# Whodunit（谁干的）

> 仓库名：**`Whodunit`**（2026-12-26 定名，原 `who-the-hell` 停用）。

> Windows 上的"元凶定位器"：文件删不掉、U 盘拔不出、端口起不来、电脑不睡 / 半夜自己醒、独显莫名工作、不知道谁在出声——
> **打开它，不用输入任何东西，3 秒给出"谁干的 + 为什么 + 怎么处理"**，用完即关。

- **状态**：🔬 **Phase 0 进行中** —— Spike A（句柄）：非提权 + 提权对照完成，部分通过；Spike B（电源）：提权下与 `powercfg` 对齐成功，部分通过；**Spike D（音频 / M5 亮点）：非提权跑通，部分通过**（2 条验收假设被推翻，见报告）。报告见 `docs/spikes/`。
- **归属**：Fynx 桌面产品矩阵 — 永久免费的口碑与信任工具。
- **许可证**：[MIT](LICENSE)（已开源，2026-12-26）。
- **产品红线**：零常驻 · 零联网 · 零驱动 · 零注入 · 开源 MIT · 不做电脑管家。

## 文档

| 文件 | 内容 |
|---|---|
| [`docs/plan.md`](docs/plan.md) | **决策总纲**：定位、原则、功能路线、技术方案、阶段与退出条件、指标与止损线、风险登记册、待拍板问题 |
| [`docs/research/01-competitive-landscape.md`](docs/research/01-competitive-landscape.md) | 竞品与社区痛点调研（PowerToys / Sysinternals / wholock / OFLH / System Informer / Seismo / Procyon / GpuSwitcher …） |
| [`docs/research/02-winapi-feasibility.md`](docs/research/02-winapi-feasibility.md) | Win32 级可行性核查：每个功能用什么 API、要不要提权、坑在哪、怎么验收 |
| [`docs/research/03-tech-stack-and-distribution.md`](docs/research/03-tech-stack-and-distribution.md) | GUI 栈实测数据、Slint 许可、代码签名、杀软误报、分发渠道、系统基线 |
| [`docs/spikes/handle-scan.md`](docs/spikes/handle-scan.md) | **Spike A 报告**：句柄深扫实测（通道 A/B 对照、新踩到的阻塞坑、预算取值、待办） |
| [`docs/spikes/power.md`](docs/spikes/power.md) | **Spike B 报告**：电源四件套实测（哪些要提权、与 `powercfg` 逐条对齐、结构体布局与 `Size` 语义坑） |
| [`docs/spikes/audio.md`](docs/spikes/audio.md) | **Spike D 报告**（M5）：音频会话实测 —— 静音后 `GetPeakValue` **不归零**、`PID 0` 系统声音也会出声、端点/会话/麦克风枚举 |
| [`docs/spikes/ui-bakeoff.md`](docs/spikes/ui-bakeoff.md) | **UI 栈对比**：本机实量 CPUI vs GPUI vs Slint（体积/启动/内存/是否用 GPU）+ 生态与许可对比 |
| [`docs/spikes/ui-prototype.md`](docs/spikes/ui-prototype.md) | **UI 原型（CPUI）**：打开即自动初检跑通（初检 20–27 ms / 窗口 0.3 s / 28 MB / 5.1 MB exe），含截图与下一步 |
| [`docs/spikes/win10-baseline.md`](docs/spikes/win10-baseline.md) | **Win10 19044 基线（通过）**：v1 报告空白 → 查出动态 CRT 硬依赖（已改 `+crt-static`）；v2 全项通过，并对比 Win10/Win11 差异（`File` 索引 37 vs 42） |
| [`docs/spikes/gpu.md`](docs/spikes/gpu.md) | **Spike C / M6 报告（通过）**：PDH GPU Engine + DXGI LUID→型号；实测 Overwatch 独显 3D 36.6% |
| [`docs/brainstorm/feature-backlog.md`](docs/brainstorm/feature-backlog.md) | 32 条功能候选池（打分排序）+ 跨模块能力 + 命名结果 + 增长设计 |
| [`docs/archive/plan-v1-draft.md`](docs/archive/plan-v1-draft.md) | v1.0 原始方向草案（归档，不再维护） |

## 已拍板的关键决策（五个问题全关闭）

| 问题 | 结论 |
|---|---|
| Q1 V0.1 亮点 | **M5「谁在发声」**（音频会话，免管理员） |
| Q2 开源 | **是，MIT**（见 [`LICENSE`](LICENSE)） |
| Q3 技术栈 | **Rust + CPUI**（UI 框架；同日由 Slint 改定，实测依据 `docs/spikes/ui-bakeoff.md`） |
| Q4 命名 | **`Whodunit`（谁干的）** |
| Q5 打开即自动初检 | **做**（先上，看实测再调 300 ms 预算） |

详见 `docs/plan.md` §6（D1–D11）与 §7。

## 现阶段最该做的三件事

1. ~~Spike D — 音频会话（M5“谁在发声”）~~ ✅ 非提权跑通，报告 `docs/spikes/audio.md`；待补：**多活动输出（插 HDMI/蓝牙）**、**麦克风实时占用（带麦 app）**。
2. **UI 原型已跑通（CPUI）** ✅：
   - 打开即初检（20–27 ms）、“谁在发声”+一键静音；
   - **M1 句柄深扫**（子进程隔离 + 进度 + 取消，4.3 s，占用者表 + 熔断/权限不足提示）；
   - **M3 端口**（TCP/UDP × IPv4/IPv6，`--ports`/`--listening`）；
   - **M4 电源**（`--power`：LastWakeTime 换算、wake_armed；45/50 如实标“需管理员”）；非空唤醒历史已拿到；
   - **C5 权限礼仪**：一键提权重扫 / 刷新电源（ShellExecuteW runas + worker 自启 SeDebugPrivilege，打不开 6100→2400）；
   - **M2 U 盘**（第一步）：卷枚举 `--volumes` + 卷级句柄扫描 `--usb-scan <盘符>`；安全弹出/快速删除策略/真 U 盘未做未验；
   - 见 `docs/spikes/ui-prototype.md`。**下一步：M2 安全弹出 + Spike C/M6 独显 + capture 会话上卡片 + 双语**。
3. ~~Spike A/B/D 双基线（Win10 19044 + Win11 26300）~~ ✅ 2026-12-27 通过（见 `docs/spikes/win10-baseline.md`）；待做：**Defender 全盘扫描门禁** + 尚未覆盖的占用形态（纯 Section 映射、delete-pending、网络共享、U 盘）+ **5 个真实用户样本** + 非空唤醒历史。

> Spike 代码与样本：`spikes/spike0`（Rust，零外部依赖）、`spikes/samples`（PowerShell/bash 样本 + 编排脚本）。
> 注意：`.ps1` 必须 UTF-8 **带 BOM**（PowerShell 5.1 否则按 GBK 解析）。
