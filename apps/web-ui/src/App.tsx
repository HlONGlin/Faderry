// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useRef, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import {
  Activity, AudioLines, Check, ChevronDown, CircleHelp, Command, FolderOpen, Headphones,
  Languages, LayoutGrid, Minus, Moon, MoreHorizontal, Plus, RotateCcw, Save, Settings2,
  SlidersHorizontal, Sun, Volume2, VolumeX, X, Zap,
} from 'lucide-react'
import {
  getAutoStart, getDevices, getEngineStatus, getMicrophoneSharingStatus, getProject, getSystemAudioStatus, getWindowVisibility, installVirtualCable, isTauri, loadProject, openSoundSettings, openVirtualCablePage,
  loadProjectFrom, renameChannel, restoreProject, saveProject, saveProjectAs, setAutoStart,
  setBusChannel, setBusDevice, setInputChannel, setInputDevice, setMicrophoneSharing, setMiniMode, setSystemAudioRouting, setValue,
} from './api'
import type { MicrophoneSharingStatus, SystemAudioStatus } from './api'
import { MicrophoneWorkspace } from './MicrophoneWorkspace'
import { MeterPoller, useMeterSelector } from './meter-state'
import { isWindowVisible, pollWhileVisible, setNativeWindowVisible } from './polling'
import { sameDeviceLists, sameEngineStatus, sameMicrophoneSharingStatus, sameProject, sameSystemAudioStatus } from './state-equality'
import { createMicMonitorProject, createMicSharingProject, MIC_GAIN_MAX_DB, MIC_GAIN_MIN_DB, type MicSelection } from './microphone'
import { copy, type Locale } from './i18n'
import type { Bus, DeviceLists, EngineStatus, Input, Project } from './types'

type View = 'mixer' | 'matrix' | 'eq'
type WorkspaceMode = 'mic' | 'advanced'
type Selection = { type: 'input' | 'bus'; index: number }
type FileDialog = 'save' | 'open' | null

const bandLabels = ['20', '25', '31', '40', '50', '63', '80', '100', '125', '160', '200', '250', '315', '400', '500', '630', '800', '1k', '1.25k', '1.6k', '2k', '2.5k', '3.15k', '4k', '5k', '6.3k', '8k', '10k', '12.5k', '16k', '20k']

export function App() {
  const audioChanging = useRef(false)
  useEffect(() => {
    if (!isTauri) return
    let disposed = false
    let changed = false
    const registration = listen<boolean>('faderry-window-visibility', event => {
      changed = true
      if (!disposed) setNativeWindowVisible(event.payload)
    })
    void registration.then(() => getWindowVisibility())
      .then(visible => { if (!disposed && !changed) setNativeWindowVisible(visible) })
      .catch(() => undefined)
    return () => { disposed = true; void registration.then(unlisten => unlisten()).catch(() => undefined) }
  }, [])
  return <MeterPoller audioChanging={audioChanging}><AppContent audioChanging={audioChanging} /></MeterPoller>
}

