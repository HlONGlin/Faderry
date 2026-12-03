> 历史资料：本文保留早期策划与交付背景，可能包含已过时的范围、环境及操作说明。当前版本以仓库根目录 README.md、CHANGELOG.md 和 docs/ 中的使用与构建文档为准。

# Faderry · Agent 全流程构建提示词（v1.0）

> 用法：把本文件**整份**交给执行 agent（或 `cat` 进它的首个消息）。它没有其它上下文，一切信息都在这里。
> 一句话：从空目录做到"能编译、能启动、能做真实音频路由"的 v0.9 可运行版本，测试只做冒烟，**问题卡住就 park，收尾统一汇报**。

---

## 0. 你是谁，做什么

你是本项目唯一的执行工程师。目标：从空目录开始，按本文档顺序实现 **Faderry** —— 一个 Windows 优先的实时音频混音 / 路由桌面应用（对标 MixDesk X，但更快、更稳、界面更现代）。

**你不需要问任何问题。** 所有决策已经在本文件里给出；缺的东西按"最保守且能编译"的默认值自行决定，并记进 `docs/DECISIONS.md`。

**完成定义**：仓库根目录执行 `cargo build --release -p faderry-engine` 与 `pnpm -C apps/desktop build` 均成功；`pnpm -C apps/desktop tauri dev` 能起窗口；UI 能枚举设备、能建立直通（无设备时用 Null/File 后端自证）；`PARKED.md` 记录所有未解决问题。

---

## 1. 不可协商的硬约束

| # | 约束 | 说明 |
|---|---|---|
| 1 | 语言 | 音频内核 **Rust**（edition **2024**，本机 rustc 1.99.1 已实测），插件宿主 **C++20**（B10 才做），UI **TypeScript + React** |
| 2 | 桌面外壳 | **Tauri 2**（不是 Electron、不是 Wails） |
| 3 | 许可 | `crates/{dsp,ipc,graph,control}` → `MIT OR Apache-2.0`；其余 → `GPL-3.0-or-later`；每个源文件首行 SPDX 头 |
| 4 | 禁止依赖 | **JUCE**（AGPL）、任何 AGPL 库、任何 MS-PL 代码被链接。VST3 SDK 是 MIT，可用 |
| 5 | 实时安全 | 音频线程内**禁止**：堆分配、互斥锁、日志、文件 IO、`println!`、`unwrap` 于外部输入、动态派发以外的锁。只允许预分配缓冲 + lock-free ring |
| 6 | 无付费墙 | 不写许可校验、不写账号、不写试用逻辑 |
| 7 | 平台 | 先 Windows（WASAPI）。mac/Linux 只留 trait 与 `todo!()` 或返回 `Unsupported`，**不要**为它们写实现 |
| 8 | 测试量 | 见 §9：**不写测试套件**，只保留极少数数值断言与冒烟步骤 |
| 9 | 不联网求助 | 不查网页、不问用户；依赖从 crates.io / npm 正常拉取即可 |
| 10 | 不重构 | 不做"以后再优化"的大改；每批结束代码必须可编译 |

---

## 1.5 命名常量（已定稿，不要自行发明）

