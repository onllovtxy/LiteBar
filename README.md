# LiteBar

Windows 11 轻量原生悬浮任务栏与桌面增强工具（Rust + Windows DirectComposition）。

## 主要特性

- **悬浮胶囊任务栏**：可自由调节底栏背景带颜色（默认浅色调 `#f3f5f8` 并保留圆角胶囊），支持预设浅色系与自定义 `#RRGGBB` 色值。
- **纯净月历弹窗**：点击时钟弹出极简月历，支持农历/节气显示，去掉冗余日程栏。
- **Windows 11 风格快捷设置**：点击网络/音量/电量区域弹出与系统一致的 3×2 快捷控制面板（Wi-Fi、蓝牙、飞行模式、辅助功能、节能模式、实时字幕）、亮度与音量滑块、分应用音量混合器及底部电量/设置入口。
- **托盘上三角弹出**：状态栏左侧独立上三角按钮，一键展开 5 列托盘图标面板，箭头随展开状态自动翻转。
- **精简轻量**：单文件原生程序，无遥测，移除 AI 额度、剪贴板历史监听及多余智能体通知模块。

## 构建与打包

需要 Windows 11、Rust 1.90+ 及 Visual Studio C++ 构建工具：

```powershell
# 运行测试
cargo test --workspace --locked

# 构建 Release 版本
cargo build --release --locked -p smooth-shell

# 打包为 out/LiteBar.exe 和 out/LiteBar-x64.zip
pwsh ./scripts/package.ps1
```

## 运行与恢复

- 试用模式（与系统任务栏并存，不接管快捷键）：`LiteBar.exe --try`
- 正常运行：`LiteBar.exe`
- 恢复系统任务栏：`LiteBar.exe --restore`

## 许可证

主程序采用 [GNU GPL v3.0](LICENSE) 协议；`crates/motion`、`crates/shapes`、`crates/compose` 采用 MIT / Apache-2.0 协议。
