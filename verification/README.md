# 验证与打包检查说明

本目录仅保留 Rust + GPUI 实现的发版质量门禁、隔离环境检查与专项验证脚本。旧版 Go 迁移档案已清理，若需回溯基线提交可查阅历史 `1660413` 与 `e90ea57`。

## CI 与发版门禁

以下脚本由 [ci.yml](../.github/workflows/ci.yml) 和 [release.yml](../.github/workflows/release.yml) 直接调用：

- `package-check.ps1`：免安装核验双架构 NSIS 安装包与便携版载荷、PE 版本资源、导入表及卸载清理范围。
- `host-check.ps1` 与 `close-host.nsi`：验证安装或卸载前对匹配隐藏托盘宿主的优雅关闭逻辑。
- `payload-entry.ps1`：验证安装版载荷的早期单实例 IPC 交接路径。

## 回归映射与 Rust 专项工具

- `map.tsv`：被 [tests/mapping.rs](../tests/mapping.rs) 嵌入，用于校验 191 项基线用例与 Rust 测试/基准的对应关系；`check-map.ps1` 可进一步校验每条映射均可被 `cargo test --list` 发现。
- `standalone.ps1` 与 `stage.ps1`：在不含旧产物与本地数据的纯净临时目录中验证独立编译、测试与打包。
- `mutations.ps1`：在临时源码树中注入像素、丢帧与句柄泄漏变异，确认关键测试能有效拦截。
- `early-input.ps1`：在隔离桌面中测量渲染器初始化前的托盘与快捷键消息入队表现。
- `line-coverage.ps1` 与 `coverage/`：使用 LLVM 统计生产模块的代码行覆盖率。

## 隔离测试注意事项

- 复现数据迁移或旧文件清理时，请同时隔离 `PINPIX_DATA_DIR`、`APPDATA`、`LOCALAPPDATA`、`TEMP` 与 `TMP`，避免触碰本机正在使用的 PinPix 配置或更新缓存。
- 若本机已有旧版 PinPix 常驻托盘，请使用独立测试账户或隔离窗口站进行手工验证，以免单实例检测直接唤起旧版进程。
