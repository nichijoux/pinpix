# Rust + GPUI 迁移验证

这里记录 `kettu/pinpix-rust-gpui-pinpix` 分支的本地检查。旧版生产代码来自 `1660413859a4368da5fbfd13ae7eb2ddc1cdbdba`，增加行为样本后的对照提交为 `e90ea57f87fa6526f4582095bc6b39a228070564`，应用版本仍为 1.1.1。最新一次打包使用 `ac03953` 的产品源码、资源和安装器。产品入口、构建与测试均从 [Cargo.toml](../Cargo.toml) 开始。

**已在 Windows 11 x64 上编译和运行隔离用例，并生成 x64、ARM64 两套本机 Windows 包。** 真实桌面端到端等价仍需独立环境确认。额外的两个窗口站测试在创建隔离区时失败。[集成事件](results/integration.txt)和[独占窗口站失败记录](results/station.txt)分别保留结果。

| 检查 | 结果与边界 |
| --- | --- |
| [冻结用例](../testdata/behavior/cases.tsv) | 原 101 项和新增 82 项测试声明加 8 个基准，共 191 行。旧 Go 源文件、原用例、夹具、Go 配置和图标共 155 个文件，与 `e90ea57` 一致。按行号、源文件名和函数名关联 [Rust 映射](map.tsv) 和[执行证据](results/equivalence.csv) |
| Windows Go 对照 | 从 `e90ea57` 归档的独立目录运行常规和 `pinpix_native` 的 `go vet` 与全套测试，并对带标签版本运行 `-race`。[按包与测试名对应的通过记录](results/go-windows.csv)中常规 175 项、带标签及竞态各 182 项通过，均含 3 个子进程辅助入口。带标签实际测试主体 179 项，另 1 项仅适用于非 Windows。历史行为见[旧版说明](../testdata/behavior/README.md) |
| Rust 默认与扩展 | 本轮默认 201 项。第一轮干净目录默认 198 项，WinRT 与 FFmpeg 扩展 204 项，另加 PP-OCRv6、渲染和 LLVM 插桩的套件 211 项，均通过。这些组相互重叠。优化构建另测了模型安装、双分钟回放、资源生命周期和性能。耗时长的专项按各自实施时的提交记录，未在最后一版整组重复执行 |
| 等价性 | 191 条记录关联 161 个 Rust 测试、8 个基准和隔离构建。Windows 上 182 条含辅助入口的测试记录通过，8 条有五轮数据，P083 仅适用于非 Windows。一对多关系要求列出的 Rust 用例全部有执行证据。基准必须找到五轮正数迭代，启动生成相关断言还要求干净构建的哨兵检查。目录中存在同名函数或编译成功都不能替代通过记录 |
| 故意破坏 | [mutations.ps1](mutations.ps1) 只改临时副本的实现。矩形横移一像素、少保留一帧和最后引用未释放均触发原断言，复原后各自通过 |
| 兼容数据 | 双向测试以 7 组人工 JSON 走 Go → Rust → Go 及 Rust → Go → Rust，覆盖 22 个顶层项、7 个快捷键、旧 AI 字段、配置列表及镜像副本。另用独立的 MyGo 测试对端核对两个方向的锁与套接字通信，包括并发首次启动、中文和空格 |
| 系统交互 | 在非输入桌面创建真正的 HWND、GPUI、D3D11、UI Automation、COM、OLE 和内存 DC。只向夹具发送事件。图像、屏幕布局、窗口内容和输入由测试生成。WinRT 和 PP-OCRv6 真推理，Media Foundation 真编码，FFmpeg 独立解码 |
| 安装包 | 214 个受版本控制的构建输入与隔离树逐份比对。x64 与 ARM64 均为 Windows GUI，含 9 个图标图像、1.1.1 版本、PerMonitorV2 与 asInvoker。两个 NSIS 逐个拆包，内含应用与相应便携版哈希一致。ARM64 交叉编译了 30 个测试程序，未执行。x64 两个名称实测早退与参数转发，详见[校验清单](results/SHA256SUMS.txt)与[核验事件](results/packages.txt)。产物未签名。未执行产品安装器、覆盖或卸载在用版本，未推送、打标签或发布 |
| [性能与资源](performance.md) | 8 组原负载、启动、交互、录屏、编码、会话和窗口生命周期的样本。保留了启动、历史重绘和部分资源未完全回落的差异 |
| [待验收项](manual.md) | 真实 Shell、键鼠、外部剪贴板与拖放、多屏 HDR、真实桌面连续录制、真磁盘耗尽、安装升级卸载、Windows 10 和 ARM64 设备等单列 |