function AppContent({ audioChanging }: { audioChanging: { current: boolean } }) {
  const [project, setProject] = useState<Project | null>(null)
  const [devices, setDevices] = useState<DeviceLists>({ inputs: [], outputs: [], backend: 'Starting' })
  const [engine, setEngine] = useState<EngineStatus | null>(null)
  const [tab, setTab] = useState<View>('mixer')
  const [workspaceMode, setWorkspaceMode] = useState<WorkspaceMode>(() => localStorage.getItem('faderry-workspace') === 'advanced' ? 'advanced' : 'mic')
  const [selected, setSelected] = useState<Selection>({ type: 'input', index: 0 })
  const [locale, setLocale] = useState<Locale>(() => localStorage.getItem('faderry-locale') === 'en' ? 'en' : 'zh')
  const [theme, setTheme] = useState<'dark' | 'light'>(() => localStorage.getItem('faderry-theme') === 'light' ? 'light' : 'dark')
  const [autoStart, setAutoStartState] = useState(false)
  const [systemAudio, setSystemAudio] = useState<SystemAudioStatus>({ available: false, active: false, autoStart: false, sourceName: null, outputName: null })
  const [microphoneSharing, setMicrophoneSharingState] = useState<MicrophoneSharingStatus>({ available: false, active: false, autoStart: false, cableName: null, defaultInputName: null })
  const [mini, setMini] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [paletteOpen, setPaletteOpen] = useState(false)
  const [paletteQuery, setPaletteQuery] = useState('')
  const [fileDialog, setFileDialog] = useState<FileDialog>(null)
  const [filePath, setFilePath] = useState('')
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [projectName, setProjectName] = useState(() => localStorage.getItem('faderry-project-name') ?? 'Live Mix.fad')
  const projectRef = useRef<Project | null>(null)
  const audioChange = useRef(0)
  const history = useRef<{ project: Project; sharing: boolean }[]>([])
  const t = copy[locale]

  const acceptProject = useCallback((next: Project) => {
    if (projectRef.current && sameProject(projectRef.current, next)) return
    projectRef.current = next
    setProject(next)
    setSelected(current => current.index < (current.type === 'input' ? next.inputs.length : next.buses.length)
      ? current
      : { type: current.type, index: 0 })
  }, [])

  const acceptDevices = useCallback((next: DeviceLists) => {
    setDevices(current => sameDeviceLists(current, next) ? current : next)
  }, [])

  const refresh = useCallback(async () => {
    // Each result paints as soon as it arrives; slow drivers must not hold the page.
    const previous = projectRef.current
    const results = await Promise.allSettled([
      getProject().then(next => {
        if (projectRef.current === previous && !audioChanging.current) acceptProject(next)
      }, reason => { setError(String(reason)); throw reason }),
      getDevices().then(acceptDevices),
      getEngineStatus().then(setEngine), getAutoStart().then(setAutoStartState),
      getSystemAudioStatus().then(setSystemAudio), getMicrophoneSharingStatus().then(setMicrophoneSharingState),
    ])
    const failure = results.find(result => result.status === 'rejected')
    if (failure?.status === 'rejected') throw failure.reason
  }, [acceptDevices, acceptProject])

  useEffect(() => {
    let disposed = false
    void refresh().catch(reason => setError(String(reason)))
    const stopProject = isTauri
      ? pollWhileVisible(async () => {
        if (audioChanging.current) return
        const revision = audioChange.current
        const previous = projectRef.current
        const next = await getProject()
        if (!disposed && !audioChanging.current && revision === audioChange.current
          && projectRef.current === previous && isWindowVisible()) acceptProject(next)
      }, 1500)
      : () => undefined
    const stopEngine = pollWhileVisible(async () => {
      if (audioChanging.current) return
      const revision = audioChange.current
      const [nextEngine, nextSystemAudio, nextSharing] = await Promise.all([getEngineStatus(), getSystemAudioStatus(), getMicrophoneSharingStatus()])
      if (!disposed && !audioChanging.current && revision === audioChange.current && isWindowVisible()) {
        setEngine(current => current && sameEngineStatus(current, nextEngine) ? current : nextEngine)
        setSystemAudio(current => sameSystemAudioStatus(current, nextSystemAudio) ? current : nextSystemAudio)
        setMicrophoneSharingState(current => sameMicrophoneSharingStatus(current, nextSharing) ? current : nextSharing)
      }
    }, 2000)
    const stopDevices = pollWhileVisible(async () => {
      if (audioChanging.current) return
      const revision = audioChange.current
      const next = await getDevices()
      if (!disposed && !audioChanging.current && revision === audioChange.current && isWindowVisible()) acceptDevices(next)
    }, 5000)
    return () => {
      disposed = true
      stopProject()
      stopEngine()
      stopDevices()
    }
  }, [acceptDevices, acceptProject, refresh])

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    localStorage.setItem('faderry-theme', theme)
  }, [theme])

  useEffect(() => {
    localStorage.setItem('faderry-project-name', projectName)
  }, [projectName])

  useEffect(() => { localStorage.setItem('faderry-locale', locale) }, [locale])
  useEffect(() => { localStorage.setItem('faderry-workspace', workspaceMode) }, [workspaceMode])

  useEffect(() => {
    if (!isTauri) return
    const update = () => {
      if (!audioChanging.current) void refresh().catch(reason => setError(String(reason)))
    }
    const registrations = [
      listen<boolean>('faderry-mini-mode', event => setMini(event.payload)),
      listen('faderry-audio-ready', update),
      listen('faderry-window-shown', update),
    ]
    return () => { for (const registration of registrations) void registration.then(dispose => dispose()) }
  }, [refresh])

  const commit = async (next: Project, action?: { command: string; args: Record<string, unknown> }) => {
    const previous = projectRef.current
    if (previous && sameProject(previous, next)) return
    // Project edits are immutable; undo can share unchanged channel/EQ arrays.
    if (previous) history.current = [...history.current.slice(-39), { project: previous, sharing: microphoneSharing.autoStart }]
    acceptProject(next)
    setError('')
    if (!action || !isTauri) return
    try {
      await setValue(action.command, action.args)
    } catch (reason) {
      setError(String(reason))
      try { acceptProject(await getProject()) } catch { /* retain the last local state */ }
    }
  }

  const updateInput = (index: number, patch: Partial<Input>) => {
    const current = projectRef.current
    if (!current) return
    const input = current.inputs[index]
    const next = { ...current, inputs: current.inputs.map((item, i) => i === index ? { ...item, ...patch } : item) }
    let action: { command: string; args: Record<string, unknown> } | undefined
    if ('gainDb' in patch) action = { command: 'set_input_gain', args: { input: index, db: patch.gainDb } }
    else if ('pan' in patch) action = { command: 'set_input_pan', args: { input: index, pan: patch.pan } }
    else if ('mute' in patch) action = { command: 'set_input_mute', args: { input: index, on: patch.mute } }
    else if ('solo' in patch) action = { command: 'set_input_solo', args: { input: index, on: patch.solo } }
    else if ('pfl' in patch) action = { command: 'set_input_pfl', args: { input: index, on: patch.pfl } }
    else if ('phase' in patch) action = { command: 'set_input_phase', args: { input: index, on: patch.phase } }
    else if ('lowCut' in patch) action = { command: 'set_input_low_cut', args: { input: index, hz: patch.lowCut?.hz, slope: patch.lowCut?.slope } }
    void commit(next, action)
    return input
  }

  const updateBus = (index: number, patch: Partial<Bus>) => {
    const current = projectRef.current
    if (!current) return
    const next = { ...current, buses: current.buses.map((bus, i) => i === index ? { ...bus, ...patch } : bus) }
    let action: { command: string; args: Record<string, unknown> } | undefined
    if ('faderDb' in patch) action = { command: 'set_bus_fader', args: { bus: index, db: patch.faderDb } }
    else if ('mute' in patch) action = { command: 'set_bus_mute', args: { bus: index, on: patch.mute } }
    else if ('delayMs' in patch) action = { command: 'set_bus_delay', args: { bus: index, ms: patch.delayMs } }
    else if ('limiter' in patch) action = { command: 'set_bus_limiter', args: { bus: index, on: patch.limiter?.on, ceiling: patch.limiter?.ceilingDbtp } }
    void commit(next, action)
  }

  const toggleRoute = (inputIndex: number, busIndex: number) => {
    const current = projectRef.current
    if (!current) return
    const on = !(current.routes.find(route => route.input === inputIndex && route.bus === busIndex)?.on ?? false)
    const routes = current.routes.some(route => route.input === inputIndex && route.bus === busIndex)
      ? current.routes.map(route => route.input === inputIndex && route.bus === busIndex ? { ...route, on } : route)
      : [...current.routes, { input: inputIndex, bus: busIndex, on }]
    const inputs = current.inputs.map((input, index) => index === inputIndex
      ? { ...input, routes: routes.filter(route => route.on && route.input === index).map(route => route.bus) }
      : input)
    void commit({ ...current, routes, inputs }, { command: 'set_route', args: { input: inputIndex, bus: busIndex, on } })
  }

  const updateEq = (band: number, value: number) => {
    const current = projectRef.current
    if (!current) return
    if (selected.type === 'input') {
      const input = current.inputs[selected.index]
      const bands = input.eq.bands.map((gain, index) => index === band ? value : gain)
      const next = { ...current, inputs: current.inputs.map((item, index) => index === selected.index ? { ...item, eq: { bands } } : item) }
      void commit(next, { command: 'set_eq_band', args: { target: { Input: selected.index }, band, db: value } })
    } else {
      const bus = current.buses[selected.index]
      const bands = bus.eq.bands.map((gain, index) => index === band ? value : gain)
      const next = { ...current, buses: current.buses.map((item, index) => index === selected.index ? { ...item, eq: { bands } } : item) }
      void commit(next, { command: 'set_eq_band', args: { target: { Bus: selected.index }, band, db: value } })
    }
  }

  const undo = async () => {
    if (audioChanging.current) return
    const previous = history.current.pop()
    if (!previous) return
    audioChanging.current = true
    audioChange.current += 1
    try {
      if (isTauri && (microphoneSharing.autoStart || previous.sharing)) {
        setMicrophoneSharingState(await setMicrophoneSharing(previous.project, previous.sharing))
      } else {
        await restoreProject(previous.project)
      }
      acceptProject(previous.project)
      setError('')
    } catch (reason) { history.current.push(previous); setError(String(reason)) }
    finally { audioChanging.current = false }
  }

  const changeInputDevice = async (deviceId: string) => {
    if (!project) return
    try {
      const next = await setInputDevice(deviceId)
      if (next) acceptProject(next)
      else acceptProject({ ...project, inputs: project.inputs.map((input, index) => ({ ...input, deviceId, channels: [index % Math.max(1, devices?.inputs.find(item => item.id === deviceId)?.channels ?? 1)] })) })
      setNotice(devices?.inputs.find(item => item.id === deviceId)?.name ?? deviceId)
    } catch (reason) { setError(String(reason)) }
  }

  const setMicMonitoring = async (selection: MicSelection, enabled: boolean, shareWithApps: boolean) => {
    const current = projectRef.current
    if (!current || !devices || audioChanging.current) return
    let next = current
    if (enabled) {
      next = createMicMonitorProject(current, devices, selection, shareWithApps)
    } else {
      const routes = current.routes.map(route => route.input === 0 && (route.bus === 0 || route.bus === 1) ? { ...route, on: false } : route)
      next = {
        ...current, routes,
        inputs: current.inputs.map((input, index) => ({
          ...input,
          routes: routes.filter(route => route.on && route.input === index).map(route => route.bus),
        })),
      }
    }
    audioChanging.current = true
    audioChange.current += 1
    try {
      if (isTauri && (microphoneSharing.autoStart || (enabled && shareWithApps))) {
        setMicrophoneSharingState(await setMicrophoneSharing(next, enabled && shareWithApps))
      } else {
        await restoreProject(next)
      }
      history.current = [...history.current.slice(-39), { project: current, sharing: microphoneSharing.autoStart }]
      acceptProject(next)
      setError('')
      void getEngineStatus().then(setEngine).catch(() => undefined)
    } finally {
      audioChanging.current = false
    }
  }

  const setMicSharing = async (selection: MicSelection, enabled: boolean) => {
    const current = projectRef.current
    if (!current || audioChanging.current) return
    audioChanging.current = true
    audioChange.current += 1
    try {
      // Refresh here so installing VB-CABLE or plugging in a mic needs no extra Apply step.
      const available = enabled ? await getDevices(true) : devices
      if (!available) throw new Error('Audio devices are not available. Refresh devices and try again.')
      const next = createMicSharingProject(current, available, selection, enabled)
      if (isTauri) setMicrophoneSharingState(await setMicrophoneSharing(next, enabled))
      else await restoreProject(next)
      history.current = [...history.current.slice(-39), { project: current, sharing: microphoneSharing.autoStart }]
      acceptProject(next)
      acceptDevices(available)
      setError('')
      // Optional status reads must not turn a successful connection into an error.
      await Promise.allSettled([getEngineStatus().then(setEngine), getDevices().then(acceptDevices)])
    } catch (reason) {
      await Promise.allSettled([getProject().then(acceptProject), getMicrophoneSharingStatus().then(setMicrophoneSharingState)])
      throw reason
    } finally {
      audioChanging.current = false
    }
  }

  const toggleSystemAudio = async (enabled: boolean) => {
    try {
      setSystemAudio(await setSystemAudioRouting(enabled))
      setError('')
    } catch (reason) {
      setError(String(reason))
      try { setSystemAudio(await getSystemAudioStatus()) } catch { /* retain the last status */ }
    }
  }

  const refreshDevices = async () => {
    acceptDevices(await getDevices(true))
  }

  const changeInputChannel = async (input: number, channel: number) => {
    try {
      const next = await setInputChannel(input, channel)
      if (next) acceptProject(next)
      else updateInput(input, { channels: [channel] })
    } catch (reason) { setError(String(reason)) }
  }

  const changeBusDevice = async (bus: number, deviceId: string) => {
    try {
      const next = await setBusDevice(bus, deviceId)
      if (next) acceptProject(next)
      else updateBus(bus, { deviceId })
      setNotice(devices?.outputs.find(item => item.id === deviceId)?.name ?? deviceId)
    } catch (reason) { setError(String(reason)) }
  }

  const changeBusChannel = async (bus: number, channel: number) => {
    try {
      const next = await setBusChannel(bus, channel)
      if (next) acceptProject(next)
      else updateBus(bus, { channels: [channel, channel + 1] })
    } catch (reason) { setError(String(reason)) }
  }

  const rename = async (kind: 'input' | 'bus', index: number, name: string) => {
    const value = window.prompt(locale === 'zh' ? '输入新名称' : 'Enter a new name', name)?.trim()
    if (!value || value === name) return
    const current = projectRef.current
    if (!current) return
    const next = kind === 'input'
      ? { ...current, inputs: current.inputs.map((item, i) => i === index ? { ...item, name: value } : item) }
      : { ...current, buses: current.buses.map((item, i) => i === index ? { ...item, name: value } : item) }
    try { await renameChannel(kind, index, value); acceptProject(next) }
    catch (reason) { setError(String(reason)) }
  }

  const doSave = async () => {
    try { await saveProject(); setNotice(t.saved); setFileDialog(null) }
    catch (reason) { setError(String(reason)) }
  }

  const confirmFileDialog = async () => {
    if (!filePath.trim()) return
    try {
      if (fileDialog === 'save') {
        await saveProjectAs(filePath.trim())
        setProjectName(filePath.trim().split(/[\\/]/).pop() ?? projectName)
        setNotice(t.saved)
      } else {
        acceptProject(await loadProjectFrom(filePath.trim()))
        setProjectName(filePath.trim().split(/[\\/]/).pop() ?? projectName)
        setNotice(t.loaded)
      }
      setFileDialog(null)
      setError('')
    } catch (reason) { setError(String(reason)) }
  }

  const setMiniMode = async (enabled: boolean) => {
    setNotice('')
    try { await setMiniModeNative(enabled); setMini(enabled) }
    catch (reason) { setError(String(reason)) }
  }

  const runCommand = async (value: string) => {
    const command = value.trim().toLowerCase()
    setPaletteOpen(false)
    setPaletteQuery('')
    if (command === 'save') return doSave()
    if (command === 'open' || command === 'load') { setFileDialog('open'); return }
    if (command === 'undo') return undo()
    if (command === 'mini') return setMiniMode(true)
    if (command === 'mute mic' && project) return updateInput(0, { mute: !project.inputs[0].mute })
    if (command === 'scene') { setNotice(t.noScene); return }
    const delay = command.match(/^bus\s+(\d+)\s+delay\s+([\d.]+)$/)
    if (delay) updateBus(Number(delay[1]) - 1, { delayMs: Number(delay[2]) })
  }

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        setPaletteOpen(open => !open)
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
        event.preventDefault()
        void undo()
      } else if (event.key === 'Escape') {
        setPaletteOpen(false)
        setFileDialog(null)
        setSettingsOpen(false)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  })

  if (!project) return <div className="boot" role="status"><Activity size={18} />{error || 'Loading Faderry...'}{error && <button onClick={() => { setError(''); void refresh().catch(reason => setError(String(reason))) }}>{locale === 'zh' ? '重试' : 'Retry'}</button>}</div>
  const selectedInput = project.inputs[selected.type === 'input' ? selected.index : 0]
  const selectedBus = project.buses[selected.type === 'bus' ? selected.index : 0]
  const engineName = engine?.backend === 'Starting' ? (locale === 'zh' ? '正在连接音频设备…' : 'Connecting audio…') : engine?.backend ?? (isTauri ? 'Starting' : t.offline)

  return <div className="app-shell" data-mini={mini} data-workspace={workspaceMode}>
    <header className="topbar">
      <div className="brand"><div className="brand-mark">F</div><div><strong>{t.product}</strong><span>{t.subtitle}</span></div></div>
      <button className="project-name" title={projectName} onClick={() => { const name = window.prompt(t.project, projectName); if (name?.trim()) setProjectName(name.trim()) }}>
        <span className="eyebrow">{t.project}</span><strong>{projectName}</strong><ChevronDown size={14} />
      </button>
      {!mini && <div className="workspace-switch" role="group" aria-label={t.workspace}>
        <button className={workspaceMode === 'mic' ? 'active' : ''} onClick={() => setWorkspaceMode('mic')}>{t.micHome}</button>
        <button className={workspaceMode === 'advanced' ? 'active' : ''} onClick={() => setWorkspaceMode('advanced')}>{t.advancedMixer}</button>
      </div>}
      <div className="top-actions">
        <span className={`engine-status ${engine?.running ? 'running' : 'stopped'}`} title={engine?.error ?? `${engine?.inputDevice ?? ''} → ${engine?.outputDevice ?? ''}`}><i />{engineName}</span>
        <HeaderMeterStats cpuLabel={t.cpu} xrunLabel={t.xruns} />
        <button className="icon-button" title={t.language} onClick={() => setLocale(locale === 'zh' ? 'en' : 'zh')}><Languages size={16} /></button>
        <button className="icon-button" title={theme === 'dark' ? t.light : t.dark} onClick={() => setTheme(theme === 'dark' ? 'light' : 'dark')}>{theme === 'dark' ? <Sun size={16} /> : <Moon size={16} />}</button>
        <div className="settings-anchor">
          <button className="icon-button" title={t.settings} onClick={() => setSettingsOpen(open => !open)}><Settings2 size={16} /></button>
          {settingsOpen && <div className="settings-menu">
            <label><span>{t.autoStart}</span><input type="checkbox" checked={autoStart} onChange={async event => { const on = event.target.checked; try { setAutoStartState(await setAutoStart(on)); setNotice(on ? t.autoStartOn : t.autoStartOff) } catch (reason) { setError(String(reason)); setAutoStartState(await getAutoStart().catch(() => !on)) } }} /></label>
            <button onClick={() => { setSettingsOpen(false); void setMiniMode(!mini) }}>{mini ? t.full : t.mini}</button>
          </div>}
        </div>
      </div>
    </header>

    {error && <div className="error-banner"><span>{t.error}: {error}</span><button className="icon-button" title={t.dismiss} onClick={() => setError('')}><X size={14} /></button></div>}
    {notice && <button className="toast" onClick={() => setNotice('')}><Check size={14} />{notice}<X size={12} /></button>}

    {mini ? <main className="mini-panel"><div className="mini-title"><AudioLines size={16} />{project.buses[0]?.name ?? t.program}<BusPeakReadout index={0} /></div><input aria-label={t.master} type="range" min="-24" max="12" step="0.1" value={project.buses[0]?.faderDb ?? 0} onChange={event => updateBus(0, { faderDb: Number(event.target.value) })} onDoubleClick={() => updateBus(0, { faderDb: 0 })} /><div className="mini-actions"><button className="icon-button" title={t.mute} onClick={() => updateInput(0, { mute: !project.inputs[0].mute })}>{project.inputs[0].mute ? <Volume2 size={15} /> : <Headphones size={15} />}</button><button className="icon-button" title={t.full} onClick={() => void setMiniMode(false)}><MoreHorizontal size={16} /></button></div></main> : workspaceMode === 'mic' ? <MicrophoneWorkspace
      project={project} devices={devices} engine={engine} locale={locale}
      onGain={gainDb => updateInput(0, { gainDb })} onOutputGain={faderDb => updateBus(0, { faderDb })}
      onMute={() => updateInput(0, { mute: !project.inputs[0].mute })}
      onOutputMute={() => updateBus(0, { mute: !project.buses[0].mute })}
      onMonitor={setMicMonitoring} onOpenSoundSettings={openSoundSettings} onOpenCablePage={openVirtualCablePage} onInstallCable={installVirtualCable}
      systemAudio={systemAudio} onSystemAudio={toggleSystemAudio} microphoneSharing={microphoneSharing} onSharing={setMicSharing}
      onSave={() => void doSave()} onUndo={() => void undo()} onRefresh={refreshDevices}
    /> : <div className="workbench">
      <aside className="sidebar left-sidebar">
        <div className="sidebar-head"><span>{t.sources}</span><span className="count">{project.inputs.length}</span></div>
        <div className="section-label">INPUTS <span>{project.inputs.length}</span></div>
        <div className="source-list">{project.inputs.map((input, index) => <button key={input.id} className={`source-item ${selected.type === 'input' && selected.index === index ? 'active' : ''}`} onClick={() => setSelected({ type: 'input', index })}>
          <span className={`source-dot ${input.mute ? 'muted' : ''}`} /><span className="source-name">{input.name}</span><small>{input.deviceId === 'demo-input' || input.deviceId === 'null-input' ? 'Demo / Null' : devices.inputs.find(device => device.id === input.deviceId)?.name ?? 'Input'}</small><b><InputPeakReadout index={index} /></b>
        </button>)}</div>
        <div className="section-label bus-label">{t.buses}<span>{project.buses.length}</span></div>
        <div className="bus-list">{project.buses.map((bus, index) => <button key={bus.id} className={`bus-item ${selected.type === 'bus' && selected.index === index ? 'active' : ''}`} onClick={() => setSelected({ type: 'bus', index })}>
          <span className="bus-icon"><Volume2 size={13} /></span><span className="source-name">{bus.name}</span><small>{index === 0 ? 'PROGRAM' : `BUS ${index + 1}`}</small>
        </button>)}</div>
        <div className="sidebar-foot"><button className="foot-action" onClick={() => void doSave()}><Save size={14} />{t.save}</button><button className="foot-action" onClick={() => { setFilePath(''); setFileDialog('save') }}><Plus size={14} />{t.saveAs}</button><button className="foot-action" onClick={() => { setFilePath(''); setFileDialog('open') }}><FolderOpen size={14} />{t.load}</button></div>
      </aside>

      <main className="main-panel">
        <nav className="tabs">
          <button className={tab === 'mixer' ? 'active' : ''} onClick={() => setTab('mixer')}><SlidersHorizontal size={15} />{t.mixer}</button>
          <button className={tab === 'matrix' ? 'active' : ''} onClick={() => setTab('matrix')}><LayoutGrid size={15} />{t.matrix}</button>
          <button className={tab === 'eq' ? 'active' : ''} onClick={() => setTab('eq')}><Activity size={15} />{t.eq}</button>
          <span className="tab-spacer" />
          <button className="icon-button" title={t.undo} onClick={() => void undo()}><RotateCcw size={15} /></button>
          <button className="icon-button" title={`${t.command} (Ctrl+K)`} onClick={() => setPaletteOpen(true)}><Command size={15} /></button>
        </nav>
        {tab === 'mixer' && <Mixer project={project} selected={selected} onSelect={setSelected} onInput={updateInput} onBus={updateBus} onRoute={toggleRoute} onRename={rename} labels={t} />}
        {tab === 'matrix' && <Matrix project={project} onToggle={toggleRoute} labels={t} />}
        {tab === 'eq' && <EqEditor title={selected.type === 'input' ? selectedInput.name : selectedBus.name} bands={selected.type === 'input' ? selectedInput.eq.bands : selectedBus.eq.bands} target={selected} lowCut={selected.type === 'input' ? selectedInput.lowCut : undefined} onChange={updateEq} resetLabel={t.resetEq} labels={t} />}
      </main>

      <aside className="sidebar inspector">
        <div className="sidebar-head"><span>{t.inspector}</span><Settings2 size={15} /></div>
        {selected.type === 'input' ? <InputInspector input={selectedInput} index={selected.index} devices={devices} project={project} onChange={updateInput} onDevice={changeInputDevice} onChannel={changeInputChannel} onRoute={toggleRoute} labels={t} />
          : <BusInspector bus={selectedBus} index={selected.index} devices={devices} onChange={updateBus} onDevice={changeBusDevice} onChannel={changeBusChannel} labels={t} />}
      </aside>
    </div>}

    <footer className="statusbar"><span><i className="signal" />{t.sampleRate}<b>{project.sampleRate / 1000} kHz</b></span><span>{t.buffer}<b>{project.blockFrames} smp</b></span><span>{t.output}<b>{engine?.outputDevice || devices.backend}</b></span><span className="status-spacer" /><button className="shortcut" title={t.command} onClick={() => setPaletteOpen(true)}>Ctrl K</button><button className="status-command" onClick={() => setPaletteOpen(true)}>{t.command}</button></footer>

    {paletteOpen && <div className="overlay" onMouseDown={event => { if (event.target === event.currentTarget) setPaletteOpen(false) }}><div className="command-dialog"><div className="command-input"><Command size={17} /><input autoFocus value={paletteQuery} onChange={event => setPaletteQuery(event.target.value)} placeholder="mute mic · save · bus 1 delay 120" onKeyDown={event => { if (event.key === 'Enter') void runCommand(paletteQuery) }} /><button className="icon-button" title={t.dismiss} onClick={() => setPaletteOpen(false)}><X size={15} /></button></div><div className="command-list">{[
      ['mute mic', t.mute], ['save', t.save], ['open', t.load], ['undo', t.undo], ['mini', t.mini], ['scene', t.noScene],
    ].filter(([name, label]) => `${name} ${label}`.toLowerCase().includes(paletteQuery.toLowerCase())).map(([name, label]) => <button key={name} onClick={() => void runCommand(name)}><span>{label}</span><code>{name}</code></button>)}</div></div></div>}

    {fileDialog && <div className="overlay" onMouseDown={event => { if (event.target === event.currentTarget) setFileDialog(null) }}><div className="file-dialog"><div className="dialog-heading"><strong>{fileDialog === 'save' ? t.saveAs : t.load}</strong><button className="icon-button" title={t.dismiss} onClick={() => setFileDialog(null)}><X size={15} /></button></div><label>{fileDialog === 'save' ? t.savePath : t.openPath}<input autoFocus value={filePath} onChange={event => setFilePath(event.target.value)} placeholder="C:\\Projects\\mix.fad" onKeyDown={event => { if (event.key === 'Enter') void confirmFileDialog() }} /></label><div className="dialog-actions"><button className="secondary-button" onClick={() => setFileDialog(null)}>{t.cancel}</button><button className="primary-button" onClick={() => void confirmFileDialog()}>{t.confirm}</button></div></div></div>}
  </div>
}

