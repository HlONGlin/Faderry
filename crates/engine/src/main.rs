// SPDX-License-Identifier: GPL-3.0-or-later
#![deny(unsafe_op_in_unsafe_fn)]

use std::time::{Duration, Instant};

use faderry_audio_io::{AudioBackend, NullBackend, PlatformBackend};
use faderry_dsp::{Biquad, DelayLine, EQ31_FREQUENCIES, GraphicEq31};

fn main() {
    if let Err(error) = run() {
        eprintln!("[faderry] {error:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let Some(command) = std::env::args().nth(1) else {
        print_usage();
        return Ok(());
    };
    match command.as_str() {
        "--list-devices" => list_devices(),
        "--selftest-null" => selftest_null(),
        "--selftest-dsp" => selftest_dsp(),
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
    let mut stream = NullBackend.open_capture("null-input", 48_000, 128, &[0, 1], producer)?;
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
    println!("faderry-engine [--list-devices | --selftest-null | --selftest-dsp | --help]");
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
