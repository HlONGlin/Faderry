// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::{AudioBackend, AudioStream, DeviceInfo, ThreadStream, validate_stream};

#[derive(Clone, Copy, Debug, Default)]
pub struct NullBackend;

impl AudioBackend for NullBackend {
    fn name(&self) -> &'static str {
        "null"
    }

    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        Ok(vec![DeviceInfo {
            id: "null-input".to_owned(),
            name: "Null Input".to_owned(),
            channels: 8,
            is_default: true,
            default_sr: 48_000,
        }])
    }

    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        Ok(vec![DeviceInfo {
            id: "null-output".to_owned(),
            name: "Null Output".to_owned(),
            channels: 8,
            is_default: true,
            default_sr: 48_000,
        }])
    }

    fn open_capture(
        &self,
        _dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: std::sync::Arc<crate::CaptureNotifier>,
        mut sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        validate_stream(sr, block, chans)?;
        let channels = chans.len().max(1);
        let samples_per_block = block.saturating_mul(channels);
        let period = Duration::from_secs_f64(block as f64 / f64::from(sr));
        let worker_notifier = std::sync::Arc::clone(&notifier);
        let stream = ThreadStream::spawn("faderry-null-capture", move |running| {
            let mut deadline = Instant::now();
            while running.load(Ordering::Acquire) {
                for _ in 0..(samples_per_block / channels) {
                    if sink.slots() < channels {
                        continue;
                    }
                    for _ in 0..channels {
                        let _ = sink.push(0.0);
                    }
                }
                worker_notifier.notify(block);
                deadline += period;
                wait_for_tick(&running, &mut deadline, period);
            }
        })
        .context("starting null capture clock")?;
        Ok(Box::new(stream))
    }

    fn open_playback(
        &self,
        _dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        _notifier: std::sync::Arc<crate::CaptureNotifier>,
        mut src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        validate_stream(sr, block, chans)?;
        let channels = chans.len().max(1);
        let samples_per_block = block.saturating_mul(channels);
        let period = Duration::from_secs_f64(block as f64 / f64::from(sr));
        let stream = ThreadStream::spawn("faderry-null-playback", move |running| {
            let mut deadline = Instant::now();
            while running.load(Ordering::Acquire) {
                for _ in 0..samples_per_block {
                    let _ = src.pop();
                }
                deadline += period;
                wait_for_tick(&running, &mut deadline, period);
            }
        })
        .context("starting null playback clock")?;
        Ok(Box::new(stream))
    }
}

fn wait_for_tick(running: &Arc<AtomicBool>, deadline: &mut Instant, period: Duration) {
    let now = Instant::now();
    if *deadline > now {
        std::thread::sleep(*deadline - now);
    } else {
        *deadline = now + period;
    }
    if !running.load(Ordering::Acquire) {
        return;
    }
}
