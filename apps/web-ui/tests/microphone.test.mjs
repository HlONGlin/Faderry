// SPDX-License-Identifier: GPL-3.0-or-later
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createMicMonitorProject, createMicSharingProject, isMicSharedWithApps, isSingleMicMonitor, sortVirtualCableOutputs } from '../src/microphone.ts'

globalThis.window = { __TAURI_INTERNALS__: { invoke: async () => undefined } }
const { demoProject } = await import('../src/api.ts')
const devices = {
  backend: 'WASAPI shared',
  inputs: [{ id: 'mic', name: 'Mono mic', channels: 1, isDefault: true, defaultSr: 48000 }],
  outputs: [
    { id: 'phones', name: 'Headphones', channels: 2, isDefault: true, defaultSr: 48000 },
    { id: 'mono', name: 'Mono output', channels: 1, isDefault: false, defaultSr: 48000 },
    { id: 'cable', name: 'CABLE Input (VB-Audio Virtual Cable)', channels: 2, isDefault: false, defaultSr: 48000 },
  ],
}
const selection = { inputDeviceId: 'mic', inputChannel: 0, outputDeviceId: 'phones', outputChannel: 0 }

test('one microphone is heard once, with foreign solo cleared and the old mix intact for undo', () => {
  const original = demoProject()
  original.inputs[0].mute = true
  original.inputs[0].pan = -1
  original.inputs[3].solo = true
  original.inputs[0].eq.bands[10] = -3
  original.buses[0].delayMs = 800
  original.buses[0].faderDb = 6
  original.routes.push({ input: 0, bus: 5, on: true })
  const before = structuredClone(original)
  const next = createMicMonitorProject(original, devices, selection)
  assert.deepEqual(original, before)
  assert.deepEqual(next.routes.filter(route => route.on), [{ input: 0, bus: 0, on: true }])
  assert.equal(next.inputs[0].mute, false)
  assert.equal(next.inputs[0].pan, 0)
  assert.equal(next.inputs.some(input => input.solo), false)
  assert.equal(next.inputs.every(input => input.deviceId === 'mic' && input.channels[0] === 0), true)
  assert.deepEqual(next.inputs.map(input => input.routes), [[0], [], [], [], [], [], [], []])
  assert.deepEqual(next.inputs[0].eq, before.inputs[0].eq)
  assert.equal(next.buses[0].delayMs, 0)
  // The user's headphone level is kept when monitoring (re)starts.
  assert.equal(next.buses[0].faderDb, 6)
  assert.deepEqual(next.buses[0].channels, [0, 1])
  assert.deepEqual(next.buses.slice(1), before.buses.slice(1))
  assert.equal(isSingleMicMonitor(original), false)
  assert.equal(isSingleMicMonitor(next), true)
})
test('mono output stays mono, and a quiet headphone setting is preserved', () => {
  const original = demoProject()
  original.buses[0].faderDb = -12
  const next = createMicMonitorProject(original, devices, { ...selection, outputDeviceId: 'mono' })
  assert.deepEqual(next.buses[0].channels, [0])
  assert.equal(next.buses[0].faderDb, -12)
})

test('sharing sends the processed mic to headphones and a selected virtual cable', () => {
  const original = demoProject()
  const next = createMicMonitorProject(original, devices, { ...selection, virtualOutputDeviceId: 'cable' }, true)
  assert.deepEqual(next.routes.filter(route => route.on), [
    { input: 0, bus: 0, on: true },
    { input: 0, bus: 1, on: true },
  ])
  assert.equal(next.buses[1].deviceId, 'cable')
  assert.deepEqual(next.buses[1].channels, [0, 1])
  assert.deepEqual(next.inputs[0].routes, [0, 1])
  assert.equal(isMicSharedWithApps(next), true)
  assert.equal(isSingleMicMonitor(next), true)
})
test('sharing cannot start without a recognized virtual cable output or second bus', () => {
  const original = demoProject()
  assert.throws(() => createMicMonitorProject(original, devices, selection, true), /virtual audio cable/i)
  assert.throws(() => createMicMonitorProject(original, { ...devices, outputs: devices.outputs.map(device => ({ ...device, name: 'Other output' })) }, { ...selection, virtualOutputDeviceId: 'cable' }, true), /virtual audio cable/i)
  assert.throws(() => createMicMonitorProject({ ...original, buses: original.buses.slice(0, 1) }, devices, { ...selection, virtualOutputDeviceId: 'cable' }, true), /virtual audio cable/i)
})

test('missing devices, invalid channel numbers and incomplete output pairs cannot start monitoring', () => {
  const original = demoProject()
  for (const invalid of [
    { ...selection, inputDeviceId: 'missing' },
    { ...selection, outputDeviceId: 'null-output' },
    { ...selection, inputChannel: 1 },
    { ...selection, inputChannel: -1 },
    { ...selection, inputChannel: 0.5 },
    { ...selection, outputChannel: 1 },
  ]) assert.throws(() => createMicMonitorProject(original, devices, invalid))
  assert.throws(() => createMicMonitorProject(original, { ...devices, inputs: [] }, selection))
})

