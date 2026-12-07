// SPDX-License-Identifier: GPL-3.0-or-later
#![deny(unsafe_op_in_unsafe_fn)]

use std::time::{Duration, Instant};

use faderry_audio_io::{AudioBackend, NullBackend, PlatformBackend, WavBuffer};
use faderry_dsp::{Biquad, DelayLine, EQ31_FREQUENCIES, GraphicEq31, Limiter, LowCut, PeakRms};
use faderry_graph::Project;
use faderry_ipc::{MeterFrame, MeterTable};

fn main() {
    if let Err(error) = run() {
        eprintln!("[faderry] {error:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let Some(command) = args.get(1).map(String::as_str) else {
        print_usage();
        return Ok(());
    };
    match command {
        "--list-devices" => list_devices(),
        "--selftest-null" => selftest_null(),
        "--selftest-dsp" => selftest_dsp(),
        "--selftest-graph" => selftest_graph(&args),
        "--dump-project" => dump_project(),
        "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        other => {
            eprintln!("[faderry] unknown argument: {other}");
            print_usage();
            Ok(())
        }
    }
}

fn list_devices() -> anyhow::Result<()> {
    let backend = PlatformBackend;
    println!("[faderry] backend: {}", backend.name());
    match backend.list_inputs() {
        Ok(devices) => print_device_group("Inputs", &devices),
        Err(error) => println!("Inputs unavailable: {error}"),
    }
    match backend.list_outputs() {
        Ok(devices) => print_device_group("Outputs", &devices),
        Err(error) => println!("Outputs unavailable: {error}"),
    }
    println!("Null inputs: {}", NullBackend.list_inputs()?.len());
    println!("Null outputs: {}", NullBackend.list_outputs()?.len());
    Ok(())
}

fn print_device_group(label: &str, devices: &[faderry_audio_io::DeviceInfo]) {
    println!("{label}:");
    for device in devices {
        let marker = if device.is_default { " (default)" } else { "" };
        println!(
            "  {}: {}{} | {} ch @ {} Hz",
            device.id, device.name, marker, device.channels, device.default_sr
        );
    }
    if devices.is_empty() {
        println!("  no devices");
    }
}

fn selftest_null() -> anyhow::Result<()> {
    let (producer, mut consumer) = rtrb::RingBuffer::new(8192);
    let mut stream = NullBackend.open_capture(
        "null-input",
        48_000,
        128,
        &[0, 1],
        std::sync::Arc::new(faderry_audio_io::CaptureNotifier::default()),
        producer,
    )?;
    let duration = Duration::from_secs(2);
    let started = Instant::now();
    let mut samples = 0_u64;
    let mut peak = 0.0_f32;
    while started.elapsed() < duration {
        match consumer.pop() {
            Ok(sample) => {
                samples += 1;
                peak = peak.max(sample.abs());
            }
            Err(_) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    stream.stop();
    let frames = samples / 2;
    let peak_db = if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f32::NEG_INFINITY
    };
    println!(
        "OK: {:.3} s, {frames} stereo frames @ 48000 Hz, peak {peak_db:.1} dBFS, running={}",
        started.elapsed().as_secs_f64(),
        stream.is_running()
    );
    Ok(())
}

fn print_usage() {
    println!(
        "faderry-engine [--list-devices | --selftest-null | --selftest-dsp | --selftest-graph --in input.wav --out output.wav | --dump-project | --help]"
    );
}

fn dump_project() -> anyhow::Result<()> {
    println!("{}", Project::default().to_json()?);
    Ok(())
}

fn selftest_graph(args: &[String]) -> anyhow::Result<()> {
    let input = argument_value(args, "--in")?.to_owned();
    let output = argument_value(args, "--out")?.to_owned();
    let source = WavBuffer::read(&input)?;
    let rendered = render_project(&source)?;
    let input_meter = PeakRms::measure(&source.samples);
    let output_meter = PeakRms::measure(&rendered.samples);
    let meters = MeterTable::new();
    meters.publish(MeterFrame::default());
    anyhow::ensure!(
        meters.header().seq == 1,
        "meter table did not publish a frame"
    );
    anyhow::ensure!(
        rendered.samples.len() / usize::from(rendered.channels)
            == source.samples.len() / usize::from(source.channels),
        "graph changed frame count"
    );
    anyhow::ensure!(
        rendered.samples.iter().all(|sample| sample.is_finite()),
        "graph produced a non-finite sample"
    );
    anyhow::ensure!(output_meter.peak > 0.0, "graph output is silent");
    rendered.write(&output)?;
    println!(
        "OK: graph {} Hz, {} channels, {} frames, input peak {:.3}, output peak {:.3}, output {}",
        rendered.sample_rate,
        rendered.channels,
        rendered.samples.len() / usize::from(rendered.channels),
        input_meter.peak,
        output_meter.peak,
        output
    );
    Ok(())
}

fn argument_value<'a>(args: &'a [String], name: &str) -> anyhow::Result<&'a str> {
    let position = args
        .iter()
        .position(|arg| arg == name)
        .ok_or_else(|| anyhow::anyhow!("missing {name}"))?;
    args.get(position + 1)
        .map(String::as_str)
        .filter(|value| !value.starts_with('-'))
        .ok_or_else(|| anyhow::anyhow!("missing value for {name}"))
}