## 第二轮贴图定位修复

`ac03953` 在[贴图创建与恢复的共同入口](../src/desktop/pins/mod.rs)按 [MyGo 的显示器选择及换算规则](../src/desktop/pins/placement.rs)把文本、颜色、文件卡片的默认位置和尺寸从 DIP 转为物理像素。移动后的实时位置与图片贴图仍使用物理坐标。关闭后 Ctrl+3 按当前显示器重新创建非图片卡片。

- [窗口回归](../src/desktop/pins/dpi.rs)在 Windows 11 x64 私有桌面上使用实际 150% 缩放。修复前文本卡片位于 (160, 140)，预期 (240, 210)，新增断言失败。修复后首次打开和移动关闭再恢复时，三类卡片的真实客户区左上角均符合预期，分别为 (240, 210)、(270, 240)、(270, 270)。测试调用 Ctrl+3 的恢复函数，未注册系统全局快捷键。
- [坐标用例](../src/desktop/pins/placement.rs)另测合成的 100%、125%、150%、200% 缩放、不同缩放屏幕的跨屏归属和负坐标图片恢复。[本轮记录](results/pin-dpi.txt)含新增的 3 项测试和 6 次窗口读数。
- 第二轮在新的独立源码目录复用上一轮的 Cargo 构建缓存，Cargo 使用离线模式，PATH 已排除 Go 和 MyGo。默认 201 项通过，应用 Clippy 和格式检查通过。已重新构建两个架构的程序和安装包。此前的干净构建、冻结映射、扩展测试、覆盖率和性能数据保留为第一轮证据，未重跑长时专项。

## 验证条件

本次机器为 Windows 11 家庭版，内部版本 26300，Intel Core i5-14600KF（14 核、20 线程），GeForce RTX 5060，驱动 32.0.16.2101。操作系统枚举到一个 2560 × 1440、150% 的物理显示器。没有用于验收的 HDR 或多屏拓扑。仅枚举显示器参数，未采集交互桌面的画面。

使用锁定的 Rust 1.101.0、GPUI 和 Windows 后端 0.3.0、MSVC 14.44.35207、Windows SDK 10.0.26100.0、NSIS 3.13。ARM64 使用工作区内单独准备的 MSVC 交叉工具链和 Rust 标准库，链接目标 SDK。核对包内容用 7-Zip，回放用 FFmpeg 9.0.2。Go 1.27.4、MyGo v0.10.0 仅用于独立的历史对照。

验证子进程使用人工数据根。Windows 组件需要可用的图形窗口站。私有桌面隔离窗口，与当前会话共享窗口站资源。只重定向路径也无法隔离系统剪贴板、热键或注册表。因此常规套件使用非输入桌面、独立的应用身份或工作目录、测试注册表子键和模拟系统边界。没有读取在用 PinPix 配置或密钥。

[额外窗口站测试](../tests/native_station.rs) 要求新建且独占的不可见窗口站。命名创建收到 `0x80070005`，尝试系统分配名称时收到 `0x800700B7`。测试按 [CreateWindowStationW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-createwindowstationw) 的独占创建语义拒绝使用已有窗口站，两个用例均在调用系统剪贴板、注册热键之前失败。没有提升权限或临时占用日常会话。下文通过数不含这两项。

## 功能证据

