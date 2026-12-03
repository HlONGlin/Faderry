<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 构建与验证

命令从仓库根目录执行。Windows 实时设备与界面检查需要 Windows 主机；Null / WAV 可用于无硬件测试。

## Windows 环境

- Windows 10/11 x64，系统采集另需 Windows build 20348+。
- 当前稳定版 Rust，目标 `x86_64-pc-windows-msvc`。根 workspace 使用 Rust 2024，声明最低 Rust 1.85；依赖可能要求更新版本，建议使用当前稳定版。
- Visual Studio 2022 Build Tools：“使用 C++ 的桌面开发”、MSVC 与 Windows SDK。
- Node.js 22.18+ 或 24 LTS；现有前端测试使用 Node 内置 TypeScript 类型剥离功能。
- pnpm / Corepack。若 Node 未提供 Corepack，可用 `npm install --global corepack` 安装。使用 `--frozen-lockfile` 保持依赖一致。
- Microsoft Edge WebView2 Runtime，用于桌面界面。
- Python 3，仅用于生成离线教程。

通用前置条件参见 [Tauri 官方文档](https://v2.tauri.app/start/prerequisites/)。路径包含空格时请保留参数引号。

## 安装与开发

```powershell
git clone https://github.com/HlONGlin/Faderry.git
cd Faderry
corepack pnpm install --frozen-lockfile
corepack pnpm --dir apps/desktop tauri dev
```

也可运行 `powershell -ExecutionPolicy Bypass -File scripts/dev.ps1`。单独运行 `corepack pnpm --dir apps/web-ui dev` 可预览前端，但普通浏览器使用模拟状态，不采集或播放真实音频。

## 自动检查

Windows 完整入口：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/smoke.ps1
```

对应独立命令：

```powershell
cargo fmt --all -- --check
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo test --workspace --locked
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --locked
corepack pnpm --dir apps/web-ui test
corepack pnpm --dir apps/web-ui build
cargo run --locked -p faderry-engine -- --selftest-dsp
cargo run --locked -p faderry-engine -- --selftest-null
cargo run --locked -p faderry-engine -- --selftest-graph --in tests/fixtures/test.wav --out target/selftest-output.wav
```

桌面 crate 有独立 workspace 和锁文件，不包含在根 `cargo test --workspace` 中，需单独测试。WAV 文件为自有合成测试信号。自动检查不代表某一声卡组合已完成实机验收。

## 构建与打包

```powershell
# 引擎与 fad CLI
cargo build --release --workspace --locked
# 桌面程序与 NSIS 安装包
corepack pnpm --dir apps/desktop tauri build --bundles nsis
# 只构建桌面 EXE
corepack pnpm --dir apps/desktop tauri build --no-bundle
```

| 文件 / 目录 | 内容 |
| --- | --- |
| `target/release/fad.exe` | HTTP 控制 CLI |
| `target/release/faderry-engine.exe` | 无界面引擎与自测入口 |
| `apps/desktop/src-tauri/target/release/faderry-desktop.exe` | 桌面程序 |
| `apps/desktop/src-tauri/target/release/bundle/nsis/` | Windows 安装包 |

便携包中的 `Faderry.exe` 为桌面 EXE 的分发名称，配置仍写到用户应用数据目录。NSIS 首次打包可能联网下载工具与 WebView2 引导程序。MSI 使用 `--bundles msi`，需相应 Windows 打包工具。

## 其他平台

根 Rust workspace 可直接执行测试及 DSP / Null / WAV 自测，无需 Orca 或特定容器。前端使用相同 pnpm 命令。桌面另需对应平台的 [Tauri 系统依赖](https://v2.tauri.app/start/prerequisites/)，如 Linux 的 WebKitGTK。

这些平台当前没有实时音频后端，可编译不代表可真实混音。Windows 安装包应在 Windows 上构建。

## 文档与发布

修改用户教程后执行 `python scripts/render_user_manual.py` 同步 HTML。

发布时同步版本与 `CHANGELOG.md`，完成检查，再从同一提交构建产物并创建版本 tag。Release 附件提供 SHA-256 校验文件并保留许可证，源码由 tag 对应的归档提供。VB-CABLE 驱动由用户从官方单独安装。
