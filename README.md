<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry

Faderry (推子坊) is an open-source, Windows-first audio mixer and routing
application. This repository is being built in small, compilable milestones.

## Current status

The workspace and crate skeleton are in place. Audio devices, DSP, routing,
control APIs, and the desktop interface are still under implementation. The
Linux container is used for repeatable builds and headless smoke checks; the
WASAPI backend and Windows installer require Windows validation.

## Build

```sh
cargo build --release -p faderry-engine
```

Use `orca-linux` on the host to run Linux builds from the repository root.

## License

The engine and audio I/O are GPL-3.0-or-later. The reusable DSP, IPC, graph,
and control crates are dual-licensed under MIT OR Apache-2.0. See the license
files and crate manifests.
