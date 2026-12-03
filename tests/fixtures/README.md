<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# 音频自测样本

`test.wav` 来自项目最初交付的自有合成测试素材，复制到稳定的测试路径，供全新克隆后的图渲染自测使用。

- 48 kHz，立体声，16-bit PCM，2 秒。
- 包含 1 kHz、100 Hz、脉冲与噪声片段。
- 随本项目按 GPL-3.0-or-later 分发，不含外部录音。

```powershell
cargo run --locked -p faderry-engine -- --selftest-graph --in tests/fixtures/test.wav --out target/selftest-output.wav
```
