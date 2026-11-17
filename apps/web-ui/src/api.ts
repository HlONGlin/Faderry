// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from '@tauri-apps/api/core'
import type { DeviceLists, EngineStatus, MeterFrame, Project } from './types'

export const isTauri = '__TAURI_INTERNALS__' in window

export async function getProject(): Promise<Project> {
  return isTauri ? invoke<Project>('get_project') : demoProject()
}

export async function getMeters(): Promise<MeterFrame> {
  return isTauri ? invoke<MeterFrame>('get_meters') : demoMeters()
}

export async function getDevices(): Promise<DeviceLists> {
  return isTauri ? invoke<DeviceLists>('get_audio_devices') : demoDevices()
}

export async function getEngineStatus(): Promise<EngineStatus> {
  return isTauri
    ? invoke<EngineStatus>('get_engine_status')
    : { running: false, backend: 'Demo', inputDevice: 'Demo input', outputDevice: 'Demo output', error: null }
}

export async function getAutoStart(): Promise<boolean> {
  return isTauri ? invoke<boolean>('get_auto_start') : false
}

export async function setValue(command: string, args: Record<string, unknown>): Promise<void> {
  if (isTauri) await invoke(command, args)
}

export async function setInputDevice(deviceId: string): Promise<Project | undefined> {
  return isTauri ? invoke<Project>('set_input_device', { deviceId }) : undefined
}

export async function setInputChannel(input: number, channel: number): Promise<Project | undefined> {
  return isTauri ? invoke<Project>('set_input_channel', { input, channel }) : undefined
}

export async function setBusDevice(bus: number, deviceId: string): Promise<Project | undefined> {
  return isTauri ? invoke<Project>('set_bus_device', { bus, deviceId }) : undefined
}

export async function setBusChannel(bus: number, channel: number): Promise<Project | undefined> {
  return isTauri ? invoke<Project>('set_bus_channel', { bus, channel }) : undefined
}

export async function renameChannel(kind: 'input' | 'bus', index: number, name: string): Promise<void> {
  if (isTauri) await invoke(kind === 'input' ? 'rename_input' : 'rename_bus', { [kind]: index, name })
}

export async function restoreProject(project: Project): Promise<void> {
  if (isTauri) await invoke('restore_project', { project })
}

export async function saveProject(): Promise<string> {
  return isTauri ? invoke<string>('save_project') : 'Demo project'
}

export async function saveProjectAs(path: string): Promise<string> {
  return isTauri ? invoke<string>('save_project_as', { path }) : path
}

export async function loadProject(): Promise<Project> {
  return isTauri ? invoke<Project>('load_project') : demoProject()
}

export async function loadProjectFrom(path: string): Promise<Project> {
  return isTauri ? invoke<Project>('load_project_from', { path }) : demoProject()
}

export async function setAutoStart(on: boolean): Promise<void> {
  if (isTauri) await invoke('set_auto_start', { on })
}

export async function setMiniMode(on: boolean): Promise<void> {
  if (isTauri) await invoke('set_mini_mode', { on })
}

export function demoProject(): Project {
  const eq = () => ({ bands: Array.from({ length: 31 }, () => 0) })
  return {
    schema: 1, sampleRate: 48000, blockFrames: 128,
    inputs: Array.from({ length: 8 }, (_, i) => ({
      id: `input${i + 1}`, name: ['Mic', 'Desktop', 'Game', 'Music', 'Voice', 'Chat', 'Aux 1', 'Aux 2'][i],
      deviceId: 'demo-input', channels: [i], gainDb: 0, pan: 0, mute: false, solo: false, pfl: false,
      phase: false, lowCut: { hz: 90, slope: 24 }, eq: eq(), routes: [0],
    })),
    buses: Array.from({ length: 8 }, (_, i) => ({
      id: `bus${i + 1}`, name: i === 0 ? 'Program' : `Bus ${i + 1}`, deviceId: 'demo-output', channels: [0, 1],
      delayMs: 0, faderDb: 0, eq: eq(), limiter: { on: true, ceilingDbtp: -1 },
    })),
    routes: Array.from({ length: 8 }, (_, i) => ({ input: i, bus: 0, on: true })), control: { httpPort: 8737 },
  }
}

function demoDevices(): DeviceLists {
  return {
    inputs: [{ id: 'demo-input', name: 'Demo input', channels: 8, isDefault: true, defaultSr: 48000 }],
    outputs: [{ id: 'demo-output', name: 'Demo output', channels: 2, isDefault: true, defaultSr: 48000 }],
    backend: 'Demo',
  }
}

function demoMeters(): MeterFrame {
  const t = performance.now() / 1000
  return {
    seq: Math.floor(t * 60), inputs: Array.from({ length: 8 }, (_, i) => ({
      peakDb: -18 + Math.sin(t * 2 + i) * 8, holdDb: -14,
    })), buses: Array.from({ length: 8 }, (_, i) => ({
      peakDb: i === 0 ? -10 + Math.sin(t * 1.7) * 5 : -60, holdDb: -8, lufsS: -18, grDb: -1,
    })), xruns: 0, cpuPct: 3.4,
  }
}
