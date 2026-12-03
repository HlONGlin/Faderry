> 历史资料：本文保留早期策划与交付背景，可能包含已过时的范围、环境及操作说明。当前版本以仓库根目录 README.md、CHANGELOG.md 和 docs/ 中的使用与构建文档为准。

# MixDesk X 1.42.000 逆向笔记

> 目标产物：把"这个软件到底怎么做的、有什么、缺什么"写成可复用的证据集，作为 Faderry 的功能与架构输入。
> 方法：静态分析（字符串/符号/i18n 抽取）+ 官方 README 交叉验证。**没有**做动态调试、没有 patch、没有绕过授权。
> 数据来源产物：`06_数据/strings_raw.txt`（139,319 行）、`06_数据/i18n_keys.md`（233 键）、`06_数据/go_symbols.md`（3 包 / 88 方法 / 83 函数）

---

## 1. 样本与识别

| 项 | 值 |
|---|---|
| 文件 | `E:\工具\MixDesk X\MixDesk X.exe` |
| 大小 / 时间 | 14.4 MB / 2026-10-26（安装于 2026-11-03） |
| PE 版本资源 | FileVersion `1.42.42.0`；卸载项显示 `1.42.000` |
| 技术栈 | **Go 1.2x + Wails v2**（`wails.Callback`、`window.go.main.App.*`、`frontend/dist/index.html` 内嵌） |
| 音频库 | `github.com/gen2brain/malgo v0.11.25`（miniaudio） |
| 托盘 | `github.com/energye/systray v1.0.3` |
| 许可服务 | Keygen.sh `https://api.keygen.sh/v1/accounts/519643fd-dfdf-45dd-a949-888179da6bf3` |
| 发布源 | `https://api.github.com/repos/adelvo-software/MixDeskX/releases/latest`、`https://adelvo.io/updates/mdx.json`、`https://adelvo.de/updates/mdx.json` |
| 购买页 | `https://adelvo.io/buy/mdxp` |

配置文件位置：`%APPDATA%\MixDeskX\`（本机观测：仅 `settings.json`，无 `license.json`、无试用标记）

```json
{ "sampleRate": 48000, "bufferFrames": 512, "wakeDB": -55,
  "eco": false, "winW": 920, "winH": 660 }
```

---

## 2. 模块边界（Go 包 = 架构分层）

| 包 | 职责 | 代表性符号 | 值得抄/警惕 |
|---|---|---|---|
| `mdx/dsp` | 纯 DSP：Biquad（low/high/shelf/peak）、EQ31、Crossover、DelayLine、Limiter、Loudness(BS.1770)、FeedbackProcessor、RTA、PinkNoise、Chirp+FFT、Pan | `NewEQ`、`NewCrossover`、`BuildChirp`、`FindChirpArrival`、`(*Loudness).gated`、`absInt` | 抄：把测量（chirp+匹配滤波）做成 dsp 层能力；警惕：`absInt` 这类小工具说明没有统一数值层 |
| `mdx/engine` | 设备与流：malgo 上下文、共享/独占流、环缓冲、sinc 重采样、漂移控制、SCK 逐应用抓取、RTP/SAP/SDP 组播、XP 音量 COM、系统默认输出切换 | `openShared`、`startSCKCapture`、`newSincResampler`、`newDriftCtl`、`buildSDP/parseSAP`、`SetSystemDefaultOutput` | 抄：漂移控制 + 重采样做网络音频；抄：SCK/ProcessLoopback 双平台抓取；警惕：`_Cfunc_mdx_procloop_start` 说明实时循环是 C，跨语言边界是必要的 |
| `mdx/clap` | CLAP 插件宿主（C ABI 直调，进程内） | `mdx_clap_open`、`mdx_process2`、`mdx_param_value`、`mdx_state_save` | 抄：`HasGUI/probeGUI` 的异步探测；**不抄**：进程内加载（崩全崩） |
| `main` | 应用层：Wails 绑定 88 个 `(*App)` 方法、托盘、热键、更新、许可、预设、控制 HTTP、自动 EQ 编排 | 见 `06_数据/go_symbols.md` | 抄：方法命名即 API（`SetBus`/`UpdateChannel`/`ExportIR`）；警惕：main 包吃掉太多职责（88 个方法一锅炖） |

**关键结论**：它的分层是对的（dsp / engine / host / app），但 **app 层过肥**、**插件层过薄**。Faderry 直接把 app 层拆成 `graph` + `control` + `apps/desktop`，插件层独立成进程。

---

## 3. 信号链还原（由方法名与 i18n 文案推导）

```
[输入设备 / 逐应用 SCK / 网络输入 / 虚拟设备]
   │  capture thread (malgo shared or exclusive, 32f)
   ▼