test('projects with fewer channels use valid route indices and retain microphone gain', () => {
  const original = demoProject()
  original.inputs = original.inputs.slice(0, 2)
  original.buses = original.buses.slice(0, 2)
  original.inputs[0].gainDb = 9
  const next = createMicMonitorProject(original, devices, selection)
  assert.equal(next.routes.length, 4)
  assert.equal(next.routes.every(route => route.input < 2 && route.bus < 2), true)
  assert.equal(next.inputs[0].gainDb, 9)
  assert.equal(isSingleMicMonitor(next), true)
})

test('CABLE Input is preferred over the 16 channel cable, which has no matching microphone', () => {
  const sorted = sortVirtualCableOutputs([
    { name: 'Speakers' },
    { name: 'CABLE In 16ch (VB-Audio Virtual Cable)' },
    { name: 'CABLE Input (VB-Audio Virtual Cable)' },
  ])
  assert.deepEqual(sorted.map(device => device.name), ['CABLE Input (VB-Audio Virtual Cable)', 'CABLE In 16ch (VB-Audio Virtual Cable)'])
})

test('one click connects a fresh project using physical defaults and a matching cable', () => {
  const original = demoProject()
  original.inputs[0].gainDb = 16.7
  const before = structuredClone(original)
  const next = createMicSharingProject(original, devices, {
    inputDeviceId: 'null-input', outputDeviceId: 'null-output', inputChannel: 99, outputChannel: 99,
  }, true)
  assert.equal(next.inputs[0].deviceId, 'mic')
  assert.equal(next.inputs[0].gainDb, 16.7)
  assert.equal(next.inputs[0].mute, false)
  assert.deepEqual(next.inputs[0].channels, [0])
  assert.equal(next.buses[0].deviceId, 'phones')
  assert.equal(next.buses[0].mute, true)
  assert.equal(next.buses[1].deviceId, 'cable')
  assert.equal(next.buses[1].mute, false)
  assert.equal(isMicSharedWithApps(next), true)
  assert.deepEqual(original, before)
})

test('sharing never feeds the virtual microphone or system loopback back into itself', () => {
  const virtualInputs = [
    { id: 'cable-capture', name: 'CABLE Output (VB-Audio Virtual Cable)', channels: 2, isDefault: true, defaultSr: 48000 },
    { id: 'faderry:system-audio-loopback', name: 'System Audio', channels: 2, isDefault: false, defaultSr: 48000 },
  ]
  const available = { ...devices, inputs: [...virtualInputs, { ...devices.inputs[0], isDefault: false }] }
  const chosen = { ...selection, inputDeviceId: 'cable-capture', inputChannel: 1 }
  const next = createMicSharingProject(demoProject(), available, chosen, true)
  assert.equal(next.inputs[0].deviceId, 'mic')
  assert.deepEqual(next.inputs[0].channels, [0])
  assert.throws(() => createMicSharingProject(demoProject(), { ...devices, inputs: virtualInputs }, chosen, true), /physical microphone/i)
})

test('enabling sharing preserves the headphone level and mute choice of an active monitor', () => {
  for (const mute of [false, true]) {
    const monitor = createMicMonitorProject(demoProject(), devices, selection)
    monitor.buses[0].mute = mute
    monitor.buses[0].faderDb = -17
    const next = createMicSharingProject(monitor, devices, selection, true)
    assert.equal(next.buses[0].mute, mute)
    assert.equal(next.buses[0].faderDb, -17)
    assert.equal(next.buses[1].mute, false)
  }
})

test('turning sharing off works without connected devices and keeps headphone monitoring', () => {
  const shared = createMicSharingProject(demoProject(), devices, selection, true)
  const before = structuredClone(shared)
  const next = createMicSharingProject(shared, { backend: 'Null', inputs: [], outputs: [] }, selection, false)
  assert.equal(isMicSharedWithApps(next), false)
  assert.equal(isSingleMicMonitor(next), true)
  assert.deepEqual(next.inputs[0].routes, [0])
  assert.deepEqual(next.buses, shared.buses)
  assert.equal(next.inputs[0].deviceId, shared.inputs[0].deviceId)
  assert.deepEqual(shared, before)
})

test('missing virtual cable fails before changing the current project', () => {
  const original = demoProject()
  const before = structuredClone(original)
  const available = { ...devices, outputs: devices.outputs.filter(device => device.id !== 'cable') }
  assert.throws(() => createMicSharingProject(original, available, selection, true), /VB-CABLE/)
  assert.deepEqual(original, before)
})
