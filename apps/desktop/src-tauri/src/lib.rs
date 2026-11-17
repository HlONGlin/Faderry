// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use faderry_control::{ControlConfig, ControlServer};
use faderry_engine::{AudioEngine, DeviceLists, EngineStatus};
use faderry_graph::Project;
use faderry_ipc::{Cmd, MeterFrame, Target};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

pub struct AppState {
    pub project: Arc<Mutex<Project>>,
    pub engine: Arc<Mutex<AudioEngine>>,
    pub auto_start: Arc<Mutex<bool>>,
}

impl AppState {
    fn new() -> Self {
        let project = load_from_path(&default_project_path()).unwrap_or_default();
        let engine = AudioEngine::start(project.clone());
        Self {
            project: Arc::new(Mutex::new(project)),
            engine: Arc::new(Mutex::new(engine)),
            auto_start: Arc::new(Mutex::new(auto_start_enabled())),
        }
    }
}

#[tauri::command]
fn get_project(state: State<'_, AppState>) -> Result<Project, String> {
    state
        .project
        .lock()
        .map(|project| project.clone())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_audio_devices() -> DeviceLists {
    AudioEngine::list_devices()
}

#[tauri::command]
fn get_meters(state: State<'_, AppState>) -> MeterFrame {
    state
        .engine
        .lock()
        .map(|engine| engine.meter_snapshot())
        .unwrap_or_default()
}

#[tauri::command]
fn get_engine_status(state: State<'_, AppState>) -> EngineStatus {
    state
        .engine
        .lock()
        .map(|engine| engine.status())
        .unwrap_or(EngineStatus {
            running: false,
            backend: "Unavailable".to_owned(),
            input_device: String::new(),
            output_device: String::new(),
            error: Some("engine state lock failed".to_owned()),
        })
}

#[tauri::command]
fn get_auto_start(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .auto_start
        .lock()
        .map(|enabled| *enabled)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn rename_input(state: State<'_, AppState>, input: u8, name: String) -> Result<(), String> {
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let item = project
        .inputs
        .get_mut(usize::from(input))
        .ok_or_else(|| "input index is out of range".to_owned())?;
    item.name = clean_name(name)?;
    Ok(())
}

#[tauri::command]
fn rename_bus(state: State<'_, AppState>, bus: u8, name: String) -> Result<(), String> {
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let item = project
        .buses
        .get_mut(usize::from(bus))
        .ok_or_else(|| "bus index is out of range".to_owned())?;
    item.name = clean_name(name)?;
    Ok(())
}

fn clean_name(name: String) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err("name must contain 1 to 64 bytes".to_owned());
    }
    Ok(name.to_owned())
}

#[tauri::command]
fn restore_project(state: State<'_, AppState>, project: Project) -> Result<Project, String> {
    let mut current = state.project.lock().map_err(|error| error.to_string())?;
    replace_project(&state, &mut current, project)
}

#[tauri::command]
fn set_input_gain(state: State<'_, AppState>, input: u8, db: f32) -> Result<(), String> {
    apply(state, Cmd::SetGain { input, db })
}
#[tauri::command]
fn set_input_pan(state: State<'_, AppState>, input: u8, pan: f32) -> Result<(), String> {
    apply(state, Cmd::SetPan { input, pan })
}
#[tauri::command]
fn set_input_mute(state: State<'_, AppState>, input: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetMute { input, on })
}
#[tauri::command]
fn set_input_solo(state: State<'_, AppState>, input: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetSolo { input, on })
}
#[tauri::command]
fn set_input_pfl(state: State<'_, AppState>, input: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetPfl { input, on })
}
#[tauri::command]
fn set_input_phase(state: State<'_, AppState>, input: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetPhase { input, on })
}
#[tauri::command]
fn set_input_low_cut(
    state: State<'_, AppState>,
    input: u8,
    hz: f32,
    slope: u8,
) -> Result<(), String> {
    apply(state, Cmd::SetLowCut { input, hz, slope })
}
#[tauri::command]
fn set_eq_band(
    state: State<'_, AppState>,
    target: Target,
    band: u8,
    db: f32,
) -> Result<(), String> {
    apply(state, Cmd::SetEqBand { target, band, db })
}
#[tauri::command]
fn set_route(state: State<'_, AppState>, input: u8, bus: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetRoute { input, bus, on })
}
#[tauri::command]
fn set_bus_fader(state: State<'_, AppState>, bus: u8, db: f32) -> Result<(), String> {
    apply(state, Cmd::SetBusFader { bus, db })
}
#[tauri::command]
fn set_bus_delay(state: State<'_, AppState>, bus: u8, ms: f32) -> Result<(), String> {
    apply(state, Cmd::SetBusDelay { bus, ms })
}
#[tauri::command]
fn set_bus_limiter(
    state: State<'_, AppState>,
    bus: u8,
    on: bool,
    ceiling: f32,
) -> Result<(), String> {
    apply(state, Cmd::SetBusLimiter { bus, on, ceiling })
}

