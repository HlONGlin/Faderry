// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState } from 'react'
import { ArrowRight, Check, Download, Headphones, Mic, RefreshCw, RotateCcw, Save, Volume2, VolumeX } from 'lucide-react'
import type { DeviceLists, EngineStatus, Project } from './types'
import type { Locale } from './i18n'
import type { MicrophoneSharingStatus, SystemAudioStatus } from './api'
import { useMeterSelector } from './meter-state'
import { isMicSharedWithApps, isPhysicalMicrophone, isSingleMicMonitor, MIC_GAIN_MAX_DB, MIC_GAIN_MIN_DB, sortVirtualCableOutputs, type MicSelection } from './microphone'
import './microphone.css'

const copy = {
  zh: {
    eyebrow: '从一个麦克风开始', title: '调大麦克风，戴上耳机听效果',
    subtitle: '选择设备 → 调整麦克风音量 → 开始监听。只用这一页就够了。',
    microphone: '选择麦克风', gain: '调整麦克风音量', output: '戴耳机听效果',
    inputDevice: '麦克风设备', outputDevice: '监听耳机 / 输出设备', chooseInput: '请选择你的麦克风', chooseOutput: '请选择你的耳机',
    inputChannel: '麦克风通道', outputChannel: '输出通道', channel: '通道', default: '默认设备',
    gainHelp: '向右拖动让麦克风信号更大，最高 +30 dB。先试 +6 dB，再边说话边调整；电平条变红时请回调。',
    outputHelp: '只调耳机里的播放音量；它不会改变其他软件收到的麦克风音量。',
    inputHelp: '一只麦克风通常选通道 1。这里使用高级混音中的第 1 路输入。',
    inputLevel: '处理后电平', outputLevel: '监听输出电平', muted: '麦克风已静音', mute: '静音麦克风', unmute: '取消静音',
    reset: '恢复 0 dB', boost: '加大 3 dB', micGain: '麦克风音量', monitorGain: '耳机音量',
    start: '开始监听这个麦克风', apply: '应用设备并开始监听', stop: '停止监听', busy: '正在连接设备…',
    ready: '已接通，请说话试听', stopped: '监听未开启', paused: '麦克风已静音，取消静音后试听',
    retry: '重新连接设备并开始监听',
    preview: '演示预览 · 不采集或播放真实音频', fallback: '尚未连接真实音频，请检查设备',
    note: '开始监听会只播放这个麦克风，并暂停其他通道的输出。已有混音可点“撤销”恢复。',
    headphones: '请使用耳机试听，避免扬声器声音再次进入麦克风。',
    external: '开启共享后会自动连接增强后的麦克风并设置 Windows 默认录音设备。目标软件使用“默认设备”或 CABLE Output；单独指定麦克风的软件需要改为其中之一。',
    save: '保存配置', undo: '撤销', refresh: '刷新设备', saved: '调整会自动保存，下次启动沿用；也可手动立即保存',
    phonesMute: '静音耳机', phonesUnmute: '取消耳机静音', phonesMuted: '耳机已静音，其他软件仍能收到麦克风',
    limiter: '输出削波时请降低音量', pending: '设备选择尚未应用，点击右上方“应用设备并开始监听”连接。',
    keep: '已有混音仍在工作；进入此页不会自动改变连接。',
    details: '更多通道、EQ 和路由请使用顶部“高级混音”。',
    noDevice: '没有找到设备，请连接设备后刷新。', live: '真实音频', error: '设备连接失败',
    sharingConnecting: '正在连接麦克风、虚拟音频线并设置 Windows 默认录音设备…',
    sharingRestoring: '正在关闭共享并恢复原来的 Windows 默认麦克风…',
    sharingOff: '勾选开关即可自动连接并生效，无需再点顶部的“应用”。',
    sharingInactive: '共享尚未生效，请检查设备后关闭并重新开启共享。',
    sharingReady: '已生效：其他软件选择“默认设备”或 CABLE Output，即可收到增强后的麦克风。',
    sharingMuted: '共享已连接，麦克风或共享输出当前已静音。取消静音后，其他软件才能收到声音。',
  },
  en: {
    eyebrow: 'Start with one microphone', title: 'Turn up your mic. Hear it in your headphones.',
    subtitle: 'Choose devices → adjust your microphone → start monitoring.',
    microphone: 'Choose your microphone', gain: 'Adjust microphone volume', output: 'Listen in headphones',
    inputDevice: 'Microphone device', outputDevice: 'Headphones / output device', chooseInput: 'Select your microphone', chooseOutput: 'Select your headphones',
    inputChannel: 'Microphone channel', outputChannel: 'Output channels', channel: 'Channel', default: 'Default',
    gainHelp: 'Drag right to boost the microphone, up to +30 dB. Try +6 dB, then speak and adjust; back off if the meter turns red.',
    outputHelp: 'Changes playback volume here. It does not change the mic volume received by other apps.',
    inputHelp: 'A single microphone usually uses channel 1. This uses input 1 of the advanced mixer.',
    inputLevel: 'Processed level', outputLevel: 'Monitor output level', muted: 'Microphone muted', mute: 'Mute microphone', unmute: 'Unmute',
    reset: 'Reset to 0 dB', boost: 'Boost 3 dB', micGain: 'Microphone volume', monitorGain: 'Headphone volume',
    start: 'Start monitoring this microphone', apply: 'Apply devices and start monitoring', stop: 'Stop monitoring', busy: 'Connecting devices…',
    ready: 'Connected. Speak to listen.', stopped: 'Monitoring is off', paused: 'Microphone muted. Unmute to listen.',
    retry: 'Reconnect devices and start monitoring',
    preview: 'Demo preview · no real audio capture or playback', fallback: 'No live audio connection. Check your devices.',
    note: 'Starting monitoring connects only this microphone to the headphones and disables other sends. Undo restores your previous mix.',
    headphones: 'Use headphones to prevent feedback from your speakers.',
    external: 'Sharing automatically connects the boosted mic and sets the Windows default input. Set target apps to "Default" or CABLE Output; apps pinned to another microphone need to be switched.',
    save: 'Save settings', undo: 'Undo', refresh: 'Refresh devices', saved: 'Changes are saved automatically and restored on next launch',
    phonesMute: 'Mute headphones', phonesUnmute: 'Unmute headphones', phonesMuted: 'Headphones muted. Other apps still receive the microphone.',
    limiter: 'Lower the volume if the output clips', pending: 'Device changes are pending. Use Apply devices and start monitoring above.',
    keep: 'Your existing mix keeps running. Opening this view does not change connections.',
    details: 'Use Advanced mixer above for more channels, EQ and routing.',
    noDevice: 'No devices found. Connect your devices and refresh.', live: 'Live audio', error: 'Device connection failed',
    sharingConnecting: 'Connecting the microphone, virtual cable, and Windows default input…',
    sharingRestoring: 'Turning sharing off and restoring the previous Windows microphone…',
    sharingOff: 'Enable the switch to connect automatically. No extra Apply click is needed.',
    sharingInactive: 'Sharing is not active. Check your devices, then turn sharing off and on again.',
    sharingReady: 'Active: set other apps to "Default" or CABLE Output to receive the boosted microphone.',
    sharingMuted: 'Sharing is connected, but the microphone or sharing output is muted. Unmute to send audio to other apps.',
  },
} as const

