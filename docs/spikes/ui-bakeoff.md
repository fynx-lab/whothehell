# UI 栈对比：CPUI vs GPUI vs Slint（Phase 0 / 本机实测 + 生态事实）

> 日期：2026-12-26 ｜ 机器：`ZI-MSI`，Windows 11 **10.0.26300.10251**，rtx 5080 Laptop + Intel 集显（Optimus 双显卡）
> 工具链：rustc **1.101.0**（本轮为编译 GPUI 从 1.96.0 升到最新 stable）
> 代码：`spikes/ui-bakeoff/{cpui-hello,slint-hello,gpui-hello}`（三个功能等价的最小窗口：一段文字 + 按钮 + 输入框 + 进度/滑块/色块）
> 测量：`spikes/ui-bakeoff/measure.ps1`（体积 / 启动→主窗口出现 / 1.5 s 后内存）、`modules.ps1`（加载了哪些图形栈 DLL）

---

## 1. 一句话结论

| 框架 | 定位 | 适合本项目吗 |
|---|---|---|
| **Slint**（已拍板 Q3） | 成熟 retained-mode 声明式 UI（`.slint` + Rust/C++ API），Royalty-free/GPLv3/商业三选一 | ✅ **稳妥首选**：API 稳定（1.19.1）、文档/组件齐全（表格/对话框/Toast/双语/DPI）、有公司支持；代价是体积 12.3 MB、占内存、走 GPU |
| **CPUI**（DEEIX-AI，2026-11 底才出现） | Rust **immediate-mode**、**纯 CPU 渲染**（softbuffer/GDI），40+ 组件，Apache-2.0 | ⭐ **最贴合本项目叙事**：4.0 MB exe、**22.3 MB 工作集 / 5.5 MB 私有**、**完全不碰 GPU**（只加载 gdi32/dwmapi）；但项目 **4 周大**、0.4 系列还在天天改 API |
| **GPUI**（Zed 出品） | GPU 加速（Windows 走 D3D11）、immediate+retained 混合、类 Tailwind 链式样式 | ⚠️ **最重**：exe 9.3 MB、**117 MB 工作集 / 158 MB 私有**、必须 D3D11 + dcomp + dxgi、要求最新 stable（1.96 编不过）、API 面向编辑器级应用；对我们小工具过重 |

> 三条实测差异（本机数字，release `opt-level=2, panic=abort`，3 次取最优/最大）：

| | CPUI 0.4.3 | Slint 1.19.1 | GPUI 0.3.0 |
|---|---|---|---|
| 最小 hello exe 体积 | **4 092 KB（4.0 MB）** | 12 544 KB（12.3 MB） | 9 567 KB（9.3 MB） |
| 冷启动 → 主窗口出现（最快一次） | **356 ms** | 324 ms | 456 ms |
| 启动 1.5 s 后 工作集（WS） | **22.3 MB** | 86.7 MB | 117.4 MB |
| 启动 1.5 s 后 私有字节（Private） | **5.5 MB** | 61.1 MB | 158.1 MB |
| 是否用 GPU | **否**（DLL：`dwmapi, gdi32, gdi32full`） | 是（`d3d12, dxgi, dwrite, opengl32` + Intel 集显驱动） | 是（`d3d11, dcomp, dxgi, dwrite` + Intel 集显驱动） |
| 干净 release 构建耗时 | **38.3 s** | 未单独计时（依赖树重；03 号文档记约 2m45s） | 依赖已编译后 58.7 s（冷构建更久） |
| 需要工具链 | Rust **1.89+** | Rust **1.95+** | **必须 ≥ 最新 stable**（0.3.0 用了 `drop_guard`，1.96 编不过；升到 1.101 才过） |

> ⚠️ 口径说明：`windowMs` 是 PowerShell `Start-Process` → 轮询 `MainWindowHandle` 非 0 的时间（含 PowerShell 启动开销与 5 ms 轮询粒度，所以三者差距在噪声区内，只能看量级）；内存是启动 1.5 s 后 3 次的**最大**值；Slint/GPUI 的工作集包含它们加载的 GPU 用户态驱动 DLL 映射。

---

## 2. 生态事实（2026-12-26 查）

| | CPUI | GPUI | Slint |
|---|---|---|---|
| 仓库 | `DEEIX-AI/cpui`（主页 cpui.io，前身是 Winc 的渲染器） | `zed-industries/gpui` | `slint-ui/slint` |
| 创建时间 | **2026-11-28**（4 周） | 2022-06-20 | 2020-05-04 |
| Stars / Forks | 2 903 / 175 | 8 910 / 589 | 25 142 / 1 116 |
| 最新版本 | **0.4.3**（2026-12-21） | **0.3.0**（2026-12-09） | **1.19.1**（2026-11-24） |
| crates.io 总下载 | 26 209 | 1 167 686 | 3 681 542 |
| 发布节奏 | 0.2.1→0.4.3 在 **2.5 周内 6 个版本**（API 还在动） | 随 Zed 走，pre-1.0 明确会破坏性变更 | 1.x 稳定，版本节奏平缓 |
| 许可证（crates.io） | **Apache-2.0** | **Apache-2.0** | `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0` |
| 我们（MIT 产品）能否用 | ✅ 兼容（Apache-2.0 → MIT 兼容，需保留 NOTICE） | ✅ 兼容（Apache-2.0） | ✅ 选 Royalty-free 即可，自有代码保持 MIT（官方 FAQ）；需在“关于”署名 |
| 生产验证 | 新，几乎零外部产品验证（Winc/自举示例） | **驱动 Zed / Delta**（生产级，但都是编辑器类重 UI） | 商业公司 + 多年产品（工业/汽车/嵌入式） |
| 平台 | Windows 10+ / macOS 13 / Linux(glibc 2.28) “Verified”；移动端实验 | Win/macOS/Linux/FreeBSD + WASM；iOS 实验 | Win/macOS/Linux + MCU/嵌入式 |
| 渲染 | **CPU**（winit + softbuffer + 自己写的 CPU 光栅，HarfRust/Skrifa 字体） | **GPU**（Windows = DirectX 11 + DirectComposition；Metal/wgpu/WASM） | GPU（femtovg/GL、Skia）或软件后端可选 |
| 编程模型 | **immediate mode**：`if ui.button("Save").clicked()`；链式样式 `.p(24).gap(12)` | immediate+retained 混合：`Entity`/`Context`/`Render`，`cx.notify()` 重绘；类 Tailwind | retained：`.slint` 声明式标记 + Rust 属性/回调绑定 |
| 无障碍/IME/剪贴板/文件对话框 | OS 原生接口（AccessKit 等） | AccessKit + Zed 已打磨 | 自带（成熟） |
| 组件数 | 40+（可排序表格、树、虚拟列表、日期选择、菜单、Sheet、Toast） | 偏底层，很多要自己搭（Zed 的组件在 zed 仓库里，不随 gpui 发布） | std-widgets 齐全（表格/对话框/菜单/Bar 等） |

