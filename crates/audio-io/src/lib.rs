// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio device backends for Faderry.

mod file;
mod live;
mod null;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod wasapi;

pub use file::{FileBackend, WavBuffer};
pub use live::{CaptureNotifier, discard_stale_frames};
pub use null::NullBackend;
#[cfg(not(windows))]
pub use unsupported::UnsupportedBackend as PlatformBackend;
#[cfg(windows)]
pub use wasapi::WasapiBackend as PlatformBackend;

pub const SYSTEM_LOOPBACK_ID: &str = "faderry:system-audio-loopback";

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub channels: u16,
    pub is_default: bool,
    pub default_sr: u32,
}

pub trait AudioBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>>;
    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>>;
    /// Enumerate a consistent pair of endpoint lists. Backends may share work
    /// between the directions, such as creating the system-loopback input.
    fn list_devices(&self) -> anyhow::Result<(Vec<DeviceInfo>, Vec<DeviceInfo>)> {
        Ok((self.list_inputs()?, self.list_outputs()?))
    }
    fn open_capture(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: std::sync::Arc<CaptureNotifier>,
        sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>>;
    fn open_playback(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: std::sync::Arc<CaptureNotifier>,
        src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>>;
}

pub trait AudioStream: Send {
    fn stop(&mut self);
    fn is_running(&self) -> bool;
    fn error(&self) -> Option<String> {
        None
    }
}

pub(crate) struct ThreadStream {
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl ThreadStream {
    pub(crate) fn spawn(
        name: &str,
        worker: impl FnOnce(std::sync::Arc<std::sync::atomic::AtomicBool>) + Send + 'static,
    ) -> anyhow::Result<Self> {
        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let worker_running = std::sync::Arc::clone(&running);
        let worker = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || worker(worker_running))?;
        Ok(Self {
            running,
            worker: Some(worker),
        })
    }
}

impl AudioStream for ThreadStream {
    fn stop(&mut self) {
        self.running
            .store(false, std::sync::atomic::Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn is_running(&self) -> bool {
        self.running.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl Drop for ThreadStream {
    fn drop(&mut self) {
        self.stop();
    }
}

fn validate_stream(sr: u32, block: usize, chans: &[u16]) -> anyhow::Result<()> {
    anyhow::ensure!(sr > 0, "sample rate must be positive");
    anyhow::ensure!(block > 0, "block size must be positive");
    anyhow::ensure!(block <= u32::MAX as usize, "block size is too large");
    anyhow::ensure!(chans.len() <= u16::MAX as usize, "too many channels");
    anyhow::ensure!(
        chans.iter().all(|channel| *channel < 64),
        "channel index exceeds 63"
    );
    Ok(())
}
