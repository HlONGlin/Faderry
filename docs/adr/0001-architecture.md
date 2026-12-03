<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# ADR 0001: Separate the Engine from the Desktop UI

Status: accepted

The audio engine is a Rust library independent of the UI. Tauri hosts it in
its own process; a separate headless executable supports development and
self-checks. UI work stays outside the real-time audio loop, and the graph
can run with Null or WAV backends. Shared control and meter types live in the
IPC crate. Live device support is Windows-first.
