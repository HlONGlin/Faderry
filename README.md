<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry

Faderry (推子坊) is an open-source, Windows-first audio mixer and routing
application. This repository is being built in small, compilable milestones.

## Current status

The workspace is in place. B1 provides a backend interface, clocked Null I/O,
WAV file I/O, and a Windows WASAPI shared-mode backend built on CPAL 0.18.2.
DSP, routing, control APIs, and the desktop interface are still under
implementation. Linux builds run in the `orca-linux` container; it does not
provide live WASAPI devices.

## Build

```sh
cargo build --release -p faderry-engine
cargo run --release -p faderry-engine -- --selftest-null
```

Use `orca-linux` on the host to run Linux builds from the repository root.

## License

The engine and audio I/O are GPL-3.0-or-later. The reusable DSP, IPC, graph,
and control crates are dual-licensed under MIT OR Apache-2.0. See the license
files and crate manifests.
