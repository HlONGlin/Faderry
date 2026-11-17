<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Parked Issues

### P-001 WASAPI runtime verification requires Windows
- Impact: Windows device enumeration and live capture/playback were not
  exercised in the Linux container.
- Attempts: Parked immediately under the platform rule. The backend compiles
  and the Null/File backends pass the deterministic checks.
- Workaround: Use shared-mode WASAPI on Windows and Null/File for headless
  verification.
- Suggested follow-up: Run the device, channel, route, and stream smoke check
  on the Windows host.

### P-002 GUI and manual Tauri smoke require a display
- Impact: The Linux container can compile the Tauri application and build the
  web UI, but cannot open a desktop window for click verification.
- Attempts: Linux release desktop build completed successfully; no display is
  available for a manual GUI run.
- Workaround: Run `corepack pnpm --dir apps/desktop tauri dev` on Windows.
- Suggested follow-up: Check mixer, matrix, EQ, save/load, tray hide, mini mode,
  and shortcut behavior on the Windows desktop.

### P-003 Windows MSI packaging requires Windows packaging tools
- Impact: Linux produces the Tauri executable with `--no-bundle`; it cannot
  produce the requested Windows MSI.
- Attempts: Linux Tauri release build completed. No Windows WiX/MSI build was
  attempted from the Linux container.
- Workaround: Run `corepack pnpm --dir apps/desktop tauri build` on Windows with
  WiX installed.
- Suggested follow-up: Publish the Windows MSI after a Windows bundle build.

### P-004 PFL monitoring and scene switching are state/UI placeholders
- Impact: PFL state is stored and exposed by the UI, but there is no separate
  monitor bus; the scene shortcut reports that no scenes are available.
- Attempts: The core P0 graph and command paths are complete; no separate
  monitor/scene data model was added beyond the requested v0.9 scope.
- Workaround: Use input solo and project save/load for the current workflow.
- Suggested follow-up: Add a monitor bus and scene snapshots in the P1 work.

### P-005 Meter field is an RMS short-window approximation
- Impact: The IPC field remains named `lufs_s` for schema compatibility, but the
  current calculation is RMS over the meter interval and is not standards
  compliant LUFS-S/LUFS-M metering.
- Attempts: Kept the existing fixed meter frame and changed the UI label to RMS
  so the product does not claim a measurement it does not implement.
- Workaround: Treat the value as a relative short-window RMS indication.
- Suggested follow-up: Implement K-weighting and gating before exposing a LUFS
  label.