| 用途 | 值 |
|---|---|
| 产品名 / 品牌 | **Faderry** |
| 中文名 | **推子坊**（只用于中文 UI 文案与文档，代码里一律英文） |
| CLI 命令 | **`fad`** |
| crate 前缀 | `faderry-`（`faderry-engine` / `faderry-dsp` …；别名 crate `faderry` 只做 facade，不含逻辑） |
| 共享内存映射名 | `faderry.meters.v1` |
| 配置与自动保存目录 | `%APPDATA%\Faderry\`（Linux `~/.config/faderry/`、mac `~/Library/Application Support/Faderry/`） |
| 工程文件扩展名 | `.fad`（内部就是 §6.3 的 JSON，别自定义二进制格式） |
| 日志前缀 | `[faderry]` |
| 提审/发布用英文名 | `Faderry — open-source audio mixer` |

命名一旦改动要全仓同步（crate 名、共享内存名、`%APPDATA%` 路径、工程扩展名一起改），所以**现在就按上表写死**。

---
## 2. 交付物（文件级清单）

```
faderry/
├─ Cargo.toml                     # workspace
├─ LICENSE                        # GPL-3.0-or-later 全文
├─ LICENSE-MIT  LICENSE-APACHE
├─ README.md                      # 是什么/怎么跑/已实现/已知限制
├─ PARKED.md                      # 卡住的问题（格式见 §10）
├─ CONTRIBUTING.md                # 极简 + DCO 一句
├─ docs/
│  ├─ ARCHITECTURE.md             # 进程/线程/数据流（可引用本文档§5）
│  ├─ DECISIONS.md                # 你自行拍板的默认值清单
│  └─ adr/0001-architecture.md
├─ crates/
│  ├─ dsp/                        # biquad, eq31, lowcut, crossover, delay, limiter, loudness, meter, smoothing
│  ├─ graph/                      # Input/Bus/Route/Send, ParamTree, Scene, Project(serde)
│  ├─ ipc/                        # SharedMeterRing, CmdQueue, MeterFrame, schema
│  ├─ audio-io/                   # trait AudioBackend + wasapi.rs + null.rs + file.rs
│  ├─ engine/                     # bin: faderry-engine（无 UI 的引擎进程）
│  └─ control/                    # axum HTTP + WS
├─ apps/
│  ├─ desktop/                    # Tauri 2 壳 + src-tauri
│  └─ web-ui/                     # React 19 + TS + Vite + Zustand + Tailwind v4
└─ scripts/
   ├─ dev.ps1                     # 一键起后端+前端
   └─ smoke.ps1                   # §9 的冒烟脚本
```

---

## 3. 功能范围

### 3.1 必做（P0，这批做完就是"可交付"）

1. **设备 I/O**：WASAPI 共享模式；枚举输入/输出设备与通道数；选择设备与通道对；支持"无设备"（Null 后端）。
2. **输入通道 1–8**：名称、设备与通道、Gain、Pan、Mute、Solo、PFL、相位、低切（40–300 Hz，12/24 dB/oct）、**31 段图形 EQ**、路由到任意总线（位图）。
3. **总线 1–8**：名称、输出设备与通道对、EQ31、延时 0–2000 ms（整数采样即可）、安全限幅（阈值 −12…0 dBTP）、推子。
4. **表头**：Peak + Peak-hold；总线 LUFS-S/M（可先只做 S）。60 fps 更新。
5. **路由矩阵视图**：输入 × 总线 的 8×8 网格，点击切换交叉点；与通道条按钮双向同步。
6. **预设**：完整工程存为 `%APPDATA%/Faderry/project.json`（schema 见 §6.3）；保存/另存/加载/启动自动加载。
7. **常驻**：托盘图标、关窗隐藏（音频继续）、迷你模式（只显示总线推子）、开机自启开关。
8. **控制面**：`http://127.0.0.1:8737/api/v1/...`（§6.4）；全局热键 3 个（Mic 静音 / 主推子 ±1 dB / 场景切换可先空实现）。
9. **UI**：见 §7。深色为默认，浅色可切。

### 3.2 有余力再做（P1，按顺序，做不完就停）

10. 插件宿主子进程（VST3 SDK，见 §8 的 B10）：1 个槽/通道、参数列表、状态保存、崩溃旁通。
11. ASIO 输入输出（`asio-sys` 或自写薄封装，构建特性 `asio`）。
12. 多轨录音（每输入/总线独立 WAV，24-bit）。
13. 场景（Scene）保存/召回。
14. 网络音频（先只做 **私有 UDP+PCM**，不做 AES67/PTP）。

### 3.3 明确不做

