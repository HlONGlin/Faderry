// SPDX-License-Identifier: GPL-3.0-or-later
//! Realtime graph runner shared by the CLI and desktop shell.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use faderry_audio_io::{
    AudioBackend, AudioStream, CaptureNotifier, NullBackend, PlatformBackend, discard_stale_frames,
};
use faderry_dsp::{DelayLine, GraphicEq31, Limiter, LowCut};
use faderry_graph::Project;
use faderry_ipc::{BusMeter, Cmd, MeterFrame, Peak, Target};

const BLOCK: usize = 128;
const INPUTS: usize = 8;
const BUSES: usize = 8;
const METER_INTERVAL: usize = 800;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub running: bool,
    pub backend: String,
    pub input_device: String,
    pub output_device: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLists {
    pub inputs: Vec<faderry_audio_io::DeviceInfo>,
    pub outputs: Vec<faderry_audio_io::DeviceInfo>,
    pub backend: String,
}

pub struct AudioEngine {
    commands: Mutex<rtrb::Producer<Cmd>>,
    meters: Mutex<rtrb::Consumer<MeterFrame>>,
    latest_meter: Mutex<MeterFrame>,
    running: std::sync::Arc<AtomicBool>,
    notifier: std::sync::Arc<CaptureNotifier>,
    stream_error: std::sync::Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
    status: EngineStatus,
}

impl AudioEngine {
    /// A silent placeholder while the desktop connects devices in the background.
    /// This starts no worker and opens no audio device.
    pub fn pending() -> Self {
        let mut engine = Self::idle("Connecting audio devices".to_owned());
        engine.status.backend = "Starting".to_owned();
        engine
    }

    pub fn list_devices() -> DeviceLists {
        let backend = PlatformBackend;
        match backend.list_devices() {
            Ok((inputs, outputs)) => DeviceLists {
                inputs,
                outputs,
                backend: backend.name().to_owned(),
            },
            _ => DeviceLists {
                inputs: NullBackend.list_inputs().unwrap_or_default(),
                outputs: NullBackend.list_outputs().unwrap_or_default(),
                backend: "Null".to_owned(),
            },
        }
    }

    pub fn start(project: Project) -> Self {
        let project = complete_project(project);
        match Self::start_platform(project.clone()) {
            Ok(engine) => engine,
            Err(error) => Self::start_null(project, Some(error.to_string())),
        }
    }

    pub fn send(&self, command: Cmd) -> anyhow::Result<()> {
        anyhow::ensure!(
            !matches!(&command, Cmd::ApplyProject(_)),
            "project replacement must restart the engine outside the processing thread"
        );
        self.commands
            .lock()
            .map_err(|_| anyhow::anyhow!("engine command queue is unavailable"))?
            .push(command)
            .map_err(|_| anyhow::anyhow!("engine command queue is full"))
    }

    pub fn replace_project(&mut self, project: Project) {
        let retired = std::mem::replace(self, Self::idle("reloading project".to_owned()));
        drop(retired);
        *self = Self::start(project);
    }

    pub fn status(&self) -> EngineStatus {
        let mut status = self.status.clone();
        status.running &= self.running.load(Ordering::Acquire);
        status.running &= self
            .worker
            .as_ref()
            .is_none_or(|worker| !worker.is_finished());
        if let Ok(error) = self.stream_error.lock() {
            if let Some(error) = error.as_ref() {
                status.error = Some(error.clone());
            }
        }
        if !status.running && status.error.is_none() {
            status.error = Some(
                "The audio stream stopped unexpectedly. Reconnect the selected devices.".to_owned(),
            );
        }
        status
    }

    pub fn meter_snapshot(&self) -> MeterFrame {
        let Ok(mut consumer) = self.meters.lock() else {
            return MeterFrame::default();
        };
        let Ok(mut latest) = self.latest_meter.lock() else {
            return MeterFrame::default();
        };
        while let Ok(frame) = consumer.pop() {
            *latest = frame;
        }
        *latest
    }

    fn start_platform(project: Project) -> anyhow::Result<Self> {
        anyhow::ensure!(
            project.inputs[0].device_id != "null-input"
                && project.buses[0].device_id != "null-output",
            "select an input and program output device to enable live audio"
        );
        let backend = PlatformBackend;
        let (inputs, outputs) = backend.list_devices()?;
        let input = inputs
            .iter()
            .find(|device| device.id == project.inputs[0].device_id && device.id != "null-input")
            .or_else(|| inputs.iter().find(|device| device.is_default))
            .or_else(|| inputs.first())
            .ok_or_else(|| anyhow::anyhow!("no WASAPI input devices"))?;
        let output = outputs
            .iter()
            .find(|device| device.id == project.buses[0].device_id && device.id != "null-output")
            .or_else(|| outputs.iter().find(|device| device.is_default))
            .or_else(|| outputs.first())
            .ok_or_else(|| anyhow::anyhow!("no WASAPI output devices"))?;
        let sample_rate = if matches!(input.default_sr, 44_100 | 48_000 | 96_000) {
            input.default_sr
        } else {
            48_000
        };
        let capture_channels: Vec<u16> = project
            .inputs
            .iter()
            .map(|item| {
                item.channels
                    .first()
                    .copied()
                    .filter(|channel| *channel < input.channels)
                    .unwrap_or(0)
            })
            .collect();
        Self::start_streams(
            project,
            &backend,
            &input.id,
            &output.id,
            sample_rate,
            capture_channels,
            &outputs,
            EngineStatus {
                running: true,
                backend: backend.name().to_owned(),
                input_device: input.name.clone(),
                output_device: output.name.clone(),
                error: None,
            },
        )
    }

