<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 架构

桌面程序在进程内托管 Rust 引擎；独立 `faderry-engine` 用于无界面运行与自测，并非桌面必须另行启动的服务。

```mermaid
flowchart LR
    UI[React / TypeScript] -->|Tauri commands| Desktop[Tauri desktop]
    CLI[fad CLI / local scripts] -->|HTTP localhost:8737| Control[Control server]
    Desktop --> Engine[Audio engine]
    Control --> Engine
    Engine --> Graph[Graph / DSP]
    Audio[WASAPI / Null / WAV] <--> Engine
```

## 模块

| 路径 | 职责 |
| --- | --- |
| `crates/audio-io` | WASAPI 与系统回环、Null / WAV 后端 |
| `crates/dsp` | 滤波、EQ、参数平滑、延时与限制器 |
| `crates/graph` | 工程模型、校验与路由 |
| `crates/engine` | 处理图、引擎生命周期与电平 |
| `crates/ipc` | 公共控制命令与电平类型 |
| `crates/control` | 本地 HTTP 服务与 `fad` CLI |
| `apps/desktop/src-tauri` | 托盘、自启、恢复、保存与 Windows 设备设置 |
| `apps/web-ui` | 麦克风首页、高级混音与中英文 UI |

## 音频与维护

采集与播放通过预分配缓冲和队列与处理循环交换交错 `f32` 音频。输入共用一个采集设备，各自选择通道并处理，经路由送入总线，再进行总线处理与输出。

标量参数约 10 ms 平滑；滤波、延时与限制器变更使用预分配双状态交叉淡化。工程替换与设备重启发生在控制路径，避免实时循环执行磁盘 I/O 或界面工作。

后台约每 2 秒检查默认工程变化并保存，同时维护共享麦克风；恢复尝试采用退避。系统回环使用临时工程，默认保存保留原麦克风工程。

Windows 通过 CPAL 使用 WASAPI 共享模式；系统采集使用进程回环。共享麦克风通过外部虚拟音频线输出，由桌面层调整和恢复默认录音端点。其他平台主要使用无设备后端。

`lufs_s` 为兼容保留的字段，承载短窗 RMS 近似值，UI 使用 RMS 标签。
