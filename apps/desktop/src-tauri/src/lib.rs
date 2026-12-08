// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use faderry_control::{ControlConfig, ControlServer};
use faderry_engine::{AudioEngine, DeviceLists, EngineStatus};
use faderry_graph::Project;
use faderry_ipc::{Cmd, MeterFrame, Target};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

mod devices;
use devices::DeviceCache;

/// Passed by the login entry so Faderry starts in the tray and waits for audio devices.
const AUTOSTART_ARG: &str = "--autostart";

pub struct AppState {
    pub project: Arc<Mutex<Project>>,
    pub engine: Arc<Mutex<AudioEngine>>,
    pub auto_start: Arc<Mutex<bool>>,
    system_audio: Arc<Mutex<SystemAudioPreferences>>,
    previous_system_project: Arc<Mutex<Option<Project>>>,
    microphone_sharing: Arc<Mutex<MicrophoneSharingPreferences>>,
    /// Last project written to disk, so the autosave loop only writes real changes.
    last_saved: Arc<Mutex<Option<Project>>>,
    devices: DeviceCache,
    initializing: AtomicBool,
    exiting: AtomicBool,
    startup_handoff: Mutex<()>,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemAudioPreferences {
    auto_start: bool,
    output_device_id: Option<String>,
    // Kept for migration from versions that routed Windows playback through VB-CABLE.
    restore_output_id: Option<String>,
    cable_playback_id: Option<String>,
    cable_capture_id: Option<String>,
    physical_output_id: Option<String>,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MicrophoneSharingPreferences {
    auto_start: bool,
    restore_input_id: Option<String>,
    cable_playback_id: Option<String>,
    cable_capture_id: Option<String>,
    shared_project: Option<Project>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemAudioStatus {
    available: bool,
    active: bool,
    auto_start: bool,
    source_name: Option<String>,
    output_name: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MicrophoneSharingStatus {
    available: bool,
    active: bool,
    auto_start: bool,
    cable_name: Option<String>,
    default_input_name: Option<String>,
}

impl AppState {
    fn new() -> Self {
        // Only load local preferences here. Single-instance detection and window
        // creation must happen before any driver calls or audio device waits.
        let project = load_from_path(&default_project_path()).unwrap_or_default();
        Self {
            project: Arc::new(Mutex::new(project)),
            engine: Arc::new(Mutex::new(AudioEngine::pending())),
            auto_start: Arc::new(Mutex::new(auto_start_enabled())),
            system_audio: Arc::new(Mutex::new(load_system_audio_preferences())),
            previous_system_project: Arc::new(Mutex::new(None)),
            microphone_sharing: Arc::new(Mutex::new(load_microphone_sharing_preferences())),
            last_saved: Arc::new(Mutex::new(None)),
            devices: DeviceCache::default(),
            initializing: AtomicBool::new(true),
            exiting: AtomicBool::new(false),
            startup_handoff: Mutex::new(()),
        }
    }

    fn initialize_audio(&self, launched_at_login: bool) -> Result<(), String> {
        if launched_at_login {
            wait_for_saved_devices(self, Duration::from_secs(45));
        }
        if self.exiting.load(Ordering::Acquire) {
            return Ok(());
        }
        let base_project = load_from_path(&default_project_path()).unwrap_or_default();
        let mut project = base_project.clone();
        let mut preferences = load_system_audio_preferences();
        let mut microphone_preferences = load_microphone_sharing_preferences();
        let mut previous_system_project = None;
        let devices = self.devices.get(false);
        migrate_legacy_system_audio_preferences(&mut preferences, &devices);
        let mut microphone_start = None;
        if microphone_preferences.auto_start {
            if let (Some(shared_project), Some((cable_playback, cable_capture))) = (
                microphone_preferences.shared_project.clone(),
                find_cable_endpoints(&devices, &microphone_preferences),
            ) {
                // Fall back to another physical mic if the last one is unplugged.
                let source = choose_shared_microphone(
                    &devices,
                    &shared_project.inputs[0].device_id,
                    microphone_preferences.restore_input_id.as_deref(),
                );
                if let (true, Some(source)) = (
                    is_microphone_sharing_project(&shared_project, cable_playback),
                    source,
                ) {
                    let shared_project = retarget_microphone(&shared_project, source);
                    let restore_input = find_microphone_restore_endpoint(
                        &devices,
                        &microphone_preferences,
                        &source.id,
                    );
                    if let Some(restore_input) = restore_input {
                        microphone_preferences.restore_input_id = Some(restore_input.id.clone());
                        microphone_preferences.cable_playback_id = Some(cable_playback.id.clone());
                        microphone_preferences.cable_capture_id = Some(cable_capture.id.clone());
                        project = shared_project;
                        microphone_start =
                            Some((cable_capture.id.clone(), restore_input.id.clone()));
                    }
                }
            }
            if microphone_start.is_none() {
                if let (Some(cable_id), Some(restore_id)) = (
                    microphone_preferences.cable_capture_id.as_deref(),
                    microphone_preferences.restore_input_id.as_deref(),
                ) {
                    if devices
                        .inputs
                        .iter()
                        .any(|device| device.is_default && device.id == cable_id)
                    {
                        let _ = set_default_endpoint(restore_id);
                    }
                }
            }
        }
        if microphone_start.is_some() && preferences.auto_start {
            preferences = SystemAudioPreferences::default();
            let _ = save_system_audio_preferences(&preferences);
        }
        if preferences.auto_start && microphone_start.is_none() {
            if let Some((next, output)) = prepare_system_audio(&project, &devices, &preferences) {
                preferences.output_device_id = Some(output.id.clone());
                project = next;
                previous_system_project = Some(base_project.clone());
            } else {
                preferences = SystemAudioPreferences::default();
            }
        }
        let mut engine = AudioEngine::start(project.clone());
        // A quit during startup must either cancel before changing the default
        // microphone, or see the fully published state so it can restore it.
        let _handoff = self
            .startup_handoff
            .lock()
            .map_err(|error| error.to_string())?;
        if self.exiting.load(Ordering::Acquire) {
            return Ok(());
        }
        let engine_status = engine.status();
        if let Some((cable_id, restore_id)) = microphone_start {
            if engine_status.running
                && engine_status.backend.contains("WASAPI")
                && set_default_endpoint(&cable_id).is_ok()
            {
                self.devices.note_default(&cable_id);
                let _ = save_microphone_sharing_preferences(&microphone_preferences);
            } else {
                if set_default_endpoint(&restore_id).is_ok() {
                    self.devices.note_default(&restore_id);
                }
                project = base_project.clone();
                engine = AudioEngine::start(project.clone());
            }
        }
        if previous_system_project.is_some()
            && (!engine_status.running || !engine_status.backend.contains("WASAPI"))
        {
            project = base_project.clone();
            previous_system_project = None;
            preferences = SystemAudioPreferences::default();
            engine = AudioEngine::start(project.clone());
        }
        let _ = save_system_audio_preferences(&preferences);
        let auto_start = auto_start_enabled();
        if auto_start {
            // Refresh legacy entries so moved or previously unquoted paths keep working.
            let _ = refresh_auto_start();
        }
        *self.project.lock().map_err(|error| error.to_string())? = project;
        *self.engine.lock().map_err(|error| error.to_string())? = engine;
        *self.auto_start.lock().map_err(|error| error.to_string())? = auto_start;
        *self
            .system_audio
            .lock()
            .map_err(|error| error.to_string())? = preferences;
        *self
            .previous_system_project
            .lock()
            .map_err(|error| error.to_string())? = previous_system_project;
        *self
            .microphone_sharing
            .lock()
            .map_err(|error| error.to_string())? = microphone_preferences;
        self.initializing.store(false, Ordering::Release);
        Ok(())
    }

    /// Writes the user's project to the default location. While system capture is
    /// active the live project is a temporary loopback layout, so the saved
    /// microphone project is left untouched.
    fn persist_project(&self) -> anyhow::Result<()> {
        if self.initializing.load(Ordering::Acquire) {
            return Ok(());
        }
        let system_active = self
            .previous_system_project
            .lock()
            .map(|previous| previous.is_some())
            .unwrap_or(true);
        if system_active {
            return Ok(());
        }
        let current = self
            .project
            .lock()
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        persist_microphone_project_if_active(self, &current);
        let mut last_saved = self
            .last_saved
            .lock()
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        if last_saved.as_ref() == Some(&*current) {
            return Ok(());
        }
        let project = current.clone();
        drop(current);
        save_to_path(&default_project_path(), &project)?;
        *last_saved = Some(project);
        Ok(())
    }
}

fn migrate_legacy_system_audio_preferences(
    preferences: &mut SystemAudioPreferences,
    devices: &DeviceLists,
) {
    let has_legacy_route = preferences.restore_output_id.is_some()
        || preferences.cable_playback_id.is_some()
        || preferences.cable_capture_id.is_some();
    if !has_legacy_route {
        return;
    }

    if let (Some(cable_id), Some(restore_id)) = (
        preferences.cable_playback_id.as_deref(),
        preferences.restore_output_id.as_deref(),
    ) {
        if devices
            .outputs
            .iter()
            .any(|device| device.is_default && device.id == cable_id)
        {
            let _ = set_default_endpoint(restore_id);
        }
    }

    let migrated = SystemAudioPreferences {
        auto_start: preferences.auto_start,
        output_device_id: preferences
            .physical_output_id
            .clone()
            .or_else(|| preferences.restore_output_id.clone()),
        ..SystemAudioPreferences::default()
    };
    *preferences = migrated;
}

fn prepare_system_audio<'a>(
    project: &Project,
    devices: &'a DeviceLists,
    preferences: &SystemAudioPreferences,
) -> Option<(Project, &'a faderry_audio_io::DeviceInfo)> {
    let loopback = devices
        .inputs
        .iter()
        .find(|device| device.id == faderry_audio_io::SYSTEM_LOOPBACK_ID)?;
    if !devices.backend.contains("WASAPI")
        || loopback.channels < 2
        || project.inputs.len() < 2
        || project.buses.is_empty()
    {
        return None;
    }
    let current_default = devices.outputs.iter().find(|device| device.is_default);
    let output = preferences
        .output_device_id
        .as_deref()
        .and_then(|id| devices.outputs.iter().find(|device| device.id == id))
        .or_else(|| {
            project.buses.first().and_then(|bus| {
                devices
                    .outputs
                    .iter()
                    .find(|device| device.id == bus.device_id)
            })
        })
        .or(current_default)
        .or_else(|| devices.outputs.first())?;

    let mut next = project.clone();
    for (index, input) in next.inputs.iter_mut().enumerate() {
        input.device_id = loopback.id.clone();
        input.channels = vec![(index % 2) as u16];
        input.mute = index >= 2;
        input.solo = false;
        input.pan = if index == 0 {
            -1.0
        } else if index == 1 {
            1.0
        } else {
            0.0
        };
        input.routes = if index < 2 { vec![0] } else { Vec::new() };
    }
    next.routes = next
        .inputs
        .iter()
        .enumerate()
        .flat_map(|(input, _)| {
            next.buses
                .iter()
                .enumerate()
                .map(move |(bus, _)| faderry_graph::Route {
                    input: input as u8,
                    bus: bus as u8,
                    on: input < 2 && bus == 0,
                })
        })
        .collect();
    next.buses[0].device_id = output.id.clone();
    next.buses[0].channels = if output.channels > 1 {
        vec![0, 1]
    } else {
        vec![0]
    };
    next.buses[0].delay_ms = 0.0;
    next.validate().ok()?;
    Some((next, output))
}

fn system_audio_preferences_path() -> PathBuf {
    default_project_path().with_file_name("system-audio.json")
}

fn microphone_sharing_preferences_path() -> PathBuf {
    default_project_path().with_file_name("microphone-sharing.json")
}

fn load_system_audio_preferences() -> SystemAudioPreferences {
    std::fs::read_to_string(system_audio_preferences_path())
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

fn save_system_audio_preferences(preferences: &SystemAudioPreferences) -> anyhow::Result<()> {
    let path = system_audio_preferences_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(preferences)?)?;
    Ok(())
}

fn load_microphone_sharing_preferences() -> MicrophoneSharingPreferences {
    std::fs::read_to_string(microphone_sharing_preferences_path())
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

fn save_microphone_sharing_preferences(
    preferences: &MicrophoneSharingPreferences,
) -> anyhow::Result<()> {
    let path = microphone_sharing_preferences_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(preferences)?)?;
    Ok(())
}

fn find_cable_endpoints<'a>(
    devices: &'a DeviceLists,
    preferences: &MicrophoneSharingPreferences,
) -> Option<(
    &'a faderry_audio_io::DeviceInfo,
    &'a faderry_audio_io::DeviceInfo,
)> {
    let cable_playback = preferences
        .cable_playback_id
        .as_deref()
        .and_then(|id| devices.outputs.iter().find(|device| device.id == id))
        .filter(|device| is_cable_playback(device))
        .or_else(|| {
            devices
                .outputs
                .iter()
                .find(|device| is_cable_playback(device))
        })?;
    let cable_capture = preferences
        .cable_capture_id
        .as_deref()
        .and_then(|id| devices.inputs.iter().find(|device| device.id == id))
        .filter(|device| is_cable_capture(device))
        .or_else(|| {
            devices
                .inputs
                .iter()
                .find(|device| is_cable_capture(device))
        })?;
    (cable_playback.channels >= 2 && cable_capture.channels >= 1)
        .then_some((cable_playback, cable_capture))
}

fn find_microphone_restore_endpoint<'a>(
    devices: &'a DeviceLists,
    preferences: &MicrophoneSharingPreferences,
    source_id: &str,
) -> Option<&'a faderry_audio_io::DeviceInfo> {
    let physical = || {
        devices
            .inputs
            .iter()
            .filter(|device| is_physical_microphone(device))
    };
    physical()
        .find(|device| device.is_default)
        .or_else(|| {
            preferences
                .restore_input_id
                .as_deref()
                .and_then(|id| physical().find(|device| device.id == id))
        })
        // Windows may already be set to CABLE Output before sharing is enabled.
        .or_else(|| physical().find(|device| device.id == source_id))
}