    fn start_null(project: Project, error: Option<String>) -> Self {
        let backend = NullBackend;
        let capture_channels: Vec<u16> = project
            .inputs
            .iter()
            .map(|item| item.channels.first().copied().unwrap_or(0))
            .collect();
        Self::start_streams(
            project,
            &backend,
            "null-input",
            "null-output",
            48_000,
            capture_channels,
            &backend.list_outputs().unwrap_or_default(),
            EngineStatus {
                running: true,
                backend: if error.is_some() {
                    "Null (fallback)"
                } else {
                    "Null"
                }
                .to_owned(),
                input_device: "Null Input".to_owned(),
                output_device: "Null Output".to_owned(),
                error,
            },
        )
        .unwrap_or_else(|error| Self::idle(error.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    fn start_streams<B: AudioBackend + ?Sized>(
        project: Project,
        backend: &B,
        input_id: &str,
        output_id: &str,
        sample_rate: u32,
        capture_channels: Vec<u16>,
        outputs: &[faderry_audio_io::DeviceInfo],
        status: EngineStatus,
    ) -> anyhow::Result<Self> {
        let (command_tx, command_rx) = rtrb::RingBuffer::new(256);
        let (meter_tx, meter_rx) = rtrb::RingBuffer::new(32);
        // Capacity absorbs large native packets; the consumer trims excessive
        // backlog without restricting the packet sizes a driver can deliver.
        let queue_frames = BLOCK * 64;
        let notifier = std::sync::Arc::new(CaptureNotifier::default());
        let mut playback_streams = Vec::with_capacity(BUSES);
        let mut playback_producers = Vec::with_capacity(BUSES);
        let mut playback_channels = Vec::with_capacity(BUSES);
        for bus_index in 0..BUSES {
            let bus = &project.buses[bus_index];
            if bus_index > 0 && bus.device_id == "null-output" {
                playback_producers.push(None);
                playback_channels.push(0);
                continue;
            }
            let output = outputs
                .iter()
                .find(|device| device.id == bus.device_id && device.id != "null-output")
                .or_else(|| outputs.iter().find(|device| device.id == output_id))
                .or_else(|| outputs.iter().find(|device| device.is_default))
                .or_else(|| outputs.first())
                .ok_or_else(|| anyhow::anyhow!("no output devices"))?;
            let requested: Vec<u16> = if bus.channels.is_empty() {
                vec![0, 1]
            } else {
                bus.channels.iter().copied().take(2).collect()
            };
            let channels: Vec<u16> = requested
                .iter()
                .map(|channel| {
                    if *channel < output.channels {
                        *channel
                    } else {
                        0
                    }
                })
                .collect();
            let mut channels = if channels.is_empty() {
                vec![0, 1]
            } else {
                channels
            };
            channels.dedup();
            let ring_channels = channels.len().clamp(1, 2);
            let (producer, consumer) = rtrb::RingBuffer::new(queue_frames * ring_channels);
            let stream = backend.open_playback(
                &output.id,
                sample_rate,
                BLOCK,
                &channels,
                std::sync::Arc::clone(&notifier),
                consumer,
            )?;
            playback_streams.push(stream);
            playback_producers.push(Some(producer));
            playback_channels.push(ring_channels);
        }
        // Do all expensive setup before capture starts, so its queue contains
        // fresh microphone audio when the processing thread begins.
        let processor = Processor::new(project, sample_rate);
        let input_channels = capture_channels.len().max(1);
        let (capture_tx, capture_rx) = rtrb::RingBuffer::new(queue_frames * input_channels);
        let capture_stream = backend.open_capture(
            input_id,
            sample_rate,
            BLOCK,
            &capture_channels,
            std::sync::Arc::clone(&notifier),
            capture_tx,
        )?;
        let running = std::sync::Arc::new(AtomicBool::new(true));
        let worker_running = std::sync::Arc::clone(&running);
        let stream_error = std::sync::Arc::new(Mutex::new(None));
        let worker_stream_error = std::sync::Arc::clone(&stream_error);
        let worker_notifier = std::sync::Arc::clone(&notifier);
        let worker = thread::Builder::new()
            .name("faderry-process".to_owned())
            .spawn(move || {
                worker_notifier.register(thread::current());
                process_loop(
                    processor,
                    input_channels,
                    capture_rx,
                    playback_producers,
                    playback_channels,
                    command_rx,
                    meter_tx,
                    capture_stream,
                    playback_streams,
                    worker_notifier,
                    worker_running,
                    worker_stream_error,
                )
            })?;
        Ok(Self {
            commands: Mutex::new(command_tx),
            meters: Mutex::new(meter_rx),
            latest_meter: Mutex::new(MeterFrame::default()),
            running,
            notifier,
            stream_error,
            worker: Some(worker),
            status,
        })
    }

    fn idle(error: String) -> Self {
        let (commands, _command_rx) = rtrb::RingBuffer::new(2);
        let (_meter_tx, meters) = rtrb::RingBuffer::new(2);
        Self {
            commands: Mutex::new(commands),
            meters: Mutex::new(meters),
            latest_meter: Mutex::new(MeterFrame::default()),
            running: std::sync::Arc::new(AtomicBool::new(false)),
            notifier: std::sync::Arc::new(CaptureNotifier::default()),
            stream_error: std::sync::Arc::new(Mutex::new(Some(error.clone()))),
            worker: None,
            status: EngineStatus {
                running: false,
                backend: "Unavailable".to_owned(),
                input_device: String::new(),
                output_device: String::new(),
                error: Some(error),
            },
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        self.notifier.wake();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_loop(
    mut processor: Processor,
    input_channels: usize,
    mut capture: rtrb::Consumer<f32>,
    mut playback: Vec<Option<rtrb::Producer<f32>>>,
    playback_channels: Vec<usize>,
    mut commands: rtrb::Consumer<Cmd>,
    mut meters: rtrb::Producer<MeterFrame>,
    capture_stream: Box<dyn AudioStream>,
    playback_streams: Vec<Box<dyn AudioStream>>,
    notifier: std::sync::Arc<CaptureNotifier>,
    running: std::sync::Arc<AtomicBool>,
    stream_error: std::sync::Arc<Mutex<Option<String>>>,
) {
    let sample_rate = processor.sample_rate;
    let mut frame = MeterFrame::default();
    let mut input_peaks = [0.0_f32; INPUTS];
    let mut input_holds = [0.0_f32; INPUTS];
    let mut input_hold_remaining = [0_usize; INPUTS];
    let mut bus_peaks = [0.0_f32; BUSES];
    let mut bus_holds = [0.0_f32; BUSES];
    let mut bus_hold_remaining = [0_usize; BUSES];
    let mut bus_energy = [0.0_f64; BUSES];
    let mut bus_reduction = [0.0_f32; BUSES];
    let mut frames_since_meter = 0;
    let mut xruns = 0_u64;
    let mut interval_started = Instant::now();
    let block_samples = BLOCK * input_channels;
    let mut block = [[0.0_f32; INPUTS]; BLOCK];
    let mut playback_block = [[0.0_f32; BLOCK * 2]; BUSES];
    let mut last_capture = Instant::now();
    while running.load(Ordering::Acquire)
        && capture_stream.is_running()
        && playback_streams.iter().all(|stream| stream.is_running())
    {
        if capture.slots() < block_samples {
            let elapsed = last_capture.elapsed();
            if elapsed > Duration::from_secs(3) {
                if let Ok(mut error) = stream_error.lock() {
                    *error = Some("No microphone samples received for 3 seconds. Check microphone access in Windows Settings and reconnect the device.".to_owned());
                }
                break;
            }
            thread::park_timeout(Duration::from_secs(3).saturating_sub(elapsed));
            continue;
        }
        last_capture = Instant::now();
        let discarded = discard_stale_frames(
            &mut capture,
            input_channels,
            notifier.packet_frames(),
            BLOCK,
            sample_rate,
        );
        xruns = xruns.saturating_add(discarded as u64);
        while let Ok(command) = commands.pop() {
            apply_command(&mut processor, command, sample_rate);
        }
        // Publish/consume a block per queue instead of synchronizing queue
        // cursors for every individual sample.
        if let Ok(chunk) = capture.read_chunk(block_samples) {
            let (first, second) = chunk.as_slices();
            let mut captured = first.iter().chain(second).copied();
            for samples in &mut block {
                samples.fill(0.0);
                for sample in samples.iter_mut().take(input_channels) {
                    *sample = captured.next().unwrap_or(0.0);
                }
            }
            chunk.commit_all();
        } else {
            continue;
        }
        for (sample_index, samples) in block.iter().enumerate() {
            let (bus_outputs, input_levels, bus_levels, reductions) =
                processor.process_frame(samples);
            for input in 0..INPUTS {
                input_peaks[input] = input_peaks[input].max(input_levels[input]);
            }
            for bus in 0..BUSES {
                bus_peaks[bus] = bus_peaks[bus].max(bus_levels[bus]);
                bus_energy[bus] +=
                    f64::from(bus_outputs[bus][0].powi(2) + bus_outputs[bus][1].powi(2)) * 0.5;
                bus_reduction[bus] = bus_reduction[bus].max(reductions[bus]);
            }
            for bus in 0..playback.len() {
                if playback[bus].is_none() {
                    continue;
                }
                let [left, right] = bus_outputs[bus];
                if playback_channels[bus] == 1 {
                    playback_block[bus][sample_index] = (left + right) * 0.5;
                } else {
                    playback_block[bus][sample_index * 2] = left;
                    playback_block[bus][sample_index * 2 + 1] = right;
                }
            }
            frames_since_meter += 1;
            if frames_since_meter >= METER_INTERVAL {
                frame.seq = frame.seq.saturating_add(1);
                frame.xruns = xruns;
                let elapsed = interval_started.elapsed().as_secs_f32().max(0.000_001);
                frame.cpu_pct = (METER_INTERVAL as f32 / sample_rate as f32 / elapsed * 100.0)
                    .clamp(0.0, 100.0);
                for index in 0..INPUTS {
                    let peak = input_peaks[index];
                    if peak >= input_holds[index] {
                        input_holds[index] = peak;
                        input_hold_remaining[index] = sample_rate as usize * 4 / 5;
                    } else if input_hold_remaining[index] > METER_INTERVAL {
                        input_hold_remaining[index] -= METER_INTERVAL;
                    } else {
                        input_holds[index] = peak;
                        input_hold_remaining[index] = 0;
                    }
                    frame.inputs[index] = Peak {
                        peak_db: to_db(peak),
                        hold_db: to_db(input_holds[index]),
                    };
                    input_peaks[index] = 0.0;
                }
                for index in 0..BUSES {
                    let peak = bus_peaks[index];
                    if peak >= bus_holds[index] {
                        bus_holds[index] = peak;
                        bus_hold_remaining[index] = sample_rate as usize * 4 / 5;
                    } else if bus_hold_remaining[index] > METER_INTERVAL {
                        bus_hold_remaining[index] -= METER_INTERVAL;
                    } else {
                        bus_holds[index] = peak;
                        bus_hold_remaining[index] = 0;
                    }
                    let rms = (bus_energy[index] / METER_INTERVAL as f64).sqrt() as f32;
                    frame.buses[index] = BusMeter {
                        peak_db: to_db(peak),
                        hold_db: to_db(bus_holds[index]),
                        lufs_s: to_db(rms),
                        gr_db: bus_reduction[index],
                    };
                    bus_peaks[index] = 0.0;
                    bus_energy[index] = 0.0;
                    bus_reduction[index] = 0.0;
                }
                let _ = meters.push(frame);
                frames_since_meter = 0;
                interval_started = Instant::now();
            }
        }
        for (bus, queue) in playback.iter_mut().enumerate() {
            let Some(queue) = queue else { continue };
            let channels = playback_channels[bus];
            let writable_frames = BLOCK.min(queue.slots() / channels);
            if writable_frames > 0 {
                let _ = queue.push_entire_slice(&playback_block[bus][..writable_frames * channels]);
            }
            xruns = xruns.saturating_add((BLOCK - writable_frames) as u64);
        }
    }
    let error = capture_stream
        .error()
        .or_else(|| playback_streams.iter().find_map(|stream| stream.error()));
    if let (Some(error), Ok(mut current)) = (error, stream_error.lock()) {
        *current = Some(error);
    }
    running.store(false, Ordering::Release);
}

struct Processor {
    project: Project,
    input_gain_db: [DbGainRamp; INPUTS],
    input_pan: [LinearRamp; INPUTS],
    input_gate: [LinearRamp; INPUTS],
    input_phase: [LinearRamp; INPUTS],
    pfl_mix: [LinearRamp; INPUTS],
    route_gain: [[LinearRamp; BUSES]; INPUTS],
    input_eq: [EqFade; INPUTS],
    low_cut: [LowCutFade; INPUTS],
    bus_fader_db: [DbGainRamp; BUSES],
    bus_gate: [LinearRamp; BUSES],
    bus_eq: [[EqFade; 2]; BUSES],
    delay: [[DelayFade; 2]; BUSES],
    limiter: [[LimiterFade; 2]; BUSES],
    ramp_samples: usize,
    sample_rate: u32,
}

impl Processor {
    fn new(mut project: Project, sample_rate: u32) -> Self {
        project
            .routes
            .reserve(64usize.saturating_sub(project.routes.len()));
        let rate = sample_rate as f32;
        let ramp_samples = (sample_rate as usize / 100).max(1);
        let has_solo = project.inputs.iter().any(|input| input.solo);
        let input_gain_db =
            std::array::from_fn(|index| DbGainRamp::new(project.inputs[index].gain_db));
        let input_pan = std::array::from_fn(|index| LinearRamp::new(project.inputs[index].pan));
        let input_gate = std::array::from_fn(|index| {
            let input = &project.inputs[index];
            LinearRamp::new(if input.mute || (has_solo && !input.solo) {
                0.0
            } else {
                1.0
            })
        });
        let input_phase = std::array::from_fn(|index| {
            LinearRamp::new(if project.inputs[index].phase {
                -1.0
            } else {
                1.0
            })
        });
        let pfl_mix = std::array::from_fn(|index| {
            LinearRamp::new(if project.inputs[index].pfl { 1.0 } else { 0.0 })
        });
        let route_gain = std::array::from_fn(|input| {
            std::array::from_fn(|bus| {
                LinearRamp::new(if route_enabled(&project, input, bus) {
                    1.0
                } else {
                    0.0
                })
            })
        });
        let input_eq =
            std::array::from_fn(|index| EqFade::new(rate, &project.inputs[index].eq.bands));
        let low_cut = std::array::from_fn(|index| {
            let cut = &project.inputs[index].low_cut;
            LowCutFade::new(rate, cut.hz, cut.slope)
        });
        let bus_fader_db =
            std::array::from_fn(|index| DbGainRamp::new(project.buses[index].fader_db));
        let bus_gate = std::array::from_fn(|index| {
            LinearRamp::new(if project.buses[index].mute { 0.0 } else { 1.0 })
        });
        let bus_eq = std::array::from_fn(|bus| {
            std::array::from_fn(|_| EqFade::new(rate, &project.buses[bus].eq.bands))
        });
        let delay = std::array::from_fn(|bus| {
            let samples = (project.buses[bus].delay_ms * rate / 1000.0).round() as usize;
            std::array::from_fn(|_| DelayFade::new(sample_rate as usize * 2, samples))
        });
        let limiter = std::array::from_fn(|bus| {
            std::array::from_fn(|_| {
                LimiterFade::new(
                    (sample_rate / 1000).max(1) as usize,
                    project.buses[bus].limiter.ceiling_dbtp,
                    project.buses[bus].limiter.on,
                )
            })
        });
        Self {
            project,
            input_gain_db,
            input_pan,
            input_gate,
            input_phase,
            pfl_mix,
            route_gain,
            input_eq,
            low_cut,
            bus_fader_db,
            bus_gate,
            bus_eq,
            delay,
            limiter,
            ramp_samples,
            sample_rate,
        }
    }

    fn process_frame(
        &mut self,
        samples: &[f32; INPUTS],
    ) -> ([[f32; 2]; BUSES], [f32; INPUTS], [f32; BUSES], [f32; BUSES]) {
        let mut buses = [[0.0_f32; 2]; BUSES];
        let mut input_levels = [0.0_f32; INPUTS];
        let mut bus_levels = [0.0_f32; BUSES];
        let mut bus_reduction = [0.0_f32; BUSES];
        for input_index in 0..INPUTS {
            let gate = self.input_gate[input_index].next();
            let phase = self.input_phase[input_index].next();
            let gain = self.input_gain_db[input_index].next();
            let pan = self.input_pan[input_index].next().clamp(-1.0, 1.0);
            let _ = self.pfl_mix[input_index].next();
            let mut value = samples[input_index] * gate * phase;
            value = self.low_cut[input_index].process_sample(value);
            value = self.input_eq[input_index].process_sample(value);
            value *= gain;
            input_levels[input_index] = value.abs();
            let left = value * (1.0 - pan) * 0.5;
            let right = value * (1.0 + pan) * 0.5;
            for bus_index in 0..BUSES {
                let route = self.route_gain[input_index][bus_index].next();
                buses[bus_index][0] += left * route;
                buses[bus_index][1] += right * route;
            }
        }
        for bus_index in 0..BUSES {
            let fader_gain = self.bus_fader_db[bus_index].next();
            let gate = self.bus_gate[bus_index].next();
            for channel in 0..2 {
                let mut value =
                    self.delay[bus_index][channel].process_sample(buses[bus_index][channel]);
                value = self.bus_eq[bus_index][channel].process_sample(value);
                let (limited, reduction) = self.limiter[bus_index][channel].process_sample(value);
                bus_reduction[bus_index] = bus_reduction[bus_index].max(reduction);
                value = limited * fader_gain * gate;
                buses[bus_index][channel] = value;
                bus_levels[bus_index] = bus_levels[bus_index].max(value.abs());
            }
        }
        (buses, input_levels, bus_levels, bus_reduction)
    }
}

fn apply_command(processor: &mut Processor, command: Cmd, sample_rate: u32) {
    match command {
        Cmd::SetGain { input, db } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                item.gain_db = db.clamp(-24.0, faderry_graph::MAX_INPUT_GAIN_DB);
                processor.input_gain_db[index].set_target(item.gain_db, processor.ramp_samples);
            }
        }
        Cmd::SetPan { input, pan } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                item.pan = pan.clamp(-1.0, 1.0);
                processor.input_pan[index].set_target(item.pan, processor.ramp_samples);
            }
        }
        Cmd::SetMute { input, on } => {
            if let Some(item) = processor.project.inputs.get_mut(usize::from(input)) {
                item.mute = on;
            }
            sync_input_gates(processor);
        }
        Cmd::SetSolo { input, on } => {
            if let Some(item) = processor.project.inputs.get_mut(usize::from(input)) {
                item.solo = on;
            }
            sync_input_gates(processor);
        }
        Cmd::SetPfl { input, on } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                item.pfl = on;
                processor.pfl_mix[index]
                    .set_target(if on { 1.0 } else { 0.0 }, processor.ramp_samples);
            }
        }
        Cmd::SetPhase { input, on } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                item.phase = on;
                processor.input_phase[index]
                    .set_target(if on { -1.0 } else { 1.0 }, processor.ramp_samples);
            }
        }
        Cmd::SetLowCut { input, hz, slope } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                item.low_cut.hz = hz.clamp(40.0, 300.0);
                item.low_cut.slope = if slope >= 24 { 24 } else { 12 };
                processor.low_cut[index].set(
                    sample_rate as f32,
                    item.low_cut.hz,
                    item.low_cut.slope,
                    processor.ramp_samples,
                );
            }
        }
        Cmd::SetEqBand {
            target: Target::Input(input),
            band,
            db,
        } => {
            let index = usize::from(input);
            if let Some(item) = processor.project.inputs.get_mut(index) {
                if let Some(value) = item.eq.bands.get_mut(usize::from(band)) {
                    *value = db.clamp(-15.0, 15.0);
                    processor.input_eq[index].set_band(
                        usize::from(band),
                        *value,
                        processor.ramp_samples,
                    );
                }
            }
        }
        Cmd::SetEqBand {
            target: Target::Bus(bus),
            band,
            db,
        } => {
            let index = usize::from(bus);
            if let Some(item) = processor.project.buses.get_mut(index) {
                if let Some(value) = item.eq.bands.get_mut(usize::from(band)) {
                    *value = db.clamp(-15.0, 15.0);
                    for channel in 0..2 {
                        processor.bus_eq[index][channel].set_band(
                            usize::from(band),
                            *value,
                            processor.ramp_samples,
                        );
                    }
                }
            }
        }
        Cmd::SetRoute { input, bus, on } => {
            if let Some(route) = processor
                .project
                .routes
                .iter_mut()
                .find(|route| route.input == input && route.bus == bus)
            {
                route.on = on;
            } else if processor.project.routes.len() < 64 {
                processor
                    .project
                    .routes
                    .push(faderry_graph::Route { input, bus, on });
            }
            if usize::from(input) < INPUTS && usize::from(bus) < BUSES {
                processor.route_gain[usize::from(input)][usize::from(bus)]
                    .set_target(if on { 1.0 } else { 0.0 }, processor.ramp_samples);
            }
        }
        Cmd::SetBusDelay { bus, ms } => {
            let index = usize::from(bus);
            if let Some(item) = processor.project.buses.get_mut(index) {
                item.delay_ms = ms.clamp(0.0, 2000.0);
                let samples = (item.delay_ms * sample_rate as f32 / 1000.0).round() as usize;
                for channel in 0..2 {
                    processor.delay[index][channel]
                        .set_delay_samples(samples, processor.ramp_samples);
                }
            }
        }
        Cmd::SetBusFader { bus, db } => {
            let index = usize::from(bus);
            if let Some(item) = processor.project.buses.get_mut(index) {
                item.fader_db = db.clamp(-24.0, 12.0);
                processor.bus_fader_db[index].set_target(item.fader_db, processor.ramp_samples);
            }
        }
        Cmd::SetBusMute { bus, on } => {
            let index = usize::from(bus);
            if let Some(item) = processor.project.buses.get_mut(index) {
                item.mute = on;
                processor.bus_gate[index]
                    .set_target(if on { 0.0 } else { 1.0 }, processor.ramp_samples);
            }
        }
        Cmd::SetBusLimiter { bus, on, ceiling } => {
            let index = usize::from(bus);
            if let Some(item) = processor.project.buses.get_mut(index) {
                item.limiter.on = on;
                item.limiter.ceiling_dbtp = ceiling.clamp(-12.0, 0.0);
                for channel in 0..2 {
                    processor.limiter[index][channel]
                        .set_ceiling_db(item.limiter.ceiling_dbtp, processor.ramp_samples);
                    processor.limiter[index][channel]
                        .set_enabled(item.limiter.on, processor.ramp_samples);
                }
            }
        }
        Cmd::ApplyProject(_) => {
            unreachable!("project replacement is handled outside the audio thread")
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DbGainRamp {
    current_db: f32,
    target_db: f32,
    db_step: f32,
    current_gain: f32,
    target_gain: f32,
    gain_ratio: f32,
    remaining: usize,
}

impl DbGainRamp {
    fn new(value_db: f32) -> Self {
        let gain = db_to_gain(value_db);
        Self {
            current_db: value_db,
            target_db: value_db,
            db_step: 0.0,
            current_gain: gain,
            target_gain: gain,
            gain_ratio: 1.0,
            remaining: 0,
        }
    }

    fn set_target(&mut self, target_db: f32, samples: usize) {
        // Re-anchor when a new gesture interrupts a ramp so multiplication
        // roundoff cannot accumulate across repeated control updates.
        self.current_gain = db_to_gain(self.current_db);
        self.target_db = target_db;
        self.target_gain = db_to_gain(target_db);
        self.remaining = samples;
        if samples == 0 {
            self.current_db = target_db;
            self.current_gain = self.target_gain;
            self.db_step = 0.0;
            self.gain_ratio = 1.0;
        } else {
            self.db_step = (target_db - self.current_db) / samples as f32;
            self.gain_ratio = db_to_gain(self.db_step);
        }
    }

    fn next(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current_db += self.db_step;
            self.current_gain *= self.gain_ratio;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current_db = self.target_db;
                self.current_gain = self.target_gain;
            }
        }
        self.current_gain
    }
}

