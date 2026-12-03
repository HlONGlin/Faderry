<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 技术决策

- 产品名 `Faderry`，中文名“推子坊”，控制命令 `fad`。
- Rust 2024 核心，Tauri 2 托管 React / TypeScript；桌面进程内嵌引擎，无界面程序另供自测。
- Windows 实时音频采用 WASAPI 共享模式，Null / WAV 用于无设备检查。
- 默认工程字段为 48 kHz、128 帧；实时采样率由采集设备默认格式决定，不作为延迟承诺。
- 8 路输入共享一个采集设备，各总线可选输出设备。输入增益上限 +30 dB，总线推子上限 +12 dB。
- 系统采集使用进程回环，不切换默认播放设备；跨应用麦克风共享依赖外部 VB-CABLE。
- 默认工程定时保存，系统采集临时工程单独维护；“另存为”不改变自动保存目标。
- 根 workspace 与桌面 crate 分别保留锁文件，构建不依赖特定容器或 Orca。
- `lufs_s` 保留用于兼容，UI 标为 RMS，待实现标准计量后再考虑 LUFS 标签。
- 整体 GPL-3.0-or-later，指定公共 crate 为 MIT OR Apache-2.0，依赖保留自身许可。