| 场景 | 使用的生产实现与交叉验证 |
| --- | --- |
| A1 启动与桌面 | [单实例](../src/instance.rs)、[系统消息](../src/native/host.rs)、[启动交接](../tests/instance_wire.rs)、[早到消息](../src/desktop/intake.rs) 和[退出](../src/desktop/exit_check.rs)。实测独占锁、Unicode JSON 交接、关最后窗口、再次唤起、保留窗口位置、销毁 HWND 和等待后台任务。消息由测试投递。托盘按钮、冲突分配和 7 个快捷键路由与系统实际接收分开记录 |
| A1 界面 | [工作台](../src/desktop/panel.rs)、[私有窗口回读](../src/desktop/render.rs)、[辅助功能](../src/desktop/accessibility.rs) 和[输入法](../src/desktop/overlay/typing.rs)。工作台五页、两种语言、系统及手选主题、315 个中英键、录键、菜单、文字预编辑与提交、关闭回收。D3D11 回读离屏渲染目标，不读取桌面 |
| A2 存储 | [路径与迁移](../src/storage.rs)、[配置](../src/settings.rs)、[日志](../src/diagnostics.rs)、[设置往返](settings-roundtrip.ps1)。检查缺失与损坏配置、同目录临时文件、跨卷复制逻辑、本地成功但同步失败、旧位置、过期包、日志轮转、崩溃子进程与远程错误脱敏。真实跨卷故障未测 |
| B1 物理坐标 | [显示器和 GDI](../src/native/capture.rs)、[HDR](../src/native/hdr.rs)、[窗口树](../src/native/snapshot.rs)、[UIA 试件](../tests/uia_window.rs)、[D3D11 纹理](../src/native/hdr/textures.rs)与[遮罩](../src/desktop/overlay/mod.rs)。冻结窗口层级、子控件、裁切、遮挡、透明和最小区域。UIA 的无尺寸容器将父边界传给子节点。真实设备复制 50 次人工 FP16 纹理并重复映射，核对所有像素和格式失败。125%、150%、200% 及负原点为合成布局 |
| B1 编辑 | [选区与历史栈](../src/editor.rs)、[画布](../src/canvas/mod.rs)、[输出断言](../tests/canvas.rs)。矩形、自由轨迹、多边形、取色、每个批注工具、特效顺序、透明边缘、标尺不写入成品、自动打码、撤销和重做。文字抗锯齿和有损编码按已固定的个别样本检查 |
| B2 贴图与交换 | [贴图](../src/desktop/pins/mod.rs)、[选词](../src/desktop/pins/selection.rs)、[恢复与显示变换](../src/pin.rs)、[历史](../src/history.rs) 和[拖放](../src/native/drag.rs)。图、文件、文本、色值四类，选字反向映射、关闭栈 12 项、历史 18 项、两个 28 MiB 预算及超限落盘。清空后 OLE 对象仍能延迟交付 PNG、文件列表和 Shell 项。用[系统 Shell 读取器](../src/native/drag/consumer.rs)取回文件项并再次读取。未向资源管理器实拖 |
| B3 导出 | [静图](../src/export.rs)、[保存按钮](../src/desktop/preview/delivery.rs) 与[系统选择框配置](../src/native/dialog/contract.rs)。四种保存的字节与当时预览相同，独立解码尺寸与像素、检查 PDF 页面和内嵌 JPEG。取消和目录冲突后能继续保存。真实 COM 对话框在 STA 上配置，未调用 Show。界面测试向同一异步返回路径提供临时文件名 |
| C1 长截图 | [拼接](../src/stitch/mod.rs)、[滚动](../src/scroll.rs)、[双向 GDI 测试](../src/native/capture/scroll_axes.rs) 与[旧版对照](results/scroll-reference.csv)。真实测试窗口接收两种滚轮消息，绘制到内存 DC，核对整页像素、停滞、收回和取消。模拟输入回退只记录选择并把消息送回该控件 |
| C2 录屏 | [录制](../src/record/recorder.rs)、[裁剪引用](../src/record/clip.rs)、[控制窗与导出](../src/desktop/recording/trim.rs)、[完整回放](../tests/sustained_playback.rs)。原片与裁剪独立持有、从重复帧开始、缓存超限、暂停和并发停止、关闭裁剪窗后导出、原目标保护、最后句柄删除。GIF、动画 WebP、APNG 按帧解码，MP4 按编号、方向和时基验证 |
| D1 识别 | [本地识别](../src/ocr/service.rs)、[引擎管理](../src/desktop/recognition/manager/checks.rs)、[PP-OCRv6](../tests/paddle.rs)、[WinRT](../tests/recognition.rs)、[条码](../src/barcode.rs)。两引擎在正反色样本识别 `截图测试 2026` 与 `PinPix 12345`，核对边界和行号。真实计时卸载后再加载。下载取消、重试、锁定文件、移除、可撤销马赛克、二维码和一维码另测 |
| D2 AI | [协议](../src/ai/mod.rs)、[可编辑结果](../src/desktop/vision.rs) 和[文档按钮](../src/desktop/vision/delivery.rs)。回环 HTTP，虚构配置，模型列表过期与手填、四类请求、认证、大小限制、交错响应、429 后重试。以实际编辑内容写 Markdown、DOCX、CSV、XLSX，解开 Office 包检查 XML |
| D3 更新与安装 | [服务与选包](../src/update.rs)、[更新界面](../src/desktop/updates.rs)、[安装脚本](../installer/pinpix.nsi) 和[包核对](package-check.ps1)。本地模拟版本、架构排序、静默检查、缺包、中断清理、显式安装意图和启动失败。未执行下载的更新程序 |