#[derive(Clone, Copy, Debug)]
struct LinearRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining: usize,
}

impl LinearRamp {
    fn new(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            step: 0.0,
            remaining: 0,
        }
    }

    fn set_target(&mut self, target: f32, samples: usize) {
        self.target = target;
        self.remaining = samples;
        self.step = if samples == 0 {
            0.0
        } else {
            (target - self.current) / samples as f32
        };
        if samples == 0 {
            self.current = target;
        }
    }

    fn next(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current += self.step;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            }
        }
        self.current
    }
}

struct EqFade {
    active: GraphicEq31,
    next: GraphicEq31,
    mix: LinearRamp,
    fading: bool,
}

impl EqFade {
    fn new(sample_rate: f32, bands: &[f32; 31]) -> Self {
        let mut active = GraphicEq31::new(sample_rate);
        for (index, gain) in bands.iter().copied().enumerate() {
            active.set_band(index, gain);
        }
        Self {
            next: active.clone(),
            active,
            mix: LinearRamp::new(1.0),
            fading: false,
        }
    }

    fn set_band(&mut self, band: usize, gain: f32, samples: usize) {
        if !self.fading {
            self.next.clone_from(&self.active);
        }
        if self.next.gains_db().get(band) == Some(&gain) {
            return;
        }
        self.next.set_band(band, gain);
        self.mix = LinearRamp::new(0.0);
        self.mix.set_target(1.0, samples);
        self.fading = true;
    }

