// SPDX-License-Identifier: MIT OR Apache-2.0
//! Loopback-only HTTP control API for Faderry.

use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use faderry_graph::{Project, Route};
use faderry_ipc::{Cmd, MeterFrame};
use serde::Deserialize;
use tokio::sync::oneshot;

type MeterReader = dyn Fn() -> MeterFrame + Send + Sync;
type CommandWriter = dyn Fn(Cmd) -> Result<(), String> + Send + Sync;

#[derive(Clone)]
struct ApiState {
    project: Arc<Mutex<Project>>,
    read_meters: Arc<MeterReader>,
    send_command: Arc<CommandWriter>,
}

pub struct ControlConfig {
    pub port: u16,
    pub project: Arc<Mutex<Project>>,
    pub read_meters: Arc<MeterReader>,
    pub send_command: Arc<CommandWriter>,
}

pub struct ControlServer {
    shutdown: Option<oneshot::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Debug)]
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

impl ControlServer {
    pub fn start(config: ControlConfig) -> anyhow::Result<Self> {
        let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let state = ApiState {
            project: config.project,
            read_meters: config.read_meters,
            send_command: config.send_command,
        };
        let app = Router::new()
            .route("/api/v1/state", get(get_state))
            .route("/api/v1/meters", get(get_meters))
            .route("/api/v1/ch/{name}/mute", post(set_mute))
            .route("/api/v1/ch/{name}/fader", post(set_fader))
            .route("/api/v1/ch/{name}/route", post(set_route))
            .route("/api/v1/bus/{bus}/delay", post(set_bus_delay))
            .route("/api/v1/bus/{bus}/fader", post(set_bus_fader))
            .route("/api/v1/bus/{bus}/mute", post(set_bus_mute))
            .route("/api/v1/bus/{bus}/limiter", post(set_bus_limiter))
            .route("/api/v1/project/save", post(save_project))
            .route("/api/v1/project/load", post(load_project))
            .with_state(state);
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("faderry-control".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = ready_tx.send(Err(error.to_string()));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let listener = match tokio::net::TcpListener::from_std(listener) {
                        Ok(listener) => listener,
                        Err(error) => {
                            let _ = ready_tx.send(Err(error.to_string()));
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(()));
                    let _ = axum::serve(listener, app)
                        .with_graceful_shutdown(async {
                            let _ = shutdown_rx.await;
                        })
                        .await;
                });
            })?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                shutdown: Some(shutdown_tx),
                worker: Some(worker),
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                anyhow::bail!("starting HTTP API on {addr}: {error}");
            }
            Err(error) => anyhow::bail!("starting HTTP API on {addr}: {error}"),
        }
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

async fn get_state(State(state): State<ApiState>) -> ApiResult<Project> {
    state
        .project
        .lock()
        .map(|project| Json(project.clone()))
        .map_err(internal)
}

async fn get_meters(State(state): State<ApiState>) -> Json<MeterFrame> {
    Json((state.read_meters)())
}

#[derive(Deserialize)]
struct ToggleBody {
    on: bool,
}

async fn set_mute(
    State(state): State<ApiState>,
    Path(name): Path<String>,
    Json(body): Json<ToggleBody>,
) -> Result<Json<Project>, ApiError> {
    let index = input_index(&state, &name)?;
    update(
        &state,
        Cmd::SetMute {
            input: index,
            on: body.on,
        },
    )
}

#[derive(Deserialize)]
struct FaderBody {
    db: f32,
}

async fn set_fader(
    State(state): State<ApiState>,
    Path(name): Path<String>,
    Json(body): Json<FaderBody>,
) -> Result<Json<Project>, ApiError> {
    let index = input_index(&state, &name)?;
    update(
        &state,
        Cmd::SetGain {
            input: index,
            db: body.db,
        },
    )
}

#[derive(Deserialize)]
struct RouteBody {
    bus: u8,
    on: bool,
}

async fn set_route(
    State(state): State<ApiState>,
    Path(name): Path<String>,
    Json(body): Json<RouteBody>,
) -> Result<Json<Project>, ApiError> {
    let index = input_index(&state, &name)?;
    let bus = one_based_index(body.bus, "bus")?;
    update(
        &state,
        Cmd::SetRoute {
            input: index,
            bus,
            on: body.on,
        },
    )
}

#[derive(Deserialize)]
struct DelayBody {
    ms: f32,
}

async fn set_bus_delay(
    State(state): State<ApiState>,
    Path(bus): Path<u8>,
    Json(body): Json<DelayBody>,
) -> Result<Json<Project>, ApiError> {
    update(
        &state,
        Cmd::SetBusDelay {
            bus: one_based_index(bus, "bus")?,
            ms: body.ms,
        },
    )
}

async fn set_bus_fader(
    State(state): State<ApiState>,
    Path(bus): Path<u8>,
    Json(body): Json<FaderBody>,
) -> Result<Json<Project>, ApiError> {
    update(
        &state,
        Cmd::SetBusFader {
            bus: one_based_index(bus, "bus")?,
            db: body.db,
        },
    )
}