function HeaderMeterStats({ cpuLabel, xrunLabel }: { cpuLabel: string; xrunLabel: string }) {
  const cpuPct = useMeterSelector(meters => meters.cpuPct)
  const xruns = useMeterSelector(meters => meters.xruns)
  return <>
    <span className="metric">{cpuLabel} <b>{cpuPct.toFixed(1)}%</b></span>
    <span className="metric">{xrunLabel} <b>{xruns}</b></span>
  </>
}

function StripMeter({ kind, index }: { kind: 'input' | 'bus'; index: number }) {
  const peakDb = useMeterSelector(meters => kind === 'input'
    ? meters.inputs[index]?.peakDb ?? -120
    : meters.buses[index]?.peakDb ?? -120)
  const level = meterHeight(peakDb)
  return <div className="meter-wrap"><div className="meter-label"><span>{peakDb.toFixed(1)}</span><span>PEAK</span></div><div className="meter"><i className={kind === 'bus' ? 'bus-level' : undefined} style={{ transform: 'scaleY(' + level / 100 + ')' }} /><b style={{ bottom: String(Math.min(98, level + 6)) + '%' }} /></div></div>
}

function BusMeterStats({ index }: { index: number }) {
  const lufsS = useMeterSelector(meters => meters.buses[index]?.lufsS ?? -120)
  const grDb = useMeterSelector(meters => meters.buses[index]?.grDb ?? 0)
  return <div className="bus-stats"><span title="Short-window RMS approximation">RMS <b>{lufsS.toFixed(1)}</b></span><span>GR <b>{grDb.toFixed(1)}</b></span></div>
}