#[tauri::command]
fn set_input_device(state: State<'_, AppState>, device_id: String) -> Result<Project, String> {
    let devices = AudioEngine::list_devices();
    let device = devices
        .inputs
        .iter()
        .find(|device| device.id == device_id)
        .ok_or_else(|| format!("unknown input device: {device_id}"))?;
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let mut next = project.clone();
    for (index, input) in next.inputs.iter_mut().enumerate() {
        input.device_id = device.id.clone();
        input.channels = vec![(index % usize::from(device.channels.max(1))) as u16];
    }
    replace_project(&state, &mut project, next)
}

#[tauri::command]
fn set_input_channel(
    state: State<'_, AppState>,
    input: u8,
    channel: u16,
) -> Result<Project, String> {
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let mut next = project.clone();
    let item = next
        .inputs
        .get_mut(usize::from(input))
        .ok_or_else(|| "input index is out of range".to_owned())?;
    item.channels = vec![channel];
    replace_project(&state, &mut project, next)
}

#[tauri::command]
fn set_bus_device(
    state: State<'_, AppState>,
    bus: u8,
    device_id: String,
) -> Result<Project, String> {
    let devices = AudioEngine::list_devices();
    let device = devices
        .outputs
        .iter()
        .find(|device| device.id == device_id)
        .ok_or_else(|| format!("unknown output device: {device_id}"))?;
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let mut next = project.clone();
    let item = next
        .buses
        .get_mut(usize::from(bus))
        .ok_or_else(|| "bus index is out of range".to_owned())?;
    item.device_id = device.id.clone();
    item.channels = (0..device.channels.min(2)).collect();
    replace_project(&state, &mut project, next)
}

#[tauri::command]
fn set_bus_channel(state: State<'_, AppState>, bus: u8, channel: u16) -> Result<Project, String> {
    let devices = AudioEngine::list_devices();
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let mut next = project.clone();
    let item = next
        .buses
        .get_mut(usize::from(bus))
        .ok_or_else(|| "bus index is out of range".to_owned())?;
    let device = devices
        .outputs
        .iter()
        .find(|device| device.id == item.device_id);
    let channel_count = device.map(|device| device.channels).unwrap_or(2);
    if channel >= channel_count {
        return Err("output channel is out of range".to_owned());
    }
    item.channels = if channel_count == 1 {
        vec![channel]
    } else {
        vec![channel, channel.saturating_add(1).min(channel_count - 1)]
    };
    replace_project(&state, &mut project, next)
}

fn replace_project(
    state: &AppState,
    current: &mut Project,
    next: Project,
) -> Result<Project, String> {
    next.validate().map_err(|error| error.to_string())?;
    state
        .engine
        .lock()
        .map_err(|error| error.to_string())?
        .replace_project(next.clone());
    *current = next.clone();
    Ok(next)
}

