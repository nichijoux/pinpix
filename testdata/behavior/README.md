# PinPix 1.1.1 行为样本

对照提交为 `1660413859a4368da5fbfd13ae7eb2ddc1cdbdba`。本目录只含测试输入、旧版输出与用例索引。文件均来自合成输入或仓库常量。移植测试可直接读取它们，无须调用 Go 或旧版 EXE。

## 如何查证

`cases.tsv` 为 UTF-8 制表符分隔表。用 `go_source` 和 `go_case` 定位到测试函数，子用例和断言以该函数为准。`origin` 区分原有与新增测试，`section` 对应迁移计划附录。A1 为桌面，A2 为配置和存储，B1 为截图编辑，B2 为贴图历史，B3 为图像输出，C1 为长截图，C2 为录屏，D1 为识别，D2 为 AI，D3 为更新。`rust_case` 的横杠表示尚未映射，此列留给后续可独立运行的 Rust 回归用例。

`windows_default` 和 `windows_full` 记录 Windows 11 build 26300、amd64、Go 1.27.4、MyGo v0.10.0 的两种运行条件。原有 101 个顶层 Test 中有一个仅非 Windows 的声明和三个子进程辅助入口。新增 82 个顶层 Test。常规运行通过 167 个测试主体，另有 5 个按条件跳过、7 个需构建标签。开启下列集成条件后通过 179 个测试主体。两种计数均不含三个辅助入口、`TestMain` 和子测试。

`benchmarks.txt` 保留原提交在同机的 8 组各 5 轮原始样本，含每次迭代的时间、分配和各基准自报指标。录制缓存按整段计时，普通段 30 帧，噪声段 15 帧。跨语言对照须用同一工作量。没有以这些单机数据设定性能门槛。

## 移植时如何构造输入

- 路径全部替换为隔离目录。`default-settings.json` 中 `$CAPTURES` 表示数据根下的 `captures`。`legacy-settings.json` 中 `$EXPORTS`、`$SYNC` 分别代表导出目录与同步文件或目录，凭据为占位文本。`catalog.json` 每一对字符串依次为简体中文、英语。
- `window-tree.json` 使用物理桌面坐标，矩形为左、上、右、下，右下不含，ID 0 表示未命中。`render-cases.json` 顺序对应 `render-reference.png`，按行每行 4 格，每格 108×76，从格子左上角读取宽高为 96×64 加两侧阴影的成品，忽略格子余白。底图每像素 RGBA 为 `(3*x+y, x+5*y, ((x/6) XOR (y/5))*17, 255)`，整数除法，通道取低 8 位。批注色为 `(231,37,91,255)`，未给线宽时取 3。用非预乘 RGBA 逐像素比较。标尺格应等于底图。
- `scroll.json` 在 200×320 页面上从指定 y 读取 200×160 视口，`narrow` 时少一列，`blank` 时全部字节为零。每次比对状态和从页首到结果高度的整段像素。页面与录像测试的 `sample` 采用相同公式 `(x+seed, 3*y, x*y+seed, 255)`，各通道取低 8 位，页面 seed 为 0。
- `TestPreviewAndExportOutliveOriginal` 的帧为 64×35，10 FPS，seed 依次为 1、2、2、3。截取零起点且双端包含的 [2,3]，关闭原片和预览后仍能导出。`record-timing.json` 使用两张相同的 18×14、seed 11 的帧。GIF 单位为百分之一秒，WebP 为毫秒，APNG 分子为 1。MP4 测试单独用分色图，奇数宽高向下取偶数，预期时间戳为 0、0.1、0.2、0.3 秒。
- `ocr-zh-en.png` 是两行印刷字“截图测试 2026”和“PinPix 12345”，也测试 RGB 反色。`redaction.json` 用于分类及词框外扩。`barcodes.json` 每位宽 3 px、高 96 px，1 为黑，0 为白，静区已包含。`vision.json` 给出语言、请求提示和本地响应。`releases.json` 的 `$ARCH` 是当前架构，`$OTHER` 为另一架构，`pick` 为从零起的下标，−1 代表无包可选。

## 隔离复跑

