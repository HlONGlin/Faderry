<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# README 界面截图

截图基于 v0.1.0 前端（源码提交 `b2f88e4`），使用内置浏览器演示模式，没有连接真实音频设备。所有图片只包含应用页面，不包含桌面、浏览器工具栏或个人设备信息，随项目按 GPL-3.0-or-later 分发。

| 图片 | 页面 | 尺寸 |
| --- | --- | --- |
| [microphone-dark.png](microphone-dark.png) | 深色麦克风首页 | 1600 × 1440 |
| [mixer-dark.png](mixer-dark.png) | 深色高级混音 | 1600 × 1280 |
| [equalizer-light.png](equalizer-light.png) | 浅色 31 段 EQ | 1600 × 850 |

更新截图时，构建前端并启动浏览器预览，再切换对应视图与主题：

```powershell
corepack pnpm --dir apps/web-ui build
corepack pnpm --dir apps/web-ui preview --host 127.0.0.1
```

使用独立的后台浏览器页面，仅调整页面视口，不改变显示器分辨率，也不启动桌面音频引擎。保留 Demo 标识，截取完整控件，并同步更新中英文 README 的说明。