fn apply(state: State<'_, AppState>, command: Cmd) -> Result<(), String> {
    let mut project = state.project.lock().map_err(|error| error.to_string())?;
    let mut next = project.clone();
    apply_command(&mut next, command.clone()).map_err(|error| error.to_string())?;
    state
        .engine
        .lock()
        .map_err(|error| error.to_string())?
        .send(command)
        .map_err(|error| error.to_string())?;
    *project = next;
    Ok(())
}

fn apply_engine_command(engine: &Arc<Mutex<AudioEngine>>, command: Cmd) -> Result<(), String> {
    let mut engine = engine.lock().map_err(|error| error.to_string())?;
    match command {
        Cmd::ApplyProject(project) => engine.replace_project(*project),
        command => engine.send(command).map_err(|error| error.to_string())?,
    }
    Ok(())
}

fn apply_command(project: &mut Project, command: Cmd) -> anyhow::Result<()> {
    match command {
        Cmd::SetGain { input, db } => {
            anyhow::ensure!(db.is_finite(), "gain must be finite");
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .gain_db = db.clamp(-24.0, 12.0);
        }
        Cmd::SetPan { input, pan } => {
            anyhow::ensure!(pan.is_finite(), "pan must be finite");
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .pan = pan.clamp(-1.0, 1.0);
        }
        Cmd::SetMute { input, on } => {
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .mute = on;
        }
        Cmd::SetSolo { input, on } => {
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .solo = on;
        }
        Cmd::SetPfl { input, on } => {
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .pfl = on;
        }
        Cmd::SetPhase { input, on } => {
            project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .phase = on;
        }
        Cmd::SetLowCut { input, hz, slope } => {
            anyhow::ensure!(hz.is_finite(), "low cut must be finite");
            let item = project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?;
            item.low_cut.hz = hz.clamp(40.0, 300.0);
            item.low_cut.slope = if slope >= 24 { 24 } else { 12 };
        }
        Cmd::SetEqBand {
            target: Target::Input(input),
            band,
            db,
        } => {
            anyhow::ensure!(db.is_finite(), "EQ gain must be finite");
            *project
                .inputs
                .get_mut(usize::from(input))
                .ok_or_else(|| anyhow::anyhow!("input index is out of range"))?
                .eq
                .bands
                .get_mut(usize::from(band))
                .ok_or_else(|| anyhow::anyhow!("EQ band is out of range"))? = db.clamp(-15.0, 15.0);
        }
        Cmd::SetEqBand {
            target: Target::Bus(bus),
            band,
            db,
        } => {
            anyhow::ensure!(db.is_finite(), "EQ gain must be finite");
            *project
                .buses
                .get_mut(usize::from(bus))
                .ok_or_else(|| anyhow::anyhow!("bus index is out of range"))?
                .eq
                .bands
                .get_mut(usize::from(band))
                .ok_or_else(|| anyhow::anyhow!("EQ band is out of range"))? = db.clamp(-15.0, 15.0);
        }
        Cmd::SetRoute { input, bus, on } => {
            if let Some(route) = project
                .routes
                .iter_mut()
                .find(|route| route.input == input && route.bus == bus)
            {
                route.on = on;
            } else {
                anyhow::ensure!(project.routes.len() < 64, "route table is full");
                project.routes.push(faderry_graph::Route { input, bus, on });
            }
        }
        Cmd::SetBusDelay { bus, ms } => {
            anyhow::ensure!(ms.is_finite(), "delay must be finite");
            project
                .buses
                .get_mut(usize::from(bus))
                .ok_or_else(|| anyhow::anyhow!("bus index is out of range"))?
                .delay_ms = ms.clamp(0.0, 2000.0);
        }
        Cmd::SetBusFader { bus, db } => {
            anyhow::ensure!(db.is_finite(), "bus fader must be finite");
            project
                .buses
                .get_mut(usize::from(bus))
                .ok_or_else(|| anyhow::anyhow!("bus index is out of range"))?
                .fader_db = db.clamp(-24.0, 12.0);
        }
        Cmd::SetBusLimiter { bus, on, ceiling } => {
            anyhow::ensure!(ceiling.is_finite(), "limiter ceiling must be finite");
            let item = project
                .buses
                .get_mut(usize::from(bus))
                .ok_or_else(|| anyhow::anyhow!("bus index is out of range"))?;
            item.limiter.on = on;
            item.limiter.ceiling_dbtp = ceiling.clamp(-12.0, 0.0);
        }
        Cmd::ApplyProject(next) => *project = *next,
    }
    for (input_index, input) in project.inputs.iter_mut().enumerate() {
        input.routes = project
            .routes
            .iter()
            .filter(|route| route.on && usize::from(route.input) == input_index)
            .map(|route| route.bus)
            .collect();
    }
    project.validate()?;
    Ok(())
}

