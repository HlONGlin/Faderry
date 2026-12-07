<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry

An open-source Windows mixer for boosting a microphone, monitoring it in headphones, and sharing the processed signal with other apps. Built with Rust, Tauri 2, React, and TypeScript.

[Download](https://github.com/HlONGlin/Faderry/releases/latest) · [简体中文](README.md) · [Build guide](docs/BUILDING.md) · [Report an issue](https://github.com/HlONGlin/Faderry/issues)

## Features

- Microphone workspace with −24 to +30 dB input gain and independent headphone mute.
- Processed microphone sharing through externally installed VB-CABLE. Sharing sets the Windows default recording and communications device; disabling sharing or quitting normally restores the previous microphone.
- Eight inputs, eight buses, an 8×8 route matrix, pan, mute, solo, phase, low-cut, 31-band EQ, bus delay, and limiting.
- Driver-free system capture via WASAPI process loopback on Windows build 20348+. Original playback continues alongside the processed copy.
- Default-project autosave approximately every two seconds, tray, mini mode, single-instance activation, login startup, asynchronous device discovery, and audio recovery attempts.
- Local HTTP control at `127.0.0.1:8737`, the `fad` CLI, Chinese/English, and light/dark themes.

## Screenshots

Captured from the actual v0.1.0 frontend with built-in demo devices and simulated meters; no live audio devices are connected. The screenshots use the Chinese UI. Click an image to view it at full resolution.

### Microphone workspace · Dark theme

Device selection, microphone gain, headphone volume, and sharing controls in one workspace.

![Faderry microphone workspace in dark mode, showing device selection, gain, headphone mute, and sharing controls](docs/screenshots/microphone-dark.png)

### Advanced mixer · Eight inputs and eight buses

Input and bus meters, faders, and the selected channel's inspector.

![Faderry advanced mixer in dark mode with eight inputs, eight output buses, and the channel inspector](docs/screenshots/mixer-dark.png)

### 31-band graphic EQ · Light theme

Per-channel EQ with channel parameters and routing controls in the inspector.

![Faderry 31-band graphic equalizer in light mode with channel parameters on the right](docs/screenshots/equalizer-light.png)

## Get started

Download the Windows x64 installer or portable ZIP from [Releases](https://github.com/HlONGlin/Faderry/releases). Extract the portable version and run `Faderry.exe`. Microsoft Edge WebView2 Runtime is required.

Select a real microphone and headphones, choose channels, and apply to start monitoring. Raise gain gradually. To share audio, install VB-CABLE using the app instructions, then enable "Use the boosted mic everywhere". Faderry selects available devices, connects the virtual cable, and sets the Windows default microphone in one step. Turning the switch off restores the previous microphone. Apps pinned to another device need to select "Default" or `CABLE Output`.

Closing the window hides the app in the tray; choose `Quit` to exit. Autosave writes `%APPDATA%\Faderry\project.json`. Save As creates a separate `.fad` copy that autosave does not update.

## Build

On Windows, install current stable Rust (MSVC), Visual Studio C++ Build Tools and Windows SDK, Node.js 22.18+ or 24 LTS, and pnpm/Corepack.

```powershell
git clone https://github.com/HlONGlin/Faderry.git
cd Faderry
corepack pnpm install --frozen-lockfile
corepack pnpm --dir apps/desktop tauri dev
# Windows installer:
corepack pnpm --dir apps/desktop tauri build --bundles nsis
```

See the [build guide](docs/BUILDING.md), [contribution guide](CONTRIBUTING.md), and [changelog](CHANGELOG.md). Current release: v0.2.0.

## Limitations and license

Live I/O targets Windows WASAPI shared mode. Other platforms provide Null/WAV operation for development and tests. All inputs share one capture device. VB-CABLE is third-party software with its own license and is not bundled. Independent PFL monitoring and scenes are unfinished. RMS metering is not standard LUFS. See [known limitations](PARKED.md).

The application, desktop, frontend, engine, and audio I/O are [GPL-3.0-or-later](LICENSE). Reusable `dsp`, `graph`, `ipc`, and `control` crates are [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE). Dependencies retain their licenses.
