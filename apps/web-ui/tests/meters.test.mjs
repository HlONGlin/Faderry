// SPDX-License-Identifier: GPL-3.0-or-later
import assert from 'node:assert/strict'
import { test } from 'node:test'

let payload
globalThis.window = {
  __TAURI_INTERNALS__: {
    invoke: async command => {
      assert.equal(command, 'get_meters')
      return payload
    },
  },
}
const { getMeters } = await import('../src/api.ts')

test('Rust meter JSON renders finite CPU, peak, RMS and reduction values', async () => {
  payload = {
    seq: 42, xruns: 3, cpu_pct: 12.5,
    inputs: Array.from({ length: 8 }, (_, i) => ({ peak_db: -i, hold_db: -i / 2 })),
    buses: Array.from({ length: 8 }, (_, i) => ({ peak_db: -i, hold_db: 0, lufs_s: -18, gr_db: -2 })),
  }
  const frame = await getMeters()
  assert.equal(frame.seq, 42)
  assert.equal(frame.xruns, 3)
  assert.equal(frame.cpuPct.toFixed(1), '12.5')
  assert.equal(frame.inputs.length, 8)
  assert.equal(frame.buses.length, 8)
  assert.deepEqual(frame.inputs[7], { peakDb: -7, holdDb: -3.5 })
  assert.deepEqual(frame.buses[0], { peakDb: -0, holdDb: 0, lufsS: -18, grDb: -2 })
  for (const meter of [...frame.inputs, ...frame.buses]) {
    for (const value of Object.values(meter)) assert.equal(typeof value.toFixed(1), 'string')
  }
})

test('camelCase meter JSON keeps zero values', async () => {
  payload = {
    seq: 1, xruns: 0, cpuPct: 0,
    inputs: [{ peakDb: 0, holdDb: 0 }],
    buses: [{ peakDb: 0, holdDb: 0, lufsS: 0, grDb: 0 }],
  }
  assert.deepEqual(await getMeters(), payload)
})

test('missing meter values use silence and zero CPU defaults', async () => {
  payload = { seq: 1, xruns: 0, inputs: [{}], buses: [{}] }
  assert.deepEqual(await getMeters(), {
    seq: 1, xruns: 0, cpuPct: 0,
    inputs: [{ peakDb: -120, holdDb: -120 }],
    buses: [{ peakDb: -120, holdDb: -120, lufsS: -120, grDb: 0 }],
  })
})

test('an uninitialized Rust meter frame is silence rather than full scale clipping', async () => {
  payload = { seq: 0, xruns: 0, cpu_pct: 0,
    inputs: [{ peak_db: 0, hold_db: 0 }],
    buses: [{ peak_db: 0, hold_db: 0, lufs_s: 0, gr_db: 0 }],
  }
  const frame = await getMeters()
  assert.deepEqual(frame.inputs[0], { peakDb: -120, holdDb: -120 })
  assert.deepEqual(frame.buses[0], { peakDb: -120, holdDb: -120, lufsS: -120, grDb: 0 })
})