FIR/卷积、Auto-EQ/ALIGN 测量、AI 降噪、AES67/PTP、驱动（.sys/HAL）、移动端、mac/Linux 后端、i18n 多语言（只做中英，硬编码在一处常量文件里也行）、插件 UI 嵌入（只做"打开原生窗口"）。

---

## 4. 实现顺序（12 个批次，逐批交付）

> 规则：**每一批结束时 `cargo build` 必须成功**。不成功就按 §9 park 后续继续；绝不允许带着编译错误进入下一批。

| 批次 | 内容 | 完成判据 |
|---|---|---|
| **B0** | workspace、三份 LICENSE、README 骨架、PARKED.md、`cargo build` 空跑通 | `cargo build --release` 成功（0 crate 也行） |
| **B1** | `crates/audio-io`：`trait AudioBackend`、`null`、`file`、`wasapi` 三实现；设备枚举结构体 | `faderry-engine --list-devices` 打印本机设备；`--selftest-null` 跑 2 s 无声无错 |
| **B2** | `crates/dsp`：biquad（RBJ）、EQ31 系数生成、lowcut、delay line、limiter（前瞻 1 ms）、peak/RMS 表、参数斜坡 | 内置 `--selftest-dsp` 输出 EQ 曲线 31 个增益与 1 kHz 正弦通过后的峰值，数值合理 |
| **B3** | `crates/graph` + `crates/engine`：通道/总线/路由、三线程装配、参数命令队列、共享内存表头环 | `--selftest-graph`：File 后端读 `test.wav`，过 1 输入 + 1 总线 + EQ，写 `out.wav`，时长一致、无 NaN、峰值不为 0 |
| **B4** | Tauri 壳 + React 骨架：三区布局、主题 token、通道条组件（静态数据）、顶栏 | `pnpm tauri dev` 起窗口，能看到 8 条假通道 |
| **B5** | 打通 IPC：Tauri command → 引擎命令；共享内存 → 表头 60 fps | 改 Gain 滑块，`out.wav` 峰值随之变化；表头在 UI 上跳动 |
| **B6** | EQ 编辑器（31 段图形，可拖动，双击归零）+ 低切 UI；通道条接入真实参数 | 拖 EQ 后引擎侧参数变化（日志或 `--dump-graph` 可见） |
| **B7** | 总线 UI + 路由矩阵视图 + 推子/表头/限幅 | 矩阵点击后通道条按钮同步；总线推子影响输出峰值 |
| **B8** | 预设保存/加载/自动加载；托盘、关窗隐藏、迷你模式、自启开关 | 关窗后进程存活、音频不停（用文件后端 + 计时器验证）；重启恢复上次工程 |
| **B9** | HTTP API + CLI + 3 个全局热键 | `curl -X POST .../ch/Mic/mute -d '{"on":true}'` 生效 |
| **B10** | MSI 打包 + README 完善 + `scripts/smoke.ps1` | `pnpm tauri build` 产出安装包；README 按模板写完 |
| **B11**（P1） | VST3 宿主子进程（独立 bin，共享内存传音频） | 加载任意 VST3 不崩主进程；杀掉宿主后主进程 3 s 内旁通 |
| **B12**（P1） | ASIO 或 录音 或 场景（三选一，按剩余时间） | 有明确可演示效果 |

---

## 5. 架构（按此实现，不要另做设计）

```
UI 进程(Tauri+React)   ──IPC(msgpack/json)──►  引擎进程 faderry-engine
     ▲  共享内存表头环(60Hz, f32×N)                  │
     └──────────────────────────────────────────────┘
                                                        │
  引擎内部三线程：capture ──ring──► process ──ring──► playback
                  参数命令(SPSC)在块边界应用，带 5–20 ms 斜坡
```