#[tauri::command]
fn save_project(state: State<'_, AppState>) -> Result<String, String> {
    let project = state.project.lock().map_err(|error| error.to_string())?;
    save_to_path(&default_project_path(), &project).map_err(|error| error.to_string())
}

#[tauri::command]
fn save_project_as(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let project = state.project.lock().map_err(|error| error.to_string())?;
    save_to_path(&PathBuf::from(path), &project).map_err(|error| error.to_string())
}

#[tauri::command]
fn load_project_from(state: State<'_, AppState>, path: String) -> Result<Project, String> {
    let project =
        Project::from_json(&std::fs::read_to_string(path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let mut current = state.project.lock().map_err(|error| error.to_string())?;
    replace_project(&state, &mut current, project)
}

#[tauri::command]
fn load_project(state: State<'_, AppState>) -> Result<Project, String> {
    let project = load_from_path(&default_project_path()).map_err(|error| error.to_string())?;
    let mut current = state.project.lock().map_err(|error| error.to_string())?;
    replace_project(&state, &mut current, project)
}

#[tauri::command]
fn set_auto_start(state: State<'_, AppState>, on: bool) -> Result<(), String> {
    update_auto_start(on)?;
    *state.auto_start.lock().map_err(|error| error.to_string())? = on;
    Ok(())
}

#[tauri::command]
fn set_mini_mode(app: AppHandle, on: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_owned())?;
    window
        .set_min_size(if on {
            Some(tauri::LogicalSize::new(420.0, 180.0))
        } else {
            Some(tauri::LogicalSize::new(1080.0, 680.0))
        })
        .map_err(|error| error.to_string())?;
    window
        .set_size(if on {
            tauri::LogicalSize::new(520.0, 240.0)
        } else {
            tauri::LogicalSize::new(1440.0, 900.0)
        })
        .map_err(|error| error.to_string())?;
    use tauri::Emitter;
    app.emit("faderry-mini-mode", on)
        .map_err(|error| error.to_string())
}

fn default_project_path() -> PathBuf {
    if let Ok(path) = std::env::var("APPDATA") {
        return PathBuf::from(path).join("Faderry").join("project.json");
    }
    if let Ok(path) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(path).join("faderry").join("project.json");
    }
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".config/faderry/project.json")
}

fn auto_start_enabled() -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("reg")
            .args([
                "query",
                "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                "/v",
                "Faderry",
            ])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        autostart_path().exists()
    }
}

fn update_auto_start(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
        if on {
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            let status = std::process::Command::new("reg")
                .args([
                    "add",
                    key,
                    "/v",
                    "Faderry",
                    "/t",
                    "REG_SZ",
                    "/d",
                    executable.to_string_lossy().as_ref(),
                    "/f",
                ])
                .status()
                .map_err(|error| error.to_string())?;
            if !status.success() {
                return Err("failed to enable Windows startup".to_owned());
            }
        } else {
            let status = std::process::Command::new("reg")
                .args(["delete", key, "/v", "Faderry", "/f"])
                .status()
                .map_err(|error| error.to_string())?;
            if !status.success() {
                return Err("failed to disable Windows startup".to_owned());
            }
        }
    }
    #[cfg(not(windows))]
    {
        let path = autostart_path();
        if on {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            std::fs::write(path, format!("[Desktop Entry]\nType=Application\nName=Faderry\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n", executable.display())).map_err(|error| error.to_string())?;
        } else if path.exists() {
            std::fs::remove_file(path).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn autostart_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(".config")
        });
    base.join("autostart/faderry.desktop")
}

