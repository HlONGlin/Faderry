<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 更新日志

## [0.1.0] - 2026-12-04

首个公开版本，提供 Windows x64 安装包、便携包与对应源码。

### 麦克风与混音

- 单麦克风首页、−24～+30 dB 增益、±3 dB 调整和独立耳机静音。
- 通过外部 VB-CABLE 共享处理后的麦克风，设置并恢复 Windows 默认及默认通讯录音设备，尝试跟随新选择的物理麦克风。
- 从 VB-Audio 官方下载并启动 VB-CABLE 安装程序的入口，驱动单独安装。
- Windows build 20348+ 的 WASAPI 系统回环采集。
- 8 路输入、8 条总线、8×8 路由、声像、静音、Solo、反相、低切、31 段 EQ、延时与限制器。
- 峰值 / RMS 电平、工程保存与载入、撤销、本机 HTTP 控制和 `fad` CLI。

### 桌面与恢复

- 默认工程约每 2 秒自动保存，系统采集临时工程不覆盖原麦克风启动工程。
- 托盘、迷你模式、单实例唤醒、主题、语言与工作区视图记忆。
- 登录后托盘启动、保存设备就绪等待、设备不可用后的重连尝试。
- 修复 Windows 音频端点 ID 转换和开机启动路径引用。

### 文档与分发

- 中英文 README、构建指南、更新后的教程与离线 HTML。
- 保留 GPL-3.0-or-later / MIT OR Apache-2.0 许可划分。
- 下载附件提供 SHA-256 校验文件；便携包附带许可证与离线教程。

限制与验证范围见 [PARKED.md](PARKED.md) 和 [REPORT.md](REPORT.md)。

[0.1.0]: https://github.com/HlONGlin/Faderry/releases/tag/v0.1.0
