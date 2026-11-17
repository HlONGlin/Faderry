<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Decisions

- Product and command names are `Faderry` and `fad`; the Chinese UI name is
  `推子坊`.
- The engine uses Rust 2024, Tauri 2 hosts a React/TypeScript UI, and audio is
  processed as interleaved `f32` blocks.
- Default engine settings are 48 kHz and 128 frames per block.
- The Windows device backend uses WASAPI shared mode. Linux is a build and
  headless verification host only; it does not receive a live audio backend.
- Linux builds and smoke checks run in the user's `orca-linux` container.
- The local Orca Linux image initially lacked Rust and pnpm. Rust stable
  1.100.0 and pnpm 10.18.1 were installed in its persistent `/root` volume.
- The host environment report supplied with the project records Windows 10 Pro
  19045, Rust 1.99.1, Node 24.14.1, pnpm 10.18.1, and available WASAPI
  endpoints (checked 2026-11-16).
- Tauri build hooks use `corepack pnpm` so the same commands work in the Linux
  container and on a Node installation that does not expose a global pnpm shim.
- The fixed meter schema keeps the `lufs_s` field for compatibility, while the
  UI calls the current RMS short-window approximation RMS until K-weighting and
  gating are implemented.
