// SPDX-License-Identifier: GPL-3.0-or-later
export type Eq = { bands: number[] }
export type Input = {
  id: string; name: string; deviceId: string; channels: number[]; gainDb: number; pan: number;
  mute: boolean; solo: boolean; pfl: boolean; phase: boolean; lowCut: { hz: number; slope: number };
  eq: Eq; routes: number[]
}
export type Bus = {
  id: string; name: string; deviceId: string; channels: number[]; delayMs: number; faderDb: number; mute: boolean;
  eq: Eq; limiter: { on: boolean; ceilingDbtp: number }
}
export type Project = {
  schema: number; sampleRate: number; blockFrames: number; inputs: Input[]; buses: Bus[];
  routes: { input: number; bus: number; on: boolean }[]; control: { httpPort: number }
}
export type MeterFrame = {
  seq: number; inputs: { peakDb: number; holdDb: number }[];
  buses: { peakDb: number; holdDb: number; lufsS: number; grDb: number }[];
  xruns: number; cpuPct: number
}
export type DeviceInfo = {
  id: string; name: string; channels: number; isDefault: boolean; defaultSr: number
}
export type DeviceLists = {
  inputs: DeviceInfo[]; outputs: DeviceInfo[]; backend: string
}
export type EngineStatus = {
  running: boolean; backend: string; inputDevice: string; outputDevice: string; error: string | null
}