- **块处理**：`block_frames ∈ {64,128,256,512,1024,2048}`，默认 128；`sample_rate ∈ {44100,48000,96000}`，默认 48000；内部统一 `f32`。
- **采集线程**：设备回调或阻塞读 → 写 ring（`rtrb`），记录 xrun（读空/写满）。
- **处理线程**：从 ring 取一块 → 逐输入（lowcut→EQ31→pan→gain→推子→路由累加到总线）→ 逐总线（EQ31→delay→limiter→表头）→ 写输出 ring。
- **播放线程**：输出 ring → 设备。
- **设备切换**：停流 → 重建图 → 回流，UI 上显示 200 ms 遮罩；不阻塞 UI 线程。
- **无设备模式**：`NullBackend` 用系统时钟驱动（每 `block_frames/48000` 秒生成一块），保证引擎能独立跑。

---

## 6. 关键接口与数据模型

### 6.1 `trait AudioBackend`

```rust
pub struct DeviceInfo { pub id: String, pub name: String, pub channels: u16,
                        pub is_default: bool, pub default_sr: u32 }

pub trait AudioBackend: Send {
    fn name(&self) -> &'static str;
    fn list_inputs(&self)  -> anyhow::Result<Vec<DeviceInfo>>;
    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>>;
    /// 打开采集流；回调里 non-blocking 写入生产者端 ring
    fn open_capture(&self, dev: &str, sr: u32, block: usize, chans: &[u16],
                    sink: rtrb::Producer<f32>) -> anyhow::Result<Box<dyn Stream>>;
    fn open_playback(&self, dev: &str, sr: u32, block: usize, chans: &[u16],
                     src: rtrb::Consumer<f32>) -> anyhow::Result<Box<dyn Stream>>;
}
pub trait Stream { fn stop(&mut self); fn is_running(&self) -> bool; }
```

`null.rs` 与 `file.rs` 是**第一公民**：所有自测都靠它们，必须先于 wasapi 完成。

> ⚠️ **cpal 0.18 是破坏性改版**（本机实测 0.18.2，先看这四条再动手，否则第一天就卡住）：
> - `Device::name()` 已移除 → 用 **`Device::description()?.name()`**
> - `SampleRate` 不再是 newtype，`sample_rate()` / `max_sample_rate()` **直接返回 `u32`**（写 `.0` 会编译失败）
> - `build_output_stream(config, …)` 的 `config` **按值传**（`cfg.config()`，不要加 `&`）
> - 所有错误统一成 `cpal::Error`（不再是每操作一个错误类型）
> - 实测可用版本：`cpal 0.18.2`、`windows 0.62.2`、`rtrb 0.4.1`

### 6.2 参数命令（引擎侧）

```rust
pub enum Cmd {
    SetGain { input: u8, db: f32 }, SetPan { input: u8, pan: f32 },
    SetMute { input: u8, on: bool }, SetSolo { input: u8, on: bool },
    SetPfL  { input: u8, on: bool }, SetLowCut { input: u8, hz: f32, slope: u8 },
    SetEqBand { target: Target, band: u8, db: f32 },   // Target = Input(u8) | Bus(u8)
    SetRoute { input: u8, bus: u8, on: bool },
    SetBusDelay { bus: u8, ms: f32 }, SetBusFader { bus: u8, db: f32 },
    SetBusLimiter { bus: u8, on: bool, ceiling: f32 },
    ApplyProject(Box<Project>),   // 整图替换（预设加载）
}
```

命令走 `rtrb` 的 `Producer<Cmd>`，在**块边界**统一 drain；参数变化必须走 10 ms 线性/等幂斜坡，禁止跳变。

### 6.3 工程文件 schema（`project.json`，`crates/graph` 用 serde）

```jsonc
{ "schema": 1,
  "engine": { "sampleRate": 48000, "blockFrames": 128 },
  "inputs": [ { "id":"in1","name":"Mic","deviceId":"...","channels":[0,1],
                "gainDb":-6.0,"pan":0.0,"mute":false,"solo":false,"pfl":false,"phase":false,
                "lowCut":{"hz":90.0,"slope":24},
                "eq":{"bands":[-2.0,0.0,0.0,3.0, 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]},
                "routes":[1,2] } ],
  "buses": [ { "id":"bus1","name":"Program","deviceId":"...","channels":[0,1],
               "delayMs":0.0,"faderDb":0.0,"eq":{"bands":[ /*31 个 0.0*/ ]},
               "limiter":{"on":true,"ceilingDbtp":-1.0} } ],
  "control": { "httpPort": 8737 } }
```