fn is_cable_playback(device: &faderry_audio_io::DeviceInfo) -> bool {
    let name = device.name.to_ascii_lowercase();
    name.contains("cable") && name.contains("input")
}

fn is_cable_capture(device: &faderry_audio_io::DeviceInfo) -> bool {
    let name = device.name.to_ascii_lowercase();
    name.contains("cable") && name.contains("output")
}

/// A capture device a person can speak into: not the loopback, the null device or a virtual cable.
fn is_physical_microphone(device: &faderry_audio_io::DeviceInfo) -> bool {
    let name = device.name.to_ascii_lowercase();
    device.id != faderry_audio_io::SYSTEM_LOOPBACK_ID
        && device.id != "null-input"
        && device.channels > 0
        && !is_cable_capture(device)
        && !name.contains("voicemeeter")
}

/// Picks which microphone should feed the shared, boosted signal.
///
/// A physical microphone selected as the Windows default wins, so choosing any mic in
/// Windows sound settings (or plugging in a headset) re-targets the boost. Otherwise the
/// current source is kept while it exists, then the remembered mic, then any mic.
fn choose_shared_microphone<'a>(
    devices: &'a DeviceLists,
    current_source: &str,
    remembered: Option<&str>,
) -> Option<&'a faderry_audio_io::DeviceInfo> {
    let physical = || {
        devices
            .inputs
            .iter()
            .filter(|device| is_physical_microphone(device))
    };
    physical()
        .find(|device| device.is_default)
        .or_else(|| physical().find(|device| device.id == current_source))
        .or_else(|| remembered.and_then(|id| physical().find(|device| device.id == id)))
        .or_else(|| physical().next())
}

