# PinPix

PinPix 是 Windows 截图、贴图、长截图、录屏和离线识别工具。这个分支的应用入口是 [Rust 程序](src/main.rs)，界面使用 GPUI 0.3.0 和 Direct3D 11。单文件程序、两个架构的安装包和 Rust 回归测试都可以独立于 Go 构建。

**第一次启动后在系统托盘找到 PinPix。** 左键打开工作台，右键显示菜单。关闭所有窗口后，托盘和快捷键继续工作。再次启动会通知已有实例并打开工作台。要结束常驻进程，请在托盘菜单中退出。

> 此分支保留与 1.1.1 相同的应用身份和数据位置。已有旧版在运行时，启动另一个副本可能唤起旧版。请用隔离环境对照两个版本。只改 `PINPIX_DATA_DIR` 仍可能迁移旧配置和清理旧更新包，详见[隔离验证说明](verification/README.md)。

## 常用操作

| 默认快捷键 | 操作 |
| --- | --- |
| `Ctrl+1` | 截取区域，悬停时吸附窗口或面板 |
| `Ctrl+2` | 将剪贴板中的文件、图片、色值或文字贴到桌面 |
| `Ctrl+3` | 恢复最近关闭的贴图，最多保留 12 项 |
| `Ctrl+Shift+L` | 框选后开始长截图 |
| `Ctrl+Shift+G` | 框选后录屏，再裁剪和导出 |
| `Ctrl+Shift+S` | 复制主屏并加入历史 |
| `Ctrl+Shift+D` | 倒计时后进入区域截图 |

在「快捷键」页单击按键框即可录制。`Esc` 取消，单独按 `Backspace` 或 `Delete` 清空。常规设置可切换简体中文、英语、系统语言和浅色、深色、跟随系统的主题。

### 截图与批注

- 选区前，空格切换吸附，`Ctrl+Tab` 循环切换矩形、自由轨迹和多边形。多边形至少三点后双击闭合。放大镜显示光标附近的像素。`Shift+C` 切换 HEX、RGB、HSV、HSL，`C` 复制色值并退出。
- 选区后，用方向键按物理像素微调。按 `R` 矩形、`O` 椭圆、`A` 箭头、`P` 画笔、`H` 荧光笔、`T` 文字、`N` 序号、`X` 马赛克、`M` 标尺。更多菜单包含选择和移动、聚光灯、折线、放大镜、水印、模糊与智能擦除。标尺仅显示测量值。
- `Ctrl+Z` 撤销，`Ctrl+Y` 或 `Ctrl+Shift+Z` 重做，`Delete` 删除选中的批注。文字输入框中按回车提交，`Esc` 取消草稿。选区中按回车复制，右键可结束折线或重新选区。
- 复制、贴图、OCR、扫码和导出都可从工具栏进入。导出预览支持 PNG、JPEG、无损 WebP 和单页 PDF，可调整 JPEG 或 PDF 质量、圆角和阴影，并应用设置中的水印。保存使用预览对应的编码结果。

### 贴图、历史和长截图

- 拖动贴图移动位置。滚轮缩放，`Ctrl+滚轮` 调透明度。`R` 旋转，`H` 翻转，`G` 灰度，`0` 原尺寸，`M` 缩略，`T` 穿透。穿透后可从托盘菜单恢复交互。
- 右键菜单可给图片批注、选词、识别或导出。`Ctrl+C` 优先复制选中的文字。显示变换不改变复制时的底图。历史缩略图可以再次贴图、复制、导出、识别、删除或拖到接收文件或 PNG 的程序中。
- 长截图支持手动和自动滚动、横向和纵向拼接、反向收回、上下裁边与实时预览。完成后可复制或贴图。
- 录屏可暂停、继续、显示键鼠提示，按实际保留帧数计时。裁剪区间包含首尾帧，可导出 GIF、WebP、APNG 或 Media Foundation H.264 MP4。MP4 宽高向下取偶数。FFmpeg 仅用于独立回放验收。

### 离线工具与联网操作

