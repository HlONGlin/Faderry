<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# v0.1.0 发布验证

验证日期：2026-12-04。下列结果来自当前 Windows 主机，替代早期仅 Linux 容器构建的交付记录。

## 环境

- Windows x64 / MSVC。
- Rust / Cargo 1.99.1。
- Node.js 24.14.1，Corepack pnpm 12.21.0。
- Tauri CLI 2.9.1。

## 自动检查

| 检查 | 结果 |
| --- | --- |
| 根 workspace 与桌面 crate 的 `cargo fmt --check` | 通过 |
| `cargo test --workspace --locked` | 3 项通过 |
| 桌面 crate `cargo test --locked` | 10 项通过 |
| 前端 Node 测试 | 11 项通过 |
| TypeScript / Vite 生产构建 | 通过 |
| DSP 自测 | 通过：31 段 EQ，峰值 1.995，平坦 EQ 差值 0，延时峰值 480 |
| Null 自测 | 通过：约 2 秒、48 kHz、96000 帧 |
| WAV 图渲染自测 | 通过：48 kHz、立体声、96000 帧，输入峰值 0.501、输出峰值 0.578 |
| 根 workspace release 构建 | 通过，生成引擎与 `fad.exe` |
| Windows Tauri release / NSIS 构建 | 通过，生成桌面 EXE 与 x64 安装包 |
| 离线教程生成 | 通过，12 个章节 |

常规检查可用 `powershell -ExecutionPolicy Bypass -File scripts/smoke.ps1` 复现，独立命令见 [构建指南](docs/BUILDING.md)。

## 打包说明

首次打包的 NSIS 下载遇到 HTTP 协议错误。通过官方地址下载并核对 Tauri 预期 SHA-1 后填充本机工具缓存，重新打包成功；未改变项目依赖。

构建出现静态 VC runtime 旧配置弃用提示，以及 Tauri 无法写入 bundle type 的警告。当前未配置自动更新插件，NSIS 安装包仍成功生成；自动更新能力不属于本次验证范围。

## 验证边界

本次未进行真实麦克风 / 耳机听音、所有声卡组合、管理员驱动安装、登录自启、休眠恢复及安装向导的人工验收。前端测试覆盖模拟状态和参数逻辑；Rust 测试覆盖总线静音、工程兼容、共享路由、端点选择及启动路径等逻辑。自动检查不等同于硬件验收。

发布附件来自当前源码的 Windows 构建，提供 SHA-256 校验信息，源码与版本 tag 对应。当前功能限制见 [PARKED.md](PARKED.md)。
