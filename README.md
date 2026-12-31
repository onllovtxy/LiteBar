# LiteBar

面向 Windows 11 的轻量原生悬浮任务栏与桌面增强工具，使用 Rust + Windows DirectComposition 构建，单文件运行、无遥测。

> [!NOTE]
> **项目来源与开源声明（GPL-3.0 衍生作品）**
>
> 本项目是基于开源项目 **[Walifun/Smooth-U](https://github.com/Walifun/Smooth-U)** 二次修改而来的个人衍生版本，其最上游开源项目为 **[fursonek/smooth](https://github.com/fursonek/smooth)**。
>
> 原项目的原始版权归原作者所有。依据 **[GNU GPL v3.0](LICENSE)** 开源协议，本项目完整保留原有许可证与开源条款、公开全部修改后的源代码，并在下方与 [CHANGELOG.md](CHANGELOG.md) 中注明自 **2026 年 12 月**起的所有修改内容。

---

## 相比上游的主要修改

LiteBar 保留了上游原生的毛玻璃圆角视觉与 DirectComposition 渲染架构，并针对 Windows 11 日常习惯做了大幅精简与布局调整：

| 模块 | 修改说明 |
| :--- | :--- |
| **任务栏底栏与胶囊** | 默认启用浅色调任务栏底栏（`#f3f5f8`），同时保留各功能岛的圆角胶囊；支持在设置中选择浅色预设或自定义 `#RRGGBB` 底色，收紧任务栏悬浮/选中高亮圆角；网络网速卡片改为紧凑两行显示，时钟新增“仅显示时间”一键开关。 |
| **弹窗悬浮位置** | 快捷设置、月历、托盘、主页、天气、开始菜单等所有弹窗统一悬浮在任务栏上方，不再遮挡任务栏。 |
| **快捷设置（Win11 布局）** | 紧凑调整为 2 页 3×2 磁贴并支持滚轮及右侧圆点上下箭头翻页（第 1 页：Wi-Fi、蓝牙、飞行模式、辅助功能、节能模式、实时字幕；第 2 页：夜间模式、热点、就近共享、投屏、投影、VPN），保留亮度/音量滑块、分应用混音器及简洁底栏。 |
| **托盘上三角与托盘弹窗** | 在状态栏左侧新增独立上三角按钮（展开时箭头翻转），点击在按钮正上方弹出 5 列圆角卡片毛玻璃托盘面板。 |
| **极简月历与双源多城市天气** | 点击时钟弹出纯净 6 周月历（支持农历/节气，移除底部日程栏与输入框）；新增独立天气任务栏按钮（支持配置到左/中/右侧），支持在设置中自由切换 **高德地图** 与 **和风天气** 双数据源（均支持掩码 Key + 小眼睛显隐开关及多城市管理），天气弹窗顶部提供城市下拉框一键切换。 |
| **通知中心与通知小卡片** | 主页弹窗精简为仅通知视图（无通知时保持留白，移除多余设置入口与待办/日程页）；收紧通知小卡片尺寸并去掉右侧冗余的 `×` 关闭按钮。 |
| **开始菜单“所有应用”** | 自动识别并隐藏已收纳进 Windows 11“Windows 工具”的系统组件，使“所有应用”列表与系统原生保持一致（搜索与窗口匹配仍完整保留）。 |
| **精简移除项** | 移除 AI 额度统计、隐私/剪贴板历史监听、T3 Code / OpenCode 智能体提醒，以及外部赞助与镜像链接；检查更新改为指向本仓库 GitHub Releases。 |

完整变更记录见 [CHANGELOG.md](CHANGELOG.md)。

---

## 下载与使用

1. 前往 **[Releases](https://github.com/onllovtxy/LiteBar/releases)** 页面下载最新版 `LiteBar.exe` 或 `LiteBar-x64.zip`（附 `SHA256SUMS.txt` 校验文件）。
2. 双击 `LiteBar.exe` 即可直接运行（单文件绿色版，无需安装）。
3. 后续可在 **设置 → 关于** 中直接检查并更新来自 GitHub Releases 的新版本。

### 常用命令行参数

| 命令 | 说明 |
| :--- | :--- |
| `LiteBar.exe` | 正常运行并接管任务栏 |
| `LiteBar.exe --try` | 试用模式（与系统任务栏并存，不接管系统快捷键） |
| `LiteBar.exe --restore` | 立即恢复 Windows 原生任务栏 |
| `LiteBar.exe --version` | 输出当前版本号 |

> [!TIP]
> 在应用内 **设置 → 关于 → 退出** 同样会立即恢复 Windows 原生任务栏。

---

## 从源码构建

环境要求：**Windows 11**、**Rust 1.90+**（MSVC 工具链）及 Visual Studio C++ 构建工具。

```powershell
# 运行单元测试
cargo test --workspace --locked

# 构建 Release 版本
cargo build --release --locked -p smooth-shell

# 打包为 out/LiteBar.exe 和 out/LiteBar-x64.zip
pwsh ./scripts/package.ps1
```

---

## 仓库结构

- `crates/shell`：主程序入口、任务栏与弹窗视图、窗口与交互调度
- `crates/core`：配置解析、状态模型、更新检查与多语言词条
- `crates/platform`：Windows 系统接口封装（任务栏、托盘、通知、应用列表、媒体、音频、网络等）
- `crates/compose`：基于 Direct2D / DirectComposition 的毛玻璃、阴影与文本渲染层
- `crates/motion`：可中断弹簧动画与动效曲线
- `crates/shapes`：配色、壁纸取色与几何工具

---

## 致谢与开源协议

感谢以下上游开源项目及作者的杰出工作，LiteBar 的核心架构与底层实现均源自于此：

- **[fursonek/smooth](https://github.com/fursonek/smooth)** — 原始开源项目
- **[Walifun/Smooth-U](https://github.com/Walifun/Smooth-U)** — 直接上游分支项目

### 许可证

- 主程序及 `crates/shell`、`crates/core`、`crates/platform` 采用 **[GNU General Public License v3.0 (GPL-3.0-only)](LICENSE)** 协议开源。
- `crates/motion`、`crates/shapes`、`crates/compose` 沿用原有的 **MIT OR Apache-2.0** 双许可证。

本项目为独立开源项目，与 Microsoft、fursonek 或 Walifun 无官方隶属关系。