fn retarget_microphone(project: &Project, device: &faderry_audio_io::DeviceInfo) -> Project {
    let mut next = project.clone();
    let same_device = project
        .inputs
        .first()
        .is_some_and(|input| input.device_id == device.id);
    if same_device {
        return next;
    }
    let channels = usize::from(device.channels.max(1));
    for (index, input) in next.inputs.iter_mut().enumerate() {
        input.device_id = device.id.clone();
        input.channels = vec![(index % channels) as u16];
    }
    next
}

/// While microphone sharing is on, keeps CABLE Output as the Windows microphone for every
/// role and makes the boost follow whichever physical microphone the user picks.
fn follow_default_microphone(state: &AppState) {
    let Ok(preferences) = state.microphone_sharing.lock().map(|value| value.clone()) else {
        return;
    };
    if !preferences.auto_start {
        return;
    }
    let devices = state.devices.get(false);
    if !devices.backend.contains("WASAPI") {
        return;
    }
    let Some((cable_playback, cable_capture)) = find_cable_endpoints(&devices, &preferences) else {
        return;
    };
    let default_is_cable = devices
        .inputs
        .iter()
        .any(|device| device.is_default && device.id == cable_capture.id);
    let Ok(mut project) = state.project.lock() else {
        return;
    };
    if !is_microphone_sharing_project(&project, cable_playback) {
        return;
    }
    let current_source = project.inputs[0].device_id.clone();
    let source_present = devices
        .inputs
        .iter()
        .any(|device| device.id == current_source && is_physical_microphone(device));
    if default_is_cable && source_present {
        return;
    }
    let Some(target) = choose_shared_microphone(
        &devices,
        &current_source,
        preferences.restore_input_id.as_deref(),
    ) else {
        return;
    };
    if target.id != current_source {
        let next = retarget_microphone(&project, target);
        if replace_project(state, &mut project, next).is_err() {
            return;
        }
    }
    drop(project);
    if let Ok(mut current) = state.microphone_sharing.lock() {
        current.restore_input_id = Some(target.id.clone());
        current.cable_capture_id = Some(cable_capture.id.clone());
        current.cable_playback_id = Some(cable_playback.id.clone());
        if let Ok(project) = state.project.lock() {
            current.shared_project = Some(project.clone());
        }
        let _ = save_microphone_sharing_preferences(&current);
    }
    if !default_is_cable {
        let _ = set_default_endpoint(&cable_capture.id);
    }
}

fn is_microphone_sharing_project(
    project: &Project,
    cable_playback: &faderry_audio_io::DeviceInfo,
) -> bool {
    project.inputs.first().is_some()
        && project
            .buses
            .get(1)
            .is_some_and(|bus| bus.device_id == cable_playback.id && bus.channels.len() >= 2)
        && project
            .routes
            .iter()
            .any(|route| route.input == 0 && route.bus == 1 && route.on)
}

fn restore_system_audio_output(state: &AppState) {
    let Ok(preferences) = state
        .system_audio
        .lock()
        .map(|preferences| preferences.clone())
    else {
        return;
    };
    let (Some(cable_id), Some(restore_id)) = (
        &preferences.cable_playback_id,
        &preferences.restore_output_id,
    ) else {
        return;
    };
    let devices = AudioEngine::list_devices();
    if devices
        .outputs
        .iter()
        .any(|device| device.id == *cable_id && device.is_default)
    {
        let _ = set_default_endpoint(restore_id);
    }
}

fn restore_microphone_input(state: &AppState) {
    let Ok(mut preferences) = state
        .microphone_sharing
        .lock()
        .map(|preferences| preferences.clone())
    else {
        return;
    };
    let (Some(cable_id), Some(restore_id)) = (
        preferences.cable_capture_id.as_deref(),
        preferences.restore_input_id.as_deref(),
    ) else {
        return;
    };
    if let Ok(project) = state.project.lock() {
        preferences.shared_project = Some(project.clone());
        let _ = save_microphone_sharing_preferences(&preferences);
    }
    let devices = AudioEngine::list_devices();
    if devices
        .inputs
        .iter()
        .any(|device| device.id == cable_id && device.is_default)
    {
        let _ = set_default_endpoint(restore_id);
    }
}

fn set_default_endpoint(endpoint_id: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_audio::set_default_endpoint(endpoint_id)
    }
    #[cfg(not(windows))]
    {
        let _ = endpoint_id;
        Err("Automatic audio endpoint routing is only available on Windows".to_owned())
    }
}

#[cfg(windows)]
mod windows_audio {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Unknown {
        vtable: *const *const c_void,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            class: *const Guid,
            outer: *mut c_void,
            context: u32,
            interface: *const Guid,
            result: *mut *mut c_void,
        ) -> i32;
    }

    pub fn set_default_endpoint(endpoint_id: &str) -> Result<(), String> {
        const CLSID_POLICY_CONFIG: Guid = Guid {
            data1: 0x870af99c,
            data2: 0x171d,
            data3: 0x4f9e,
            data4: [0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9],
        };
        const IID_POLICY_CONFIG: Guid = Guid {
            data1: 0xf8679f50,
            data2: 0x850a,
            data3: 0x41cf,
            data4: [0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90, 0xc8],
        };
        let initialized = unsafe { CoInitializeEx(std::ptr::null_mut(), 0x2) };
        if initialized < 0 && initialized != 0x80010106_u32 as i32 {
            return Err(format!(
                "Could not initialize Windows audio control (0x{:08x})",
                initialized as u32
            ));
        }
        let uninitialize = initialized >= 0;
        let mut policy = std::ptr::null_mut();
        let created = unsafe {
            CoCreateInstance(
                &CLSID_POLICY_CONFIG,
                std::ptr::null_mut(),
                0x17,
                &IID_POLICY_CONFIG,
                &mut policy,
            )
        };
        if created < 0 {
            if uninitialize {
                unsafe { CoUninitialize() }
            }
            return Err(format!(
                "Could not access Windows audio settings (0x{:08x})",
                created as u32
            ));
        }
        // Device IDs from cpal carry a "wasapi:" host prefix; Windows expects the raw endpoint ID.
        let endpoint_id = endpoint_id.strip_prefix("wasapi:").unwrap_or(endpoint_id);
        let wide: Vec<u16> = endpoint_id.encode_utf16().chain(Some(0)).collect();
        let vtable = unsafe { (*(policy as *mut Unknown)).vtable };
        let set_default: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
            unsafe { std::mem::transmute(*vtable.add(13)) };
        let mut result = 0;
        for role in 0..=2 {
            result = unsafe { set_default(policy, wide.as_ptr(), role) };
            if result < 0 {
                break;
            }
        }
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(*vtable.add(2)) };
        unsafe { release(policy) };
        if uninitialize {
            unsafe { CoUninitialize() }
        }
        if result < 0 {
            Err(format!(
                "Could not change the Windows default audio device (0x{:08x})",
                result as u32
            ))
        } else {
            Ok(())
        }
    }
}

#[tauri::command]
async fn get_project(app: AppHandle) -> Result<Project, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>()
            .project
            .lock()
            .map(|project| project.clone())
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn get_audio_devices(app: AppHandle, refresh: Option<bool>) -> Result<DeviceLists, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>()
            .devices
            .get(refresh.unwrap_or(false))
            .as_ref()
            .clone()
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_system_audio_status(app: AppHandle) -> Result<SystemAudioStatus, String> {
    tauri::async_runtime::spawn_blocking(move || system_audio_status(&app.state::<AppState>()))
        .await
        .map_err(|error| error.to_string())?
}