[Channel]  lowCut(40–160, 12/24dB) → EQ(2/3/11/31 图形 + 编辑器模态)
           → FeedbackNotches(动态/固定) → FX 槽(CLAP, 可多实例)
           → PFL 抽头 → Pan → Gain → Fader → VU/LUFS
   │  路由：以"总线编号位图"实现（busLoop 位掩码，见前端 `busLoop&1<<index`）
   ▼
[Bus]      XOVER(LP/HP/BP + LR12/24/48) → EQ31 → FX 槽 → Delay(0–1000ms)
           → 安全限幅器(GR 表) → 输出设备（可多声道逐对） → VU/LUFS
           ↘ CUE/PFL 独立输出条（自带设备/EQ/限幅，不占总线）
           ↘ 录音？→ 无（缺失）
           ↘ 网络输出（Pro：Direct / AES67 组播）
```

**环回保护**：`loop.bus/loop.ch` 两段文案说明它检测"输入源 == 该总线输出设备"就自动断开路由，防止自激。这是必须抄的安全设计。

---

## 4. 功能全集（证据表）

| 域 | 能力 | 证据（键/符号） |
|---|---|---|
| 输入 | 任意采集设备、逐应用抓取、全系统 tap、单声道/立体声、多声道逐对 | `group.apps`、`ListSCKApps`、`SCKRequestAccess`、`in.chTitle`、`in.stereo/in.mono` |
| 通道处理 | 增益/声像（可 in/out 旁通）、2/3/11/31 段 EQ、CLAP 链、低切、反馈抑制、静音/独奏/PFL、推子、表头 | `eq.edit`、`eq.calHint`、`eq.fbkHint`、`eq.fbkModeHint` |
| 总线 | 独立设备、EQ、CLAP、延时 0–1000 ms、限幅器+GR、推子、VU、OS 音量滑块（mac） | `out.chTitle`、`out.proTitle`、`foot.srTitle` |
| 分频 | LP·SUB / HP·TOP / BP·MID，LR 12/24/48 dB/oct | `NewCrossover`、README X-OVER |
| 测量 | 粉噪 Auto-EQ（31 段）、啁啾 ALIGN（FFT 匹配滤波，一键加延时）、UMIK/REW 校准文件 | `RunAutoEQ`、`MeasureAlignment`、`LoadMicCalibration`、`parseCalFile` |
| IR | 导出校正曲线为 24-bit 单声道 WAV（最小相位，44.1/48/96），可并入 cab IR（Pro） | `ExportIR`、`ir.pro`、`ir.cab` |
| 响度 | PEAK/LUFS 双模、M/S/I/LRA/TruePeak(4×)、目标线 | `lufs.*`、`(*Loudness)` |
| 插件 | CLAP 多槽、原生 GUI、通用参数编辑器、一键装 Airwindows 包 | `mdx/clap.*`、`InstallFXPack` |
| 网络 | Direct / AES67 组播、SAP/SDP 发现、漂移补偿、20–200 ms 缓冲、保活 | `net.*`（41 键）、`buildRTP`、`parseSDP` |
| 控制 | 全局热键（后台有效）、HTTP API、Companion/Stream Deck 导出、迷你混音 | `ctl.*`（46 键）、`controlHTTPApply`、`SaveCompanionConfig` |
| 常驻 | 托盘、关窗隐藏（`OnBeforeClose` + `HideWindow`）、Eco、watchdog 自愈、防睡眠 | `HideWindow`、`SetEcoMode`、`StartWatchdog`、`HealCount`、`awake.*` |
| 其它 | 预设、自动加载上次、16 语言、EULA 滚动、自动更新 + Authenticode 校验、虚拟设备探测（Adelvo 驱动 / VB-Cable / pactl） | `SavePreset`、`LoadPreset`、`alert.driver`、`alert.cable`、`verifyAuthenticode` |

---

## 5. 授权与付费墙（重要，Faderry 的反面教材）

- **在线校验**：Keygen.sh，key 形态 `MDXP-XXXX-XXXX-…`（正则 `^MDXP(-[A-Z0-9]{4}){8}$`）。
- **本地状态**：`license.json` + 试用标记（`trialStart`/`readTrialMarker`/`trialMarkerPaths`）+ `proActiveCached` 缓存 + 机器指纹 `hardwareID/platformUUID`。
- **错误态**：格式错/被拒/超激活数/离线/需联网确认/系统时钟回拨/保存失败 —— 共 7 种，文案齐全（说明授权逻辑做得细）。
- **免费边界**：输入 1–2、输出 1–2 免费；**输入/输出第 3 路起**需要 Pro；IR 导出需 Pro；网络音频需 Pro。$19 一次性 / 2 机 / 14 天试用。
- **判定位置**：后端 `main.inChanLocked` 只被通道增改路径引用；`ExportIR` 与网络开关各自判定。前端 `proActive` 只作为 props 传给通道条/总线条 → **只有"第几路"被锁，功能本身没锁**（这也是上次问答的结论）。

> 对 Faderry 的启示：技术实现完全一样简单，但**把闸门放在最基础的通道数上，等于主动制造差评**。我们要把闸门放在"边际成本高"的东西上（网络、多机、AI 模型、沙箱、多轨）。

---

## 6. 缺失能力清单（差异化靶子）

| # | MixDesk X 没有 | 影响面 | Faderry 对应 |
|---|---|---|---|
| 1 | VST3 / AU / LV2 | 绝大多数商业插件用户 | M2 进程外宿主 |
| 2 | 插件进程隔离/崩溃恢复 | 稳定性口碑 | M2 |
| 3 | ASIO（输入输出 + 虚拟 ASIO 多客户端） | 音乐人、低延迟 | M4 |
| 4 | 录音 / 回放 / 多轨 / clip | 播客、现场返听 | M4 |
| 5 | Aux Send/Return、Group/VCA、Sidechain | 真调音台语义 | M4 |
| 6 | 路由矩阵视图 | >6 总线不可用 | M1 |
| 7 | 场景 / 快照 / morph / 自动化 | 演出换场 | M4 |
| 8 | 逐应用**音量**控制（只有抓取，没有独立音量） | 直播最常用 | M1（低成本高感知） |
| 9 | 门 / 压缩 / 去齿音等内置动态 | 只有 limiter 与 CLAP | M3 |
| 10 | FIR 导入 / 线性相位分频 / 卷积（只有 IIR 与 IR 导出） | 房间校正上限 | M3 |
| 11 | 192 kHz / float64 / Dither | 母带与测量场景 | P2 |
| 12 | 移动端 App（仅 HTTP + Companion 导出） | 现场遥控 | M5 |
| 13 | 浅色主题 / 可停靠布局 / 命令面板 / 高 DPI 打磨 | "美观"诉求 | M1–M6 |
| 14 | Headless / 服务化部署 | 小主机当处理器 | P2 |
| 15 | 开放工程格式 + CLI | 自动化生态 | P0（JSON + CLI 很便宜） |

---

## 7. 复现方式

```powershell
# 依赖：Python 3.11+（无第三方包）
python 02_脚本\extract_features.py "E:\工具\MixDesk X\MixDesk X.exe"

# 输出
#   06_数据/strings_raw.txt   全部可打印字符串（UTF-8）
#   06_数据/i18n_keys.json    233 个 i18n 键（英文口径）
#   06_数据/i18n_keys.md      按前缀分组，便于做功能清单
#   06_数据/go_symbols.md     Go 包 / (*App) 方法 / 顶层函数
```

抽取脚本用 UTF-8 宽容解码 + "英文得分"启发式在多语言包里挑英文文案；个别键会落到别的语言，键名本身可靠。若要 100% 精确，可只取 bundle 里第一个语言对象（英文）——见脚本注释。

---

## 8. 参考

- 官方仓库与功能说明：<https://github.com/adelvo-software/MixDeskX>（README，master 分支）
- 官网/手册：<https://adelvo.io/mix-desk-x>、<https://adelvo.io/mix-desk-x/manual/>
- 配套驱动（macOS，基于 BlackHole）：<https://github.com/adelvo-software/mde-audio-drivers>
