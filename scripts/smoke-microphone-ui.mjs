// SPDX-License-Identifier: GPL-3.0-or-later
// Run inside orca-linux with a cached headless Chromium. No npm browser dependency is needed.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import { resolve, extname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const dist = resolve(process.argv[2] ?? resolve(root, 'apps/web-ui/dist'))
const artifacts = resolve(root, 'target/microphone-ui-smoke')
const chromium = process.env.FADERRY_TEST_CHROMIUM ?? '/root/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome'
const server = createServer(async (request, response) => {
  const path = resolve(dist, '.' + decodeURIComponent(new URL(request.url, 'http://localhost').pathname))
  if (path !== dist && !path.startsWith(dist + '/')) { response.writeHead(403).end(); return }
  const target = path === dist || path.endsWith('/') ? resolve(dist, 'index.html') : path
  try {
    const data = await readFile(target)
    response.setHeader('Content-Type', { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' }[extname(target)] ?? 'application/octet-stream')
    response.end(data)
  } catch { response.writeHead(404).end() }
})
await new Promise(done => server.listen(0, '127.0.0.1', done))
const url = 'http://127.0.0.1:' + server.address().port + '/'
const browser = spawn(chromium, ['--headless', '--no-sandbox', '--disable-dev-shm-usage', '--remote-debugging-port=0', '--user-data-dir=/tmp/faderry-mic-smoke-' + process.pid, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
let socket
const runtimeErrors = []
try {
  const browserUrl = await new Promise((done, reject) => {
    let output = ''
    const timeout = setTimeout(() => reject(new Error('Chromium did not start')), 15000)
    browser.once('error', reject)
    browser.once('exit', (code, signal) => { clearTimeout(timeout); reject(new Error('Chromium exited before connecting: ' + code + ' / ' + signal + '\n' + output)) })
    browser.stderr.on('data', chunk => {
      output += chunk.toString()
      const match = output.match(/DevTools listening on (ws:\/\/[^\s]+)/)
      if (match) { clearTimeout(timeout); done(match[1]) }
    })
  })
  socket = new WebSocket(browserUrl)
  await new Promise((done, reject) => { socket.addEventListener('open', done, { once: true }); socket.addEventListener('error', reject, { once: true }) })
  let nextId = 0
  const pending = new Map()
  socket.addEventListener('message', event => {
    const data = JSON.parse(event.data)
    if (data.method === 'Runtime.exceptionThrown') runtimeErrors.push(data.params.exceptionDetails)
    if (data.id) {
      const result = pending.get(data.id)
      if (!result) return
      pending.delete(data.id)
      clearTimeout(result.timeout)
      if (data.error) result.reject(new Error(JSON.stringify(data.error)))
      else result.done(data.result)
    }
  })
  const send = (method, params = {}, sessionId) => new Promise((done, reject) => {
    const id = ++nextId
    const timeout = setTimeout(() => { pending.delete(id); reject(new Error('CDP timeout: ' + method)) }, 10000)
    pending.set(id, { done, reject, timeout })
    socket.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }))
  })
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  const command = (method, params) => send(method, params, sessionId)
  const evaluate = async expression => {
    const result = await command('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })
    if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails))
    return result.result.value
  }
  const waitFor = async expression => {
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await evaluate(expression)) return
      await new Promise(done => setTimeout(done, 50))
    }
    throw new Error('UI did not reach expected state: ' + expression)
  }
  await command('Page.enable')
  await command('Runtime.enable')
  await command('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false })
  await command('Page.addScriptToEvaluateOnNewDocument', { source: fixture.toString() + ';fixture();' })
  await command('Page.navigate', { url: url + '?slow-startup=1' })
  await waitFor("Boolean(document.querySelector('.microphone-workspace')) && window.__startupPending >= 3")
  assert.equal(await evaluate("Boolean(document.querySelector('.boot'))"), false)
  await evaluate("document.querySelector('.settings-anchor > button').click()")
  await waitFor("Boolean(document.querySelector('.settings-menu'))")
  assert.equal(await evaluate('window.__startupPending >= 3'), true)
  await evaluate('window.__releaseStartup()')
  await waitFor("window.__startupPending === 0 && document.querySelector('select[aria-label=\"麦克风设备\"] option[value=mic]')")
  await command('Page.navigate', { url })
  await waitFor("Boolean(document.querySelector('.microphone-workspace'))")
  assert.equal(await evaluate("document.querySelectorAll('.channel-strip').length"), 0)
  assert.equal(await evaluate("document.querySelector('select[aria-label=\"麦克风设备\"]').value"), '')
  assert.equal(await evaluate("document.querySelector('.microphone-monitor-button').disabled"), true)
  await evaluate("document.querySelector('.microphone-quick-actions button:nth-child(2)').click()")
  await waitFor('window.__project.inputs[0].gainDb === 3')
  await evaluate("document.querySelector('select[aria-label=\"麦克风设备\"]').value = 'mic'; document.querySelector('select[aria-label=\"麦克风设备\"]').dispatchEvent(new Event('change', {bubbles:true}))")
  await evaluate("document.querySelector('select[aria-label=\"监听耳机 / 输出设备\"]').value = 'phones'; document.querySelector('select[aria-label=\"监听耳机 / 输出设备\"]').dispatchEvent(new Event('change', {bubbles:true}))")
  assert.equal(await evaluate('window.__project.inputs[0].deviceId'), 'null-input')
  await evaluate("document.querySelector('.microphone-monitor-button').click()")
  await waitFor("document.querySelector('.microphone-monitor-button').textContent.includes('停止监听')")
  await evaluate('window.__meterSeq = 0')
  await waitFor("document.querySelector('.microphone-monitor-button').textContent.includes('重新连接设备')")
  await waitFor("document.querySelector('.microphone-state').textContent.includes('尚未连接真实音频')")
  await evaluate('window.__meterSeq = 1')
  await waitFor("document.querySelector('.microphone-monitor-button').textContent.includes('停止监听')")
  assert.deepEqual(await evaluate('window.__project.routes.filter(route => route.on)'), [{ input: 0, bus: 0, on: true }])
  assert.equal(await evaluate('window.__project.inputs.some(input => input.solo)'), false)
  assert.equal(await evaluate('window.__project.inputs[0].gainDb'), 3)
  await evaluate("document.querySelector('.microphone-mute').click()")
  await waitFor('window.__project.inputs[0].mute')
  await evaluate("document.querySelector('.microphone-mute').click()")
  await waitFor('!window.__project.inputs[0].mute')
  await evaluate("document.querySelector('.microphone-monitor-button').click()")
  await waitFor('!window.__project.routes.some(route => route.on)')
  await evaluate("document.querySelector('.microphone-actions button').click()")
  await waitFor('window.__project.routes.some(route => route.on)')
  await evaluate("document.querySelector('.microphone-actions button:last-child').click()")
  await waitFor("window.__calls.some(call => call.command === 'save_project')")

  await mkdir(artifacts, { recursive: true })
  const screenshot = async name => {
    const { data } = await command('Page.captureScreenshot', { format: 'png' })
    await writeFile(resolve(artifacts, name), Buffer.from(data, 'base64'))
  }
  await screenshot('microphone-dark.png')
  await command('Emulation.setDeviceMetricsOverride', { width: 1080, height: 680, deviceScaleFactor: 1, mobile: false })
  assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true)
  assert.equal(await evaluate("document.querySelector('.microphone-monitor-button').getBoundingClientRect().bottom < window.innerHeight"), true)
  await screenshot('microphone-1080.png')
  await evaluate("document.querySelectorAll('.workspace-switch button')[1].click()")
  await waitFor("document.querySelectorAll('.channel-strip').length === 16")
  assert.equal(await evaluate('window.__project.routes.filter(route => route.on).length'), 1)
  await evaluate("document.querySelectorAll('.workspace-switch button')[0].click()")
  await waitFor("Boolean(document.querySelector('.microphone-workspace'))")
  await evaluate("document.querySelector('button[title=\"浅色主题\"]').click()")
  await screenshot('microphone-light.png')
  await evaluate("document.querySelector('button[title=\"设置\"]').click()")
  await evaluate("Array.from(document.querySelectorAll('.settings-menu button')).find(button => button.textContent === '迷你模式').click()")
  await waitFor("document.querySelector('.app-shell').dataset.mini === 'true'")
  await command('Emulation.setDeviceMetricsOverride', { width: 520, height: 240, deviceScaleFactor: 1, mobile: false })
  assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true)
  assert.equal(await evaluate("getComputedStyle(document.querySelector('.mini-panel')).display"), 'grid')
  await screenshot('mini-520.png')
  await command('Emulation.setDeviceMetricsOverride', { width: 420, height: 180, deviceScaleFactor: 1, mobile: false })
  assert.equal(await evaluate('document.documentElement.scrollWidth <= window.innerWidth'), true)
  await screenshot('mini-420.png')
  await evaluate("document.querySelector('button[title=\"完整视图\"]').click()")
  await waitFor("Boolean(document.querySelector('.microphone-workspace'))")
  await command('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false })
  await evaluate("document.querySelector('.microphone-monitor-button').click()")
  await waitFor('!window.__project.routes.some(route => route.on)')
  await evaluate("window.__failRestore = true; document.querySelector('.microphone-monitor-button').click()")
  await waitFor("Boolean(document.querySelector('[role=\"alert\"]'))")
  assert.equal(await evaluate('window.__project.routes.some(route => route.on)'), false)
  await evaluate("window.__failRestore = false; document.querySelector('.microphone-monitor-button').click()")
  await waitFor('window.__project.routes.some(route => route.on)')
  await evaluate("document.querySelector('button[title=\"切换语言\"]').click()")
  await waitFor("document.querySelector('h1').textContent.includes('Turn up')")

  // Undoing an ordinary second-bus mix must not change the Windows microphone.
  await evaluate('window.__project.routes = [...window.__project.routes.filter(route => route.input !== 0 || route.bus !== 1), { input: 0, bus: 1, on: true }]')
  await waitFor("document.querySelector('.app-sharing-toggle input').checked")
  const sharingCallsBeforeUndo = await evaluate("window.__calls.filter(call => call.command === 'set_microphone_sharing').length")
  await evaluate("document.querySelector('.microphone-quick-actions button:nth-child(2)').click()")
  await waitFor('window.__project.inputs[0].gainDb === 6')
  await evaluate("document.querySelector('.microphone-actions button').click()")
  await waitFor('window.__project.inputs[0].gainDb === 3')
  assert.equal(await evaluate("window.__calls.filter(call => call.command === 'set_microphone_sharing').length"), sharingCallsBeforeUndo)

  // A fresh project needs only the sharing switch, without selecting devices or Apply.
  await evaluate("localStorage.setItem('faderry-locale', 'zh')")
  await command('Page.reload')
  await waitFor("Boolean(document.querySelector('.app-sharing-toggle input'))")
  await evaluate("document.querySelector('.app-sharing-toggle input').click()")
  await waitFor("window.__sharing.active && document.querySelector('.app-sharing-live')")
  assert.equal(await evaluate('window.__project.inputs[0].deviceId'), 'mic')
  assert.equal(await evaluate('window.__project.buses[0].mute'), true)
  assert.equal(await evaluate('window.__project.buses[1].deviceId'), 'cable')
  assert.equal(await evaluate("document.querySelector('.app-sharing-toggle input').checked"), true)
  assert.equal(await evaluate("document.querySelectorAll('.app-sharing [role=meter]').length"), 1)
  assert.deepEqual(await evaluate('window.__project.routes.filter(route => route.on)'), [
    { input: 0, bus: 0, on: true }, { input: 0, bus: 1, on: true },
  ])
  await evaluate("document.querySelector('.app-sharing-toggle input').click()")
  await waitFor("!window.__sharing.autoStart && !document.querySelector('.app-sharing-toggle input').checked")
  assert.equal(await evaluate('window.__sharing.defaultInputName'), '测试麦克风')
  assert.equal(await evaluate('window.__project.routes.some(route => route.on && route.bus === 1)'), false)
  await evaluate("window.__failSharing = true; document.querySelector('.app-sharing-toggle input').click()")
  await waitFor("Boolean(document.querySelector('.app-sharing [role=alert]')) && !document.querySelector('.app-sharing-toggle input').disabled")
  assert.equal(await evaluate("document.querySelector('.app-sharing-toggle input').checked"), false)
  assert.equal(await evaluate('window.__sharing.autoStart'), false)
  await evaluate("window.__failSharing = false; document.querySelector('.app-sharing-toggle input').click()")
  await waitFor('window.__sharing.active')
  await evaluate("document.querySelector('.microphone-actions button').click()")
  await waitFor('!window.__sharing.autoStart')
  assert.equal(await evaluate('window.__sharing.defaultInputName'), '测试麦克风')
  assert.deepEqual(runtimeErrors, [])
  console.log('PASS: page and settings open while device/status reads are pending, device placeholders, deferred apply, +3 dB, one route, mute, stop, undo, save, advanced mixer, locale, error recovery, one-click sharing, sharing rollback and undo, 1080px layout, mini 520/420px, no runtime errors')
  console.log('Screenshots: ' + artifacts)
} finally {
  socket?.close()
  browser.kill('SIGTERM')
  server.close()
}

