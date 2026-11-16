<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Parked Issues

### P-001 WASAPI runtime verification requires Windows
- Impact: Windows device enumeration and live capture/playback were not
  exercised in the Linux container; Null and WAV backends remain available.
- Attempts: Parked immediately under the hardware/platform rule in §10.3.
- Workaround: Windows GNU cross-compilation succeeds; use Null/File for
  container smoke checks.
- Suggested follow-up: Run the shared-mode device smoke check on Windows.