    fn process_sample(&mut self, input: f32) -> f32 {
        if !self.fading {
            return self.active.process_sample(input);
        }
        let old = self.active.process_sample(input);
        let new = self.next.process_sample(input);
        let mix = self.mix.next();
        if self.mix.remaining == 0 {
            std::mem::swap(&mut self.active, &mut self.next);
            self.fading = false;
        }
        old * (1.0 - mix) + new * mix
    }
}

struct LowCutFade {
    active: LowCut,
    next: LowCut,
    mix: LinearRamp,
    fading: bool,
}

impl LowCutFade {
    fn new(sample_rate: f32, frequency: f32, slope: u8) -> Self {
        let active = LowCut::new(sample_rate, frequency, slope);
        Self {
            next: active,
            active,
            mix: LinearRamp::new(1.0),
            fading: false,
        }
    }

    fn set(&mut self, sample_rate: f32, frequency: f32, slope: u8, samples: usize) {
        self.next = LowCut::new(sample_rate, frequency, slope);
        self.mix = LinearRamp::new(0.0);
        self.mix.set_target(1.0, samples);
        self.fading = true;
    }

    fn process_sample(&mut self, input: f32) -> f32 {
        if !self.fading {
            return self.active.process_sample(input);
        }
        let old = self.active.process_sample(input);
        let new = self.next.process_sample(input);
        let mix = self.mix.next();
        if self.mix.remaining == 0 {
            std::mem::swap(&mut self.active, &mut self.next);
            self.fading = false;
        }
        old * (1.0 - mix) + new * mix
    }
}

