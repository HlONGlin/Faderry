<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry Delivery Report

## Build and start

- Root release build: passed in `orca-linux` with `cargo build --release`.
- Web UI build: passed with `tsc -b && vite build`.
- Tauri Linux release build: passed with `tauri build --no-bundle`; the binary
  was written to `/root/faderry-tauri-target/release/faderry-desktop` inside the
  container.
- Windows MSI: not produced in Linux; see P-003 in `PARKED.md`.

The final Rust build ended with:

```text
Compiling faderry-engine v0.1.0 (/workspace/crates/engine)
Finished `release` profile [optimized] target(s) in 3.17s
```

The final Tauri build ended with:

```text
Finished `release` profile [optimized] target(s) in 1m 06s
Built application at: /root/faderry-tauri-target/release/faderry-desktop
```

## P0 feature status

1. Device I/O: implemented. Windows WASAPI shared mode is present; Null and
   WAV backends provide Linux/headless operation. Runtime WASAPI verification is
   P-001.
2. Inputs 1-8: implemented, including gain, pan, mute, solo, PFL state, phase,
   low-cut, 31-band EQ, and route state.
3. Buses 1-8: implemented, including output device/channel selection, EQ,
   delay, limiter, and fader. Unselected buses do not create physical output
   streams.
4. Metering: peak, hold, CPU, and XRUN fields are implemented. The short-window
   meter is RMS approximation and is labelled accordingly; see P-005.
5. Routing matrix: implemented as an 8x8 UI and engine route table.
6. Project files: implemented with schema-1 JSON, save, save-as, load, startup
   load, undo, and project replacement outside the audio thread.
7. Tray and modes: implemented with tray hide/show, mini mode, and auto-start
   settings. GUI verification is P-002.
8. Control: implemented on `127.0.0.1:8737` with state, meters, mute, fader,
   route, bus delay/fader, and project save/load endpoints. The `fad` CLI covers
   the same common commands.
9. UI: implemented with dark/light themes, mixer, matrix, EQ, inspector, route
   controls, keyboard command palette, undo, and bilingual labels. Manual GUI
   verification is P-002.

## Verification commands

```text
orca-linux bash -lc "cargo fmt --all -- --check"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo build --release"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --list-devices"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-dsp"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-null"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-graph --in '交付包/assets/test.wav' --out /tmp/faderry-out.wav"
orca-linux bash -lc "corepack pnpm --config.minimum-release-age=0 --config.verify-deps-before-run=false --dir apps/web-ui build"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-tauri-target corepack pnpm --config.minimum-release-age=0 --config.verify-deps-before-run=false --dir apps/desktop tauri build --no-bundle"
```

Observed self-check values: DSP peak `1.995`, flat EQ delta `0`, delay peak
`480`; Null runtime about `2.003 s`; graph output `48000 Hz`, stereo,
`96000` frames, input peak `0.501`, output peak `0.578`.

## Parked items and next work

Open items are P-001 through P-005 in `PARKED.md`. The next three useful steps
are a Windows WASAPI and GUI smoke run, a Windows MSI bundle build, and a P1
monitor-bus/scene implementation followed by compliant LUFS metering.