## 已知行为与差异

- 保留四个对照结果。移动路径后撤销仍可能保留偏移。重叠的视觉请求按完成顺序写窗口，旧结果可能覆盖新结果，已选配置不随之回退。左侧负坐标选区的控制条仍可能偏到别屏。仅有异架构的更新文件时旧选包顺序仍可能选中它。没有把这些结果改成更理想的预期。
- 纵向与横向粗匹配的行为有区别。对 200 × 160 的规则图案，顺向两次各 60 像素再回 30，最终纵向高 250 或横向宽 290。高频噪声图中纵向同样收回，横向的四像素步长搜索会漏掉这次位移，画布仍宽 320。[基线复现](scroll-reference.ps1) 和 [Windows 成品断言](../src/native/capture/scroll_axes.rs) 分开验证两个输入。
- 应用改用 GPUI 和 Win32。工作台的历史使用可回收的单列列表，旧版为双列。翻页动画限于标题，避免按下和抬起的命中区域移动。原已存在的 JPEG 质量和延时字段提供了直接调节控件。常用按钮、主题、快捷键和配置键按旧版对照。系统字体、原生窗口边缘和个别提示的排版可能不同。
- 自动打码结果在选区被替换后不再写进新选区。即使边界框相同也核对形状和编辑版本。旧配置保留，加载离线引擎前额外核对锁定的 1.32.0 DLL 摘要，手动替换的其他 DLL 可能被拒绝。离线识别失败时仍按旧顺序尝试系统 OCR。
- Windows 的 [Shell 项数组读取接口](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateshellitemarrayfromdataobject) 在本机只请求了 [Shell IDList Array](https://learn.microsoft.com/en-us/windows/win32/shell/clipboard)。仅提供旧版文件列表和 PNG 时收到 `0x80040064`。保留原枚举和延迟生成规则，收到该直接请求时才生成文件，并由 [Shell 项的绑定处理器](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitem-bindtohandler) 返回派生格式。初次解析还会把临时根的 8.3 名称展开，文件相同但路径文本不同。[提供文件实际元数据](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemfromparsingname)后，短名、中文长名、路径阻塞及文件被删除后的重试都保留原路径。该验证只调用私有对象和系统解析器。
- 缓存块为进程内实现细节，使用重复行与无损压缩，难压缩时不强行扩张数据。MP4 对大画面提示编码器少用工作线程，详情见[实测](performance.md)。编码器生成的压缩字节、色彩量化及有损像素可能不同，测试逐格式区分精确比对、帧语义、误差和容器结构。
- 应用仍用 `PinPix.Native.Host` 接收系统消息。仅有通知区图标时 [MainWindowHandle 可能为零](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.mainwindowhandle)，[CloseMainWindow](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.closemainwindow) 不能保证退出。安装脚本在原确认流程之后校验 HWND 所有者、完整 EXE 路径和 PID，再请求正常退出。旧版的限时等待和结束进程回退仍限于目标 EXE。同目录升级沿用安装登记。卸载只删除程序、卸载器和相关快捷方式及登记，保留 `data` 和同目录其他文件。旧版模板会递归删除安装目录。
- 迁移期间曾有一次旧的隔离窗口树测试在断言后由 `CloseDesktop` 返回资源忙，单项重跑 50 次及后续全套均通过。新增的 UIA 计时试件与多路 D3D 窗口并发运行时，曾在取得根元素后超时。按 [UI Automation 客户端缓存](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-cachingforclients) 比较过批量和逐项读取，保留旧版按层获取属性的做法。计时试件独立成为一个 Cargo 集成测试可执行文件，与其他 GPUI 测试顺序运行。试件的时间、重试和判断不变。系统繁忙时仍可能只取得原生窗口。另有阻塞提供方验证 65 毫秒预算、单工作者和迟到结果隔离。

## 在干净目录复跑

下列脚本从仓库根目录调用，建议每条使用单独的 PowerShell 7.2+ 进程。`target` 存放一次性源树、编译缓存和结果，预留足够空间。不要把在用配置放在 `target` 中。工具准备见 [README](../README.md)。普通测试不启动正式常驻实例。默认全目标 Clippy 成功退出，测试及基准里有 7 处不同的风格提示，其中共享的检查由两个测试程序分别编译。保留既有测试原文。对应用库和二进制单独执行的 `-D warnings` 无警告。不要在有在用 PinPix 的账户执行 `cargo run` 做对照。

### Rust、无 Go 源码构建与包检查

`standalone.ps1` 复制 Rust、锁文件、资源、安装脚本、测试及固定数据，拒绝输入中的 Go 文件、已有 EXE、DLL、ONNX 与 syso，并检查 PATH 找不到 Go 或 MyGo。从空的 Cargo 输出目录构建。`-Offline` 使用已缓存的 Cargo 源包，需要预先安装所用 Rust 目标和组件。机器本身装有 Go，对照进程与 Rust 构建环境隔离。没有声称在从未安装 Go 的全新 OS 上测过。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo clippy --lib --bin PinPix --locked -- -D warnings
cargo test --workspace --locked
pwsh -NoProfile -File verification/standalone.ps1 -Offline -Test -Package
```

脚本输出 `PINPIX_STAGE` 和 `PINPIX_BUILD_ISOLATED_OK`。最后一个标志要求所有步骤成功、运行数据哨兵内容和时间保持原样、源图标未改变。使用输出目录下的 `dist` 做下一步，或在当前工作树按照 [构建说明](../README.md) 生成 `dist`。非 PATH 的 NSIS 通过 `-MakeNsis` 指定。以下命令默认使用当前工作树的包。

```powershell
pwsh -NoProfile -File verification/package-check.ps1
pwsh -NoProfile -File verification/host-check.ps1
pwsh -NoProfile -File verification/payload-entry.ps1
pwsh -NoProfile -File verification/mutations.ps1
```

包检查需要 `7z.exe`。第一条只解包和读 PE。第二条编译独立的无页面测试程序，创建一个自己的隐藏窗口，验证另一个路径无操作而正确路径能关窗。第三条只复制本机架构的便携文件到独立目录，PATH 仅留 System32，故意用普通文件阻止首实例初始化。错误码 183 为预期。另用独立监听器检查每个名称两次中文参数交接。这些脚本均未执行产品安装器。最后一条故意制造并撤销临时副本的故障，不会修改仓库中的断言。

### 扩展测试与报表

Windows OCR 需要可识别简体中文与英文的语言包。`ppocr_assets` 会从代码中固定的公开位置获取资源，运行前只准备工作树的 `target/ppocr-fixture/ocr`，不搜索已安装模型。首次运行需要网络。FFmpeg 放到测试进程的 PATH。最后一条有两个约两分钟的录制过程和真实的引擎卸载等待，使用优化构建，保留测试输出。

```powershell
$features = 'ppocr-test,winrt-test,ffmpeg-test,render-test,performance-test,long-record-test,resource-test'
$cpu = 'x86_64-pc-windows-msvc'
cargo test --locked --release --target $cpu --features $features --test ppocr_assets
$env:PINPIX_SAVE_SYNTHETIC_VIEWS = '1'
cargo test --locked --workspace --release --target $cpu --features $features --no-fail-fast -- --test-threads=1
Remove-Item Env:PINPIX_SAVE_SYNTHETIC_VIEWS
```

D3D11 合成图只在显式开启时写入 `target/synthetic-views`。启用 `station-test` 的两项额外检查需要独立的测试环境。当前机器曾实际执行并在独占窗口站的前置检查失败，未把它们计作通过。在满足条件的隔离会话内复跑使用 `cargo test --locked --features station-test --test native_station -- --test-threads=1`。

第一轮 LLVM 统计使用 `render-test,winrt-test,ppocr-test,ffmpeg-test` 的调试构建和 4 个测试线程。211 个 Rust 测试通过。按 [rustc 插桩说明](https://doc.rust-lang.org/rustc/instrument-coverage.html) 和 [Cargo 工作区编译器包装器](https://doc.rust-lang.org/cargo/reference/environment-variables.html) 只对工作区目标启用插桩。合并进程计数后用语法树排除仅测试模块、测试函数和辅助实现。[应用行计数](results/line-coverage.csv) 有 14,369 行映射，其中 12,559 行执行过，覆盖率 **87.40%**。两个只含模块声明、导出或常量的根文件没有计数。没有将未生成的代码、无计数行或其他平台归为已覆盖。它与 Go 语句覆盖率的分母不同。

```powershell
rustup component add llvm-tools-preview --toolchain 1.101.0
cargo test --locked --manifest-path verification/coverage/Cargo.toml
pwsh -NoProfile -File verification/line-coverage.ps1 -Features render-test,winrt-test,ppocr-test,ffmpeg-test
./verification/check-map.ps1
$events = (Get-ChildItem verification/results/events/*.txt).FullName
./verification/check-map.ps1 -Evidence $events -Report target/rechecked.csv
```

`line-coverage.ps1` 可用 `-LlvmBin` 指向与 rustc 匹配的 LLVM 工具目录。它输出 `PINPIX_PROFILES`，其中有原始计数、LCOV、`summary.csv` 和未命中行号。`check-map.ps1` 单独执行时只列用例。指定 `-Evidence` 时需要匹配每项的成功记录，[事件摘录](results/events) 仅含用例名、五轮原始基准数值和隔离构建标志。失败、忽略或证据缺失时检查会报错。摘录用于复核本次运行。验证新版本时要传入新产生的原始日志。


### 用新日志生成对照表

[collect.ps1](collect.ps1)需要五份按上文命令生成的独立日志。运行前先确保日志路径在工作区内。例如可以把一次构建的标准输出和错误流保存到 `target\isolated.log`，并检查进程退出码。运行性能脚本的时间段应避开其他构建。

```powershell
pwsh -NoProfile -File verification/standalone.ps1 -Offline -Test -Package *> target/isolated.log
if ($LASTEXITCODE) { throw 'Standalone build failed' }
```

其余四份日志对应上面的 `ppocr_assets`、七个功能标志的优化版全套、`line-coverage.ps1` 和 `compare.ps1`。第一轮的扩展日志使用 204 项回归，另保留 211 项的覆盖率日志，长时专项见性能表。复跑时可用七个标志一次性收集扩展日志。保留默认测试报告，不加 `--quiet` 或 `--nocapture`。若使用 PowerShell 参数，推荐直接将完整路径传给脚本。

```powershell
$logs = @{
    Isolated = 'target/isolated.log'
    Assets = 'target/assets.log'
    Extended = 'target/extended.log'
    Coverage = 'target/coverage.log'
    Paired = 'target/paired.log'
}
./verification/collect.ps1 @logs
```

首次核对直接使用五份原始日志。脚本再输出精简的成功事件、双方的基准和第二份对照表，要求两次检查得到的用例标识、源文件、绑定和结果完全相同。`PINPIX_EVIDENCE` 给出新目录。现有记录不会被改写。已分别确认删去一轮基准、丢失隔离构建标志、混入窗口站失败记录都会被拒绝。此表只复核映射和运行状态，等价范围仍由原始断言、附注和上述真机限制决定。

### 旧版本的隔离对照

对照脚本需要本地 Git 中的基线对象、Go 和已缓存的旧依赖。在工作树根目录直接运行原 Go 根测试会重写 `resources/icon.png`。请按[原测试说明](../testdata/behavior/README.md) 在临时归档中运行全量回归。下列比较程序只构建检查所需的源树与辅助入口。它们均不进入 Rust 依赖、可执行文件和安装包。

```powershell
pwsh -NoProfile -File verification/mygo-peer.ps1
pwsh -NoProfile -File verification/settings-roundtrip.ps1
pwsh -NoProfile -File verification/scroll-reference.ps1
pwsh -NoProfile -File verification/legacy-measure.ps1 -Benchmarks -Video
pwsh -NoProfile -File verification/compare.ps1
pwsh -NoProfile -File verification/boot.ps1 -Samples 30
pwsh -NoProfile -File verification/early-input.ps1 -Samples 30
```

`early-input.ps1` 只需 Rust。墙钟和性能基准分开运行，已完成的进程和热身样本才用于区分启动阶段。不要将带 LLVM 插桩或与其他编译并行的耗时用于性能对照。

## 构建边界

本地已验证当前稳定版 1.1.1 的构建与包内容。默认 Windows 构建与分发使用 Rust，旧版 Go 对照在单独的工作流执行。三份工作流经 actionlint 检查。版本校验片段接受 `v1.1.1`，拒绝不同版本及不完整标签。没有执行远程 CI、签名、上传或发布。两个包核验脚本当前从 Cargo 读取纯三段数字版本，带预发布后缀的版本尚不能通过这两个入口。
