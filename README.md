# PinPix

一款免费、轻巧、顺手的 **Windows 截图、贴图、长截图与录屏工具**。

打开就能用，不弹广告、不要求登录。平时安安静静待在屏幕右下角托盘里，按一下快捷键马上就能截图、标重点、把图钉在桌面上对照着看。

| 浅色外观 | 深色外观 |
| :---: | :---: |
| ![浅色主工作台](docs/screenshots/workspace-light.png) | ![深色主工作台](docs/screenshots/workspace-dark.png) |

---

## 你能用它做什么

### 自动框选窗口，指哪取哪色

按下 `Ctrl+1` 开始截图，鼠标移到窗口或按钮上就会自动贴合边界，不用每次手动拉框。附带高倍放大镜，可以精准对齐边缘，也能直接吸取屏幕上的颜色一键复制。

![智能吸附与像素放大镜](docs/screenshots/capture-loupe.png)

### 随手圈重点，隐私一键打码

框好区域后，可以直接画框、加箭头、标 ①②③ 步骤、写文字、打马赛克或模糊，发给同事讲问题一目了然。截图里有手机号、邮箱等隐私信息，点一下「自动打码」就能帮你遮住。

![区域截图与批注工具栏](docs/screenshots/capture-annotate.png)

### 钉在桌面上对照着看

写文档、改表格、核对信息时，不用在几个窗口之间来回切。按 `Ctrl+2` 或点「贴图」，就能把截图、文字、颜色甚至文件卡片钉在最前面：

- 滚轮放大缩小，`Ctrl+滚轮` 调半透明，还能旋转、翻转、变黑白；
- 贴出来的图片里可以直接**划词选中复制文字**；
- 怕挡住操作可以一键「鼠标穿透」，不小心关掉按 `Ctrl+3` 随时找回来（最近 12 张都能恢复）。

![多类型桌面贴图](docs/screenshots/pins-showcase.png)

### 截图加圆角阴影，录屏顺手剪一刀

截图可以一键加上漂亮的圆角、柔和阴影和文字水印再保存，发教程、发群里更好看；录屏结束后直接拉一下起止进度条，就能剪出想要的片段保存成 GIF 动图或 MP4 视频。遇到长网页、长聊天记录，直接用「长截图」滚着拼成一张完整长图。

| 圆角与阴影导出 | 录屏剪辑与导出 |
| :---: | :---: |
| ![导出预览](docs/screenshots/export-preview.png) | ![录屏剪辑与导出](docs/screenshots/record-trim.png) |

### 识字、扫码，以及可选的 AI 助手

- **离线识字与扫码**：截完图直接提取里面的中英文，全部在自己电脑上完成，断网也能用；顺手还能扫二维码或自己生成二维码。
- **可选的 AI 翻译与整理**：如果你有自己的 AI 接口（也支持本地模型），可以点一下把截图翻译成中文、把表格转成 Excel、或把公式识别出来。不用的时候完全不会联网。

---

## 下载与开始使用

打开 [下载页面（Releases）](https://github.com/nichijoux/pinpix/releases)，按你的习惯二选一即可：

- **免安装绿色版（推荐）**：直接下载 `PinPix.exe`，双击就能用，不需要安装。
- **安装版**：下载 `pinpix-setup-...-amd64.exe` 一路下一步安装即可（ARM 芯片的 Windows 电脑请选择 `arm64` 版本）。

### 常用快捷键

记住最常用的几个就够了，所有快捷键都可以在主面板的「快捷键」里改成自己顺手的按键：

| 按键 | 做什么 |
| --- | --- |
| `Ctrl+1` | 区域截图（最常用） |
| `Ctrl+2` | 把剪贴板里的图片、文字或颜色贴到桌面 |
| `Ctrl+3` | 找回刚刚关掉的贴图 |
| `Ctrl+Shift+L` | 滚动长截图 |
| `Ctrl+Shift+G` | 区域录屏 |
| `Ctrl+Shift+S` | 一键截取全屏并复制 |
| `Ctrl+Shift+D` | 倒计时延时截图（适合截下拉菜单） |

<details>
<summary>更多顺手的小操作（点我展开）</summary>

- **截图前**：按 `空格` 开关自动吸附；按 `Ctrl+Tab` 切换矩形 / 自由套索 / 多边形；按 `C` 直接复制光标处的颜色（`Shift+C` 换颜色格式）。
- **截图后**：方向键微调边框；`R` 矩形、`O` 椭圆、`A` 箭头、`P` 画笔、`H` 荧光笔、`T` 文字、`N` 序号、`X` 马赛克、`M` 测距尺；`Ctrl+Z` 撤销，`Enter` 复制完成，`Esc` 或右键取消。
- **贴图上**：左键拖动位置；滚轮缩放，`Ctrl+滚轮` 调透明度；`R` 旋转、`H` 水平翻转、`G` 黑白、`0` 还原大小、`M` 缩成小图标、`T` 鼠标穿透；双击或按 `Esc` 关闭贴图。

</details>

---

## 常见问题

**关掉主窗口后，为什么还能按快捷键截图？**
为了让你随时随地按下快捷键就能截，关闭窗口后 PinPix 会缩小到屏幕右下角的系统托盘里待机。左键点托盘图标就能重新打开主界面，想彻底退出软件，右键点托盘图标选「退出」即可。

**我的截图会上传到网络吗？**
不会。截图、贴图、打码、文字识别和扫码全部在你的电脑本地完成。只有当你主动配置了 AI 接口并点击翻译、提取表格等 AI 功能时，才会把那一张图发送给你自己填的服务地址。

**设置和历史记录存在哪里？**
免安装版默认存在 `PinPix.exe` 旁边的 `data` 文件夹里，拷到 U 盘也能带着配置走；安装版存在系统当前用户的应用数据目录中，卸载软件时不会删掉你的配置。

**如何升级到新版本？**
在主界面左侧点「关于 → 检查更新」，有新版本时会提示你手动下载安装，不会在后台偷偷更新。

---

<details>
<summary>开发者信息：从源码构建与项目文档</summary>

PinPix 基于 Rust + GPUI（Direct3D 11）构建。需要 Windows 环境、Rust 1.101.0、MSVC 工具链与 Windows SDK；打包安装程序还需 Unicode NSIS 3。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked

cargo build --locked --release --target x86_64-pc-windows-msvc
./installer/package.ps1 -Architecture amd64
```

- 存储布局与缓存上限：[docs/storage-and-logging.md](docs/storage-and-logging.md)
- 打包核验与测试说明：[verification/README.md](verification/README.md)
- 版本更新记录：[CHANGELOG.md](CHANGELOG.md)
- 开源与字体图标许可：[resources](resources)

</details>