type Props = {
  project: Project; devices: DeviceLists; engine: EngineStatus | null; locale: Locale
  onGain: (db: number) => void; onOutputGain: (db: number) => void; onMute: () => void; onOutputMute: () => void
  onMonitor: (selection: MicSelection, enabled: boolean, shareWithApps: boolean) => Promise<void>
  onSharing: (selection: MicSelection, enabled: boolean) => Promise<void>
  onOpenSoundSettings: () => Promise<void>; onOpenCablePage: () => Promise<void>; onInstallCable: () => Promise<void>
  systemAudio: SystemAudioStatus; onSystemAudio: (enabled: boolean) => Promise<void>
  microphoneSharing: MicrophoneSharingStatus
  onSave: () => void; onUndo: () => void; onRefresh: () => Promise<void>
}

export function MicrophoneWorkspace({ project, devices, engine, locale, onGain, onOutputGain, onMute, onOutputMute, onMonitor, onSharing, onOpenSoundSettings, onOpenCablePage, onInstallCable, systemAudio, onSystemAudio, microphoneSharing, onSave, onUndo, onRefresh }: Props) {
  const hasMeterFrame = useMeterSelector(meters => meters.seq > 0)
  const t = copy[locale]
  const input = project.inputs[0]
  const bus = project.buses[0]
  const inputs = devices.inputs.filter(isPhysicalMicrophone)
  const outputs = devices.outputs.filter(device => device.id !== 'null-output')
  const virtualOutputs = sortVirtualCableOutputs(outputs)
  const [inputId, setInputId] = useState(input.deviceId)
  const [outputId, setOutputId] = useState(bus.deviceId)
  const [inputChannel, setInputChannel] = useState(input.channels[0] ?? 0)
  const [outputChannel, setOutputChannel] = useState(bus.channels[0] ?? 0)
  const [sharingTarget, setSharingTarget] = useState<boolean | null>(null)
  const sharingRequest = useRef(false)
  const [virtualOutputId, setVirtualOutputId] = useState(() => virtualOutputs.find(device => device.id === project.buses[1]?.deviceId)?.id ?? virtualOutputs[0]?.id ?? '')
  const [operationBusy, setBusy] = useState(false)
  const starting = !engine || engine.backend === 'Starting' || devices.backend === 'Starting'
  const busy = operationBusy || starting
  const sharingBusy = sharingTarget !== null
  const [systemBusy, setSystemBusy] = useState(false)
  const [installState, setInstallState] = useState<'idle' | 'running' | 'launched'>('idle')
  const [failure, setFailure] = useState('')
  useEffect(() => { setInputId(input.deviceId); setInputChannel(input.channels[0] ?? 0) }, [input.deviceId, input.channels[0]])
  useEffect(() => { setOutputId(bus.deviceId); setOutputChannel(bus.channels[0] ?? 0) }, [bus.deviceId, bus.channels[0]])
  const sharedNow = microphoneSharing.autoStart || isMicSharedWithApps(project)
  const shareWithApps = sharingTarget ?? sharedNow
  useEffect(() => {
    setVirtualOutputId(current => {
      const activeId = project.buses[1]?.deviceId
      if (sharedNow && virtualOutputs.some(device => device.id === activeId)) return activeId
      return virtualOutputs.some(device => device.id === current) ? current : virtualOutputs[0]?.id ?? ''
    })
  }, [devices.outputs, project.buses[1]?.deviceId, sharedNow])
  const selectedInput = inputs.find(device => device.id === inputId)
  const selectedOutput = outputs.find(device => device.id === outputId)
  const pending = inputId !== input.deviceId || outputId !== bus.deviceId
    || inputChannel !== (input.channels[0] ?? 0) || outputChannel !== (bus.channels[0] ?? 0)
    || shareWithApps !== isMicSharedWithApps(project)
    || (shareWithApps && virtualOutputId !== project.buses[1]?.deviceId)
  const connected = isSingleMicMonitor(project)
  const live = Boolean(engine?.running && engine.backend.toLowerCase().includes('wasapi') && hasMeterFrame)
  const demo = engine?.backend === 'Demo'
  const eligible = Boolean(selectedInput && selectedOutput
    && inputChannel >= 0 && inputChannel < selectedInput.channels
    && outputChannel >= 0 && outputChannel < Math.max(1, selectedOutput.channels - 1))
  const active = connected && live && !input.mute
  const zh = locale === 'zh'
  const installCable = async () => {
    setInstallState('running')
    setFailure('')
    try { await onInstallCable(); setInstallState('launched') }
    catch (reason) { setFailure(String(reason)); setInstallState('idle') }
  }
  const toggle = async () => {
    setBusy(true)
    setFailure('')
    try {
      await onMonitor({ inputDeviceId: inputId, outputDeviceId: outputId, inputChannel, outputChannel, virtualOutputDeviceId: virtualOutputId }, !connected || pending || !live, shareWithApps)
    } catch (reason) { setFailure(String(reason)) }
    finally { setBusy(false) }
  }
  const applySharing = async (enabled: boolean, cableId = virtualOutputId) => {
    if (sharingRequest.current) return
    sharingRequest.current = true
    setBusy(true)
    setSharingTarget(enabled)
    setFailure('')
    try {
      await onSharing({ inputDeviceId: inputId, outputDeviceId: outputId, inputChannel, outputChannel, virtualOutputDeviceId: cableId }, enabled)
    } catch (reason) {
      setFailure(String(reason))
    } finally { sharingRequest.current = false; setSharingTarget(null); setBusy(false) }
  }
  return <main className="microphone-workspace">
    {systemAudio.active && <section className="system-audio-active-notice"><p>{locale === 'zh' ? '系统声音采集已启用。麦克风首页的设置已暂停；请到高级混音编辑系统采集的音量、EQ 和路由，或点下方"停止系统声音采集"后继续使用麦克风。' : 'System audio capture is active. Microphone settings are paused. Edit system capture volume, EQ, and routing in Advanced Mixer, or stop system capture below to return to microphone mode.'}</p></section>}
    <header className="microphone-heading">
      <div><span className="eyebrow">{systemAudio.active ? (locale === 'zh' ? '系统声音处理中' : 'Processing system audio') : t.eyebrow}</span><h1>{systemAudio.active ? (locale === 'zh' ? '系统声音采集' : 'System Audio Capture') : t.title}</h1><p>{systemAudio.active ? (locale === 'zh' ? '正在采集 Windows 播放声音并处理' : 'Capturing and processing Windows playback audio') : t.subtitle}</p></div>
      <div className="microphone-header-tools"><div className="microphone-actions">
        <button className="secondary-button" onClick={onUndo} disabled={busy || systemAudio.active}><RotateCcw size={15} />{t.undo}</button>
        <button className="secondary-button" title={t.saved} onClick={onSave} disabled={busy || systemAudio.active}><Save size={15} />{t.save}</button>
      </div><button className={'primary-button microphone-monitor-button' + (connected && !pending && live && !systemAudio.active ? ' monitoring' : '')} disabled={busy || ((!connected || pending || !live) && !eligible) || systemAudio.active} onClick={() => void toggle()}><Headphones size={18} />{busy ? t.busy : connected && !pending && live ? t.stop : !live && connected ? t.retry : pending ? t.apply : t.start}</button></div>
    </header>
    {(!connected || pending) && !systemAudio.active && <p className="microphone-setup-notice">{t.note}</p>}
    {!systemAudio.active && <div className="microphone-cards">
      <section className="microphone-card device-card">
        <div className="microphone-step"><span>1</span><Mic size={19} /><h2>{t.microphone}</h2></div>
        <label className="simple-device"><span>{t.inputDevice}</span><select aria-label={t.inputDevice} disabled={busy} value={selectedInput ? inputId : ''} onChange={event => { setInputId(event.target.value); setInputChannel(0) }}>
          <option value="" disabled>{t.chooseInput}</option>{inputs.map(device => <option key={device.id} value={device.id}>{device.name}{device.isDefault ? ' · ' + t.default : ''}</option>)}
        </select></label>
        <label className="simple-device channel-device"><span>{t.inputChannel}</span><select aria-label={t.inputChannel} value={selectedInput && inputChannel < selectedInput.channels ? inputChannel : ''} disabled={!selectedInput || busy} onChange={event => setInputChannel(Number(event.target.value))}>
          {!selectedInput && <option value="">{t.channel}</option>}{Array.from({ length: selectedInput?.channels ?? 0 }, (_, channel) => <option key={channel} value={channel}>{t.channel} {channel + 1}</option>)}
        </select></label>
        <p className="microphone-help">{t.inputHelp}</p>
        <button className="device-refresh" disabled={busy} onClick={async () => { setBusy(true); setFailure(''); try { await onRefresh() } catch (reason) { setFailure(String(reason)) } finally { setBusy(false) } }}><RefreshCw size={14} />{t.refresh}</button>
        {!starting && !inputs.length && <p className="microphone-warning">{t.noDevice}</p>}
      </section>
      <section className="microphone-card gain-card">
        <div className="microphone-step"><span>2</span><Volume2 size={19} /><h2>{t.gain}</h2></div>
        <div className="microphone-gain"><output htmlFor="microphone-volume">{input.gainDb > 0 ? '+' : ''}{input.gainDb.toFixed(1)}<small>dB</small></output><span>{t.micGain}</span></div>
        <input id="microphone-volume" aria-label={t.micGain} className="microphone-slider" type="range" min={MIC_GAIN_MIN_DB} max={MIC_GAIN_MAX_DB} step="0.5" value={input.gainDb} disabled={busy} onChange={event => onGain(Number(event.target.value))} onDoubleClick={() => onGain(0)} />
        <div className="microphone-slider-scale"><span>{MIC_GAIN_MIN_DB} dB</span><span>0</span><span>+{MIC_GAIN_MAX_DB} dB</span></div>
        <p className="microphone-help">{t.gainHelp}</p>
        <div className="microphone-quick-actions"><button className="secondary-button" disabled={busy || input.gainDb <= MIC_GAIN_MIN_DB} onClick={() => onGain(Math.max(MIC_GAIN_MIN_DB, input.gainDb - 3))}>−3 dB</button><button className="secondary-button" disabled={busy || input.gainDb >= MIC_GAIN_MAX_DB} onClick={() => onGain(Math.min(MIC_GAIN_MAX_DB, input.gainDb + 3))}>+3 dB</button><button className="secondary-button" disabled={busy} onClick={() => onGain(0)}>{t.reset}</button></div>
        <InputMicLevel label={t.inputLevel} index={0} />
        <button className={'microphone-mute' + (input.mute ? ' muted' : '')} aria-pressed={input.mute} disabled={busy} onClick={onMute}>{input.mute ? <VolumeX size={17} /> : <Mic size={17} />}{input.mute ? t.unmute : t.mute}</button>
      </section>
      <section className="microphone-card output-card">
        <div className="microphone-step"><span>3</span><Headphones size={19} /><h2>{t.output}</h2></div>
        <label className="simple-device"><span>{t.outputDevice}</span><select aria-label={t.outputDevice} value={selectedOutput ? outputId : ''} disabled={busy} onChange={event => { setOutputId(event.target.value); setOutputChannel(0) }}>
          <option value="" disabled>{t.chooseOutput}</option>{outputs.map(device => <option key={device.id} value={device.id}>{device.name}{device.isDefault ? ' · ' + t.default : ''}</option>)}
        </select></label>
        <label className="simple-device channel-device"><span>{t.outputChannel}</span><select aria-label={t.outputChannel} value={selectedOutput && outputChannel < Math.max(1, selectedOutput.channels - 1) ? outputChannel : ''} disabled={!selectedOutput || busy} onChange={event => setOutputChannel(Number(event.target.value))}>
          {!selectedOutput && <option value="">{t.channel}</option>}{Array.from({ length: selectedOutput ? Math.max(1, selectedOutput.channels - 1) : 0 }, (_, channel) => <option key={channel} value={channel}>{channel + 1}{selectedOutput && selectedOutput.channels > 1 ? ' / ' + (channel + 2) : ''}</option>)}
        </select></label>
        <label className="headphone-volume" htmlFor="headphone-volume"><span>{t.monitorGain}</span><output>{bus.faderDb > 0 ? '+' : ''}{bus.faderDb.toFixed(1)} dB</output></label>
        <input id="headphone-volume" aria-label={t.monitorGain} className="microphone-slider" type="range" min="-24" max="12" step="0.1" value={bus.faderDb} disabled={busy} onChange={event => onOutputGain(Number(event.target.value))} />
        <BusMicLevel label={t.outputLevel} index={0} />
        <button className={'microphone-mute' + (bus.mute ? ' muted' : '')} aria-pressed={bus.mute} disabled={busy} onClick={onOutputMute}>{bus.mute ? <VolumeX size={17} /> : <Headphones size={17} />}{bus.mute ? t.phonesUnmute : t.phonesMute}</button>
        {bus.mute && <p className="microphone-help">{microphoneSharing.active ? t.phonesMuted : zh ? '本机监听已静音。开启下方共享后，其他软件仍可收到麦克风。' : 'Local monitoring is muted. Enable sharing below to send your mic to other apps.'}</p>}
        <p className="microphone-help">{t.outputHelp}</p>
        {!starting && !outputs.length && <p className="microphone-warning">{t.noDevice}</p>}
      </section>
    </div>}
    {systemAudio.active && <div className="system-audio-mixer-notice">
      <p>{locale === 'zh' ? '系统采集启用时，麦克风首页的设置已暂停。请在顶部菜单的"高级混音"中调整系统采集的音量、EQ、路由和其他参数。' : 'Microphone settings are unavailable during system audio capture. Adjust volume, EQ, routing, and other parameters in the "Advanced Mixer" from the top menu.'}</p>
    </div>}
    <section className="system-audio-control">
      <div className="system-audio-copy"><h2>{locale === 'zh' ? '系统声音免驱动采集' : 'Capture system audio without a driver'}</h2><p>{locale === 'zh' ? '通过 Windows WASAPI 回环采集系统混音，要求 Windows 内部版本 20348 或更新版本。Faderry 不会切换默认播放设备，也不需要安装虚拟声卡。系统原声仍会照常播放，处理后的声音会另行输出；若两路使用同一设备，可能听到延迟重叠。' : 'Captures the Windows audio mix through WASAPI loopback and requires Windows build 20348 or later. Faderry does not change your default playback device or require a virtual audio driver. Original audio continues to play while Faderry outputs a processed copy; using the same output for both can cause a delayed duplicate.'}</p>{systemAudio.sourceName && <small>{locale === 'zh' ? '采集源：' : 'Capture source: '}{systemAudio.sourceName}</small>}{systemAudio.outputName && <small>{locale === 'zh' ? '处理后输出：' : 'Processed output: '}{systemAudio.outputName}</small>}</div>
      <div className="system-audio-actions"><div className={'system-audio-state' + (systemAudio.active ? ' active' : '')}><i />{systemAudio.active ? (locale === 'zh' ? '正在采集系统声音' : 'Capturing system audio') : (locale === 'zh' ? '系统声音采集未开启' : 'System audio capture is off')}</div><button className="primary-button" disabled={busy || systemBusy || (!systemAudio.available && !systemAudio.active)} onClick={async () => { setSystemBusy(true); try { await onSystemAudio(!systemAudio.active) } finally { setSystemBusy(false) } }}>{systemBusy ? (locale === 'zh' ? '正在切换…' : 'Switching…') : systemAudio.active ? (locale === 'zh' ? '停止系统声音采集' : 'Stop system capture') : (locale === 'zh' ? '开始免驱动采集' : 'Start driver-free capture')}</button></div>
    </section>
    {!systemAudio.active && <>
    <section className="app-sharing">
      <div className="app-sharing-heading"><div><h2>{zh ? '让所有软件都用增强后的麦克风' : 'Use the boosted microphone in every app'}</h2><p>{zh ? '开启后会自动连接麦克风和虚拟音频线，并把 CABLE Output 设为 Windows 默认麦克风和默认通讯麦克风，无需再点“应用”。关闭共享或正常退出时恢复原来的默认麦克风。' : 'Enable this to connect your microphone and virtual cable, then set CABLE Output as the Windows default and communications microphone. No extra Apply click is needed. Turning sharing off or quitting normally restores the previous default microphone.'}</p></div><label className="app-sharing-toggle"><input type="checkbox" checked={shareWithApps} onChange={event => void applySharing(event.target.checked)} disabled={busy || systemBusy || (!virtualOutputs.length && !sharedNow)} /><span>{zh ? '所有软件使用增强后的麦克风' : 'Use the boosted mic everywhere'}</span></label></div>
      {!starting && !virtualOutputs.length && <div className="app-sharing-install">
        <p>{installState === 'launched'
          ? (zh ? '安装程序已启动：在弹出的窗口中点“Install Driver”，完成后点“刷新设备”。部分电脑需要重启后才会出现 CABLE 设备。' : 'The installer is open. Choose "Install Driver", then refresh devices. Some PCs need a restart before CABLE devices appear.')
          : (zh ? '需要先安装免费的虚拟麦克风驱动 VB-CABLE（约 1 MB，来自 VB-Audio 官方）。安装时 Windows 会请求管理员权限。' : 'Install the free VB-CABLE virtual microphone driver from VB-Audio first. Windows will ask for administrator permission.')}</p>
        <div className="app-sharing-controls">
          <button className="primary-button" onClick={() => void installCable()} disabled={busy || installState === 'running'}><Download size={15} />{installState === 'running' ? (zh ? '正在下载…' : 'Downloading…') : (zh ? '一键安装 VB-CABLE' : 'Install VB-CABLE')}</button>
          <button className="secondary-button" onClick={async () => { setBusy(true); try { await onRefresh() } finally { setBusy(false) } }} disabled={busy}><RefreshCw size={15} />{t.refresh}</button>
          <button className="secondary-button" onClick={() => void onOpenCablePage()} disabled={busy}><ArrowRight size={15} />{zh ? '官网手动下载' : 'Download manually'}</button>
        </div>
      </div>}
      {shareWithApps && <div className="app-sharing-controls">
        <label className="simple-device"><span>{zh ? '虚拟音频线输出' : 'Virtual audio cable output'}</span><select value={virtualOutputId} onChange={event => void applySharing(true, event.target.value)} disabled={busy || !virtualOutputs.length}><option value="" disabled>{zh ? '选择虚拟音频线' : 'Select a virtual cable'}</option>{virtualOutputs.map(device => <option key={device.id} value={device.id}>{device.name}</option>)}</select></label>
        <button className="secondary-button" onClick={() => void onOpenSoundSettings()} disabled={busy}><ArrowRight size={15} />{zh ? '打开 Windows 声音设置' : 'Open Windows sound settings'}</button>
      </div>}
      <p className={'app-sharing-limit' + (!sharingBusy && shareWithApps && microphoneSharing.active && live ? ' app-sharing-live' : '')} role="status" aria-live="polite">{demo ? t.preview : sharingBusy ? shareWithApps ? t.sharingConnecting : t.sharingRestoring : shareWithApps && microphoneSharing.active && live ? <><Check size={15} />{input.mute || project.buses[1]?.mute ? t.sharingMuted : t.sharingReady}</> : shareWithApps ? t.sharingInactive : t.sharingOff}</p>
      {!demo && shareWithApps && !sharingBusy && (!microphoneSharing.active || !live) && <button className="secondary-button" disabled={busy} onClick={() => void applySharing(true)}><RefreshCw size={15} />{zh ? '重新连接共享' : 'Reconnect sharing'}</button>}
      {shareWithApps && microphoneSharing.active && <BusMicLevel label={zh ? '发送给其他软件的电平' : 'Level sent to other apps'} index={1} />}
      {failure && <p className="microphone-warning" role="alert">{t.error}: {failure}</p>}
    </section>
    <section className="microphone-monitor">
      <div className="microphone-monitor-heading"><div className={'microphone-state' + (active && !bus.mute ? ' active' : '')}><i />{demo ? t.preview : connected ? input.mute ? t.paused : live ? bus.mute ? (zh ? '本机监听已静音' : 'Local monitoring is muted') : t.ready : t.fallback : t.stopped}</div></div>
      <div className="microphone-signal-path" aria-label={t.subtitle}><span><Mic size={15} />{selectedInput?.name ?? t.microphone}</span><ArrowRight size={17} /><span>{t.micGain} {input.gainDb.toFixed(1)} dB</span><ArrowRight size={17} /><span><Headphones size={15} />{selectedOutput?.name ?? t.output}</span></div>
      <p>{pending ? t.pending : !connected ? t.keep : t.headphones}</p>
      {engine?.error && !demo && <p className="microphone-warning" role="status">{engine.error}</p>}
      <LimiterWarning text={t.limiter} />
    </section>
    <footer className="microphone-footnote"><Check size={15} /><div>{t.external}<small>{t.details}</small></div></footer>
    </>}
  </main>
}