### 6.4 HTTP API（`crates/control`，axum，只绑 127.0.0.1）

```
GET  /api/v1/state
GET  /api/v1/meters
POST /api/v1/ch/:name/mute      {"on":true}
POST /api/v1/ch/:name/fader     {"db":-6.0}
POST /api/v1/ch/:name/route     {"bus":3,"on":true}
POST /api/v1/bus/:n/delay       {"ms":12.5}
POST /api/v1/bus/:n/fader       {"db":-3.0}
POST /api/v1/project/save       {"path":"..."}
POST /api/v1/project/load       {"path":"..."}
```
`:name` 用**通道名**（大小写不敏感），不是 id —— 便于人肉 curl。

### 6.5 共享内存表头帧

```rust
#[repr(C)]
pub struct MeterFrame {          // 每帧固定布局，UI 侧按同样布局读
    pub seq: u64,
    pub inputs: [Peak; 8],       // Peak { peak_db: f32, hold_db: f32 }
    pub buses:  [BusMeter; 8],   // BusMeter { peak_db: f32, hold_db: f32, lufs_s: f32, gr_db: f32 }
    pub xruns: u64, pub cpu_pct: f32,
}
```
用 `shared_memory` crate 建命名映射（`faderry.meters.v1`），引擎写、UI 读；UI 侧 60 Hz 轮询 + `seq` 防撕裂。

---

## 7. UI 规范（照此实现，别再自创风格）

- **布局**：顶栏（工程名 / 预设按钮 / 主输出表 / CPU / xrun / 搜索）· 左侧 Sources+Buses 列表（可折叠）· 中央 Tabs（Mixer / Matrix / EQ）· 右侧 Inspector（选中对象属性）· 底部（采样率 / 缓冲 / 主推子 / 录音态）。
- **主题**：CSS 变量，`--bg-0:#15161A --bg-1:#1C1E24 --bg-2:#24262E`，语义色 `--signal:#22D3EE --warn:#F59E0B --danger:#F43F5E --ok:#34D399 --accent:#A78BFA`；浅色主题同名变量另一套值，`data-theme="light"` 切换。
- **密度**：三档 `compact/normal/roomy`，只改间距变量。
- **通道条**（宽 76 px）：顶部名称（双击改名）、源设备小字、低切按钮、EQ 缩略曲线（31 段小柱）、Pan 旋钮、推子（纵向，双击回 0）、表头（右缘 3 px 渐变）、底排 M/S/PFL 与总线芯片（`1 2 3 …`）。
- **表头**：Canvas（OffscreenCanvas + worker），Peak 用绿→黄→红渐变，Peak-hold 线 800 ms 回落；总线条额外显示 LUFS 数字与 GR。
- **矩阵**：8×8 圆点网格，行=输入、列=总线，点=通断；hover 高亮整行整列；点击即切；右键批量。
- **交互必备**：推子拖动 + 双击归零 + 滚轮 1 dB；旋钮拖动；`Ctrl+Z` 撤销上一次参数变更；`Ctrl+K` 命令面板（可先只支持 `mute <name>` / `scene` 占位）。
- **性能**：表头 60 fps 不得掉帧；任何列表 > 32 项要虚拟滚动。
- **文案**：所有界面文字集中在 `apps/web-ui/src/i18n.ts`，中英两份。

---

## 8. 构建与运行命令

