<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Faderry · 推子坊

**调大麦克风，戴上耳机听效果，再把处理后的声音送给其他软件。**

Faderry 是面向 Windows 的开源实时音频混音与路由桌面应用。日常使用从单麦克风首页开始，需要更多控制时切换到 8 路输入、8 条输出总线的高级混音台。音频引擎使用 Rust，桌面外壳使用 Tauri 2，界面使用 React 和 TypeScript。

[下载最新版本](https://github.com/HlONGlin/Faderry/releases/latest) · [中文教程](docs/Faderry_用户使用教程.md) · [English](README.en.md) · [反馈问题](https://github.com/HlONGlin/Faderry/issues)

## 主要功能

- **麦克风增强与监听**：选择麦克风和耳机，调整 −24～+30 dB 输入增益，独立控制麦克风静音与耳机静音。
- **共享给其他应用**：通过外部 VB-CABLE 将处理后的麦克风送给会议、聊天、游戏和浏览器。开启共享后设置 Windows 默认及默认通讯录音设备，关闭共享或正常退出时恢复。固定指定物理麦克风的应用仍需手动切换设备。
- **高级混音**：8 路输入、8 条总线、8×8 路由矩阵，支持增益、声像、静音、Solo、反相、低切、31 段 EQ、总线延时和限制器。
- **系统声音采集**：Windows build 20348+ 使用 WASAPI 进程回环，无需虚拟声卡即可采集并输出处理后的副本，系统原声仍会播放。
- **桌面常驻**：默认工程约每 2 秒自动保存，支持托盘、迷你模式、单实例唤醒、开机启动和设备不可用后的重连尝试。
- **脚本控制**：本机 HTTP 接口 `127.0.0.1:8737` 与 `fad` CLI。
- **中文 / English、浅色 / 深色主题**。

## 界面预览

以下截图来自 v0.1.0 的真实前端界面，使用内置演示设备与模拟电平展示，不代表已连接真实音频设备。点击图片可查看原图。

### 麦克风首页 · 深色主题

设备选择、麦克风增益、耳机音量与共享入口集中在一页。

![Faderry 深色麦克风首页：设备选择、增益、耳机静音与共享入口](docs/screenshots/microphone-dark.png)

### 高级混音 · 8 路输入与 8 条总线

同时查看输入、输出总线、电平、推子和所选通道的检查器。

![Faderry 深色高级混音台：8 路输入、8 条输出总线及通道检查器](docs/screenshots/mixer-dark.png)

### 31 段图形均衡器 · 浅色主题

为所选输入或总线调整 EQ，右侧保留通道参数与路由控制。

![Faderry 浅色图形均衡器：31 个频段及右侧通道参数](docs/screenshots/equalizer-light.png)

## 下载与开始使用

前往 [Releases](https://github.com/HlONGlin/Faderry/releases) 下载 Windows x64 安装包或便携包。便携包解压后运行 `Faderry.exe`，可选命令行工具为 `fad.exe`。界面依赖 Microsoft Edge WebView2 Runtime，安装版会在需要时引导安装。

1. 接好麦克风和耳机，确认 Windows 能正常录音与播放。
2. 首页选择真实麦克风、输入通道和耳机输出；单麦通常选通道 1，立体声输出选 `1 / 2`。
3. 点击“开始监听这个麦克风”或“应用设备并开始监听”，从较小音量试起，边说话边调整增益。
4. 需要共享给其他软件时，按首页指引安装 VB-CABLE，然后勾选“所有软件使用增强后的麦克风”。Faderry 会自动选择可用设备、连接虚拟音频线并设置 Windows 默认麦克风，无需再次点“应用”。看到“已生效”后，目标应用选择“默认设备”或 `CABLE Output`；取消勾选会立即恢复原麦克风。

“静音耳机”只关闭本机监听，不影响共享的声音；“静音麦克风”关闭该输入。关闭主窗口只隐藏到托盘，真正退出请在托盘菜单选择 `Quit`。

当前版本为 **v0.2.1**。启动时主界面会先显示，音频设备在后台初始化；重复打开程序会唤起已有窗口。新版减少界面轮询、设备扫描和音频处理开销，实测范围见[性能记录](docs/PERFORMANCE.md)。VB-CABLE 是独立第三方软件，受其自身许可约束，未随 Faderry 分发；首页安装入口会从官方站点下载并启动安装程序，需要用户确认管理员权限。

## 当前边界

- 实时音频以 Windows 10/11 的 WASAPI 共享模式为目标。Windows 10 常规版本可用麦克风混音，系统采集另需内部版本 20348+。其他平台主要用于 Null/WAV 无设备测试。
- 8 路输入共用一个采集设备，不直接聚合多只 USB 麦克风。没有内置虚拟声卡驱动、录音按钮或逐应用分流器。
- 默认工程自动保存至 `%APPDATA%\Faderry\project.json`；另存为的 `.fad` 副本需要手动更新。
- PFL 独立监听总线与场景切换尚未实现，RMS 不是标准 LUFS。详见 [已知限制](PARKED.md)。

## 从源码构建

Windows 开发需要当前稳定版 Rust（MSVC）、Visual Studio C++ Build Tools 与 Windows SDK、Node.js 22.18+ 或 24 LTS，以及 pnpm/Corepack。详见 [构建指南](docs/BUILDING.md)。

```powershell
git clone https://github.com/HlONGlin/Faderry.git
cd Faderry
corepack pnpm install --frozen-lockfile
corepack pnpm --dir apps/desktop tauri dev
```

构建 Windows 安装包：

```powershell
corepack pnpm --dir apps/desktop tauri build --bundles nsis
```

## 文档与贡献

| 文档 | 内容 |
| --- | --- |
| [用户教程](docs/Faderry_用户使用教程.md) | 接线、混音、共享、保存与常见问题 |
| [离线教程 HTML](docs/Faderry_用户使用教程.html) | 下载后阅读、搜索与打印 |
| [构建指南](docs/BUILDING.md) | 开发、测试、打包与发布 |
| [更新日志](CHANGELOG.md) | 版本功能与改动 |
| [架构](docs/ARCHITECTURE.md) | 引擎、控制层、桌面与前端 |
| [贡献指南](CONTRIBUTING.md) | 问题反馈与提交要求 |
| [验证记录](REPORT.md) | 本次发布的检查结果与范围 |

源码位于 `apps/` 和 `crates/`，开发脚本位于 `scripts/`，自测素材位于 `tests/fixtures/`。构建缓存与本地安装包不纳入源码仓库；正式下载见 [Releases](https://github.com/HlONGlin/Faderry/releases)。

## 许可证

整体应用、桌面端、前端、音频引擎和音频 I/O 使用 [GPL-3.0-or-later](LICENSE)。可复用的 `dsp`、`graph`、`ipc`、`control` crate 使用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)，以各 crate 的 `Cargo.toml` 和源码 SPDX 标记为准。第三方依赖保留各自许可证。
