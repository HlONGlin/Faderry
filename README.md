<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry

中文用户教程：[Markdown](docs/Faderry_用户使用教程.md) · [离线阅读及打印版 HTML](docs/Faderry_用户使用教程.html)。HTML 文件可下载后双击打开。

Faderry is a Windows-first, open-source real-time audio mixer and routing
desktop application. The engine is Rust, the desktop shell is Tauri 2, and the
workbench UI is React and TypeScript.

The current delivery includes:

- WASAPI shared-mode device enumeration and streaming on Windows, plus Null and
  WAV backends for deterministic headless operation.
- Eight input strips, eight buses, gain/pan/mute/solo/PFL/phase, low-cut, 31-band
  EQ, route matrix, bus delay, limiter, fader, peak/hold meters, and RMS short
  window approximation.
- Tauri commands, HTTP control on `127.0.0.1:8737`, the `fad` CLI, tray hiding,
  global mute/master shortcuts, project save/load, auto-start, and mini mode.
- Ten millisecond parameter ramps and preallocated dual-state crossfades for
  filters, delay, and limiter changes.

Linux builds run in the `orca-linux` container. Linux has no live WASAPI
devices and no GUI display in that container; those limits are recorded in
[`PARKED.md`](PARKED.md).

Build the Rust workspace:

```sh
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo build --release"
```

Run the required self-checks:

```sh
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-dsp"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-null"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-graph --in '交付包/assets/test.wav' --out /tmp/faderry-out.wav"
```

Build the web UI and Linux desktop binary:

```sh
orca-linux bash -lc "corepack pnpm --config.minimum-release-age=0 --config.verify-deps-before-run=false --dir apps/web-ui build"
orca-linux bash -lc "CARGO_TARGET_DIR=/root/faderry-tauri-target corepack pnpm --config.minimum-release-age=0 --config.verify-deps-before-run=false --dir apps/desktop tauri build --no-bundle"
```

On Windows, use `corepack pnpm --dir apps/desktop tauri dev` for the desktop
smoke run and `corepack pnpm --dir apps/desktop tauri build` for the Windows
bundle. MSI generation requires a Windows packaging toolchain; Linux cannot
produce a Windows MSI.

The engine and audio I/O are GPL-3.0-or-later. The reusable DSP, graph, IPC,
and control crates are dual-licensed under MIT OR Apache-2.0.