```powershell
cargo build --release -p faderry-engine
cargo run --release -p faderry-engine -- --list-devices
cargo run --release -p faderry-engine -- --selftest-dsp
cargo run --release -p faderry-engine -- --selftest-graph --in test.wav --out out.wav
pnpm -C apps/desktop install
pnpm -C apps/desktop tauri dev
pnpm -C apps/desktop tauri build      # 产出 MSI
```

若本机没有音频设备/没有 GUI，**不要卡住**：用 `NullBackend` + `FileBackend` 完成 B1–B3、B5 的验证，把"需要真实设备"的部分写进 PARKED。

---

## 9. 测试与验证（刻意做少）

**只做这些，不要更多：**

1. `cargo build --release` 通过 = 每批的硬门禁。
2. 三个 self-test 子命令（`--selftest-dsp` / `--selftest-graph` / `--selftest-null`）能跑完且输出合理数字。它们**不是测试框架**，是 main 里的分支。
3. DSP 只保留 3 个断言级检查：① 1 kHz 正弦过 peaking +6 dB 后峰值约 2.0±0.2；② 31 段全 0 时 EQ 输出与输入逐样本差异 < 1e-6；③ 延时 480 采样后互相关峰值落在 480±2。
4. UI 只做"能开、能点、不报错"的人工冒烟，写进 `scripts/smoke.ps1` 作为检查清单文本，不要自动化框架。
5. **不写**：单元测试套件、集成测试、E2E（Playwright）、CI 矩阵、benchmark、覆盖率、fuzz、property test。

---

## 10. 问题处理协议（最重要的一条）

### 10.1 什么算"一次尝试"
一次**不同的修复假设 + 实际执行**（改代码 / 改配置 / 换 API / 读依赖源码）算一次。重复跑同一条命令不算。

### 10.2 三次规则
同一个问题（同一处报错 / 同一功能不可用），**最多尝试 3 次**：
- 第 1 次：按最直接的方案改。
- 第 2 次：换实现路径（换 crate / 换 API / 降级方案）。
- 第 3 次：最小可复现裁剪（把无关代码剥掉，只留 20 行验证假设）。
- **3 次仍无结果 → 立即 park**，写进 `PARKED.md`，继续下一项。**不允许**第 4 次尝试，不允许"再研究一下"，不允许因此停下整个项目。

### 10.3 立即 park（不用试 3 次）的情形
- 需要真实音频硬件 / 需要 GUI 交互 / 需要 Windows 签名证书 / 需要联网第三方服务。
- 需要用户决策（例如"到底用 ASIO 还是 WASAPI 独占"）。
- 依赖上游 bug 且无 workaround。

### 10.4 `PARKED.md` 每条格式

```markdown
### P-001  WASAPI 独占模式打开失败 0x88890008
- 影响：B1 独占模式不可用；共享模式正常，P0 不受阻
- 尝试 1：`AUDCLNT_STREAMFLAGS_EVENTCALLBACK` 去掉 → 仍失败
- 尝试 2：改用 `IAudioClient3::InitializeSharedAudioStream` → 编译过，运行同样错误
- 尝试 3：最小复现（40 行）确认与驱动独占锁有关，非代码问题
- 绕过：默认走共享模式；UI 里把独占选项置灰并提示
- 建议：后续用 `--exclusive` 特性开关 + 单独排查驱动
```

### 10.5 收尾报告（必须产出，写在对话最后 + `REPORT.md`）

1. **能不能编译/启动**：贴 `cargo build --release` 与 `tauri build` 的最后 5 行输出。
2. **已实现功能**：按 §3.1 的 9 条逐条打勾，说明验证方式（哪条命令/哪个文件）。
3. **未解决问题**：`PARKED.md` 的编号 + 一句话影响。
4. **如何运行**：三条命令。
5. **下一步建议**：按 P1 顺序给 3 条。

---

## 11. 代码风格与提交

