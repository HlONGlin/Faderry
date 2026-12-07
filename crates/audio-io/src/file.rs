// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::{Context, ensure};

use crate::{AudioBackend, AudioStream, DeviceInfo, ThreadStream, validate_stream};

#[derive(Clone, Debug)]
pub struct WavBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl WavBuffer {
    pub fn read(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let mut reader = hound::WavReader::open(path.as_ref())
            .with_context(|| format!("opening WAV file {}", path.as_ref().display()))?;
        let spec = reader.spec();
        ensure!(spec.channels > 0, "WAV file has no channels");
        ensure!(spec.sample_rate > 0, "WAV file has no sample rate");

        let samples = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .context("decoding float WAV samples")?,
            hound::SampleFormat::Int => {
                ensure!(spec.bits_per_sample > 0, "WAV file has invalid bit depth");
                let scale = 2.0_f32.powi(i32::from(spec.bits_per_sample) - 1);
                reader
                    .samples::<i32>()
                    .map(|sample| sample.map(|value| value as f32 / scale))
                    .collect::<Result<Vec<_>, _>>()
                    .context("decoding integer WAV samples")?
            }
        };
        ensure!(
            samples.len() % usize::from(spec.channels) == 0,
            "WAV file ends in a partial frame"
        );

        Ok(Self {
            sample_rate: spec.sample_rate,
            channels: spec.channels,
            samples,
        })
    }

    pub fn write(&self, path: impl AsRef<Path>) -> anyhow::Result<()> {
        ensure!(
            self.channels > 0,
            "output WAV must have at least one channel"
        );
        ensure!(
            self.samples.len() % usize::from(self.channels) == 0,
            "output samples end in a partial frame"
        );
        let spec = hound::WavSpec {
            channels: self.channels,
            sample_rate: self.sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(path.as_ref(), spec)
            .with_context(|| format!("creating WAV file {}", path.as_ref().display()))?;
        for sample in &self.samples {
            writer.write_sample(*sample).context("writing WAV sample")?;
        }
        writer.finalize().context("finalizing WAV file")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FileBackend;

impl AudioBackend for FileBackend {
    fn name(&self) -> &'static str {
        "file"
    }

    fn list_inputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        Ok(Vec::new())
    }

    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        Ok(Vec::new())
    }

    fn open_capture(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        notifier: std::sync::Arc<crate::CaptureNotifier>,
        mut sink: rtrb::Producer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        validate_stream(sr, block, chans)?;
        let wav = WavBuffer::read(dev)?;
        ensure!(
            wav.sample_rate == sr,
            "file sample rate differs from requested rate"
        );
        let selected: Vec<usize> = if chans.is_empty() {
            (0..usize::from(wav.channels)).collect()
        } else {
            chans.iter().map(|channel| usize::from(*channel)).collect()
        };
        ensure!(
            !selected.is_empty(),
            "at least one channel must be selected"
        );
        ensure!(
            selected
                .iter()
                .all(|channel| *channel < usize::from(wav.channels)),
            "selected channel is outside the WAV channel range"
        );

        let mut samples =
            Vec::with_capacity((wav.samples.len() / usize::from(wav.channels)) * selected.len());
        for frame in wav.samples.chunks_exact(usize::from(wav.channels)) {
            for channel in &selected {
                samples.push(frame[*channel]);
            }
        }
        let period = Duration::from_secs_f64(block as f64 / f64::from(sr));
        let samples_per_block = block.saturating_mul(selected.len());
        let stream = ThreadStream::spawn("faderry-file-capture", move |running| {
            let mut offset = 0;
            let mut deadline = Instant::now();
            while running.load(Ordering::Acquire) && offset < samples.len() {
                let end = (offset + samples_per_block).min(samples.len());
                for index in offset..end {
                    let _ = sink.push(samples[index]);
                }
                offset = end;
                notifier.notify(block);
                deadline += period;
                let now = Instant::now();
                if deadline > now {
                    std::thread::sleep(deadline - now);
                } else {
                    deadline = now + period;
                }
            }
            running.store(false, Ordering::Release);
            notifier.wake();
        })
        .context("starting file capture")?;
        Ok(Box::new(stream))
    }

    fn open_playback(
        &self,
        dev: &str,
        sr: u32,
        block: usize,
        chans: &[u16],
        _notifier: std::sync::Arc<crate::CaptureNotifier>,
        mut src: rtrb::Consumer<f32>,
    ) -> anyhow::Result<Box<dyn AudioStream>> {
        validate_stream(sr, block, chans)?;
        let channels = if chans.is_empty() { 2 } else { chans.len() };
        let channels = u16::try_from(channels).context("too many output channels")?;
        let spec = hound::WavSpec {
            channels,
            sample_rate: sr,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let writer = hound::WavWriter::create(dev, spec)
            .with_context(|| format!("creating output WAV file {dev}"))?;
        let samples_per_block = block.saturating_mul(usize::from(channels));
        let period = Duration::from_secs_f64(block as f64 / f64::from(sr));
        let stream = ThreadStream::spawn("faderry-file-playback", move |running| {
            let mut writer = writer;
            let mut deadline = Instant::now();
            while running.load(Ordering::Acquire) {
                for _ in 0..samples_per_block {
                    let sample = src.pop().unwrap_or(0.0);
                    if writer.write_sample(sample).is_err() {
                        running.store(false, Ordering::Release);
                        break;
                    }
                }
                deadline += period;
                let now = Instant::now();
                if deadline > now {
                    std::thread::sleep(deadline - now);
                } else {
                    deadline = now + period;
                }
            }
            let _ = writer.finalize();
        })
        .context("starting file playback")?;
        Ok(Box::new(stream))
    }
}