struct DelayFade {
    active: DelayLine,
    active_delay: usize,
    next_delay: usize,
    max_delay_samples: usize,
    mix: LinearRamp,
    fading: bool,
}

impl DelayFade {
    fn new(max_delay_samples: usize, delay_samples: usize) -> Self {
        let active = DelayLine::new(max_delay_samples, delay_samples);
        Self {
            active_delay: delay_samples.min(max_delay_samples),
            next_delay: delay_samples.min(max_delay_samples),
            max_delay_samples,
            active,
            mix: LinearRamp::new(1.0),
            fading: false,
        }
    }

    fn set_delay_samples(&mut self, delay_samples: usize, samples: usize) {
        let delay_samples = delay_samples.min(self.max_delay_samples);
        let current_target = if self.fading {
            self.next_delay
        } else {
            self.active_delay
        };
        if delay_samples == current_target {
            return;
        }
        self.next_delay = delay_samples;
        self.mix = LinearRamp::new(0.0);
        self.mix.set_target(1.0, samples);
        self.fading = true;
    }

    fn process_sample(&mut self, input: f32) -> f32 {
        if !self.fading {
            return self.active.process_sample(input);
        }
        let (old, new) = self.active.process_sample_pair(input, self.next_delay);
        let mix = self.mix.next();
        if self.mix.remaining == 0 {
            self.active.set_delay_samples(self.next_delay);
            self.active_delay = self.next_delay;
            self.fading = false;
        }
        old * (1.0 - mix) + new * mix
    }
}