在独立 Windows 测试账户或可丢弃环境中，使用含本测试提交的 `git archive` 临时副本。原有根测试会写 `resources/icon.png`，打包会生成临时资源。先把子进程的 `PINPIX_DATA_DIR`、`APPDATA`、`LOCALAPPDATA`、`USERPROFILE`、`HOME`、`TEMP`、`TMP` 和短路径 `XDG_RUNTIME_DIR` 指向新建的测试目录。只重定向数据根仍可能触发旧配置迁移。不要把在用安装、个人配置、用户 API 或发布服务接入测试。

```powershell
go vet ./...
go test -v -count=1 ./...
go test -race -count=1 -timeout=5m ./...
go test -run '^$' '-bench=.' -benchmem -count=5 -p=1 ./...
go tool mygo build -platform windows/amd64
go tool mygo build -platform windows/arm64
```

可选测试使用专用目录中的已验证 PP-OCRv6 模型与运行库，设置 `PINPIX_OCR_INTEGRATION=verify`。本次先在空测试目录用原版 `TestPPOCRv6Integration` 的 `download` 模式取得公开样本并校验。系统 OCR 要求已装简体中文识别包并设置 `PINPIX_WINRT_OCR_TEST=zh-CN`。`PINPIX_RECORD_TEST_DIR` 指向可写空目录，PATH 中提供 FFmpeg（本次为 7.1），用于独立解码 Media Foundation 的输出。以上均为测试条件。

```powershell
go vet -tags pinpix_native ./...
go test -v -count=1 -tags pinpix_native ./...
go test -race -count=1 -timeout=6m -tags pinpix_native ./...
```

`pinpix_native` 在子进程的非交互桌面创建真实 HWND。默认使用软件渲染，`MYGO_GPU=1` 可另测 GPU 路径。窗口事件仅发给测试创建的窗口。GDI 像素来自内存 DC，浮窗输入坐标与录屏帧为合成数据，OCR 空闲时钟为模拟时间，识别推理与媒体编码使用本机组件。AI 只连接回环服务，发布检查使用模拟传输。真实外部剪贴板、资源管理器拖放、系统热键冲突、物理多屏 HDR、实际滚动与持续录屏、磁盘真正耗尽、安装升级卸载及 ARM64 运行需另行验证。

## 已观察到的差异

- `TestLegacyPathMoveUndoAndRedo` 中，移动画笔或折线后撤销仍显示移动后的路径。
- `TestNativeVisionLateResponse` 中，切换配置后先显示第二项结果，迟到的第一项结果随后覆盖内容，活动配置和文件仍为第二项。
- `TestNativeCaptureControlPositions` 中，左侧选区的控制条横坐标被限制到 12 DIP，长图预览按固定的 1880 DIP 换边。这里核验实际窗口坐标，未判断物理屏幕上的可操作性。
- `TestReleaseAssetPreference` 中，仅有异架构安装包时也可能被选中。测试不执行下载件。
- 在测试进程创建倒计时并立即取消的试验中，额外设置 `MYGO_GPU=1`，用 `go test -race -tags pinpix_native -count=2 -run '^Test(IsolatedNative|Native)' ./internal/app` 重复运行，曾在窗口断言通过后报告退出竞态。取消回调经 `app.go:1017` 唤醒主线程。MyGo v0.10.0 的 `internal/windows/app.go` 中 `Backend.Signal`（202 行）读取应用窗口句柄，`Backend.Exiting`（366 行）清零同一字段。另一次试验中，D3D11 刷新回调也触发过相同的句柄竞争。
- 提交的 `TestNativePanelDelayAndCancellation` 等到第一次跳秒再取消，并等待窗口关闭通知。上面的 GPU 命令复跑两轮均通过，单测在 GPU 和软件渲染下分别连跑 8 轮和 6 轮也通过。表中完整集成列采用软件渲染。旧框架未修改，仍应检查退出时在途回调和窗口句柄的同步。

为验证断言，另在一次性副本中逐项将首个矩形的起点 x 从 74 改为 75、从动画输入删除重复帧、额外持有一个裁剪片段。三项分别在像素 (74,9)、GIF 只余一次延时、最后一个文件句柄未释放处失败。本目录保留未破坏的样本。
