<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# ADR 0001: Separate the Engine from the Desktop UI

Status: accepted

The audio engine runs as a headless Rust process, separate from the Tauri UI.
This keeps UI work outside the real-time processing path and allows the graph
to run with null or file backends. Commands use bounded queues and meters use
a fixed-layout shared-memory frame. Live device support is Windows-first.
