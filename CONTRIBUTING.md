<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 参与 Faderry

欢迎提交问题、文档改进和 Pull Request。先阅读 [README](README.md)、[构建指南](docs/BUILDING.md) 与 [已知限制](PARKED.md)。

## 反馈问题

请在 [GitHub Issues](https://github.com/HlONGlin/Faderry/issues) 提供：

- Faderry 版本、Windows 版本与内部版本号。
- 麦克风、输出设备、虚拟声卡名称及通道配置。
- 可重复的操作步骤、预期结果与实际结果。
- 相关错误提示、日志或截图，移除个人路径等无关信息。

没有声音时，请说明界面显示 WASAPI、Null 还是演示预览，以及电平是否变化。

## 提交修改

1. Fork 仓库，从默认分支创建工作分支，每个 PR 集中解决一个问题。
2. 保持音频循环无阻塞、无动态分配，设备重启、磁盘 I/O 与工程替换放在控制线程。
3. 修改命令或工程格式时同步检查 Rust、Tauri、TypeScript、CLI 与兼容性。
4. 更新相关中英文文案与教程；修改用户教程后运行 `python scripts/render_user_manual.py` 同步离线 HTML。
5. 执行相关检查，完整入口为 `powershell -ExecutionPolicy Bypass -File scripts/smoke.ps1`。PR 中记录结果和未覆盖的硬件条件。

采用 Conventional Commits，例如 `fix(audio): recover after device loss`。新增依赖请说明用途与许可证，保留源码 SPDX 标记。

## 贡献许可

使用 `git commit -s` 添加 `Signed-off-by`，按照 [Developer Certificate of Origin 1.1](https://developercertificate.org/) 确认有权提交贡献。贡献沿用对应部分的既有许可证：应用 GPL-3.0-or-later，指定公共 crate 为 MIT OR Apache-2.0。
