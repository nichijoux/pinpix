# PinPix

轻量级 Windows 原生截图、贴图、长截图、录屏与离线 OCR 工具。基于 **Go + [MyGo](https://github.com/egoist/mygo) 原生 Direct3D 11** 构建，零 Electron / WebView2 依赖，单文件约 17.5 MB，托盘静默常驻内存低至数 MB。

## 核心特性

- **精准截图与标注**：支持区域截图、窗口智能吸附、全屏截图与延迟截图；内置矩形、椭圆、箭头、画笔、序号、马赛克、模糊、智能擦除、放大镜与水印等标注工具，支持圆角与阴影导出（PNG / JPEG / WebP / PDF）。
- **多形态悬浮贴图**：支持将截图、剪贴板图片、纯文本、HEX 色值卡片及文件卡片直接贴在屏幕上；支持缩放、透明度调节、旋转/翻转、灰度预览、鼠标穿透、右键统一菜单及关闭后一键恢复。
- **自动滚动长截图**：支持自动滚动拼接与边界智能裁剪。
- **轻量级区域录屏**：支持录制导出为 GIF、WebP、APNG 与 MP4，并可选显示键鼠操作提示。
- **双引擎离线 OCR 与文字划选**：默认集成 Windows 系统原生 OCR，并支持在设置中一键下载启用高精度离线 **PP-OCRv6（ONNX Runtime）** 引擎（闲置 60 秒自动卸载释放内存）；贴图支持直接划选文字复制。
- **二维码与条形码**：支持扫码识别与内容生成。
- **多配置 AI 视觉分析**：支持接入 OpenAI 兼容接口及本地 Ollama 视觉模型，提供识图问答、翻译、代码/表格提取等工作流。
- **原生轻量架构**：单进程无子进程，主面板与 Toast 关闭后自动销毁并释放共享 Direct3D 11 设备，配合空闲内存收缩机制保持极低托盘常驻占用。
- **应用内自动更新**：内置基于 GitHub Releases 的版本检测与一键下载安装。

## 默认快捷键

所有全局快捷键均可在控制面板「快捷键」页面自定义。

| 功能 | 默认快捷键 |
| --- | --- |
| 区域截图 | `Ctrl + 1` |
| 剪贴板贴图 | `Ctrl + 2` |
| 恢复最近关闭的贴图 | `Ctrl + 3` |
| 滚动长截图 | `Ctrl + Shift + L` |
| 区域录屏 | `Ctrl + Shift + G` |
| 全屏截图 | `Ctrl + Shift + S` |
| 延迟截图 | `Ctrl + Shift + D` |

## 下载与安装

前往 [GitHub Releases](https://github.com/nichijoux/pinpix/releases) 下载最新版本：

- **便携单文件版（免安装）**：下载 `PinPix.exe`（或 `PinPix-<ver>-windows-amd64-portable.exe` / `arm64-portable.exe`）放到任意可写目录直接运行。
- **标准安装程序**：下载 `pinpix-setup-<ver>-amd64.exe`（x64）或 `pinpix-setup-<ver>-arm64.exe`（ARM64）。

首次启动后应用将静默驻留于系统托盘，点击托盘图标可打开控制面板，右键可呼出快捷菜单。

## 数据目录与日志

PinPix 优先将配置、截图、离线 OCR 模型与日志保存在程序同级的 `data\` 目录中（目录不可写时自动回退至 `%AppData%\PinPix`，亦可通过 `PINPIX_DATA_DIR` 环境变量指定）。录屏和贴图恢复数据超出内存预算时会使用 `data\temp` 下的临时文件。详见[数据存储、临时空间与日志](docs/storage-and-logging.md)。

## 本地开发与构建

### 环境要求

- Windows 10 / 11（amd64 或 arm64）
- Go `1.27+`（参见 `go.mod`）
- 打包 Windows 安装程序需要 NSIS（`makensis`）

### 常用命令

```powershell
# 运行代码静态检查与全量测试
go vet ./...
go test ./...

# 本地直接运行
go run .

# 构建 Windows 发布版可执行文件与安装程序
go tool mygo build -platform windows/amd64
```

构建产物默认输出至 `build/windows-amd64/`。

## 变更记录

完整版本更新内容见 [CHANGELOG.md](CHANGELOG.md)。