fn system_audio_status(state: &AppState) -> Result<SystemAudioStatus, String> {
    let devices = state.devices.snapshot();
    let preferences = state
        .system_audio
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    let source = devices
        .inputs
        .iter()
        .find(|device| device.id == faderry_audio_io::SYSTEM_LOOPBACK_ID);
    let project = state.project.lock().map_err(|error| error.to_string())?;
    let engine = state
        .engine
        .lock()
        .map_err(|error| error.to_string())?
        .status();
    let active = preferences.auto_start
        && engine.running
        && engine.backend.contains("WASAPI")
        && project
            .inputs
            .first()
            .is_some_and(|input| input.device_id == faderry_audio_io::SYSTEM_LOOPBACK_ID);
    let output_name = project.buses.first().and_then(|bus| {
        devices
            .outputs
            .iter()
            .find(|device| device.id == bus.device_id)
            .map(|device| device.name.clone())
    });
    Ok(SystemAudioStatus {
        available: source.is_some() && devices.backend.contains("WASAPI"),
        active,
        auto_start: preferences.auto_start,
        source_name: source.map(|device| device.name.clone()),
        output_name,
    })
}

#[tauri::command]
async fn get_microphone_sharing_status(app: AppHandle) -> Result<MicrophoneSharingStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        microphone_sharing_status(&app.state::<AppState>())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn microphone_sharing_status(state: &AppState) -> Result<MicrophoneSharingStatus, String> {
    let devices = state.devices.snapshot();
    let preferences = state
        .microphone_sharing
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    let endpoints = find_cable_endpoints(&devices, &preferences);
    let project = state.project.lock().map_err(|error| error.to_string())?;
    let default_input = devices.inputs.iter().find(|device| device.is_default);
    let engine = state
        .engine
        .lock()
        .map_err(|error| error.to_string())?
        .status();
    let active = engine.running
        && engine.backend.contains("WASAPI")
        && preferences.auto_start
        && endpoints.is_some_and(|(playback, capture)| {
            default_input.is_some_and(|device| device.id == capture.id)
                && is_microphone_sharing_project(&project, playback)
        });
    Ok(MicrophoneSharingStatus {
        available: endpoints.is_some(),
        active,
        auto_start: preferences.auto_start,
        cable_name: endpoints.map(|(playback, _)| playback.name.clone()),
        default_input_name: default_input.map(|device| device.name.clone()),
    })
}