function InputPeakNote({ index }: { index: number }) {
  const peakDb = useMeterSelector(meters => meters.inputs[index]?.peakDb ?? -120)
  return <span>{peakDb.toFixed(1)} dBFS peak</span>
}

function BusPeakNote({ index }: { index: number }) {
  const peakDb = useMeterSelector(meters => meters.buses[index]?.peakDb ?? -120)
  const grDb = useMeterSelector(meters => meters.buses[index]?.grDb ?? 0)
  return <span>Peak {peakDb.toFixed(1)} · GR {grDb.toFixed(1)} dB</span>
}

function BusPeakReadout({ index }: { index: number }) {
  const peakDb = useMeterSelector(meters => meters.buses[index]?.peakDb ?? -120)
  return <span>{peakDb.toFixed(1)} dB</span>
}

function InputPeakReadout({ index }: { index: number }) {
  const peakDb = useMeterSelector(meters => meters.inputs[index]?.peakDb ?? -120)
  return <>{peakDb.toFixed(0)} dB</>
}

function setMiniModeNative(enabled: boolean) {
  return setMiniMode(enabled)
}

function Mixer({ project, selected, onSelect, onInput, onBus, onRoute, onRename, labels }: {
  project: Project; selected: Selection; onSelect: (selection: Selection) => void
  onInput: (index: number, patch: Partial<Input>) => Input | undefined; onBus: (index: number, patch: Partial<Bus>) => void
  onRoute: (input: number, bus: number) => void; onRename: (kind: 'input' | 'bus', index: number, name: string) => void; labels: typeof copy[Locale]
}) {
  const t = labels
  return <section className="mixer-view">
    <div className="view-heading"><div><span className="eyebrow">{t.liveInputs}</span><h1>{t.mixer}</h1></div><div className="view-actions"><span className="channel-count">{project.inputs.length} IN <i /> {project.buses.length} BUS</span></div></div>
    <div className="channel-scroll"><div className="channel-grid">{project.inputs.map((input, index) => <ChannelStrip key={input.id} input={input} index={index} selected={selected.type === 'input' && selected.index === index} onSelect={() => onSelect({ type: 'input', index })} onChange={patch => onInput(index, patch)} onRoute={bus => onRoute(index, bus)} onRename={name => onRename('input', index, name)} />)}</div></div>
    <div className="bus-heading"><span className="eyebrow">{t.outputBuses}</span><span>{project.buses.length} buses</span></div>
    <div className="channel-scroll"><div className="bus-grid">{project.buses.map((bus, index) => <BusStrip key={bus.id} bus={bus} index={index} selected={selected.type === 'bus' && selected.index === index} onSelect={() => onSelect({ type: 'bus', index })} onChange={patch => onBus(index, patch)} onRename={name => onRename('bus', index, name)} />)}</div></div>
  </section>
}