struct LimiterFade {
    active: Limiter,
    next: Limiter,
    mix: LinearRamp,
    enabled: LinearRamp,
    fading: bool,
}

impl LimiterFade {
    fn new(lookahead_samples: usize, ceiling_db: f32, enabled: bool) -> Self {
        let active = Limiter::new(lookahead_samples, ceiling_db);
        Self {
            next: active.clone(),
            active,
            mix: LinearRamp::new(1.0),
            enabled: LinearRamp::new(if enabled { 1.0 } else { 0.0 }),
            fading: false,
        }
    }

    fn set_ceiling_db(&mut self, ceiling_db: f32, samples: usize) {
        self.next.clone_from(&self.active);
        self.next.set_ceiling_db(ceiling_db);
        self.mix = LinearRamp::new(0.0);
        self.mix.set_target(1.0, samples);
        self.fading = true;
    }

    fn set_enabled(&mut self, enabled: bool, samples: usize) {
        self.enabled
            .set_target(if enabled { 1.0 } else { 0.0 }, samples);
    }

    fn process_sample(&mut self, input: f32) -> (f32, f32) {
        let limited = if !self.fading {
            self.active.process_sample(input)
        } else {
            let old = self.active.process_sample(input);
            let new = self.next.process_sample(input);
            let mix = self.mix.next();
            if self.mix.remaining == 0 {
                std::mem::swap(&mut self.active, &mut self.next);
                self.fading = false;
            }
            old * (1.0 - mix) + new * mix
        };
        let enabled = self.enabled.next();
        let output = input * (1.0 - enabled) + limited * enabled;
        let reduction = (to_db(input.abs()) - to_db(output.abs())).max(0.0) * enabled;
        (output, reduction)
    }
}

fn sync_input_gates(processor: &mut Processor) {
    let solo_active = processor.project.inputs.iter().any(|input| input.solo);
    let mut targets = [0.0_f32; INPUTS];
    for (index, input) in processor.project.inputs.iter().enumerate().take(INPUTS) {
        targets[index] = if input.mute || (solo_active && !input.solo) {
            0.0
        } else {
            1.0
        };
    }
    for (index, target) in targets.into_iter().enumerate() {
        processor.input_gate[index].set_target(target, processor.ramp_samples);
    }
}

fn route_enabled(project: &Project, input: usize, bus: usize) -> bool {
    project
        .routes
        .iter()
        .any(|route| route.on && usize::from(route.input) == input && usize::from(route.bus) == bus)
}

fn to_db(value: f32) -> f32 {
    if value > 0.0 {
        20.0 * value.log10()
    } else {
        -120.0
    }
}

fn db_to_gain(value: f32) -> f32 {
    10.0_f32.powf(value / 20.0)
}

