// SPDX-License-Identifier: GPL-3.0-or-later
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { isWindowVisible, pollWhileVisible, setNativeWindowVisible } from '../src/polling.ts'

test('polling suspends timers while hidden and resumes without overlapping requests', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const events = new EventTarget()
  globalThis.document = events
  document.hidden = false
  setNativeWindowVisible(true)
  let calls = 0
  let resolveRequest
  const stop = pollWhileVisible(() => {
    calls += 1
    return new Promise(resolve => { resolveRequest = resolve })
  }, 50, true)
  const settle = async () => { resolveRequest(); await Promise.resolve(); await Promise.resolve() }

  assert.equal(calls, 1)
  t.mock.timers.tick(500)
  assert.equal(calls, 1)
  await settle()
  t.mock.timers.tick(50)
  assert.equal(calls, 2)
  setNativeWindowVisible(false)
  assert.equal(isWindowVisible(), false)
  await settle()
  t.mock.timers.tick(5000)
  assert.equal(calls, 2)
  setNativeWindowVisible(true)
  assert.equal(calls, 3)
  await settle()

  document.hidden = true
  document.dispatchEvent(new Event('visibilitychange'))
  t.mock.timers.tick(5000)
  assert.equal(calls, 3)
  document.hidden = false
  document.dispatchEvent(new Event('visibilitychange'))
  assert.equal(calls, 4)
  stop()
  await settle()
  t.mock.timers.tick(5000)
  assert.equal(calls, 4)
  delete globalThis.document
})