function ChannelStrip({ input, index, selected, onSelect, onChange, onRoute, onRename }: {
  input: Input; index: number; selected: boolean; onSelect: () => void
  onChange: (patch: Partial<Input>) => Input | undefined; onRoute: (bus: number) => void; onRename: (name: string) => void
}) {
  return <article className={`channel-strip ${selected ? 'selected' : ''}`} onClick={onSelect}>
    <div className="strip-top"><span className="strip-number">{String(index + 1).padStart(2, '0')}</span><strong title="Double-click to rename" onDoubleClick={event => { event.stopPropagation(); onRename(input.name) }}>{input.name}</strong><button className={`mini-button ${input.mute ? 'danger' : ''}`} title="Mute" onClick={event => { event.stopPropagation(); onChange({ mute: !input.mute }) }}>{input.mute ? 'M' : 'm'}</button></div>
    <small className="device-name">CH {input.channels[0] ?? 0} · {deviceKind(input.deviceId, 'input')}</small>
    <div className="eq-mini" aria-label="EQ preview"><span style={{ height: '22px' }} /><span style={{ height: '31px' }} /><span style={{ height: '17px' }} /><span style={{ height: '26px' }} /></div>
    <div className="pan-knob"><span>L</span><input aria-label="Pan" type="range" min="-1" max="1" step="0.01" value={input.pan} onClick={event => event.stopPropagation()} onChange={event => onChange({ pan: Number(event.target.value) })} /><span>R</span></div>
    <StripMeter kind="input" index={index} />
    <input aria-label="Gain" className="fader" type="range" min={MIC_GAIN_MIN_DB} max={MIC_GAIN_MAX_DB} step="0.1" value={input.gainDb} onClick={event => event.stopPropagation()} onDoubleClick={() => onChange({ gainDb: 0 })} onWheel={event => { event.preventDefault(); onChange({ gainDb: clamp(input.gainDb + (event.deltaY < 0 ? 1 : -1), MIC_GAIN_MIN_DB, MIC_GAIN_MAX_DB) }) }} onChange={event => onChange({ gainDb: Number(event.target.value) })} />
    <div className="gain-readout">{input.gainDb.toFixed(1)} <span>dB</span></div>
    <div className="strip-actions"><button className={input.mute ? 'active danger' : ''} title="Mute" onClick={() => onChange({ mute: !input.mute })}>M</button><button className={input.solo ? 'active' : ''} title="Solo" onClick={() => onChange({ solo: !input.solo })}>S</button><button className={input.pfl ? 'active' : ''} title="PFL" onClick={() => onChange({ pfl: !input.pfl })}>PFL</button></div>
    <div className="route-dots" title="Route to bus">{Array.from({ length: 8 }, (_, bus) => <button key={bus} className={input.routes.includes(bus) ? 'on' : ''} title={`Bus ${bus + 1}`} onClick={event => { event.stopPropagation(); onRoute(bus) }}>{bus + 1}</button>)}</div>
  </article>
}

