<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Architecture

Faderry separates its desktop UI from the headless Rust engine. Capture and
playback backends exchange preallocated audio blocks with a processing graph
through lock-free queues. Control commands are applied at block boundaries;
meter frames are published independently of the audio path.

Scalar controls use a 10 ms linear ramp. EQ, low-cut, delay, and limiter
changes keep two preallocated processing states and crossfade between them, so
the processing loop does not allocate when a control changes. Replacing a
project is handled by the control thread, which retires and restarts the engine
outside the real-time loop.

The first delivery targets Windows with WASAPI shared mode through CPAL. Null
and WAV file backends provide deterministic operation without audio hardware.
Other platforms keep the backend interface and report that live device I/O is
unsupported. The WASAPI path is cross-compiled from the Linux container, while
runtime device checks require Windows.

The current bus meter field named `lufs_s` carries a short-window RMS
approximation for schema compatibility. It is displayed as RMS until a
standards-compliant loudness meter is implemented.
