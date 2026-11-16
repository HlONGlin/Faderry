// SPDX-License-Identifier: GPL-3.0-or-later
#![deny(unsafe_op_in_unsafe_fn)]

use std::time::{Duration, Instant};

use faderry_audio_io::{AudioBackend, NullBackend, PlatformBackend};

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
    println!("faderry-engine [--list-devices | --selftest-null | --help]");
}