function fixture() {
  window.__startupPending = 0
  const slowStartup = new URLSearchParams(location.search).has('slow-startup')
  const startupGate = slowStartup ? new Promise(done => { window.__releaseStartup = done }) : Promise.resolve()
  const eq = () => ({ bands: Array(31).fill(0) })
  window.__calls = []
  window.__meterSeq = 1
  window.__failRestore = false
  window.__failSharing = false
  window.__sharing = { available: true, active: false, autoStart: false, cableName: 'CABLE Input', defaultInputName: '测试麦克风' }
  window.__project = {
    schema: 1, sampleRate: 48000, blockFrames: 128, control: { httpPort: 8737 },
    inputs: Array.from({ length: 8 }, (_, index) => ({
      id: 'input' + (index + 1), name: 'Input ' + (index + 1), deviceId: 'null-input', channels: [index],
      gainDb: 0, pan: 0, mute: false, solo: index === 4, pfl: false, phase: false, lowCut: { hz: 90, slope: 24 }, eq: eq(), routes: [0],
    })),
    buses: Array.from({ length: 8 }, (_, index) => ({
      id: 'bus' + (index + 1), name: index ? 'Bus ' + (index + 1) : 'Program', deviceId: 'null-output',
        channels: [0, 1], delayMs: 0, faderDb: -12, mute: false, eq: eq(), limiter: { on: true, ceilingDbtp: -1 },
    })),
    routes: Array.from({ length: 8 }, (_, index) => ({ input: index, bus: 0, on: true })),
  }
  const clone = value => JSON.parse(JSON.stringify(value))
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 1, unregisterCallback: () => {},
    invoke: async (command, args) => {
      window.__calls.push({ command, args: args ? clone(args) : {} })
      if (slowStartup && ['get_audio_devices', 'get_system_audio_status', 'get_microphone_sharing_status'].includes(command)) {
        window.__startupPending += 1
        await startupGate
        window.__startupPending -= 1
      }
      const project = window.__project
      if (command === 'get_project') return clone(project)
      if (command === 'get_audio_devices') return {
        backend: 'WASAPI shared',
        inputs: [{ id: 'mic', name: '测试麦克风', channels: 1, defaultSr: 48000, isDefault: true }],
        outputs: [
          { id: 'phones', name: '测试耳机', channels: 2, defaultSr: 48000, isDefault: true },
          { id: 'cable', name: 'CABLE Input (VB-Audio Virtual Cable)', channels: 2, defaultSr: 48000, isDefault: false },
        ],
      }
      if (command === 'get_system_audio_status') return { available: false, active: false, autoStart: false, sourceName: null, outputName: null }
      if (command === 'get_microphone_sharing_status') return clone(window.__sharing)
      if (command === 'set_microphone_sharing') {
        await new Promise(done => setTimeout(done, 150))
        if (window.__failSharing) throw new Error('Simulated microphone sharing error')
        window.__project = clone(args.project)
        window.__sharing = { ...window.__sharing, autoStart: args.enabled, active: args.enabled, defaultInputName: args.enabled ? 'CABLE Output' : '测试麦克风' }
        return clone(window.__sharing)
      }
      if (command === 'get_engine_status') return { running: true, backend: project.inputs[0].deviceId === 'mic' ? 'WASAPI shared' : 'Null (fallback)', inputDevice: '测试麦克风', outputDevice: '测试耳机', error: null }
      if (command === 'get_meters') return { seq: window.__meterSeq, cpu_pct: 4, xruns: 0, inputs: Array.from({ length: 8 }, (_, index) => ({ peak_db: !index && !project.inputs[0].mute ? -18 : -120, hold_db: -14 })), buses: Array.from({ length: 8 }, (_, index) => ({ peak_db: !index && project.routes.some(route => route.on) ? -24 : -120, hold_db: -20, lufs_s: -30, gr_db: 0 })) }
      if (command === 'restore_project') {
        if (window.__failRestore) throw new Error('Simulated device error')
        window.__project = clone(args.project)
        return clone(window.__project)
      }
      if (command === 'set_input_gain') project.inputs[args.input].gainDb = args.db
      if (command === 'set_bus_fader') project.buses[args.bus].faderDb = args.db
      if (command === 'set_input_mute') project.inputs[args.input].mute = args.on
      if (command === 'get_auto_start') return false
      if (command === 'save_project') return 'test-project.json'
      if (command === 'plugin:event|listen') return 1
      return null
    },
  }
}