fn save_to_path(path: &PathBuf, project: &Project) -> anyhow::Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, project.to_json()?)?;
    Ok(path.display().to_string())
}

fn load_from_path(path: &PathBuf) -> anyhow::Result<Project> {
    if !path.exists() {
        return Ok(Project::default());
    }
    Project::from_json(&std::fs::read_to_string(path)?).or_else(|_| Ok(Project::default()))
}

pub fn run() {
    let state = AppState::new();
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_project,
            get_audio_devices,
            get_meters,
            get_engine_status,
            get_auto_start,
            rename_input,
            rename_bus,
            restore_project,
            set_input_device,
            set_input_channel,
            set_bus_device,
            set_bus_channel,
            set_input_gain,
            set_input_pan,
            set_input_mute,
            set_input_solo,
            set_input_pfl,
            set_input_phase,
            set_input_low_cut,
            set_eq_band,
            set_route,
            set_bus_fader,
            set_bus_delay,
            set_bus_limiter,
            save_project,
            save_project_as,
            load_project,
            load_project_from,
            set_auto_start,
            set_mini_mode
        ])
        .setup(|app| {
            let state = app.state::<AppState>();
            let control = ControlServer::start(ControlConfig {
                port: state
                    .project
                    .lock()
                    .map_err(|error| error.to_string())?
                    .control
                    .http_port,
                project: Arc::clone(&state.project),
                read_meters: {
                    let engine = Arc::clone(&state.engine);
                    Arc::new(move || {
                        engine
                            .lock()
                            .map(|engine| engine.meter_snapshot())
                            .unwrap_or_default()
                    })
                },
                send_command: {
                    let engine = Arc::clone(&state.engine);
                    Arc::new(move |command| apply_engine_command(&engine, command))
                },
            })
            .map_err(|error| error.to_string())?;
            app.manage(control);
            let mute_mic = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyM);
            let master_down =
                Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowDown);
            let master_up = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowUp);
            let scene_next = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
            let state = app.state::<AppState>();
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            app.global_shortcut()
                .on_shortcut(mute_mic, move |_app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Ok(mut project) = project.lock() {
                            if let Some(input) = project.inputs.first_mut() {
                                input.mute = !input.mute;
                                let _ = apply_engine_command(
                                    &engine,
                                    Cmd::SetMute {
                                        input: 0,
                                        on: input.mute,
                                    },
                                );
                            }
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            app.global_shortcut()
                .on_shortcut(master_down, move |_app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Ok(mut project) = project.lock() {
                            if let Some(bus) = project.buses.first_mut() {
                                bus.fader_db = (bus.fader_db - 1.0).clamp(-24.0, 12.0);
                                let _ = apply_engine_command(
                                    &engine,
                                    Cmd::SetBusFader {
                                        bus: 0,
                                        db: bus.fader_db,
                                    },
                                );
                            }
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            app.global_shortcut()
                .on_shortcut(master_up, move |_app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Ok(mut project) = project.lock() {
                            if let Some(bus) = project.buses.first_mut() {
                                bus.fader_db = (bus.fader_db + 1.0).clamp(-24.0, 12.0);
                                let _ = apply_engine_command(
                                    &engine,
                                    Cmd::SetBusFader {
                                        bus: 0,
                                        db: bus.fader_db,
                                    },
                                );
                            }
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            app.global_shortcut()
                .on_shortcut(scene_next, |_app, _shortcut, _event| {})
                .map_err(|error| error.to_string())?;
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Faderry");
            }
            let show = MenuItem::with_id(app, "show", "Show Faderry", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Faderry")
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .ok_or("default window icon is missing")?,
                )
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            app.manage(tray);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Faderry");
}