function BusStrip({ bus, index, selected, onSelect, onChange, onRename }: {
  bus: Bus; index: number; selected: boolean; onSelect: () => void
  onChange: (patch: Partial<Bus>) => void; onRename: (name: string) => void
}) {
  return <article className={`channel-strip bus-strip ${selected ? 'selected' : ''} ${bus.mute ? 'muted' : ''}`} onClick={onSelect}>
    <div className="strip-top"><span className="strip-number bus">{index === 0 ? 'M' : String(index + 1).padStart(2, '0')}</span><strong title="Double-click to rename" onDoubleClick={event => { event.stopPropagation(); onRename(bus.name) }}>{bus.name}</strong><button className={`mini-button ${bus.mute ? 'danger' : ''}`} title={bus.mute ? 'Unmute bus' : 'Mute bus'} aria-pressed={bus.mute} onClick={event => { event.stopPropagation(); onChange({ mute: !bus.mute }) }}>{bus.mute ? <VolumeX size={12} /> : <Volume2 size={12} />}</button></div>
    <small className="device-name">{bus.channels.map(channel => channel + 1).join('/') || '1/2'} · {deviceKind(bus.deviceId, 'output')}</small>
    <div className="bus-chip"><Volume2 size={13} />{index === 0 ? 'PROGRAM' : `BUS ${index + 1}`}</div>
    <StripMeter kind="bus" index={index} />
    <input aria-label="Bus fader" className="fader" type="range" min="-24" max="12" step="0.1" value={bus.faderDb} onDoubleClick={() => onChange({ faderDb: 0 })} onWheel={event => { event.preventDefault(); onChange({ faderDb: clamp(bus.faderDb + (event.deltaY < 0 ? 1 : -1), -24, 12) }) }} onChange={event => onChange({ faderDb: Number(event.target.value) })} />
    <div className="gain-readout">{bus.faderDb.toFixed(1)} <span>dB</span></div>
    <BusMeterStats index={index} />
  </article>
}

