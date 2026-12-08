// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, anyhow, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::live::LivePlayback;
use crate::{AudioBackend, AudioStream, CaptureNotifier, DeviceInfo};

#[derive(Clone, Copy, Debug, Default)]
pub struct WasapiBackend;

impl AudioBackend for WasapiBackend {
    fn name(&self) -> &'static str {
        "WASAPI shared"
    }

    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        self.list_devices().map(|(inputs, _)| inputs)
    }

    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        list_devices(Direction::Output)
    }

    fn list_devices(&self) -> anyhow::Result<(Vec<DeviceInfo>, Vec<DeviceInfo>)> {
        let mut inputs = list_devices(Direction::Input)?;
        let outputs = list_devices(Direction::Output)?;
        if let Some(output) = outputs
            .iter()
            .find(|device| device.is_default)
            .or_else(|| outputs.first())
        {
            inputs.insert(
                0,
                DeviceInfo {
                    id: crate::SYSTEM_LOOPBACK_ID.to_owned(),
                    name: "System Audio (WASAPI loopback)".to_owned(),
                    channels: 2,
                    is_default: false,
                    default_sr: output.default_sr,
                },
            );
        }
        Ok((inputs, outputs))
    }

    fn open_capture(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: Arc<CaptureNotifier>,
        mut sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        if dev == crate::SYSTEM_LOOPBACK_ID {
            return open_system_loopback_capture(sr, chans, notifier, sink);
        }
        let device = find_device(dev, Direction::Input)?;
        let (config, selected) = make_config(&device, Direction::Input, sr, block, chans)?;
        let device_channels = usize::from(config.channels);
        let failed = Arc::new(AtomicBool::new(false));
        let stream_failed = Arc::clone(&failed);
        let error = Arc::new(Mutex::new(None));
        let stream_error = Arc::clone(&error);
        let callback_notifier = Arc::clone(&notifier);
        let error_notifier = notifier;
        let stream = device
            .build_input_stream::<f32, _, _>(
                config,
                move |data, _| {
                    crate::live::capture_packet(&mut sink, data, device_channels, &selected);
                    callback_notifier.notify(data.len() / device_channels);
                },
                move |err| {
                    if is_recoverable(&err) {
                        return;
                    }
                    if let Ok(mut message) = stream_error.lock() {
                        *message = Some(format!("WASAPI microphone: {err}"));
                    }
                    stream_failed.store(true, Ordering::Release);
                    error_notifier.wake();
                },
                Some(Duration::from_secs(5)),
            )
            .context("building WASAPI capture stream")?;
        stream.play().context("starting WASAPI capture stream")?;
        Ok(Box::new(CpalStream {
            inner: stream,
            running: AtomicBool::new(true),
            failed,
            error,
        }))
    }

    fn open_playback(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: Arc<CaptureNotifier>,
        src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        let device = find_device(dev, Direction::Output)?;
        let (config, selected) = make_config(&device, Direction::Output, sr, block, chans)?;
        let device_channels = usize::from(config.channels);
        let failed = Arc::new(AtomicBool::new(false));
        let stream_failed = Arc::clone(&failed);
        let error = Arc::new(Mutex::new(None));
        let stream_error = Arc::clone(&error);
        let error_notifier = notifier;
        let mut playback = LivePlayback::new(src, selected, device_channels, sr, block);
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |data, _| {
                    playback.render(data);
                },
                move |err| {
                    if is_recoverable(&err) {
                        return;
                    }
                    if let Ok(mut message) = stream_error.lock() {
                        *message = Some(format!("WASAPI output: {err}"));
                    }
                    stream_failed.store(true, Ordering::Release);
                    error_notifier.wake();
                },
                Some(Duration::from_secs(5)),
            )
            .context("building WASAPI playback stream")?;
        stream.play().context("starting WASAPI playback stream")?;
        Ok(Box::new(CpalStream {
            inner: stream,
            running: AtomicBool::new(true),
            failed,
            error,
        }))
    }
}

