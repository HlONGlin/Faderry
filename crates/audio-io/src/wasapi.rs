// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, anyhow, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::{AudioBackend, AudioStream, DeviceInfo};

#[derive(Clone, Copy, Debug, Default)]
pub struct WasapiBackend;

impl AudioBackend for WasapiBackend {
    fn name(&self) -> &'static str {
        "WASAPI shared"
    }

    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        list_devices(Direction::Input)
    }

    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        list_devices(Direction::Output)
    }

    fn open_capture(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        mut sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        let device = find_device(dev)?;
        let (config, selected) = make_config(&device, Direction::Input, sr, block, chans)?;
        let device_channels = usize::from(config.channels);
        let failed = Arc::new(AtomicBool::new(false));
        let stream_failed = Arc::clone(&failed);
        let stream = device
            .build_input_stream::<f32, _, _>(
                config,
                move |data, _| {
                    for frame in data.chunks_exact(device_channels) {
                        for channel in &selected {
                            if let Some(sample) = frame.get(*channel) {
                                let _ = sink.push(*sample);
                            }
                        }
                    }
                },
                move |_| {
                    stream_failed.store(true, Ordering::Release);
                },
                Some(Duration::from_secs(5)),
            )
            .context("building WASAPI capture stream")?;
        stream.play().context("starting WASAPI capture stream")?;
        Ok(Box::new(CpalStream {
            inner: stream,
            running: AtomicBool::new(true),
            failed,
        }))
    }

    fn open_playback(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        mut src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        let device = find_device(dev)?;
        let (config, selected) = make_config(&device, Direction::Output, sr, block, chans)?;
        let device_channels = usize::from(config.channels);
        let failed = Arc::new(AtomicBool::new(false));
        let stream_failed = Arc::clone(&failed);
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |data, _| {
                    for frame in data.chunks_exact_mut(device_channels) {
                        frame.fill(0.0);
                        for channel in &selected {
                            if let Some(sample) = frame.get_mut(*channel) {
                                *sample = src.pop().unwrap_or(0.0);
                            }
                        }
                    }
                },
                move |_| {
                    stream_failed.store(true, Ordering::Release);
                },
                Some(Duration::from_secs(5)),
            )
            .context("building WASAPI playback stream")?;
        stream.play().context("starting WASAPI playback stream")?;
        Ok(Box::new(CpalStream {
            inner: stream,
            running: AtomicBool::new(true),
            failed,
        }))
    }
}

struct CpalStream {
    inner: cpal::Stream,
    running: AtomicBool,
    failed: Arc<AtomicBool>,
}

impl AudioStream for CpalStream {
    fn stop(&mut self) {
        let _ = self.inner.pause();
        self.running.store(false, Ordering::Release);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire) && !self.failed.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Input,
    Output,
}

fn list_devices(direction: Direction) -> anyhow::Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_id = match direction {
        Direction::Input => host.default_input_device(),
        Direction::Output => host.default_output_device(),
    }
    .and_then(|device| device.id().ok())
    .map(|id| id.to_string());
    let devices: Vec<_> = match direction {
        Direction::Input => host.input_devices()?.collect(),
        Direction::Output => host.output_devices()?.collect(),
    };

    devices
        .into_iter()
        .map(|device| {
            let id = device.id()?.to_string();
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

fn find_device(id: &str) -> anyhow::Result<cpal::Device> {
    let host = cpal::default_host();
    for device in host.devices()? {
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
    config.buffer_size = cpal::BufferSize::Fixed(block as u32);
    ensure!(
        selected
            .iter()
            .all(|channel| *channel < usize::from(config.channels)),
        "selected channel is outside the device stream"
    );
    Ok((config, selected))
}
