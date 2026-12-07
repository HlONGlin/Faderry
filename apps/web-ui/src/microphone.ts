// SPDX-License-Identifier: GPL-3.0-or-later
import type { DeviceInfo, DeviceLists, Project } from './types'

export const MIC_GAIN_MIN_DB = -24
export const MIC_GAIN_MAX_DB = 30

export type MicSelection = {
  inputDeviceId: string
  inputChannel: number
  outputDeviceId: string
  outputChannel: number
  virtualOutputDeviceId?: string
}

export function isVirtualCableOutput(name: string): boolean {
  return /cable.*input|virtual.*cable|voicemeeter.*input/i.test(name)
}

/**
 * Virtual cable playback endpoints, best match first. "CABLE Input" pairs with the
 * "CABLE Output" microphone; extras such as "CABLE In 16ch" have no matching mic.
 */
export function sortVirtualCableOutputs<T extends { name: string }>(outputs: T[]): T[] {
  const rank = (name: string) => /^cable input\b/i.test(name) ? 0 : /cable.*input/i.test(name) ? 1 : 2
  return outputs
    .filter(device => isVirtualCableOutput(device.name))
    .sort((a, b) => rank(a.name) - rank(b.name))
}

export function isSingleMicMonitor(project: Project): boolean {
  return project.routes.some(route => route.input === 0 && route.bus === 0 && route.on)
    && !project.routes.some(route => route.on && (route.input !== 0 || (route.bus !== 0 && route.bus !== 1)))
    && !project.inputs.some((input, index) => index > 0 && input.solo)
}

export function isMicSharedWithApps(project: Project): boolean {
  return project.routes.some(route => route.input === 0 && route.bus === 1 && route.on)
}

export function isPhysicalMicrophone(device: DeviceInfo): boolean {
  return device.id !== 'null-input' && device.id !== 'faderry:system-audio-loopback'
    && device.channels > 0 && !/cable.*output|voicemeeter/i.test(device.name)
}

/** Connect sharing in one step, or remove its send without changing the local monitor. */
export function createMicSharingProject(project: Project, devices: DeviceLists, selection: MicSelection, enabled: boolean): Project {
  if (!enabled) {
    const routes = project.routes.map(route => route.input === 0 && route.bus === 1 ? { ...route, on: false } : route)
    return {
      ...project, routes,
      inputs: project.inputs.map((input, index) => ({
        ...input, routes: routes.filter(route => route.on && route.input === index).map(route => route.bus),
      })),
    }
  }

  const microphones = devices.inputs.filter(isPhysicalMicrophone)
  const outputs = devices.outputs.filter(device => device.id !== 'null-output' && device.channels > 0 && !isVirtualCableOutput(device.name))
  const microphone = microphones.find(device => device.id === selection.inputDeviceId)
    ?? microphones.find(device => device.id === project.inputs[0]?.deviceId)
    ?? microphones.find(device => device.isDefault) ?? microphones[0]
  const output = outputs.find(device => device.id === selection.outputDeviceId)
    ?? outputs.find(device => device.id === project.buses[0]?.deviceId)
    ?? outputs.find(device => device.isDefault) ?? outputs[0]
  const cables = sortVirtualCableOutputs(devices.outputs).filter(device => device.channels >= 2)
  const cable = cables.find(device => device.id === selection.virtualOutputDeviceId)
    ?? cables.find(device => device.id === project.buses[1]?.deviceId) ?? cables[0]
  if (!microphone) throw new Error('No physical microphone is available. Connect a microphone and refresh devices.')
  if (!output) throw new Error('No headphone or speaker output is available. Connect an output and refresh devices.')
  if (!cable) throw new Error('Install VB-CABLE and refresh devices before enabling microphone sharing.')
  const validChannel = (channel: number, count: number) => Number.isInteger(channel) && channel >= 0 && channel < count
  const inputChannel = microphone.id === selection.inputDeviceId && validChannel(selection.inputChannel, microphone.channels)
    ? selection.inputChannel : 0
  const outputChannel = output.id === selection.outputDeviceId && validChannel(selection.outputChannel, Math.max(1, output.channels - 1))
    ? selection.outputChannel : 0
  const next = createMicMonitorProject(project, devices, {
    inputDeviceId: microphone.id, inputChannel, outputDeviceId: output.id, outputChannel, virtualOutputDeviceId: cable.id,
  }, true)
  // Enabling app sharing must not unexpectedly start playing the microphone through speakers.
  next.buses[0].mute = project.buses[0].mute || !isSingleMicMonitor(project)
  return next
}

export function createMicMonitorProject(project: Project, devices: DeviceLists, selection: MicSelection, shareWithApps = false): Project {
  const input = devices.inputs.find(device => device.id === selection.inputDeviceId && device.id !== 'null-input')
  const output = devices.outputs.find(device => device.id === selection.outputDeviceId && device.id !== 'null-output')
  if (!input || !output || !project.inputs[0] || !project.buses[0]) throw new Error('Select a microphone and headphone output first')
  if (!Number.isInteger(selection.inputChannel) || selection.inputChannel < 0 || selection.inputChannel >= input.channels) {
    throw new Error('Microphone channel is out of range')
  }
  const outputCount = output.channels > 1 ? 2 : 1
  if (!Number.isInteger(selection.outputChannel) || selection.outputChannel < 0 || selection.outputChannel + outputCount > output.channels) {
    throw new Error('Headphone channels are out of range')
  }
  const virtualOutput = shareWithApps
    ? devices.outputs.find(device => device.id === selection.virtualOutputDeviceId && isVirtualCableOutput(device.name))
    : undefined
  if (shareWithApps && (!virtualOutput || project.buses.length < 2)) {
    throw new Error('Install a virtual audio cable and select its playback endpoint first')
  }
  const routes = project.inputs.flatMap((_, inputIndex) => project.buses.map((_, busIndex) => ({
    input: inputIndex, bus: busIndex, on: inputIndex === 0 && (busIndex === 0 || (shareWithApps && busIndex === 1)),
  })))
  return {
    ...project,
    inputs: project.inputs.map((item, index) => ({
      ...item,
      deviceId: input.id,
      channels: [index === 0 ? selection.inputChannel : index % input.channels],
      mute: index === 0 ? false : item.mute,
      solo: false,
      pan: index === 0 ? 0 : item.pan,
      routes: index === 0 ? (shareWithApps ? [0, 1] : [0]) : [],
    })),
    buses: project.buses.map((bus, index) => index === 0 ? {
      ...bus,
      deviceId: output.id,
      channels: Array.from({ length: outputCount }, (_, channel) => selection.outputChannel + channel),
      delayMs: 0,
    } : index === 1 && virtualOutput ? {
      ...bus,
      deviceId: virtualOutput.id,
      channels: [0, 1],
      delayMs: 0,
      mute: false,
    } : bus),
    routes,
  }
}