---

## 3. 它与本项目红线/叙事的相互作用（关键洞察）

1. **「我们自己是干什么的」——一个“谁在唤醒我的独显”的工具，自己不应该占 GPU。**
   实测：CPUI 只加载 `gdi32/dwmapi` → **不进 GPU 列表**；Slint 与 GPUI 都加载了 `d3d11/d3d12/dxgi/opengl32` 和 **Intel 集显驱动**（说明它们走的是 iGPU，不是独显；但在“GPU Engine”计数里会被看到）。
   → 如果我们自己用 Slint/GPUI，**工具本身会出现在自己的“谁在用 GPU”报告里**，需要文案解释（或做白名单）；CPUI 没这个问题。
2. **“3 秒给出答案 + 20–25 MB 内存”的红线**：本机最小 hello CPUI 22.3 MB WS / 5.5 MB private 达标；Slint 86.7/61.1、GPUI 117.4/158.1 超了（虽然经过真实页面优化后能降，但量级就在那）。
3. **项目风险**：CPUI 才 4 周，0.4 还在几乎每周 breaking change → 如果要选，必须**锁版本 + 把 UI 层与 core 严格分开**（core 是 UI 无关的探测层，换框架成本可控）。
4. **许可**：三者对我们（MIT）都可用；CPUI/GPUI Apache-2.0 最省事（只需保留 NOTICE），Slint 需要履行 Royalty-free 署名并在“关于”里写清。
5. **学习成本/生产风险**：GPUI 是为 Zed 这种 GPU 编辑器造的，API 面向大型 app；对一个“点开就用完关”的小工具，它的复杂度与内存都不划算。

---

## 4. 建议怎么选（三档）

| 方案 | 适用期望 | 代价 |
|---|---|---|
| **A. 保持 Slint（原拍板）** | 要成熟、稳、省心，愿意接受 12 MB exe / 86 MB WS | 最稳；与我们红线有冲突（GPU 占用、内存偏大），需在 UI 里做白名单/文案 |
| **B. 试 CPUI（推荐先做一个 1–2 天的试验分支）** | 想吃“新框架”红利 + 最小内存 + 完全不碰 GPU + 叙事一致 | 4 周大、API 还在动；需要锁 0.4.3 并接受可能的坑（中文输入、DPI、无障碍未实测） |
| **C. 试 GPUI** | 想学习 Zed 的技术栈 | 对我们这个工具明显过重（117/158 MB、必须最新 stable、D3D11+dcomp） |

**我的建议：B + A 双轨做 2 天** —— 用 **同一份 UI 无关的 core**（句柄/电源/音频探测，已经在 `spikes/spike0`），在 `crates/ui` 做两版骨架：CPUI（默认）与 Slint（备选）。谁先做出“卡片 + 虚拟化表格 + 右键菜单 + 深浅色 + 中英 + 125%/150% DPI”的骨架且量出数字，谁上；同时解决 CPUI 两个未验风险：中文输入法、DPI 缩放。

---

## 5. 实测复现

```bash
# 构建（需要 rustc 1.101+；gpui 0.3 用 1.96 编不过）
rustup update stable
cmd.exe /c "cd /d D:\Side\whodunit\spikes\ui-bakeoff\cpui-hello  && C:\Users\zi\.cargo\bin\cargo.exe build --release"
cmd.exe /c "cd /d D:\Side\whodunit\spikes\ui-bakeoff\slint-hello && C:\Users\zi\.cargo\bin\cargo.exe build --release"
cmd.exe /c "cd /d D:\Side\whodunit\spikes\ui-bakeoff\gpui-hello  && C:\Users\zi\.cargo\bin\cargo.exe build --release"
# 量体积 / 启动 / 内存，以及加载的图形栈 DLL
powershell -NoProfile -ExecutionPolicy Bypass -File spikes\ui-bakeoff\measure.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File spikes\ui-bakeoff\modules.ps1
```
（cpui-hello 源码见 `spikes/ui-bakeoff/cpui-hello/src/main.rs`；slint-hello 的 `.slint` 里 ProgressBar 在 1.19 的 std-widgets 中不可用，已换成 `Slider` —— 也说明 Slint 的组件名会随版本变，别照抄旧教程。）
