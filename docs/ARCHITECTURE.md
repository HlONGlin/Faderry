<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Architecture

Faderry separates its desktop UI from the headless Rust engine. Capture and
playback backends exchange preallocated audio blocks with a processing graph
through lock-free queues. Control commands are applied at block boundaries;
meter frames are published independently of the audio path.

The first delivery targets Windows with WASAPI shared mode through CPAL. Null
and WAV file backends provide deterministic operation without audio hardware.
Other platforms keep the backend interface and report that live device I/O is
unsupported. The WASAPI path is cross-compiled from the Linux container, while
runtime device checks require Windows.
