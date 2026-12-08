// SPDX-License-Identifier: GPL-3.0-or-later
import type { Bus, DeviceInfo, DeviceLists, EngineStatus, Input, Project } from './types'
import type { MicrophoneSharingStatus, SystemAudioStatus } from './api'

function sameArray<T>(left: readonly T[], right: readonly T[], equal: (a: T, b: T) => boolean = Object.is): boolean {
  return left === right || (left.length === right.length && left.every((value, index) => equal(value, right[index])))
}

function sameInput(a: Input, b: Input): boolean {
  return a === b || (a.id === b.id && a.name === b.name && a.deviceId === b.deviceId
    && a.gainDb === b.gainDb && a.pan === b.pan && a.mute === b.mute && a.solo === b.solo
    && a.pfl === b.pfl && a.phase === b.phase && a.lowCut.hz === b.lowCut.hz
    && a.lowCut.slope === b.lowCut.slope && sameArray(a.channels, b.channels)
    && sameArray(a.eq.bands, b.eq.bands) && sameArray(a.routes, b.routes))
}

function sameBus(a: Bus, b: Bus): boolean {
  return a === b || (a.id === b.id && a.name === b.name && a.deviceId === b.deviceId
    && a.delayMs === b.delayMs && a.faderDb === b.faderDb && a.mute === b.mute
    && a.limiter.on === b.limiter.on && a.limiter.ceilingDbtp === b.limiter.ceilingDbtp
    && sameArray(a.channels, b.channels) && sameArray(a.eq.bands, b.eq.bands))
}

export function sameProject(a: Project, b: Project): boolean {
  return a === b || (a.schema === b.schema && a.sampleRate === b.sampleRate && a.blockFrames === b.blockFrames
    && a.control.httpPort === b.control.httpPort && sameArray(a.inputs, b.inputs, sameInput)
    && sameArray(a.buses, b.buses, sameBus)
    && sameArray(a.routes, b.routes, (x, y) => x.input === y.input && x.bus === y.bus && x.on === y.on))
}

function sameDevice(a: DeviceInfo, b: DeviceInfo): boolean {
  return a === b || (a.id === b.id && a.name === b.name && a.channels === b.channels
    && a.isDefault === b.isDefault && a.defaultSr === b.defaultSr)
}

export function sameDeviceLists(a: DeviceLists, b: DeviceLists): boolean {
  return a === b || (a.backend === b.backend && sameArray(a.inputs, b.inputs, sameDevice) && sameArray(a.outputs, b.outputs, sameDevice))
}

export function sameEngineStatus(a: EngineStatus, b: EngineStatus): boolean {
  return a.running === b.running && a.backend === b.backend && a.inputDevice === b.inputDevice
    && a.outputDevice === b.outputDevice && a.error === b.error
}

export function sameSystemAudioStatus(a: SystemAudioStatus, b: SystemAudioStatus): boolean {
  return a.available === b.available && a.active === b.active && a.autoStart === b.autoStart
    && a.sourceName === b.sourceName && a.outputName === b.outputName
}

export function sameMicrophoneSharingStatus(a: MicrophoneSharingStatus, b: MicrophoneSharingStatus): boolean {
  return a.available === b.available && a.active === b.active && a.autoStart === b.autoStart
    && a.cableName === b.cableName && a.defaultInputName === b.defaultInputName
}