fn open_system_loopback_capture(
    sample_rate: u32,
    channels: &[u16],
    notifier: Arc<CaptureNotifier>,
    sink: rtrb::Producer<f32>,
) -> anyhow::Result<Box<dyn AudioStream>> {
    ensure!(
        (8_000..=192_000).contains(&sample_rate),
        "unsupported system audio sample rate"
    );
    let selected: Vec<usize> = if channels.is_empty() {
        vec![0]
    } else {
        channels
            .iter()
            .map(|channel| usize::from(*channel))
            .collect()
    };
    ensure!(
        selected.iter().all(|channel| *channel < 2),
        "system audio loopback exposes two channels"
    );

    let running = Arc::new(AtomicBool::new(true));
    let worker_running = Arc::clone(&running);
    let failed = Arc::new(AtomicBool::new(false));
    let worker_failed = Arc::clone(&failed);
    let error = Arc::new(Mutex::new(None));
    let worker_error = Arc::clone(&error);
    let worker_notifier = Arc::clone(&notifier);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("faderry-system-loopback".to_owned())
        .spawn(move || {
            let failure_notifier = Arc::clone(&worker_notifier);
            let result = run_system_loopback_capture(
                sample_rate,
                selected,
                sink,
                worker_notifier,
                Arc::clone(&worker_running),
                &ready_tx,
            );
            if let Err(reason) = result {
                let message = format!("WASAPI system loopback: {reason}");
                let _ = ready_tx.try_send(Err(message.clone()));
                if let Ok(mut current) = worker_error.lock() {
                    *current = Some(message);
                }
                worker_failed.store(true, Ordering::Release);
                worker_running.store(false, Ordering::Release);
                failure_notifier.wake();
            }
        })?;

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(Box::new(SystemLoopbackStream {
            running,
            failed,
            error,
            worker: Some(worker),
        })),
        Ok(Err(reason)) => {
            running.store(false, Ordering::Release);
            let _ = worker.join();
            Err(anyhow!(reason))
        }
        Err(reason) => {
            running.store(false, Ordering::Release);
            let _ = worker.join();
            Err(anyhow!("system loopback did not start: {reason}"))
        }
    }
}

fn run_system_loopback_capture(
    sample_rate: u32,
    selected: Vec<usize>,
    mut sink: rtrb::Producer<f32>,
    notifier: Arc<CaptureNotifier>,
    running: Arc<AtomicBool>,
    ready: &SyncSender<Result<(), String>>,
) -> anyhow::Result<()> {
    wasapi::initialize_mta()
        .ok()
        .map_err(|error| anyhow!("initializing WASAPI: {error}"))?;
    let format = wasapi::WaveFormat::new(
        32,
        32,
        wasapi::SampleType::Float,
        sample_rate as usize,
        2,
        None,
    );
    let mut client = wasapi::AudioClient::new_application_loopback_client(
        std::process::id(),
        // Exclude Faderry's process tree so its monitor output cannot feed back into capture.
        false,
    )
    .map_err(|error| {
        anyhow!("activating process loopback (Windows 10 build 20348 or later): {error}")
    })?;
    let mode = wasapi::StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 200_000,
    };
    client.initialize_client(&format, wasapi::Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;
    ready
        .send(Ok(()))
        .map_err(|_| anyhow!("loopback startup receiver closed"))?;

    let mut data = Vec::new();
    while running.load(Ordering::Acquire) {
        match event.wait_for_event(20) {
            Ok(()) => {}
            Err(wasapi::WasapiError::EventTimeout) => {
                let frames = sample_rate as usize / 50;
                for _ in 0..frames {
                    if sink.slots() < selected.len() {
                        continue;
                    }
                    for _ in &selected {
                        let _ = sink.push(0.0);
                    }
                }
                notifier.notify(frames);
                continue;
            }
            Err(error) => return Err(anyhow!("waiting for loopback audio: {error}")),
        }

        while let Some(packet_frames) = capture.get_next_packet_size()? {
            if packet_frames == 0 {
                break;
            }
            let packet_bytes = packet_frames as usize * 2 * std::mem::size_of::<f32>();
            data.resize(packet_bytes, 0);
            let (frames_read, _) = capture.read_from_device(&mut data)?;
            for frame in data[..frames_read as usize * 8].chunks_exact(8) {
                if sink.slots() < selected.len() {
                    continue;
                }
                for channel in &selected {
                    let start = channel * 4;
                    let sample = f32::from_ne_bytes(
                        frame[start..start + 4]
                            .try_into()
                            .expect("four-byte loopback sample"),
                    );
                    let _ = sink.push(if sample.is_finite() { sample } else { 0.0 });
                }
            }
            notifier.notify(frames_read as usize);
        }
    }
    client.stop_stream()?;
    Ok(())
}

struct SystemLoopbackStream {
    running: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
}

impl AudioStream for SystemLoopbackStream {
    fn stop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire) && !self.failed.load(Ordering::Acquire)
    }

    fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|error| error.clone())
    }
}

impl Drop for SystemLoopbackStream {
    fn drop(&mut self) {
        self.stop();
    }
}

struct CpalStream {
    inner: cpal::Stream,
    running: AtomicBool,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

impl AudioStream for CpalStream {
    fn stop(&mut self) {
        let _ = self.inner.pause();
        self.running.store(false, Ordering::Release);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire) && !self.failed.load(Ordering::Acquire)
    }

    fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|error| error.clone())
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Input,
    Output,
}

// WASAPI can report a discontinuity while continuing to deliver valid samples.
// Only terminal failures should stop the graph.
fn is_recoverable(error: &cpal::Error) -> bool {
    matches!(
        error.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied
    )
}