fn render_project(source: &WavBuffer) -> anyhow::Result<WavBuffer> {
    anyhow::ensure!(
        source.channels > 0 && source.channels <= 8,
        "graph supports 1 to 8 input channels"
    );
    anyhow::ensure!(
        matches!(source.sample_rate, 44_100 | 48_000 | 96_000),
        "unsupported WAV sample rate"
    );
    let mut project = Project::default();
    project.sample_rate = source.sample_rate;
    project.validate()?;

    let input_count = usize::from(source.channels);
    let mut input_eq: Vec<GraphicEq31> = (0..input_count)
        .map(|_| GraphicEq31::new(source.sample_rate as f32))
        .collect();
    let mut input_low_cut: Vec<LowCut> = project.inputs[..input_count]
        .iter()
        .map(|input| {
            LowCut::new(
                source.sample_rate as f32,
                input.low_cut.hz,
                input.low_cut.slope,
            )
        })
        .collect();
    let mut bus_eq_l = GraphicEq31::new(source.sample_rate as f32);
    let mut bus_eq_r = GraphicEq31::new(source.sample_rate as f32);
    let delay_samples =
        (project.buses[0].delay_ms * source.sample_rate as f32 / 1000.0).round() as usize;
    let mut delay_l = DelayLine::new(source.sample_rate as usize * 2, delay_samples);
    let mut delay_r = DelayLine::new(source.sample_rate as usize * 2, delay_samples);
    let mut limiter_l = Limiter::new(
        (source.sample_rate / 1000) as usize,
        project.buses[0].limiter.ceiling_dbtp,
    );
    let mut limiter_r = Limiter::new(
        (source.sample_rate / 1000) as usize,
        project.buses[0].limiter.ceiling_dbtp,
    );
    let mut output = Vec::with_capacity((source.samples.len() / input_count) * 2);
    let routes_to_program: Vec<bool> = (0..input_count)
        .map(|input| {
            project
                .routes
                .iter()
                .any(|route| route.on && usize::from(route.input) == input && route.bus == 0)
        })
        .collect();

    for frame in source.samples.chunks_exact(input_count) {
        let mut left = 0.0;
        let mut right = 0.0;
        for (index, sample) in frame.iter().copied().enumerate() {
            let input = &project.inputs[index];
            let mut value = if input.mute { 0.0 } else { sample };
            if input.phase {
                value = -value;
            }
            value = input_low_cut[index].process_sample(value);
            value = input_eq[index].process_sample(value);
            value *= 10.0_f32.powf(input.gain_db / 20.0);
            if routes_to_program[index] {
                left += value * (1.0 - input.pan.clamp(-1.0, 1.0)) * 0.5;
                right += value * (1.0 + input.pan.clamp(-1.0, 1.0)) * 0.5;
            }
        }
        left = bus_eq_l.process_sample(delay_l.process_sample(left));
        right = bus_eq_r.process_sample(delay_r.process_sample(right));
        if project.buses[0].limiter.on {
            left = limiter_l.process_sample(left);
            right = limiter_r.process_sample(right);
        }
        let fader = 10.0_f32.powf(project.buses[0].fader_db / 20.0);
        output.push(left * fader);
        output.push(right * fader);
    }
    Ok(WavBuffer {
        sample_rate: source.sample_rate,
        channels: 2,
        samples: output,
    })
}

fn selftest_dsp() -> anyhow::Result<()> {
    let sample_rate = 48_000.0;
    let mut peaking = Biquad::peaking(sample_rate, 1_000.0, 6.0, 1.0);
    let mut peak = 0.0_f32;
    for index in 0..48_000 {
        let input = (2.0 * std::f32::consts::PI * 1_000.0 * index as f32 / sample_rate).sin();
        peak = peak.max(peaking.process_sample(input).abs());
    }
    anyhow::ensure!(
        (peak - 2.0).abs() <= 0.2,
        "peaking self-test peak was {peak}"
    );

    let mut eq = GraphicEq31::new(sample_rate);
    let mut max_difference = 0.0_f32;
    for index in 0..256 {
        let input = (index as f32 * 0.071).sin();
        max_difference = max_difference.max((eq.process_sample(input) - input).abs());
    }
    anyhow::ensure!(
        max_difference < 1e-6,
        "flat EQ self-test difference was {max_difference}"
    );

    let mut delay = DelayLine::new(1_024, 480);
    let mut delayed_peak = 0;
    for index in 0..1_024 {
        let input = if index == 0 { 1.0 } else { 0.0 };
        if delay.process_sample(input).abs() > 0.5 {
            delayed_peak = index;
        }
    }
    anyhow::ensure!(
        (delayed_peak as i32 - 480).abs() <= 2,
        "delay self-test peak was {delayed_peak}"
    );

    println!(
        "OK: EQ31 {} bands, 1 kHz peaking peak {peak:.3}, flat delta {max_difference:.2e}, delay peak {delayed_peak}",
        EQ31_FREQUENCIES.len()
    );
    Ok(())
}