function InputInspector({ input, index, devices, project, onChange, onDevice, onChannel, onRoute, labels }: {
  input: Input; index: number; devices: DeviceLists; project: Project
  onChange: (index: number, patch: Partial<Input>) => Input | undefined; onDevice: (id: string) => void
  onChannel: (input: number, channel: number) => void; onRoute: (input: number, bus: number) => void; labels: typeof copy[Locale]
}) {
  const device = devices.inputs.find(item => item.id === input.deviceId) ?? devices.inputs[0]
  return <>
    <div className="inspector-title"><span className="channel-badge">{String(index + 1).padStart(2, '0')}</span><div><strong>{input.name}</strong><small>{labels.inputSettings}</small></div></div>
    <div className="inspector-group"><label>{labels.device}<output>{devices.backend}</output></label><select value={device?.id ?? ''} onChange={event => onDevice(event.target.value)}>{devices.inputs.map(item => <option key={item.id} value={item.id}>{item.name}{item.isDefault ? ' · Default' : ''}</option>)}</select></div>
    <div className="inspector-group"><label>{labels.channel}<output>{input.channels[0] ?? 0}</output></label><select value={input.channels[0] ?? 0} onChange={event => onChannel(index, Number(event.target.value))}>{Array.from({ length: device?.channels ?? 1 }, (_, channel) => <option key={channel} value={channel}>{channel + 1}</option>)}</select></div>
    <RangeControl label={labels.gain} value={input.gainDb} min={MIC_GAIN_MIN_DB} max={MIC_GAIN_MAX_DB} step={0.1} unit="dB" onChange={gainDb => onChange(index, { gainDb })} onReset={() => onChange(index, { gainDb: 0 })} />
    <RangeControl label={labels.pan} value={input.pan} min={-1} max={1} step={0.01} format={value => value === 0 ? 'C' : value.toFixed(2)} onChange={pan => onChange(index, { pan })} />
    <RangeControl label={labels.lowCut} value={input.lowCut.hz} min={40} max={300} step={1} unit="Hz" onChange={hz => onChange(index, { lowCut: { ...input.lowCut, hz } })} />
    <div className="switch-row"><span>{labels.lowCut} slope</span><div className="segmented"><button className={input.lowCut.slope === 12 ? 'active' : ''} onClick={() => onChange(index, { lowCut: { ...input.lowCut, slope: 12 } })}>12</button><button className={input.lowCut.slope === 24 ? 'active' : ''} onClick={() => onChange(index, { lowCut: { ...input.lowCut, slope: 24 } })}>24</button></div></div>
    <Toggle label={labels.phase} value={input.phase} onChange={phase => onChange(index, { phase })} />
    <Toggle label={labels.mute} value={input.mute} danger onChange={mute => onChange(index, { mute })} />
    <Toggle label={labels.solo} value={input.solo} onChange={solo => onChange(index, { solo })} />
    <Toggle label={labels.pfl} value={input.pfl} onChange={pfl => onChange(index, { pfl })} />
    <div className="inspector-routes"><span className="section-label">{labels.routes}</span><div>{project.buses.map((bus, busIndex) => <button key={bus.id} className={input.routes.includes(busIndex) ? 'active' : ''} onClick={() => onRoute(index, busIndex)}>{busIndex + 1}</button>)}</div></div>
    <div className="inspector-note"><Zap size={14} /><InputPeakNote index={index} /></div>
  </>
}

function BusInspector({ bus, index, devices, onChange, onDevice, onChannel, labels }: {
  bus: Bus; index: number; devices: DeviceLists
  onChange: (index: number, patch: Partial<Bus>) => void; onDevice: (bus: number, id: string) => void
  onChannel: (bus: number, channel: number) => void
  labels: typeof copy[Locale]
}) {
  const output = devices.outputs.find(item => item.id === bus.deviceId) ?? devices.outputs[0]
  return <>
    <div className="inspector-title"><span className="channel-badge bus-badge">{index === 0 ? 'M' : String(index + 1).padStart(2, '0')}</span><div><strong>{bus.name}</strong><small>{labels.busSettings}</small></div></div>
    <div className="inspector-group"><label>{labels.device}<output>{devices.backend}</output></label><select value={devices.outputs.some(item => item.id === bus.deviceId) ? bus.deviceId : devices.outputs[0]?.id ?? ''} onChange={event => onDevice(index, event.target.value)}>{devices.outputs.map(item => <option key={item.id} value={item.id}>{item.name}{item.isDefault ? ' · Default' : ''}</option>)}</select></div>
    <div className="inspector-group"><label>{labels.channel}<output>{(bus.channels[0] ?? 0) + 1}/{(bus.channels[1] ?? bus.channels[0] ?? 0) + 1}</output></label><select value={bus.channels[0] ?? 0} onChange={event => onChannel(index, Number(event.target.value))}>{Array.from({ length: Math.max(1, output?.channels ?? 1) }, (_, channel) => <option key={channel} value={channel}>{channel + 1}{output && output.channels > 1 ? ` / ${Math.min(channel + 2, output.channels)}` : ''}</option>)}</select></div>
    <RangeControl label={labels.gain} value={bus.faderDb} min={-24} max={12} step={0.1} unit="dB" onChange={faderDb => onChange(index, { faderDb })} onReset={() => onChange(index, { faderDb: 0 })} />
    <Toggle label={labels.mute} value={bus.mute} danger onChange={mute => onChange(index, { mute })} />
    <RangeControl label={labels.delay} value={bus.delayMs} min={0} max={2000} step={1} unit="ms" onChange={delayMs => onChange(index, { delayMs })} />
    <Toggle label={labels.limiter} value={bus.limiter.on} onChange={on => onChange(index, { limiter: { ...bus.limiter, on } })} />
    <RangeControl label={labels.ceiling} value={bus.limiter.ceilingDbtp} min={-12} max={0} step={0.1} unit="dBTP" onChange={ceilingDbtp => onChange(index, { limiter: { ...bus.limiter, ceilingDbtp } })} />
    <div className="inspector-note"><Activity size={14} /><BusPeakNote index={index} /></div>
  </>
}