- `cargo fmt` 后提交；`#![deny(unsafe_op_in_unsafe_fn)]`；`unsafe` 只出现在 FFI 薄封装并写 `// SAFETY:`。
- 错误处理：库层 `thiserror`，应用层 `anyhow`；音频线程不返回 `Result`（内部消化并累加错误计数）。
- 提交：Conventional Commits（`feat(engine): ...`），**每批至少 1 次提交**，提交信息里写批次号（`B3: graph + engine threads`）。
- 不提交 `target/`、`node_modules/`、`*.wav`（`assets/test.wav` ≤ 400 KB 例外，含 4 段测试信号，见 START-HERE）。
- 每个文件首行：`// SPDX-License-Identifier: GPL-3.0-or-later`（四个宽松库用 `MIT OR Apache-2.0`）。

---

## 12. 现在开始

1. 建目录与 B0 骨架，跑通 `cargo build`。
2. 按 §4 的 B1 → B12 顺序推进，**每批编译通过才进下一批**。
3. 遇阻按 §10 处理，绝不回头。
4. 全部做完（或时间/步骤耗尽）后按 §10.5 出报告。

开始吧。

---

## 附录 A：超短版启动卡（agent 上下文有限时粘贴这段）

```text
任务：从空目录实现 Faderry，一个 Windows 优先的实时音频混音/路由桌面应用（对标 MixDesk X）。全程不问人，遇阻自强。

技术栈（不可改）：Rust 引擎（crates: dsp/graph/ipc/audio-io/engine/control）+ Tauri 2 + React 19 + TS。
许可：四个库 MIT OR Apache-2.0，其余 GPL-3.0-or-later，每文件首行 SPDX；禁用 JUCE 与任何 AGPL/MS-PL 代码。
实时红线：音频线程零分配、零锁、零 IO，只用 rtrb 环 + 预分配缓冲；参数在块边界应用并 10 ms 斜坡。

必须实现（P0）：
1 WASAPI 共享模式设备枚举+打开，另实现 Null/File 后端用于无设备自证
2 输入 1–8：Gain/Pan/Mute/Solo/PFL/相位/低切(40–300Hz,12/24dB)/31 段图形 EQ/路由位图
3 总线 1–8：设备+通道对/EQ31/延时 0–2000ms/安全限幅/推子
4 Peak+Hold 表头与总线 LUFS-S，60fps；共享内存环传表头
5 8×8 路由矩阵视图，与通道条按钮双向同步
6 工程存 %APPDATA%/Faderry/project.json（serde，schema=1），保存/另存/加载/自动加载
7 托盘、关窗隐藏（音频继续）、迷你模式、开机自启
8 HTTP 控制 127.0.0.1:8737：/api/v1/state|meters|ch/:name/{mute,fader,route}|bus/:n/{delay,fader}|project/{save,load}
9 深色/浅色主题、三区布局、通道条 76px、Ctrl+Z 撤销、Ctrl+K 命令面板

批次（每批必须 cargo build 通过才进下一批）：
B0 骨架 → B1 audio-io(null/file/wasapi) → B2 dsp → B3 graph+engine 三线程 →
B4 Tauri+React 骨架 → B5 IPC+表头接通 → B6 EQ 编辑器 → B7 总线+矩阵 →
B8 预设+托盘 → B9 HTTP+热键 → B10 MSI 打包+README → （余力）B11 VST3 宿主子进程 / B12 录音或 ASIO

测试只要三件事：① cargo build --release 成功；② 三个 --selftest-* 子命令输出合理数字；③ UI 能开能点不报错。不写测试套件、不配 CI、不做 E2E。

问题协议：同一问题最多 3 次不同假设的尝试（直接改 / 换路径 / 最小复现），3 次无果立即写入 PARKED.md（影响+3 次尝试+绕过+建议）并继续下一项，禁止第 4 次尝试、禁止因此停工。需要硬件/签名/用户决策的直接 park。

收尾：产出 REPORT.md + 对话末尾汇报——能否编译启动（贴最后 5 行输出）、P0 九条逐条打勾及验证方式、PARKED 编号与影响、三条运行命令、下一步 3 条建议。
```