- 默认调用 Windows 系统 OCR，需要相应的系统语言包。可在「识别与 AI」里下载 PP-OCRv6 及其 ONNX Runtime。资源校验通过后可离线识别，空闲约 60 秒释放推理会话。未安装或推理失败时尝试系统 OCR。
- 贴图划词、自动打码、二维码生成及 QR、UPC/EAN、Code 128、Code 39、ITF、Codabar 识别在本地完成。请在分享前检查打码范围。
- 用户主动运行 AI 翻译、文档、表格或公式任务时，才把任务图片交给选定的 OpenAI 兼容服务。支持自定义服务、本地 Ollama、手填模型和获取模型列表。文档可导出 Markdown、DOCX，表格可导出 XLSX、CSV，公式结果为 LaTeX。
- 应用可检查 [PinPix Releases](https://github.com/nichijoux/pinpix/releases) 的新版本。可在「关于」关闭自动检查。下载并运行升级包需要用户主动操作。此分支的本地构建未发布。

## 数据与安装

程序默认使用 EXE 同级的 `data`，不可写时回退到 `%AppData%\PinPix`，也可以显式指定 `PINPIX_DATA_DIR`。配置、导出、同步、日志轮换、贴图恢复和录屏的空间预算见[数据存储与日志](docs/storage-and-logging.md)。配置及同步副本可能含服务凭据，请勿随诊断文件分享。

安装程序按当前用户安装，默认目录为 `%LOCALAPPDATA%\Programs\PinPix`。便携版不需要安装。在已有数据的设备上升级或卸载前，先备份配置和已保存的文件。此分支的卸载器保留用户数据，旧版卸载器可能递归删除安装目录。

## 从源码构建

在 Windows 上使用 Rust 1.101.0、MSVC 桌面 C++ 工具、Windows SDK（含 `rc.exe`、`fxc.exe`）和 PowerShell 7.2 或更高版本。ARM64 交叉构建还需要相应的 MSVC 编译器、库和 Windows SDK ARM64 库。生成安装包需要 Unicode NSIS 3，`makensis.exe` 可从 PATH 或 `-MakeNsis` 指定。

```powershell
rustup toolchain install 1.101.0 --profile minimal --component rustfmt,clippy
rustup target add --toolchain 1.101.0 x86_64-pc-windows-msvc aarch64-pc-windows-msvc

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo build --locked --release --target aarch64-pc-windows-msvc
./installer/package.ps1 -PackageOnly
```

若只需本机 x64 包，可直接执行 `./installer/package.ps1 -Architecture amd64`。在独立的测试账户中可用 `cargo run --locked --release --bin PinPix` 启动正式入口，这会启用托盘、快捷键和数据迁移。普通回归使用合成数据和独立测试进程。

[Cargo.toml](Cargo.toml) 的包版本驱动应用、PE 资源、更新比较与安装器。可执行文件在 `target\<目标三元组>\release\PinPix.exe`。打包脚本把以下文件写入 `dist`。

| 文件 | 用途 |
| --- | --- |
| `PinPix.exe` | x64 便携版的同内容别名 |
| `PinPix-<版本>-windows-<架构>-portable.exe` | amd64 或 arm64 单文件程序 |
| `pinpix-setup-<版本>-<架构>.exe` | 对应架构的双语安装包 |
| `SHA256SUMS.txt` | 本批产物的 SHA-256 校验清单 |

## 迁移与验证

[验证记录和复跑说明](verification/README.md) 区分了模拟测试、Windows 系统集成和仍需真机的场景，包含性能和资源数据。[用例映射](verification/map.tsv) 关联了 `1660413` 的回归、`e90ea57` 的补充用例和 Rust 测试。旧版 Go 源码与原测试保留在对应历史提交中，验证脚本可按需从历史归档恢复；当前工作区与 CI 仅保留 Rust 与 GPUI 实现。

既有版本记录见 [CHANGELOG.md](CHANGELOG.md)。字体及图标等资源说明位于 [resources](resources)，并嵌入程序的 `RCDATA 101` 资源。
