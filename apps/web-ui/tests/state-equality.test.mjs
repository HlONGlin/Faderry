// SPDX-License-Identifier: GPL-3.0-or-later
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { sameProject, sameDeviceLists } from '../src/state-equality.ts'

globalThis.window = {}
const { getProject } = await import('../src/api.ts')

test('project comparison detects every serialized setting and retains equal snapshots', async () => {
  const original = await getProject()
  assert.equal(sameProject(original, structuredClone(original)), true)
  const visit = (value, path = []) => {
    if (value && typeof value === 'object') {
      for (const [key, child] of Object.entries(value)) visit(child, [...path, key])
      return
    }
    const changed = structuredClone(original)
    let container = changed
    for (const key of path.slice(0, -1)) container = container[key]
    container[path.at(-1)] = typeof value === 'number' ? value + 1 : typeof value === 'boolean' ? !value : value + '!'
    assert.equal(sameProject(original, changed), false, path.join('.'))
  }
  visit(original)
  const fewerChannels = structuredClone(original)
  fewerChannels.inputs.pop()
  assert.equal(sameProject(original, fewerChannels), false)
})

test('device comparison detects default changes, format changes and removals', () => {
  const device = { id: 'mic', name: 'Microphone', channels: 2, isDefault: true, defaultSr: 48000 }
  const original = { inputs: [device], outputs: [device], backend: 'WASAPI shared' }
  assert.equal(sameDeviceLists(original, structuredClone(original)), true)
  for (const patch of [{ isDefault: false }, { defaultSr: 96000 }, { channels: 1 }, { name: 'Renamed' }, { id: 'new-device' }]) {
    assert.equal(sameDeviceLists(original, { ...original, inputs: [{ ...device, ...patch }] }), false)
  }
  assert.equal(sameDeviceLists(original, { ...original, outputs: [] }), false)
})
