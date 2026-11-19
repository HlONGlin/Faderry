// SPDX-License-Identifier: GPL-3.0-or-later
export const copy = {
  zh: {
    workspace: '工作区', micHome: '麦克风', advancedMixer: '高级混音',
    liveInputs: '实时输入', outputBuses: '输出总线', routing: '路由', signalMatrix: '信号矩阵', inputBus: '输入 / 总线', inputToBus: '输入 × 总线', inputEq: '输入 EQ', busEq: '总线 EQ', graphicEq: '31 段图示 EQ', range: '范围', rms: 'RMS',
    product: 'Faderry', subtitle: '推子坊音频混音器', project: '工程', sources: '输入', buses: '总线',
    inspector: '检查器', mixer: '混音台', matrix: '路由矩阵', eq: '图形均衡', save: '保存', saveAs: '另存为',
    load: '打开工程', gain: '增益', pan: '声像', lowCut: '低切', phase: '相位反转', mute: '静音', solo: '独奏',
    pfl: '预推子监听', route: '路由', output: '输出', device: '设备', channel: '通道', delay: '延时', limiter: '安全限幅',
    ceiling: '限幅阈值', sampleRate: '采样率', buffer: '缓冲', cpu: 'CPU', xruns: 'XRUN', online: '音频引擎运行中',
    offline: '演示模式', light: '浅色主题', dark: '深色主题', language: '切换语言', inputChannel: '输入通道',
    busChannel: '总线', inputSettings: '输入设置', busSettings: '总线设置', audio: '音频', program: '主输出',
    mini: '迷你模式', full: '完整视图', autoStart: '开机启动', settings: '设置', command: '命令面板',
    undo: '撤销', reset: '双击推子归零', routes: '发送到总线', eqRange: '范围 ±15 dB', resetEq: '重置全部频段',
    processing: '处理链', error: '操作失败', dismiss: '关闭', saved: '工程已保存', loaded: '工程已加载',
    path: '工程文件路径', savePath: '保存路径', openPath: '打开路径', cancel: '取消', confirm: '确认',
    noScene: '当前工程没有可切换的场景', master: '主推子', compact: '紧凑视图',
  },
  en: {
    workspace: 'Workspace', micHome: 'Microphone', advancedMixer: 'Advanced mixer',
    liveInputs: 'Live inputs', outputBuses: 'Output buses', routing: 'Routing', signalMatrix: 'Signal matrix', inputBus: 'Input / bus', inputToBus: 'Input × bus', inputEq: 'Input EQ', busEq: 'Bus EQ', graphicEq: '31-band graphic EQ', range: 'Range', rms: 'RMS',
    product: 'Faderry', subtitle: 'Open-source audio mixer', project: 'Project', sources: 'Inputs', buses: 'Buses',
    inspector: 'Inspector', mixer: 'Mixer', matrix: 'Routing matrix', eq: 'Graphic EQ', save: 'Save', saveAs: 'Save as',
    load: 'Open project', gain: 'Gain', pan: 'Pan', lowCut: 'Low cut', phase: 'Phase invert', mute: 'Mute', solo: 'Solo',
    pfl: 'PFL', route: 'Route', output: 'Output', device: 'Device', channel: 'Channel', delay: 'Delay', limiter: 'Limiter',
    ceiling: 'Ceiling', sampleRate: 'Sample rate', buffer: 'Buffer', cpu: 'CPU', xruns: 'XRUN', online: 'Audio engine running',
    offline: 'Demo mode', light: 'Light theme', dark: 'Dark theme', language: 'Switch language', inputChannel: 'Input channel',
    busChannel: 'Bus', inputSettings: 'Input settings', busSettings: 'Bus settings', audio: 'Audio', program: 'Program',
    mini: 'Mini mode', full: 'Full view', autoStart: 'Launch at login', settings: 'Settings', command: 'Command palette',
    undo: 'Undo', reset: 'Double-click fader to reset', routes: 'Sends', eqRange: 'Range ±15 dB', resetEq: 'Reset all bands',
    processing: 'Signal chain', error: 'Action failed', dismiss: 'Dismiss', saved: 'Project saved', loaded: 'Project loaded',
    path: 'Project file path', savePath: 'Save path', openPath: 'Open path', cancel: 'Cancel', confirm: 'Confirm',
    noScene: 'There are no scenes in this project', master: 'Master fader', compact: 'Compact view',
  },
} as const

export type Locale = keyof typeof copy