function RangeControl({ label, value, min, max, step, unit = '', format, onChange, onReset }: {
  label: string; value: number; min: number; max: number; step: number; unit?: string
  format?: (value: number) => string; onChange: (value: number) => void; onReset?: () => void
}) {
  return <div className="inspector-group"><label>{label}<output>{format ? format(value) : `${value.toFixed(step < 1 ? 1 : 0)} ${unit}`}</output></label><input type="range" min={min} max={max} step={step} value={value} onDoubleClick={onReset} onWheel={event => { event.preventDefault(); onChange(clamp(value + (event.deltaY < 0 ? step : -step), min, max)) }} onChange={event => onChange(Number(event.target.value))} /></div>
}

function Toggle({ label, value, onChange, danger = false }: { label: string; value: boolean; onChange: (value: boolean) => void; danger?: boolean }) {
  return <div className="switch-row"><span>{label}</span><button className={`switch ${value ? 'on' : ''} ${value && danger ? 'danger' : ''}`} role="switch" aria-checked={value} aria-label={label} onClick={() => onChange(!value)}><i /></button></div>
}

function Matrix({ project, onToggle, labels }: { project: Project; onToggle: (input: number, bus: number) => void; labels: typeof copy[Locale] }) {
  const routeIsOn = (input: number, bus: number) => project.routes.some(route => route.input === input && route.bus === bus && route.on)
  return <section className="matrix-view"><div className="view-heading"><div><span className="eyebrow">ROUTING</span><h1>Signal matrix</h1></div><span className="matrix-hint">INPUT × BUS</span></div><div className="matrix-scroll"><div className="matrix-table"><div className="matrix-corner">INPUT / BUS</div>{project.buses.map(bus => <div className="matrix-head" key={bus.id}>{bus.name}</div>)}{project.inputs.map((input, inputIndex) => <div className="matrix-row" key={input.id}><div className="matrix-input"><span>{String(inputIndex + 1).padStart(2, '0')}</span><b>{input.name}</b></div>{project.buses.map((bus, busIndex) => <button key={bus.id} className={`matrix-cell ${routeIsOn(inputIndex, busIndex) ? 'on' : ''}`} onClick={() => onToggle(inputIndex, busIndex)} aria-label={`${input.name} to ${bus.name}`} title={`${input.name} → ${bus.name}`}><i /></button>)}</div>)}</div></div></section>
}

function EqEditor({ title, bands, target, lowCut, onChange, resetLabel, labels }: {
  title: string; bands: number[]; target: Selection; lowCut?: Input['lowCut']; onChange: (band: number, value: number) => void; resetLabel: string; labels: typeof copy[Locale]
}) {
  return <section className="eq-view"><div className="view-heading"><div><span className="eyebrow">{target.type === 'input' ? 'INPUT EQ' : 'BUS EQ'}</span><h1>{title} · 31 band graphic EQ</h1></div><div className="eq-summary">{lowCut && <span>Low cut <b>{lowCut.hz} Hz · {lowCut.slope} dB/oct</b></span>}<span>Range <b>±15 dB</b></span></div></div>
    <div className="eq-panel"><div className="eq-scale"><span>+15</span><span>+7.5</span><span>0</span><span>-7.5</span><span>-15</span></div><div className="eq-bands">{bands.map((value, index) => <EqBand key={index} value={value} index={index} onChange={onChange} />)}</div></div>
    <div className="eq-footer"><span>Signal chain</span><b>{lowCut ? 'Low cut → EQ31 → Gain → Route' : 'Route → Delay → EQ31 → Limiter → Fader'}</b><button className="secondary-button" onClick={() => bands.forEach((_, index) => onChange(index, 0))}><RotateCcw size={13} />{resetLabel}</button></div>
  </section>
}

function EqBand({ value, index, onChange }: { value: number; index: number; onChange: (index: number, value: number) => void }) {
  const track = useRef<HTMLDivElement>(null)
  const move = (event: React.PointerEvent<HTMLButtonElement>) => {
    const rect = track.current?.getBoundingClientRect()
    if (!rect) return
    const next = clamp((0.5 - (event.clientY - rect.top) / rect.height) * 30, -15, 15)
    onChange(index, Math.round(next * 10) / 10)
  }
  return <div className="eq-band"><div className="eq-track" ref={track}><i style={{ height: `${Math.max(2, Math.abs(value) / 15 * 50)}%`, top: value >= 0 ? `${50 - Math.abs(value) / 15 * 50}%` : '50%' }} /><button title={`${bandLabels[index]} Hz · ${value.toFixed(1)} dB`} style={{ left: '50%', top: `${50 - value / 30 * 100}%` }} onDoubleClick={() => onChange(index, 0)} onPointerDown={event => { event.currentTarget.setPointerCapture(event.pointerId); move(event) }} onPointerMove={event => { if (event.buttons > 0) move(event) }} /></div><span>{bandLabels[index]}</span><small>{value.toFixed(1)}</small></div>
}

function meterHeight(db: number) { return clamp((db + 60) / 60 * 100, 3, 100) }
function clamp(value: number, min: number, max: number) { return Math.max(min, Math.min(max, value)) }
function deviceKind(deviceId: string, direction: 'input' | 'output') {
  if (deviceId.startsWith('demo-')) return 'Demo'
  if (deviceId.includes('null')) return direction === 'output' ? 'Default output' : 'Null'
  return 'WASAPI'
}