async fn set_bus_mute(
    State(state): State<ApiState>,
    Path(bus): Path<u8>,
    Json(body): Json<ToggleBody>,
) -> Result<Json<Project>, ApiError> {
    update(
        &state,
        Cmd::SetBusMute {
            bus: one_based_index(bus, "bus")?,
            on: body.on,
        },
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LimiterBody {
    on: bool,
    ceiling_dbtp: f32,
}

async fn set_bus_limiter(
    State(state): State<ApiState>,
    Path(bus): Path<u8>,
    Json(body): Json<LimiterBody>,
) -> Result<Json<Project>, ApiError> {
    update(
        &state,
        Cmd::SetBusLimiter {
            bus: one_based_index(bus, "bus")?,
            on: body.on,
            ceiling: body.ceiling_dbtp,
        },
    )
}

#[derive(Deserialize, Default)]
struct ProjectPath {
    path: Option<String>,
}

async fn save_project(
    State(state): State<ApiState>,
    Json(body): Json<ProjectPath>,
) -> Result<Json<String>, ApiError> {
    let project = state.project.lock().map_err(internal)?;
    let path = body
        .path
        .map(PathBuf::from)
        .unwrap_or_else(default_project_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(internal)?;
    }
    std::fs::write(&path, project.to_json().map_err(internal)?).map_err(internal)?;
    Ok(Json(path.display().to_string()))
}

async fn load_project(
    State(state): State<ApiState>,
    Json(body): Json<ProjectPath>,
) -> Result<Json<Project>, ApiError> {
    let path = body
        .path
        .map(PathBuf::from)
        .unwrap_or_else(default_project_path);
    let project =
        Project::from_json(&std::fs::read_to_string(path).map_err(internal)?).map_err(internal)?;
    (state.send_command)(Cmd::ApplyProject(Box::new(project.clone()))).map_err(internal)?;
    *state.project.lock().map_err(internal)? = project.clone();
    Ok(Json(project))
}

fn input_index(state: &ApiState, name: &str) -> Result<u8, ApiError> {
    state
        .project
        .lock()
        .map_err(internal)?
        .inputs
        .iter()
        .position(|input| input.name.eq_ignore_ascii_case(name))
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("unknown input: {name}")))
}

fn update(state: &ApiState, command: Cmd) -> Result<Json<Project>, ApiError> {
    let mut project = state.project.lock().map_err(internal)?;
    let mut next = project.clone();
    apply_to_project(&mut next, &command)?;
    (state.send_command)(command).map_err(internal)?;
    *project = next.clone();
    Ok(Json(next))
}

fn apply_to_project(project: &mut Project, command: &Cmd) -> Result<(), ApiError> {
    match command {
        Cmd::SetGain { input, db } => {
            finite(*db)?;
            let item = project
                .inputs
                .get_mut(usize::from(*input))
                .ok_or_else(bad_input)?;
            item.gain_db = db.clamp(-24.0, faderry_graph::MAX_INPUT_GAIN_DB);
        }
        Cmd::SetMute { input, on } => {
            let item = project
                .inputs
                .get_mut(usize::from(*input))
                .ok_or_else(bad_input)?;
            item.mute = *on;
        }
        Cmd::SetRoute { input, bus, on } => {
            if usize::from(*input) >= project.inputs.len() {
                return Err(bad_input());
            }
            if usize::from(*bus) >= project.buses.len() {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "bus index is out of range".to_owned(),
                ));
            }
            if let Some(route) = project
                .routes
                .iter_mut()
                .find(|route| route.input == *input && route.bus == *bus)
            {
                route.on = *on;
            } else if project.routes.len() < 64 {
                project.routes.push(Route {
                    input: *input,
                    bus: *bus,
                    on: *on,
                });
            } else {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "route table is full".to_owned(),
                ));
            }
            if let Some(item) = project.inputs.get_mut(usize::from(*input)) {
                item.routes = project
                    .routes
                    .iter()
                    .filter(|route| route.on && route.input == *input)
                    .map(|route| route.bus)
                    .collect();
            }
        }
        Cmd::SetBusDelay { bus, ms } => {
            finite(*ms)?;
            let item = project
                .buses
                .get_mut(usize::from(*bus))
                .ok_or_else(bad_bus)?;
            item.delay_ms = ms.clamp(0.0, 2000.0);
        }
        Cmd::SetBusFader { bus, db } => {
            finite(*db)?;
            let item = project
                .buses
                .get_mut(usize::from(*bus))
                .ok_or_else(bad_bus)?;
            item.fader_db = db.clamp(-24.0, 12.0);
        }
        Cmd::SetBusMute { bus, on } => {
            let item = project
                .buses
                .get_mut(usize::from(*bus))
                .ok_or_else(bad_bus)?;
            item.mute = *on;
        }
        Cmd::SetBusLimiter { bus, on, ceiling } => {
            finite(*ceiling)?;
            let item = project
                .buses
                .get_mut(usize::from(*bus))
                .ok_or_else(bad_bus)?;
            item.limiter.on = *on;
            item.limiter.ceiling_dbtp = ceiling.clamp(-12.0, 0.0);
        }
        _ => {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "unsupported API command".to_owned(),
            ));
        }
    }
    project.validate().map_err(internal)?;
    Ok(())
}

fn default_project_path() -> PathBuf {
    if let Ok(path) = std::env::var("APPDATA") {
        return PathBuf::from(path).join("Faderry/project.json");
    }
    if let Ok(path) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(path).join("faderry/project.json");
    }
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".config/faderry/project.json")
}

fn bad_input() -> ApiError {
    ApiError(
        StatusCode::BAD_REQUEST,
        "input index is out of range".to_owned(),
    )
}
fn bad_bus() -> ApiError {
    ApiError(
        StatusCode::BAD_REQUEST,
        "bus index is out of range".to_owned(),
    )
}
fn one_based_index(index: u8, label: &str) -> Result<u8, ApiError> {
    index.checked_sub(1).ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            format!("{label} indexes start at 1"),
        )
    })
}
fn finite(value: f32) -> Result<(), ApiError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(ApiError(
            StatusCode::BAD_REQUEST,
            "numeric values must be finite".to_owned(),
        ))
    }
}
fn internal(error: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}