fn device_key(device: &cpal::Device) -> anyhow::Result<String> {
    Ok(device.id()?.to_string())
}

fn list_devices(direction: Direction) -> anyhow::Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_id = match direction {
        Direction::Input => host.default_input_device(),
        Direction::Output => host.default_output_device(),
    }
    .and_then(|device| device_key(&device).ok());
    let devices: Vec<_> = match direction {
        Direction::Input => host.input_devices()?.collect(),
        Direction::Output => host.output_devices()?.collect(),
    };

    devices
        .into_iter()
        .map(|device| {
            let id = device_key(&device)?;
            let description = device.description()?;
            let (channels, default_sr) = match direction {
                Direction::Input => (
                    device
                        .supported_input_configs()?
                        .map(|config| config.channels())
                        .max()
                        .unwrap_or(0),
                    device.default_input_config()?.sample_rate(),
                ),
                Direction::Output => (
                    device
                        .supported_output_configs()?
                        .map(|config| config.channels())
                        .max()
                        .unwrap_or(0),
                    device.default_output_config()?.sample_rate(),
                ),
            };
            Ok(DeviceInfo {
                is_default: default_id.as_deref() == Some(id.as_str()),
                id,
                name: description.name().to_owned(),
                channels,
                default_sr,
            })
        })
        .collect()
}

fn find_device(id: &str, direction: Direction) -> anyhow::Result<cpal::Device> {
    let host = cpal::default_host();
    let devices: Vec<_> = match direction {
        Direction::Input => host.input_devices()?.collect(),
        Direction::Output => host.output_devices()?.collect(),
    };
    for device in &devices {
        if device_key(device)? == id {
            return Ok(device.clone());
        }
    }
    // Migrate legacy raw IDs. Prefer the actual default when drivers reuse IDs.
    let default = match direction {
        Direction::Input => host.default_input_device(),
        Direction::Output => host.default_output_device(),
    };
    if let Some(device) = default {
        if device.id()?.to_string() == id {
            return Ok(device);
        }
    }
    for device in devices {
        if device.id()?.to_string() == id {
            return Ok(device);
        }
    }
    Err(anyhow!("audio device not found: {id}"))
}

fn make_config(
    device: &cpal::Device,
    direction: Direction,
    sr: u32,
    block: usize,
    chans: &[u16],
) -> anyhow::Result<(cpal::StreamConfig, Vec<usize>)> {
    ensure!(sr > 0, "sample rate must be positive");
    ensure!(
        block > 0 && block <= u32::MAX as usize,
        "invalid block size"
    );
    let selected: Vec<usize> = if chans.is_empty() {
        vec![0]
    } else {
        chans.iter().map(|channel| usize::from(*channel)).collect()
    };
    ensure!(
        selected.iter().all(|channel| *channel < 64),
        "channel index exceeds 63"
    );
    let required_channels = selected.iter().copied().max().unwrap_or(0) + 1;

    let supported = match direction {
        Direction::Input => device.supported_input_configs()?.find(|range| {
            range.sample_format() == cpal::SampleFormat::F32
                && usize::from(range.channels()) >= required_channels
                && range.min_sample_rate() <= sr
                && sr <= range.max_sample_rate()
        }),
        Direction::Output => device.supported_output_configs()?.find(|range| {
            range.sample_format() == cpal::SampleFormat::F32
                && usize::from(range.channels()) >= required_channels
                && range.min_sample_rate() <= sr
                && sr <= range.max_sample_rate()
        }),
    }
    .ok_or_else(|| anyhow!("device has no f32 stream config for {sr} Hz and selected channels"))?;

    let mut config = supported.with_sample_rate(sr).config();
    // The graph uses 128-frame blocks independently of the native callback size.
    // Let shared-mode WASAPI choose its supported hardware period.
    config.buffer_size = cpal::BufferSize::Default;
    ensure!(
        selected
            .iter()
            .all(|channel| *channel < usize::from(config.channels)),
        "selected channel is outside the device stream"
    );
    Ok((config, selected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discontinuities_and_device_reroutes_do_not_stop_live_audio() {
        for kind in [
            cpal::ErrorKind::Xrun,
            cpal::ErrorKind::DeviceChanged,
            cpal::ErrorKind::RealtimeDenied,
        ] {
            assert!(is_recoverable(&cpal::Error::new(kind)));
        }
        for kind in [
            cpal::ErrorKind::DeviceNotAvailable,
            cpal::ErrorKind::PermissionDenied,
            cpal::ErrorKind::StreamInvalidated,
            cpal::ErrorKind::BackendError,
        ] {
            assert!(!is_recoverable(&cpal::Error::new(kind)));
        }
    }
}
