# Whodunit（谁干的）

> 仓库名：**`Whodunit`**（2026-12-26 定名，原 `who-the-hell` 停用）。

> Windows 上的"元凶定位器"：文件删不掉、U 盘拔不出、端口起不来、电脑不睡 / 半夜自己醒、独显莫名工作、不知道谁在出声——
> **打开它，不用输入任何东西，3 秒给出"谁干的 + 为什么 + 怎么处理"**，用完即关。

- **状态**：🔬 **Phase 0 进行中** —— Spike A（句柄深扫）非提权单基线**部分通过**，Spike B（电源四件套）非提权首轮**未过**（需提权 + 双基线）。报告见 `docs/spikes/`。
- **归属**：Fynx 桌面产品矩阵 — 永久免费的口碑与信任工具。
- **产品红线**：零常驻 · 零联网 · 零驱动 · 零注入 · 不开源不做（拟 MIT）· 不做电脑管家。

## 文档

| 文件 | 内容 |
|---|---|
| [`docs/plan.md`](docs/plan.md) | **决策总纲**：定位、原则、功能路线、技术方案、阶段与退出条件、指标与止损线、风险登记册、待拍板问题 |
| [`docs/research/01-competitive-landscape.md`](docs/research/01-competitive-landscape.md) | 竞品与社区痛点调研（PowerToys / Sysinternals / wholock / OFLH / System Informer / Seismo / Procyon / GpuSwitcher …） |
| [`docs/research/02-winapi-feasibility.md`](docs/research/02-winapi-feasibility.md) | Win32 级可行性核查：每个功能用什么 API、要不要提权、坑在哪、怎么验收 |
| [`docs/research/03-tech-stack-and-distribution.md`](docs/research/03-tech-stack-and-distribution.md) | GUI 栈实测数据、Slint 许可、代码签名、杀软误报、分发渠道、系统基线 |
| [`docs/spikes/handle-scan.md`](docs/spikes/handle-scan.md) | **Spike A 报告**：句柄深扫实测（通道 A/B 对照、新踩到的阻塞坑、预算取值、待办） |
| [`docs/spikes/power.md`](docs/spikes/power.md) | **Spike B 报告**：电源四件套实测（哪些要提权、结构体布局、待办） |
| [`docs/brainstorm/feature-backlog.md`](docs/brainstorm/feature-backlog.md) | 32 条功能候选池（打分排序）+ 跨模块能力 + 命名结果 + 增长设计 |
| [`docs/archive/plan-v1-draft.md`](docs/archive/plan-v1-draft.md) | v1.0 原始方向草案（归档，不再维护） |

## 四个还等着拍板的问题

命名已定（`Whodunit`）。剩下四个见 `docs/plan.md` §7：① V0.1 的亮点选谁（推荐"谁在发声"）② 是否开源（强推荐开源）③ 技术栈（推荐 Slint）④ 是否做"打开即自动初检"（推荐做）。

## 现阶段最该做的三件事

1. ~~`git init` 并把 `docs/` 纳入版本控制~~ ✅ 已做（仓库 <https://github.com/z4none/Whodunit>，私有）。
2. **Spike A/B 的提权对照 + 双基线（Win10 19045 / Win11 26200）** —— 见 `docs/spikes/handle-scan.md` §6、`docs/spikes/power.md` §4 的待办清单。
3. 补齐样本库（现有 `spikes/samples/s01–s07`）并跑 Defender 全盘扫描门禁。

> Spike 代码与样本：`spikes/spike0`（Rust，零外部依赖）、`spikes/samples`（PowerShell/bash 样本 + 编排脚本）。
> 注意：`.ps1` 必须 UTF-8 **带 BOM**（PowerShell 5.1 否则按 GBK 解析）。