#[tauri::command]
async fn set_microphone_sharing(
    app: AppHandle,
    project: Project,
    enabled: bool,
) -> Result<MicrophoneSharingStatus, String> {
    // Opening audio streams can take seconds. Keep the UI responsive while connecting.
    tauri::async_runtime::spawn_blocking(move || {
        set_microphone_sharing_inner(app.state::<AppState>(), project, enabled)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn set_microphone_sharing_inner(
    state: State<'_, AppState>,
    project: Project,
    enabled: bool,
) -> Result<MicrophoneSharingStatus, String> {
    let current_preferences = state
        .microphone_sharing
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    if enabled {
        if state
            .system_audio
            .lock()
            .map_err(|error| error.to_string())?
            .auto_start
        {
            return Err(
                "Turn off system playback routing before sharing the processed microphone"
                    .to_owned(),
            );
        }
        let devices = AudioEngine::list_devices();
        let (cable_playback, cable_capture) = find_cable_endpoints(&devices, &current_preferences)
            .ok_or_else(|| {
                "Install VB-CABLE and confirm CABLE Input and CABLE Output are available".to_owned()
            })?;
        if !is_microphone_sharing_project(&project, cable_playback) {
            return Err(
                "Route the microphone to the VB-CABLE output bus before sharing it".to_owned(),
            );
        }
        if !devices.inputs.iter().any(|device| {
            device.id == project.inputs[0].device_id && is_physical_microphone(device)
        }) {
            return Err("Select a physical microphone before sharing processed audio".to_owned());
        }
        project.validate().map_err(|error| error.to_string())?;
        let restore_input = find_microphone_restore_endpoint(
            &devices,
            &current_preferences,
            &project.inputs[0].device_id,
        )
        .ok_or_else(|| "Could not determine the Windows microphone to restore".to_owned())?;
        let mut next_preferences = current_preferences.clone();
        next_preferences.auto_start = true;
        next_preferences.restore_input_id = Some(restore_input.id.clone());
        next_preferences.cable_playback_id = Some(cable_playback.id.clone());
        next_preferences.cable_capture_id = Some(cable_capture.id.clone());
        next_preferences.shared_project = Some(project.clone());
        save_microphone_sharing_preferences(&next_preferences)
            .map_err(|error| error.to_string())?;

        let mut current = state.project.lock().map_err(|error| error.to_string())?;
        let previous = current.clone();
        if let Err(error) = replace_project(&state, &mut current, project) {
            let _ = save_microphone_sharing_preferences(&current_preferences);
            return Err(error);
        }
        if let Err(error) = save_microphone_sharing_preferences(&next_preferences) {
            let _ = replace_project(&state, &mut current, previous);
            let _ = save_microphone_sharing_preferences(&current_preferences);
            return Err(error.to_string());
        }
        let status = state
            .engine
            .lock()
            .map_err(|error| error.to_string())?
            .status();
        if !status.running || !status.backend.contains("WASAPI") {
            let _ = replace_project(&state, &mut current, previous);
            let _ = save_microphone_sharing_preferences(&current_preferences);
            return Err("Faderry could not open the microphone and VB-CABLE. Windows settings were not changed.".to_owned());
        }
        if let Err(error) = set_default_endpoint(&cable_capture.id) {
            let _ = set_default_endpoint(&restore_input.id);
            let _ = replace_project(&state, &mut current, previous);
            let _ = save_microphone_sharing_preferences(&current_preferences);
            return Err(error);
        }
        *state
            .microphone_sharing
            .lock()
            .map_err(|error| error.to_string())? = next_preferences;
    } else {
        let devices = AudioEngine::list_devices();
        if let (Some(cable_id), Some(restore_id)) = (
            current_preferences.cable_capture_id.as_deref(),
            current_preferences.restore_input_id.as_deref(),
        ) {
            if devices
                .inputs
                .iter()
                .any(|device| device.id == cable_id && device.is_default)
            {
                set_default_endpoint(restore_id)?;
            }
        }
        let mut current = state.project.lock().map_err(|error| error.to_string())?;
        let previous = current.clone();
        if let Err(error) = replace_project(&state, &mut current, project) {
            if current_preferences.auto_start {
                if let Some(cable_id) = current_preferences.cable_capture_id.as_deref() {
                    let _ = set_default_endpoint(cable_id);
                }
            }
            return Err(error);
        }
        let cleared_preferences = MicrophoneSharingPreferences::default();
        if let Err(error) = save_microphone_sharing_preferences(&cleared_preferences) {
            let _ = replace_project(&state, &mut current, previous);
            if current_preferences.auto_start {
                if let Some(cable_id) = current_preferences.cable_capture_id.as_deref() {
                    let _ = set_default_endpoint(cable_id);
                }
            }
            return Err(error.to_string());
        }
        *state
            .microphone_sharing
            .lock()
            .map_err(|error| error.to_string())? = cleared_preferences;
    }
    state.devices.get(true);
    microphone_sharing_status(&state)
}

#[tauri::command]
fn set_system_audio_routing(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SystemAudioStatus, String> {
    if enabled {
        if state
            .microphone_sharing
            .lock()
            .map_err(|error| error.to_string())?
            .auto_start
        {
            return Err(
                "Turn off processed microphone sharing before routing system playback".to_owned(),
            );
        }
        let devices = AudioEngine::list_devices();
        let preferences = state
            .system_audio
            .lock()
            .map_err(|error| error.to_string())?
            .clone();
        let current = state
            .project
            .lock()
            .map_err(|error| error.to_string())?
            .clone();
        let (next, output) = prepare_system_audio(&current, &devices, &preferences)
            .ok_or_else(|| "WASAPI system loopback capture is not available".to_owned())?;
        let next_preferences = SystemAudioPreferences {
            auto_start: true,
            output_device_id: Some(output.id.clone()),
            ..SystemAudioPreferences::default()
        };
        save_system_audio_preferences(&next_preferences).map_err(|error| error.to_string())?;
        let mut project = state.project.lock().map_err(|error| error.to_string())?;
        let previous = project.clone();
        let applied = replace_project(&state, &mut project, next);
        if let Err(error) = applied {
            let _ = save_system_audio_preferences(&preferences);
            return Err(error);
        }
        drop(project);
        let engine_status = state
            .engine
            .lock()
            .map_err(|error| error.to_string())?
            .status();
        if !engine_status.running || !engine_status.backend.contains("WASAPI") {
            if let Ok(mut current) = state.project.lock() {
                let _ = replace_project(&state, &mut current, previous);
            }
            let _ = save_system_audio_preferences(&preferences);
            return Err(engine_status.error.unwrap_or_else(|| {
                "Faderry could not start WASAPI system loopback capture".to_owned()
            }));
        }
        *state
            .previous_system_project
            .lock()
            .map_err(|error| error.to_string())? = Some(previous);
        let mut preferences = state
            .system_audio
            .lock()
            .map_err(|error| error.to_string())?;
        *preferences = next_preferences;
    } else {
        if let Some(previous) = state
            .previous_system_project
            .lock()
            .map_err(|error| error.to_string())?
            .take()
        {
            let mut project = state.project.lock().map_err(|error| error.to_string())?;
            replace_project(&state, &mut project, previous)?;
        }
        let mut preferences = state
            .system_audio
            .lock()
            .map_err(|error| error.to_string())?;
        *preferences = SystemAudioPreferences::default();
        save_system_audio_preferences(&preferences).map_err(|error| error.to_string())?;
    }
    state.devices.get(true);
    system_audio_status(&state)
}

#[tauri::command]
fn get_meters(state: State<'_, AppState>) -> MeterFrame {
    state
        .engine
        .try_lock()
        .map(|engine| engine.meter_snapshot())
        .unwrap_or_default()
}

#[tauri::command]
async fn get_engine_status(app: AppHandle) -> Result<EngineStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if state.initializing.load(Ordering::Acquire) {
            return Ok(EngineStatus {
                running: false,
                backend: "Starting".to_owned(),
                input_device: String::new(),
                output_device: String::new(),
                error: None,
            });
        }
        state
            .engine
            .lock()
            .map(|engine| engine.status())
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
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
fn set_bus_mute(state: State<'_, AppState>, bus: u8, on: bool) -> Result<(), String> {
    apply(state, Cmd::SetBusMute { bus, on })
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
    persist_microphone_project_if_active(state, &next);
    Ok(next)
}

fn persist_microphone_project_if_active(state: &AppState, project: &Project) {
    if let Ok(mut preferences) = state.microphone_sharing.lock() {
        if preferences.auto_start && preferences.shared_project.as_ref() != Some(project) {
            let previous = preferences.shared_project.take();
            preferences.shared_project = Some(project.clone());
            if let Err(error) = save_microphone_sharing_preferences(&preferences) {
                preferences.shared_project = previous;
                eprintln!("microphone sharing autosave failed: {error}");
            }
        }
    }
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
    // The maintenance loop saves the latest shared project once per cycle,
    // rather than rewriting the configuration for every slider event.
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
                .gain_db = db.clamp(-24.0, faderry_graph::MAX_INPUT_GAIN_DB);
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
        Cmd::SetBusMute { bus, on } => {
            project
                .buses
                .get_mut(usize::from(bus))
                .ok_or_else(|| anyhow::anyhow!("bus index is out of range"))?
                .mute = on;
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
    // During system capture the live project is a temporary loopback layout; keep the
    // user's microphone project as the startup default instead.
    let project = match state
        .previous_system_project
        .lock()
        .map_err(|error| error.to_string())?
        .clone()
    {
        Some(previous) => previous,
        None => state
            .project
            .lock()
            .map_err(|error| error.to_string())?
            .clone(),
    };
    let path =
        save_to_path(&default_project_path(), &project).map_err(|error| error.to_string())?;
    if let Ok(mut last_saved) = state.last_saved.lock() {
        *last_saved = Some(project);
    }
    Ok(path)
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
fn set_auto_start(state: State<'_, AppState>, on: bool) -> Result<bool, String> {
    update_auto_start(on)?;
    let enabled = auto_start_enabled();
    if enabled != on {
        return Err(if on {
            "Windows did not accept the startup entry. Check Task Manager > Startup apps."
                .to_owned()
        } else {
            "The startup entry could not be removed.".to_owned()
        });
    }
    *state.auto_start.lock().map_err(|error| error.to_string())? = enabled;
    Ok(enabled)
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

#[tauri::command]
fn open_sound_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:sound")
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Windows sound settings are only available on Windows".to_owned())
    }
}

#[tauri::command]
fn open_virtual_cable_page() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg("https://vb-audio.com/Cable/")
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("The VB-CABLE download page is opened from Windows".to_owned())
    }
}

/// Downloads the official VB-CABLE driver pack and launches its installer with
/// administrator rights. The user still confirms UAC and clicks "Install Driver".
#[tauri::command]
async fn install_virtual_cable() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(|| {
            let folder = std::env::temp_dir().join("Faderry-VBCABLE");
            let archive = std::env::temp_dir().join("Faderry-VBCABLE.zip");
            let setup = if cfg!(target_pointer_width = "64") {
                "VBCABLE_Setup_x64.exe"
            } else {
                "VBCABLE_Setup.exe"
            };
            // Paths are passed as environment variables so no user path is spliced into script text.
            let script = "$ErrorActionPreference = 'Stop'; \
                [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
                Invoke-WebRequest -UseBasicParsing -Uri $env:FADERRY_CABLE_URL -OutFile $env:FADERRY_CABLE_ZIP; \
                if (Test-Path -LiteralPath $env:FADERRY_CABLE_DIR) { Remove-Item -LiteralPath $env:FADERRY_CABLE_DIR -Recurse -Force }; \
                Expand-Archive -LiteralPath $env:FADERRY_CABLE_ZIP -DestinationPath $env:FADERRY_CABLE_DIR -Force; \
                Start-Process -FilePath (Join-Path $env:FADERRY_CABLE_DIR $env:FADERRY_CABLE_SETUP) -Verb RunAs";
            let mut command = std::process::Command::new("powershell.exe");
            command
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
                .env("FADERRY_CABLE_URL", VB_CABLE_PACKAGE_URL)
                .env("FADERRY_CABLE_ZIP", &archive)
                .env("FADERRY_CABLE_DIR", &folder)
                .env("FADERRY_CABLE_SETUP", setup);
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            let output = command.output().map_err(|error| error.to_string())?;
            if output.status.success() {
                Ok(())
            } else {
                let detail = String::from_utf8_lossy(&output.stderr);
                let detail = detail.lines().find(|line| !line.trim().is_empty()).unwrap_or("");
                Err(format!("VB-CABLE installer could not be started. {detail}").trim().to_owned())
            }
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("VB-CABLE installation is only available on Windows".to_owned())
    }
}

#[cfg(target_os = "windows")]
const VB_CABLE_PACKAGE_URL: &str =
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";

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
        windows_autostart::is_enabled()
    }
    #[cfg(target_os = "linux")]
    {
        autostart_path().exists()
    }
    #[cfg(target_os = "macos")]
    {
        macos_autostart_path()
            .map(|path| path.exists())
            .unwrap_or(false)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

fn update_auto_start(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if on {
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            windows_autostart::enable(&windows_startup_command(&executable))?;
        } else {
            windows_autostart::disable()?;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let path = autostart_path();
        if on {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            let argument = desktop_entry_argument(&executable.to_string_lossy());
            std::fs::write(path, format!("[Desktop Entry]\nType=Application\nName=Faderry\nExec={argument} {AUTOSTART_ARG}\nX-GNOME-Autostart-enabled=true\n")).map_err(|error| error.to_string())?;
        } else if path.exists() {
            std::fs::remove_file(path).map_err(|error| error.to_string())?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        let path = macos_autostart_path()?;
        if on {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            std::fs::write(path, macos_launch_agent(&executable.to_string_lossy()))
                .map_err(|error| error.to_string())?;
        } else if path.exists() {
            std::fs::remove_file(path).map_err(|error| error.to_string())?;
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    if on {
        return Err("automatic startup is not supported on this platform".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn windows_startup_command(executable: &Path) -> String {
    // The Run key is parsed as a command line, so quote paths such as Program Files.
    format!("\"{}\" {AUTOSTART_ARG}", executable.display())
}

/// Re-registers the startup entry so it follows the executable if it was moved.
fn refresh_auto_start() -> Result<(), String> {
    update_auto_start(true)
}

#[cfg(windows)]
mod windows_autostart {
    use windows_registry::{Type, CURRENT_USER};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    // Task Manager's "Startup apps" switch lives here; a disabled entry is skipped at login.
    const APPROVED_KEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const VALUE_NAME: &str = "Faderry";
    const APPROVED_ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    pub fn enable(command: &str) -> Result<(), String> {
        CURRENT_USER
            .create(RUN_KEY)
            .and_then(|key| key.set_string(VALUE_NAME, command))
            .map_err(|error| format!("failed to enable Windows startup: {error}"))?;
        CURRENT_USER
            .create(APPROVED_KEY)
            .and_then(|key| key.set_bytes(VALUE_NAME, Type::Bytes, &APPROVED_ENABLED))
            .map_err(|error| format!("failed to enable Windows startup: {error}"))
    }

    pub fn disable() -> Result<(), String> {
        for path in [RUN_KEY, APPROVED_KEY] {
            if let Ok(key) = CURRENT_USER.options().read().write().open(path) {
                if key.get_value(VALUE_NAME).is_ok() {
                    key.remove_value(VALUE_NAME)
                        .map_err(|error| format!("failed to disable Windows startup: {error}"))?;
                }
            }
        }
        Ok(())
    }

    pub fn is_enabled() -> bool {
        let registered = CURRENT_USER
            .open(RUN_KEY)
            .and_then(|key| key.get_string(VALUE_NAME))
            .is_ok_and(|command| !command.trim().is_empty());
        if !registered {
            return false;
        }
        // Bytes 4..12 hold the time the user disabled the entry; all zero means enabled.
        CURRENT_USER
            .open(APPROVED_KEY)
            .and_then(|key| key.get_value(VALUE_NAME))
            .map(|value| value.len() < 12 || value[4..12].iter().all(|byte| *byte == 0))
            .unwrap_or(true)
    }
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
fn desktop_entry_argument(argument: &str) -> String {
    let escaped = argument
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$");
    format!("\"{escaped}\"")
}

#[cfg(target_os = "macos")]
fn macos_autostart_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_owned())?;
    Ok(PathBuf::from(home).join("Library/LaunchAgents/com.faderry.desktop.plist"))
}

#[cfg(target_os = "macos")]
fn macos_launch_agent(executable: &str) -> String {
    let escaped = executable
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>com.faderry.desktop</string><key>ProgramArguments</key><array><string>{escaped}</string></array><key>RunAtLoad</key><true/></dict></plist>\n")
}

fn save_to_path(path: &PathBuf, project: &Project) -> anyhow::Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Write then rename so a shutdown mid-write never leaves a truncated project.
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, project.to_json()?)?;
    std::fs::rename(&temporary, path)?;
    Ok(path.display().to_string())
}

fn load_from_path(path: &PathBuf) -> anyhow::Result<Project> {
    if !path.exists() {
        return Ok(Project::default());
    }
    Project::from_json(&std::fs::read_to_string(path)?).or_else(|_| Ok(Project::default()))
}

pub fn run() {
    let launched_at_login = std::env::args().any(|arg| arg == AUTOSTART_ARG);
    let commands: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        get_project,
        get_audio_devices,
        get_system_audio_status,
        set_system_audio_routing,
        get_microphone_sharing_status,
        set_microphone_sharing,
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
        set_bus_mute,
        set_bus_delay,
        set_bus_limiter,
        save_project,
        save_project_as,
        load_project,
        load_project_from,
        open_sound_settings,
        open_virtual_cable_page,
        install_virtual_cable,
        set_auto_start,
        set_mini_mode
    ];
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(move |invoke| {
            let app = invoke.message.webview().app_handle().clone();
            if let Some(state) = app.try_state::<AppState>() {
                if state.initializing.load(Ordering::Acquire)
                    && !command_allowed_during_startup(invoke.message.command())
                {
                    invoke
                        .resolver
                        .reject("Audio devices are still connecting. Please try again shortly.");
                    return true;
                }
            }
            commands(invoke)
        })
        .setup(move |app| {
            // The single-instance plugin has already handled secondary launches.
            app.manage(AppState::new());
            let state = app.state::<AppState>();
            match ControlServer::start(ControlConfig {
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
                    let app = app.handle().clone();
                    let engine = Arc::clone(&state.engine);
                    Arc::new(move |command| {
                        if app.state::<AppState>().initializing.load(Ordering::Acquire) {
                            return Err("audio devices are still connecting".to_owned());
                        }
                        apply_engine_command(&engine, command)
                    })
                },
            }) {
                Ok(control) => {
                    app.manage(control);
                }
                Err(error) => eprintln!("control API unavailable: {error}"),
            }
            let mute_mic = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyM);
            let master_down =
                Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowDown);
            let master_up = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowUp);
            let scene_next = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
            let state = app.state::<AppState>();
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            if let Err(error) =
                app.global_shortcut()
                    .on_shortcut(mute_mic, move |app, _shortcut, event| {
                        if app.state::<AppState>().initializing.load(Ordering::Acquire) {
                            return;
                        }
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
            {
                eprintln!("could not register Ctrl+Alt+M shortcut: {error}");
            }
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            if let Err(error) =
                app.global_shortcut()
                    .on_shortcut(master_down, move |app, _shortcut, event| {
                        if app.state::<AppState>().initializing.load(Ordering::Acquire) {
                            return;
                        }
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
            {
                eprintln!("could not register Ctrl+Alt+Down shortcut: {error}");
            }
            let project = Arc::clone(&state.project);
            let engine = Arc::clone(&state.engine);
            if let Err(error) =
                app.global_shortcut()
                    .on_shortcut(master_up, move |app, _shortcut, event| {
                        if app.state::<AppState>().initializing.load(Ordering::Acquire) {
                            return;
                        }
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
            {
                eprintln!("could not register Ctrl+Alt+Up shortcut: {error}");
            }
            if let Err(error) = app
                .global_shortcut()
                .on_shortcut(scene_next, |_app, _shortcut, _event| {})
            {
                eprintln!("could not register Ctrl+Alt+S shortcut: {error}");
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Faderry");
                // The window starts hidden; a login launch stays in the tray.
                if !launched_at_login {
                    let _ = window.show();
                    let _ = window.set_focus();
                    let _ = window.emit("faderry-window-visibility", true);
                }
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
                    "show" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            app.manage(tray);
            spawn_background_maintenance(app.handle().clone(), launched_at_login)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                let _ = window.emit("faderry-window-visibility", false);
            } else if matches!(event, WindowEvent::Resized(_)) {
                let visible =
                    window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
                let _ = window.emit("faderry-window-visibility", visible);
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Faderry");
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(state) = app.try_state::<AppState>() {
                state.exiting.store(true, Ordering::Release);
                let _handoff = state
                    .startup_handoff
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                if state.initializing.load(Ordering::Acquire) {
                    return;
                }
                let _ = state.persist_project();
                restore_system_audio_output(&state);
                restore_microphone_input(&state);
            }
        }
    });
}

fn command_allowed_during_startup(command: &str) -> bool {
    matches!(
        command,
        "get_project"
            | "get_audio_devices"
            | "get_system_audio_status"
            | "get_microphone_sharing_status"
            | "get_meters"
            | "get_engine_status"
            | "get_auto_start"
            | "set_auto_start"
            | "set_mini_mode"
            | "open_sound_settings"
            | "open_virtual_cable_page"
            | "install_virtual_cable"
    )
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("faderry-window-visibility", true);
        let _ = window.emit("faderry-window-shown", ());
    }
}

/// Blocks until the devices referenced by the saved project are present, or the timeout passes.
fn wait_for_saved_devices(state: &AppState, timeout: Duration) {
    let project = load_from_path(&default_project_path()).unwrap_or_default();
    let started = Instant::now();
    while started.elapsed() < timeout && !state.exiting.load(Ordering::Acquire) {
        if saved_devices_present(&project, &state.devices.get(false)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
}

fn saved_devices_present(project: &Project, devices: &DeviceLists) -> bool {
    let Some(input) = project.inputs.first() else {
        return true;
    };
    let Some(bus) = project.buses.first() else {
        return true;
    };
    if input.device_id == "null-input" || bus.device_id == "null-output" {
        return true;
    }
    devices.backend.contains("WASAPI")
        && devices
            .inputs
            .iter()
            .any(|device| device.id == input.device_id)
        && devices
            .outputs
            .iter()
            .any(|device| device.id == bus.device_id)
}

/// Autosaves project changes and reconnects audio after sleep, login or device loss.
fn spawn_background_maintenance(app: AppHandle, launched_at_login: bool) -> std::io::Result<()> {
    let spawned = std::thread::Builder::new()
        .name("faderry-maintenance".to_owned())
        .spawn(move || {
            let state = app.state::<AppState>();
            if let Err(error) = state.initialize_audio(launched_at_login) {
                eprintln!("audio startup failed: {error}");
            }
            if state.exiting.load(Ordering::Acquire) {
                return;
            }
            state.initializing.store(false, Ordering::Release);
            let _ = app.emit("faderry-audio-ready", ());
            let mut next_recovery = Instant::now() + Duration::from_secs(5);
            let mut failures: u32 = 0;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Some(state) = app.try_state::<AppState>() else {
                    return;
                };
                if state.exiting.load(Ordering::Acquire) {
                    return;
                }
                state.devices.get(false);
                if let Err(error) = state.persist_project() {
                    eprintln!("autosave failed: {error}");
                }
                follow_default_microphone(&state);
                if Instant::now() >= next_recovery {
                    failures = match recover_engine(&state) {
                        Recovery::Healthy => 0,
                        Recovery::Waiting => failures,
                        Recovery::Failed => failures.saturating_add(1),
                    };
                    // Back off up to one minute while a device keeps failing to open.
                    let delay = 5u64.saturating_mul(1 << failures.min(4)).min(60);
                    next_recovery = Instant::now() + Duration::from_secs(delay);
                }
            }
        });
    spawned.map(|_| ())
}

enum Recovery {
    Healthy,
    Waiting,
    Failed,
}

fn engine_is_live(state: &AppState) -> bool {
    state
        .engine
        .lock()
        .map(|engine| {
            let status = engine.status();
            status.running && status.backend.contains("WASAPI")
        })
        .unwrap_or(true)
}

fn recover_engine(state: &AppState) -> Recovery {
    if engine_is_live(state) {
        return Recovery::Healthy;
    }
    let Ok(mut project) = state.project.lock() else {
        return Recovery::Waiting;
    };
    if project
        .inputs
        .first()
        .is_none_or(|input| input.device_id == "null-input")
        || !saved_devices_present(&project, &state.devices.get(false))
    {
        return Recovery::Waiting;
    }
    let next = project.clone();
    let _ = replace_project(state, &mut project, next);
    drop(project);
    if engine_is_live(state) {
        Recovery::Healthy
    } else {
        Recovery::Failed
    }
}

#[cfg(test)]
mod system_audio_tests {
    use super::*;

    #[test]
    fn startup_keeps_window_controls_available_but_protects_the_saved_audio_project() {
        for command in [
            "get_project",
            "get_audio_devices",
            "get_engine_status",
            "set_mini_mode",
        ] {
            assert!(command_allowed_during_startup(command));
        }
        for command in [
            "restore_project",
            "save_project",
            "set_input_gain",
            "set_microphone_sharing",
        ] {
            assert!(!command_allowed_during_startup(command));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_startup_command_quotes_paths_with_spaces() {
        let executable = PathBuf::from(r"C:\Program Files\Faderry\faderry-desktop.exe");
        assert_eq!(
            windows_startup_command(&executable),
            r#""C:\Program Files\Faderry\faderry-desktop.exe" --autostart"#
        );
    }

    #[test]
    fn saved_devices_present_waits_for_the_saved_microphone_and_output() {
        let mut project = Project::default();
        let lists = microphone_devices(false);
        assert!(saved_devices_present(&project, &lists));
        project.inputs[0].device_id = lists.inputs[0].id.clone();
        project.buses[0].device_id = lists.outputs[0].id.clone();
        assert!(saved_devices_present(&project, &lists));
        project.inputs[0].device_id = "unplugged-mic".to_owned();
        assert!(!saved_devices_present(&project, &lists));
    }

    fn three_microphones(default_id: &str) -> DeviceLists {
        let mut lists = microphone_devices(default_id == "cable-capture");
        for (id, name) in [
            ("headset", "Microphone (ROG Headset)"),
            ("bar", "Microphone (HECATE Bar)"),
        ] {
            lists.inputs.push(faderry_audio_io::DeviceInfo {
                id: id.to_owned(),
                name: name.to_owned(),
                channels: 2,
                is_default: false,
                default_sr: 48_000,
            });
        }
        for device in &mut lists.inputs {
            device.is_default = device.id == default_id;
        }
        lists
    }

    #[test]
    fn shared_boost_follows_the_physical_microphone_picked_in_windows() {
        // User switched the Windows default to the headset: the boost moves there.
        let lists = three_microphones("headset");
        let chosen = choose_shared_microphone(&lists, "mic", Some("mic")).unwrap();
        assert_eq!(chosen.id, "headset");

        // CABLE Output is the default (normal sharing state): keep the current source.
        let lists = three_microphones("cable-capture");
        let chosen = choose_shared_microphone(&lists, "bar", Some("mic")).unwrap();
        assert_eq!(chosen.id, "bar");

        // The current source was unplugged: fall back to the remembered mic.
        let chosen = choose_shared_microphone(&lists, "gone", Some("headset")).unwrap();
        assert_eq!(chosen.id, "headset");

        // Never pick the virtual cable or loopback as the boosted source.
        assert!(!is_physical_microphone(&lists.inputs[1]));
    }

    #[test]
    fn retargeting_keeps_gain_and_routes() {
        let mut project = microphone_share_project();
        project.inputs[0].gain_db = 18.0;
        let lists = three_microphones("cable-capture");
        let headset = lists
            .inputs
            .iter()
            .find(|device| device.id == "headset")
            .unwrap();
        let next = retarget_microphone(&project, headset);
        assert!(next.inputs.iter().all(|input| input.device_id == "headset"));
        assert_eq!(next.inputs[0].gain_db, 18.0);
        assert_eq!(next.inputs[0].channels, vec![0]);
        assert_eq!(next.routes, project.routes);
        assert_eq!(next.buses, project.buses);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_argument_escapes_special_characters() {
        assert_eq!(
            desktop_entry_argument("/home/user/Faderry $\"Mix`\\App"),
            "\"/home/user/Faderry \\$\\\"Mix\\`\\\\App\""
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launch_agent_escapes_xml_path_characters() {
        let plist = macos_launch_agent("/Applications/Faderry & Mix.app");
        assert!(plist.contains("/Applications/Faderry &amp; Mix.app"));
        assert!(plist.contains("<key>RunAtLoad</key><true/>"));
    }

    fn devices(default_is_cable: bool) -> DeviceLists {
        DeviceLists {
            inputs: vec![faderry_audio_io::DeviceInfo {
                id: faderry_audio_io::SYSTEM_LOOPBACK_ID.to_owned(),
                name: "System Audio (WASAPI loopback)".to_owned(),
                channels: 2,
                is_default: false,
                default_sr: 48_000,
            }],
            outputs: vec![
                faderry_audio_io::DeviceInfo {
                    id: "speaker".to_owned(),
                    name: "Headphones".to_owned(),
                    channels: 2,
                    is_default: !default_is_cable,
                    default_sr: 48_000,
                },
                faderry_audio_io::DeviceInfo {
                    id: "cable-playback".to_owned(),
                    name: "CABLE Input (VB-Audio Virtual Cable)".to_owned(),
                    channels: 2,
                    is_default: default_is_cable,
                    default_sr: 48_000,
                },
            ],
            backend: "WASAPI shared".to_owned(),
        }
    }

    fn microphone_devices(default_is_cable: bool) -> DeviceLists {
        DeviceLists {
            inputs: vec![
                faderry_audio_io::DeviceInfo {
                    id: "mic".to_owned(),
                    name: "USB Microphone".to_owned(),
                    channels: 1,
                    is_default: !default_is_cable,
                    default_sr: 48_000,
                },
                faderry_audio_io::DeviceInfo {
                    id: "cable-capture".to_owned(),
                    name: "CABLE Output (VB-Audio Virtual Cable)".to_owned(),
                    channels: 2,
                    is_default: default_is_cable,
                    default_sr: 48_000,
                },
            ],
            outputs: vec![
                faderry_audio_io::DeviceInfo {
                    id: "speaker".to_owned(),
                    name: "Headphones".to_owned(),
                    channels: 2,
                    is_default: true,
                    default_sr: 48_000,
                },
                faderry_audio_io::DeviceInfo {
                    id: "cable-playback".to_owned(),
                    name: "CABLE Input (VB-Audio Virtual Cable)".to_owned(),
                    channels: 2,
                    is_default: false,
                    default_sr: 48_000,
                },
            ],
            backend: "WASAPI shared".to_owned(),
        }
    }

    fn microphone_share_project() -> Project {
        let mut project = Project::default();
        project.inputs[0].device_id = "mic".to_owned();
        project.buses[1].device_id = "cable-playback".to_owned();
        project.buses[1].channels = vec![0, 1];
        project.routes.push(faderry_graph::Route {
            input: 0,
            bus: 1,
            on: true,
        });
        project
    }

    #[test]
    fn system_loopback_uses_the_default_output_without_changing_it() {
        let original = Project::default();
        let device_lists = devices(false);
        let next =
            prepare_system_audio(&original, &device_lists, &SystemAudioPreferences::default())
                .unwrap();
        let (project, output) = next;
        assert_eq!(output.id, "speaker");
        assert!(project
            .inputs
            .iter()
            .all(|input| input.device_id == faderry_audio_io::SYSTEM_LOOPBACK_ID));
        assert_eq!(project.inputs[0].channels, [0]);
        assert_eq!(project.inputs[1].channels, [1]);
        assert_eq!(project.inputs[0].pan, -1.0);
        assert_eq!(project.inputs[1].pan, 1.0);
        assert_eq!(project.routes.iter().filter(|route| route.on).count(), 2);
        assert_eq!(project.buses[0].device_id, "speaker");
        assert_eq!(original.inputs[0].device_id, "null-input");
    }

    #[test]
    fn system_loopback_keeps_the_saved_output_if_it_is_not_the_default() {
        let preferences = SystemAudioPreferences {
            output_device_id: Some("speaker".to_owned()),
            ..SystemAudioPreferences::default()
        };
        let device_lists = devices(true);
        let route = prepare_system_audio(&Project::default(), &device_lists, &preferences).unwrap();
        assert_eq!(route.1.id, "speaker");
    }

    #[test]
    fn system_loopback_requires_a_stereo_wasapi_capture_source() {
        let mut missing = devices(false);
        missing.inputs.clear();
        assert!(prepare_system_audio(
            &Project::default(),
            &missing,
            &SystemAudioPreferences::default()
        )
        .is_none());
        let mut mono = devices(false);
        mono.inputs[0].channels = 1;
        assert!(prepare_system_audio(
            &Project::default(),
            &mono,
            &SystemAudioPreferences::default()
        )
        .is_none());
        let mut unsupported_backend = devices(false);
        unsupported_backend.backend = "Null".to_owned();
        assert!(prepare_system_audio(
            &Project::default(),
            &unsupported_backend,
            &SystemAudioPreferences::default()
        )
        .is_none());
    }

    #[test]
    fn microphone_share_routes_processed_mic_to_cable_and_keeps_headphones() {
        let devices = microphone_devices(false);
        let preferences = MicrophoneSharingPreferences::default();
        let (playback, capture) = find_cable_endpoints(&devices, &preferences).unwrap();
        let restore = find_microphone_restore_endpoint(&devices, &preferences, "mic").unwrap();
        let project = microphone_share_project();

        assert_eq!(playback.id, "cable-playback");
        assert_eq!(capture.id, "cable-capture");
        assert_eq!(restore.id, "mic");
        assert!(is_microphone_sharing_project(&project, playback));
        assert_eq!(project.buses[0].device_id, "null-output");
    }

    #[test]
    fn microphone_share_recovers_original_mic_when_cable_is_still_default() {
        let devices = microphone_devices(true);
        let preferences = MicrophoneSharingPreferences {
            restore_input_id: Some("mic".to_owned()),
            cable_capture_id: Some("cable-capture".to_owned()),
            ..MicrophoneSharingPreferences::default()
        };
        assert_eq!(
            find_microphone_restore_endpoint(&devices, &preferences, "mic")
                .unwrap()
                .id,
            "mic"
        );
    }

    #[test]
    fn microphone_share_can_start_after_windows_was_manually_set_to_cable() {
        let devices = microphone_devices(true);
        let restore = find_microphone_restore_endpoint(
            &devices,
            &MicrophoneSharingPreferences::default(),
            "mic",
        )
        .unwrap();
        assert_eq!(restore.id, "mic");
    }

    #[test]
    fn microphone_share_never_remembers_the_cable_as_the_original_microphone() {
        let devices = microphone_devices(true);
        let preferences = MicrophoneSharingPreferences {
            restore_input_id: Some("cable-capture".to_owned()),
            ..MicrophoneSharingPreferences::default()
        };
        assert_eq!(
            find_microphone_restore_endpoint(&devices, &preferences, "mic")
                .unwrap()
                .id,
            "mic"
        );
        assert!(find_microphone_restore_endpoint(&devices, &preferences, "gone").is_none());
    }

    #[test]
    fn microphone_share_requires_the_cable_output_bus_route() {
        let devices = microphone_devices(false);
        let playback = &devices.outputs[1];
        let mut project = microphone_share_project();
        project.routes.retain(|route| route.bus != 1);

        assert!(!is_microphone_sharing_project(&project, playback));
    }
}