fn complete_project(mut project: Project) -> Project {
    let defaults = Project::default();
    for index in project.inputs.len()..INPUTS {
        project.inputs.push(defaults.inputs[index].clone());
    }
    for index in project.buses.len()..BUSES {
        project.buses.push(defaults.buses[index].clone());
    }
    project
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};

    #[test]
    fn db_gain_ramp_tracks_the_existing_db_interpolation() {
        for (start, target) in [(-24.0, 30.0), (12.0, -24.0), (0.0, 18.0)] {
            let mut optimized = DbGainRamp::new(start);
            let mut reference = LinearRamp::new(start);
            optimized.set_target(target, 480);
            reference.set_target(target, 480);
            for _ in 0..480 {
                let actual = optimized.next();
                let expected = db_to_gain(reference.next());
                assert!((actual - expected).abs() <= expected.abs() * 0.000_02 + 1.0e-7);
            }
            assert_eq!(optimized.next(), db_to_gain(target));
        }
    }

    #[test]
    fn delay_changes_match_two_history_buffers_even_when_interrupted() {
        let mut optimized = DelayFade::new(100, 0);
        let mut active = DelayLine::new(100, 0);
        let mut next = active.clone();
        let mut mix = LinearRamp::new(1.0);
        let mut fading = false;
        for sample_index in 0..2000 {
            if [40, 53, 90, 170, 400].contains(&sample_index) {
                let delay = (sample_index * 7) % 101;
                optimized.set_delay_samples(delay, 32);
                next = active.clone();
                next.set_delay_samples(delay);
                mix = LinearRamp::new(0.0);
                mix.set_target(1.0, 32);
                fading = true;
            }
            let input = (sample_index as f32 * 0.123).sin();
            let expected = if fading {
                let old = active.process_sample(input);
                let new = next.process_sample(input);
                let blend = mix.next();
                if mix.remaining == 0 {
                    std::mem::swap(&mut active, &mut next);
                    fading = false;
                }
                old * (1.0 - blend) + new * blend
            } else {
                active.process_sample(input)
            };
            assert_eq!(optimized.process_sample(input), expected);
        }
    }

    #[test]
    fn batched_eq_changes_keep_all_requested_bands() {
        let mut eq = EqFade::new(48_000.0, &[0.0; 31]);
        eq.set_band(1, 4.0, 480);
        eq.set_band(17, -3.0, 480);
        for _ in 0..480 {
            eq.process_sample(0.0);
        }
        assert_eq!(eq.active.gains_db()[1], 4.0);
        assert_eq!(eq.active.gains_db()[17], -3.0);
        eq.set_band(1, 0.0, 480);
        eq.set_band(17, 0.0, 480);
        for _ in 0..480 {
            eq.process_sample(0.0);
        }
        assert_eq!(eq.active.gains_db(), &[0.0; 31]);
    }

    #[test]
    fn desktop_placeholder_starts_no_audio_or_processing_thread() {
        let engine = AudioEngine::pending();
        let status = engine.status();
        assert!(!status.running);
        assert_eq!(status.backend, "Starting");
        assert!(engine.worker.is_none());
        assert_eq!(engine.meter_snapshot().seq, 0);
    }

    struct SetupBackend {
        calls: Mutex<Vec<&'static str>>,
        worker_checked: mpsc::Sender<()>,
    }

    struct SetupStream(Option<mpsc::Sender<()>>);

    impl AudioStream for SetupStream {
        fn stop(&mut self) {}

        fn is_running(&self) -> bool {
            if let Some(checked) = &self.0 {
                let _ = checked.send(());
            }
            true
        }
    }

    impl AudioBackend for SetupBackend {
        fn name(&self) -> &'static str {
            "setup test"
        }

        fn list_inputs(&self) -> anyhow::Result<Vec<faderry_audio_io::DeviceInfo>> {
            NullBackend.list_inputs()
        }

        fn list_outputs(&self) -> anyhow::Result<Vec<faderry_audio_io::DeviceInfo>> {
            self.calls.lock().unwrap().push("list outputs");
            NullBackend.list_outputs()
        }

        fn open_capture(
            &self,
            _dev: &str,
            _sr: u32,
            _block: usize,
            _chans: &[u16],
            _notifier: Arc<CaptureNotifier>,
            _sink: rtrb::Producer<f32>,
        ) -> anyhow::Result<Box<dyn AudioStream>> {
            self.calls.lock().unwrap().push("capture");
            Ok(Box::new(SetupStream(Some(self.worker_checked.clone()))))
        }

        fn open_playback(
            &self,
            _dev: &str,
            _sr: u32,
            _block: usize,
            _chans: &[u16],
            _notifier: Arc<CaptureNotifier>,
            _src: rtrb::Consumer<f32>,
        ) -> anyhow::Result<Box<dyn AudioStream>> {
            self.calls.lock().unwrap().push("playback");
            Ok(Box::new(SetupStream(None)))
        }
    }

    #[test]
    fn output_setup_precedes_capture_and_idle_shutdown_wakes_worker() {
        let (checked_tx, checked_rx) = mpsc::channel();
        let backend = SetupBackend {
            calls: Mutex::new(Vec::new()),
            worker_checked: checked_tx,
        };
        let mut project = complete_project(Project::default());
        project.buses[1].device_id = "second-output".to_owned();
        let outputs = backend.list_outputs().unwrap();
        let engine = AudioEngine::start_streams(
            project,
            &backend,
            "test-input",
            "null-output",
            48_000,
            vec![0],
            &outputs,
            EngineStatus {
                running: true,
                backend: backend.name().to_owned(),
                input_device: "Test Input".to_owned(),
                output_device: "Test Output".to_owned(),
                error: None,
            },
        )
        .unwrap();
        assert_eq!(
            *backend.calls.lock().unwrap(),
            ["list outputs", "playback", "playback", "capture"]
        );
        checked_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        // No capture samples are produced, so the processor waits for its
        // notifier. Drop must wake it rather than wait for the 3-second watchdog.
        let started = Instant::now();
        drop(engine);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn null_engine_processes_audio_with_capture_notifications() {
        let engine = AudioEngine::start_null(complete_project(Project::default()), None);
        let started = Instant::now();
        while engine.meter_snapshot().seq == 0 && started.elapsed() < Duration::from_secs(1) {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            engine.meter_snapshot().seq > 0,
            "capture never woke the processor"
        );
        assert!(engine.status().running);
        assert!(engine.status().error.is_none());
    }

    #[test]
    fn processing_blocks_preserve_wrapped_capture_and_mono_stereo_outputs() {
        for input_channels in [1, 2, 8] {
            let mut project = complete_project(Project::default());
            project.routes.push(faderry_graph::Route {
                input: 0,
                bus: 1,
                on: true,
            });
            project.inputs[0].pan = 0.3;
            let mut reference = Processor::new(project.clone(), 48_000);
            let mut expected = [Vec::new(), Vec::new()];
            let mut captured = Vec::new();
            for index in 0..BLOCK {
                let samples = std::array::from_fn(|channel| {
                    if channel < input_channels {
                        ((index + channel * 13) as f32 * 0.17).sin() * 0.1
                    } else {
                        0.0
                    }
                });
                captured.extend_from_slice(&samples[..input_channels]);
                let (outputs, _, _, _) = reference.process_frame(&samples);
                expected[0].push((outputs[0][0] + outputs[0][1]) * 0.5);
                expected[1].extend_from_slice(&outputs[1]);
            }
            let (mut capture_tx, mut capture_rx) = rtrb::RingBuffer::new(captured.len() + 11);
            capture_tx.push_entire_slice(&[0.0; 7]).unwrap();
            for _ in 0..7 {
                capture_rx.pop().unwrap();
            }
            capture_tx.push_entire_slice(&captured).unwrap();

            let mut playback = Vec::new();
            let mut readers = Vec::new();
            for channels in [1, 2] {
                let (mut writer, mut reader) = rtrb::RingBuffer::new(BLOCK * channels + 11);
                writer.push_entire_slice(&[0.0; 7]).unwrap();
                for _ in 0..7 {
                    reader.pop().unwrap();
                }
                playback.push(Some(writer));
                readers.push(reader);
            }
            let (_commands, command_rx) = rtrb::RingBuffer::new(4);
            let (meters, _meter_rx) = rtrb::RingBuffer::new(4);
            let running = Arc::new(AtomicBool::new(true));
            let worker_running = Arc::clone(&running);
            let notifier = Arc::new(CaptureNotifier::default());
            let worker_notifier = Arc::clone(&notifier);
            let worker = thread::spawn(move || {
                worker_notifier.register(thread::current());
                process_loop(
                    Processor::new(project, 48_000),
                    input_channels,
                    capture_rx,
                    playback,
                    vec![1, 2],
                    command_rx,
                    meters,
                    Box::new(SetupStream(None)),
                    Vec::new(),
                    worker_notifier,
                    worker_running,
                    Arc::new(Mutex::new(None)),
                );
            });
            let started = Instant::now();
            while (readers[0].slots() < BLOCK || readers[1].slots() < BLOCK * 2)
                && started.elapsed() < Duration::from_secs(1)
            {
                thread::sleep(Duration::from_millis(1));
            }
            running.store(false, Ordering::Release);
            notifier.wake();
            worker.join().unwrap();
            for (bus, reader) in readers.iter_mut().enumerate() {
                let actual: Vec<_> = std::iter::from_fn(|| reader.pop().ok()).collect();
                assert_eq!(actual, expected[bus]);
            }
        }
    }

    /// Run with --release --ignored --nocapture; never opens or switches audio devices.
    #[test]
    #[ignore]
    fn benchmark_processing() {
        for scenario in ["microphone_flat", "mixer_sparse_eq", "mixer_full_eq"] {
            let mut project = Project::default();
            if scenario == "microphone_flat" {
                project.routes.retain(|route| route.input == 0);
                project.routes.push(faderry_graph::Route {
                    input: 0,
                    bus: 1,
                    on: true,
                });
                project.inputs[0].gain_db = 12.0;
                project.buses[0].mute = true;
            } else {
                project.routes = (0..INPUTS)
                    .flat_map(|input| {
                        (0..BUSES).map(move |bus| faderry_graph::Route {
                            input: input as u8,
                            bus: bus as u8,
                            on: true,
                        })
                    })
                    .collect();
                for input in &mut project.inputs {
                    for (band, gain) in input.eq.bands.iter_mut().enumerate() {
                        if scenario == "mixer_full_eq" || band % 10 == 0 {
                            *gain = 1.5;
                        }
                    }
                }
                for bus in &mut project.buses {
                    bus.eq.bands = project.inputs[0].eq.bands;
                }
            }
            let mut elapsed = Vec::new();
            let mut checksum = 0.0_f64;
            for _ in 0..5 {
                let mut processor = Processor::new(project.clone(), 48_000);
                let input: Vec<[f32; INPUTS]> = (0..1024)
                    .map(|frame| {
                        std::array::from_fn(|channel| {
                            ((frame + channel * 11) as f32 * 0.071).sin() * 0.05
                        })
                    })
                    .collect();
                for samples in &input {
                    std::hint::black_box(processor.process_frame(std::hint::black_box(samples)));
                }
                let started = Instant::now();
                for frame in 0..48_000 {
                    let (outputs, _, _, _) = std::hint::black_box(
                        processor.process_frame(std::hint::black_box(&input[frame % input.len()])),
                    );
                    checksum += f64::from(outputs[1][0] + outputs[0][1]);
                }
                elapsed.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            elapsed.sort_by(f64::total_cmp);
            println!(
                "{}",
                serde_json::json!({ "benchmark": scenario, "frames": 48000, "sample_rate": 48000, "runs_ms": elapsed, "median_ms": elapsed[2], "checksum": checksum })
            );
        }
    }

    #[test]
    #[ignore]
    fn benchmark_device_enumeration() {
        let mut elapsed = Vec::new();
        let mut count = (0, 0);
        for _ in 0..6 {
            let started = Instant::now();
            let devices = AudioEngine::list_devices();
            elapsed.push(started.elapsed().as_secs_f64() * 1000.0);
            count = (devices.inputs.len(), devices.outputs.len());
        }
        println!(
            "{}",
            serde_json::json!({ "benchmark": "device_enumeration", "runs_ms": elapsed, "inputs": count.0, "outputs": count.1 })
        );
    }

    fn routed_bus_level(processor: &mut Processor) -> f32 {
        let mut samples = [0.0_f32; INPUTS];
        let mut level = 0.0_f32;
        for frame in 0..4_800 {
            samples[0] = 0.5 * (std::f32::consts::TAU * 1_000.0 * frame as f32 / 48_000.0).sin();
            let (_, _, buses, _) = processor.process_frame(&samples);
            if frame >= 2_400 {
                level = level.max(buses[0]);
            }
        }
        level
    }

    #[test]
    fn bus_mute_silences_output_and_restores_it() {
        let mut project = complete_project(Project::default());
        project.buses[0].limiter.on = false;
        let mut processor = Processor::new(project.clone(), 48_000);
        assert!(routed_bus_level(&mut processor) > 0.01);

        apply_command(&mut processor, Cmd::SetBusMute { bus: 0, on: true }, 48_000);
        assert!(processor.project.buses[0].mute);
        assert!(routed_bus_level(&mut processor) < 1e-6);

        apply_command(
            &mut processor,
            Cmd::SetBusMute { bus: 0, on: false },
            48_000,
        );
        assert!(routed_bus_level(&mut processor) > 0.01);

        project.buses[0].mute = true;
        let mut muted_on_start = Processor::new(project, 48_000);
        assert!(routed_bus_level(&mut muted_on_start) < 1e-6);
    }

    #[test]
    fn projects_without_bus_mute_still_load() {
        let mut json: serde_json::Value =
            serde_json::from_str(&Project::default().to_json().unwrap()).unwrap();
        for bus in json["buses"].as_array_mut().unwrap() {
            bus.as_object_mut().unwrap().remove("mute");
        }
        let project = Project::from_json(&json.to_string()).unwrap();
        assert!(project.buses.iter().all(|bus| !bus.mute));
    }
}