function InputMicLevel({ label, index }: { label: string; index: number }) {
  const value = useMeterSelector(meters => meters.inputs[index]?.peakDb ?? -120)
  return <MicLevel label={label} value={value} />
}

function BusMicLevel({ label, index }: { label: string; index: number }) {
  const value = useMeterSelector(meters => meters.buses[index]?.peakDb ?? -120)
  return <MicLevel label={label} value={value} />
}

function LimiterWarning({ text }: { text: string }) {
  const clipping = useMeterSelector(meters => (meters.buses[0]?.peakDb ?? -120) >= 0)
  return clipping ? <p className="microphone-warning">{text}</p> : null
}

function MicLevel({ label, value }: { label: string; value: number }) {
  const db = Number.isFinite(value) ? value : -120
  const level = Math.max(0, Math.min(100, (db + 60) / 60 * 100))
  return <div className="microphone-level"><div><span>{label}</span><output>{db <= -60 ? '−∞ dBFS' : db.toFixed(1) + ' dBFS'}</output></div><div className={'microphone-level-track' + (db >= 0 ? ' clipping' : '')} role="meter" aria-label={label} aria-valuemin={-60} aria-valuemax={0} aria-valuenow={Math.max(-60, Math.min(0, db))}><i style={{ transform: 'scaleX(' + level / 100 + ')' }} /></div></div>
}
