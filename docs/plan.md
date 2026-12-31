# Whodunit（谁干的）— Windows 元凶定位工具 · 产品定义与阶段实施计划

> **版本**：v2.1（2026-12-26；本版变更：项目仓库正式定名 `Whodunit`，原仓名 `who-the-hell` 作废，命名问题 Q4 关闭）
> **前版**：v2.0 调研完善版、v1.0 方向草案（已归档至 `docs/archive/plan-v1-draft.md`）
> **仓库 / 产品名**：`Whodunit`（中文副名：谁干的）
> **归属**：Fynx 桌面产品矩阵 — 免费口碑与品牌引流工具
> **一句话原则**：纯原生、用户态合规、不报毒、聚焦"3 秒揪出元凶"、**不做重型电脑管家**

## 文档地图

| 文件 | 内容 |
|---|---|
| `docs/plan.md` | 本文。决策总纲：定位、范围、技术方案、阶段、指标、风险 |
| `docs/research/01-competitive-landscape.md` | 竞品与社区痛点调研（含竞品对比矩阵、原文证据） |
| `docs/research/02-winapi-feasibility.md` | 每个功能用哪个 API、要不要提权、坑在哪、怎么验 |
| `docs/research/03-tech-stack-and-distribution.md` | 技术栈实测数据、Slint 许可、签名、杀软风险、分发渠道 |
| `docs/brainstorm/feature-backlog.md` | 32 条功能候选池（含打分与排序）+ 跨模块能力 + 命名候选 + 增长设计 |

> 下文引用约定：**01 / 02 / 03 号文档** 分别指 `docs/research/` 下的竞品调研、技术可行性核查、技术栈与分发三个文件；**04 号文档** 指 `docs/brainstorm/feature-backlog.md`。

---

## 0. 相对 v1.0 草案，本版改了什么

| # | 改变 | 依据 |
|---|---|---|
| 1 | **类别重定义**：从"资源占用排查工具"改为 **"问题导向的 3 秒结案器"**，明确不做"更好的任务管理器" | 2026 年新增的 Seismo / Procyon / TMOP / System Informer 已把"监控面板"打成红海（见 01 号文档 §2.8） |
| 2 | **新增"现场初检（Triage）"入口设计**：打开即自动跑 300 ms 廉价体检并给出 0–3 张"你可能想解决的事"卡片，而不只是等功能列表 | 把"3 秒"从口号变成默认路径 |
| 3 | **独显方案替换**：不再以 NVIDIA NVML 为主，改为 **PDH `\GPU Engine` + DXGI 适配器 LUID 归因**，跨 A/I/N、免提权 | 多份开源实现互相印证；NVML 只作可选增强（02 号文档 F6） |
| 4 | **文件锁深扫定为子进程隔离 + 预算截断**，并把"路径必须用 FileIdInfo 身份比对"、"`NtQueryObject` 会永久阻塞"写成硬约束 | PowerToys / go-handle / wholock 三家踩坑记录（02 号文档 F1） |
| 5 | **新增 P0-差异化：端口"无主诊断"**（Hyper-V/WSL 保留端口段 ≠ 进程占用） | 现有工具全都不做，开发者痛点真实（02 号文档 F3） |
| 6 | **U 盘弹出升级为与文件锁并列的主卖点**，并写明处置礼仪（不许杀 explorer、区分快速删除策略） | 01 号文档 §2.2 |
| 7 | **明确 V0.1 不做"关闭远程句柄"**；处置动作分三档（优雅关闭 / 结束进程 / 释放句柄(后置)） | `handle.exe -c` 自带高危属性 + 杀软启发式（03 号文档 §3） |
| 8 | **新增跨模块能力**：诊断报告导出（求助即传播）、CLI + JSON、解释字段、权限礼仪 | 02 号文档 + 04 号文档 C 节 |
| 9 | **新增技术栈结论**：Rust/C++ + Slint 为首选，Tauri/egui/WinUI 3 出局，全部附第三方实测数字 | 03 号文档 §1–2 |
| 10 | **新增自设性能红线并进 CI 门禁**（二进制 ≤12 MB、可交互 ≤400 ms、空窗 ≤40 MB、单查询 p95 ≤1.5 s、0 常驻、0 联网） | 把承诺变成可回归的指标 |
| 11 | **新增杀软误报缓解清单 10 条 + 签名路径结论**（SignPath Foundation / Azure Artifact Signing 资格限制） | 01 号文档 §1、03 号文档 §3–4 |
| 12 | **新增量化指标与止损线**，把"看社区反应"变成可判定阈值 | 原 Phase 2/3 只有定性描述 |
| 13 | **新增风险登记册 + 决策记录 + 待拍板问题的推荐答案** | 原草案第三节仅列 3 个问题无建议 |
| 14 | **命名候选与产品人格**：`Whodunit（谁干的）` + "案件/嫌疑人/证据/结案"词汇体系 | 04 号文档 §3 |
| 15 | 发布前必须补 **git 仓库初始化**（当前目录尚无版本控制） | 见 §4 Phase 0 待办 |
| 16 | **仓库 / 产品定名 `Whodunit`**（中文副名「谁干的」），原仓名 `who-the-hell` 停用；§7 Q4 关闭 | 2026-12-26 拍板 |

---

## 1. 产品定义

### 1.1 一句话定位

> **一款极轻、现代、免安装的 Windows 原生"元凶定位器"**：当文件删不掉、U 盘拔不出、端口起不来、电脑不睡/自己醒、独显莫名工作、不知道谁在出声时，打开它——**不用输入任何东西，它先猜你要解决什么；3 秒内给出"谁干的 + 为什么 + 怎么处理"**，用完即关，不留后台。

### 1.2 在 Fynx 矩阵中的角色

- **商业定位**：永久免费的**口碑与信任工具**，不直接收费。
- **矩阵价值**：在 V2EX / 小众软件 / HelloGitHub / GitHub / Reddit 建立"Fynx 做的工具很干净"的认知，再在"关于 / 更多工具"里温和展示 Fynx 主页与 Kyna Player、PinLaunch。
- **反向价值**：本项目会沉淀一套可复用的 **Windows 用户态取证/诊断内核库**（句柄枚举、电源请求、GPU 归因、Core Audio 会话、提权与保护名单），对矩阵里其他桌面产品（尤其是"播放器功耗/独显占用"这类问题）有直接复用价值。

### 1.3 目标用户与高频场景

| 用户 | 场景 | 对应模块 |
|---|---|---|
| Windows 开发者 / 折腾党 | 端口冲突（含"没人占但起不来"）、构建目录被锁、WSL/Docker 占文件、串口被占 | 端口、文件锁 |
| 进阶桌面用户 / 笔记本用户 | U 盘弹不出、合盖不睡、半夜自己亮屏、独显待机常亮、不知道谁在响 | U 盘、电源、独显、音频 |
| 隐私敏感用户 | 摄像头/麦克风上次被谁用过 | 隐私记录 |
| 所有人 | "文件删不掉"这一最普遍的小挫败 | 文件锁 |

### 1.4 产品原则（比功能更重要）

1. **问题优先于面板**：首页是"我现在遇到的麻烦"，不是图表墙。
2. **零输入即可出结论**：初检（Triage）先猜，猜不中再让用户拖/选/输入。
3. **每条结论必须带"为什么"**：证据字段（掩码语义、请求类型、引擎类型、LUID→型号）不是装饰，是产品价值。
4. **免提权优先**：能不提权就不提权；必须提权时**先说明为什么、结果里标注不全、提权后保留上下文**。
5. **零常驻、零联网、零驱动、零注入**：写进首页承诺，也写进架构（没有后台服务、没有更新器、没有遥测）。
6. **破坏性动作三档 + 二次确认 + 保护名单**：永远先给"不那么暴力"的那一档。
7. **诚实边界**：查不到就说查不到并解释原因（如"该端口无进程占用，落在系统保留段"）；不编造单进程功耗、不把"上次使用"说成"正在偷看"。
8. **每次发布按杀软误报验收**：这是这类工具的生命线，不是发布后的杂事。
9. **一个版本最多加一个新模块**：防止滑向"全家桶"。

### 1.5 差异化定位（相对竞品）

| 竞品类型 | 代表 | 它们的强项 | 我们的切入 |
|---|---|---|---|
| 单项文件锁工具 | PowerToys File Locksmith、Handle、LockHunter、wholock、OFLH | 已成熟、部分免费 | **不靠"能查到"，靠"解释 + 报告 + 多场景聚合 + 3 秒体验"**；PowerToys 的公开缺陷（目录/服务/无 CLI）就是清单 |
| 综合监控/任务管理器 | 任务管理器、资源监视器、System Informer、Seismo、Procyon、TMOP | 全面、有历史/图表 | **我们不做监控面板**；它的问题是"给我看数据"，我们回答"是谁干的" |
| 命令行 | `powercfg`、`netstat`、`handle.exe` | 权威、可脚本化 | 结构化输出 + 可视化 + 一键处置；同时自己提供 CLI，把命令行用户也接住 |

**一句话差异**：> 别人给你 **数据**，我们给你 **结论**；别人要你 **知道问什么**，我们会 **猜你想问什么**。

### 1.6 产品红线（明确不做）

- 不做内存"优化"、垃圾清理、注册表优化、开机跑分、驱动管理、常驻加速。（电脑管家心智，直接摧毁信任）
- 不写内核驱动、不做全局钩子/DLL 注入、不加壳/混淆、不自解压。（必触发 Defender/火绒/360 报毒，免费口碑归零）
- 不走 Electron/WebView 套壳（已用实测数据坐实：WebView2 方案页面 RSS ≈ 330–365 MB、首帧 400–900 ms，见 03 号文档）。
- 不做常驻托盘、不做开机自启、不做遥测上报、不做自动更新器（V0.2 再讨论"手动检查更新"）。**唯一例外在未来**：若要做"时间机器/录屏检测"这类需要常驻的产品，另立项目，不污染本产品。
- 不碰需要检测/对抗安全软件的功能（键盘记录器检测、杀软自己会做的事）。

---

## 2. 功能路线

### 2.1 版本框架

| 版本 | 范围（硬上限） | 说明 |
|---|---|---|
| **V0.1 MVP** | 4 个 P0 模块 + 1 个 P1 亮点 + 跨模块能力（初检/报告/CLI/解释/提权礼仪） | 严格不加塞 |
| V0.2 | 最多 +2 个 P1 模块 | 由社区呼声决定 |
| V0.3+ | 每版 +1 个模块 | 按 04 号文档打分与反馈排序 |

### 2.2 功能清单（P0 / P1 / P2 及明确放弃）

#### 梯队 1 — P0（V0.1 必做）

| 模块 | 用户痛点 | 技术路径（详见 02 号文档） | 权限 | 关键约束 / 已知坑 |
|---|---|---|---|---|
| **M1 文件/目录被谁锁** | 删不掉、改不了名、移动失败 | 双通道：RM（`RmStartSession/RmRegisterResources/RmGetList`）+ 句柄深扫（`NtQuerySystemInformation(SystemExtendedHandleInformation)` → `DuplicateHandle` → `NtQueryObject`，**子进程隔离 + 预算 + 可取消**） | 普通权限（部分场景需提权） | RM **不支持目录**；`NtQueryObject` 与 `GetFileInformationByHandleEx(FileIdInfo)` 都会**永久阻塞**（须先按对象类型过滤 + 工作线程超时 + 按 PID 熔断；⚠️ 实测：访问掩码黑名单不能用于必经路径，会漏报）；路径用 **FileIdInfo** 身份比对（8.3/硬链接/卷 GUID） |
| **M2 U 盘/移动盘为何弹不出** | "设备正在使用中"但不说谁 | 复用 M1：可移动盘符 → `QueryDosDevice`/卷 GUID → 过滤落在该卷上的句柄 → 处置 → 触发弹出（`CM_Request_Device_Eject`，V0.2 再考虑 `FSCTL_DISMOUNT_VOLUME` 强卸） | 普通权限（服务占用需提权） | `explorer.exe` 是最常见元凶，**不许建议杀它**；要区分"快速删除"策略（此时本不需安全弹出）；要让用户明白强卸 ≈ 拔盘 |
| **M3 端口被谁占用** | 本地服务起不来 | `GetExtendedTcpTable/GetExtendedUdpTable`（`OWNER_PID_ALL`，**v4+v6 都要**）+ 进程路径/命令行；**无主时的保留端口段诊断** | 普通权限（补全路径/命令行/服务归因需提权） | PID 4 (System) 只能归因到"内核/HTTP.sys"；**"没人占但起不来" = 保留段**，这是本模块的差异化钩子 |
| **M4 谁阻止了睡眠 / 谁唤醒了它** | 半夜自己亮屏、合盖发烫 | `NtPowerInformation` 未公开信息类：`GetPowerRequestList`（请求类型 DISPLAY/SYSTEM/AWAYMODE/EXECUTION + reason）、`SystemWakeSource`、`LastWakeTime`、`WakeTimerList`；辅以 Kernel-Power 事件日志（42/1/107）；`powercfg` 文本解析作交叉校验与降级 | **`powercfg /requests` 需管理员**，我们同样如此，必须明示；⚠️ **实测（2026-12-26，Spike B）**：非管理员下 `GetPowerRequestList(45)` / `WakeTimerList(50)` 返回 `STATUS_ACCESS_DENIED`；**仅 `LastWakeTime(14)` / `SystemWakeSource(35)` 免提权可用**；`powercfg /devicequery wake_armed` 也免提权。UI 规则：只显示 `PowerRequestCount` 之和 > 0 的条目（与 `powercfg` 一致；实测 20 条里只有 2 条计数非零） | 不伪造单进程功耗（只有 SRUM/E3 事后估计）；`[DRIVER]` 请求没有进程名，如实展示；**未公开 API 在 Win10 19045 / Win11 26200 行为可能不同 → Phase 0 双系统验证** |

#### 梯队 2 — P1（V0.1 选 1 项，其余进 V0.2）

| 模块 | 用户痛点 | 技术路径 | 权限 | 评估 |
|---|---|---|---|---|
| **M5 谁在发声 / 一键静音** ⭐推荐 | 一堆标签页和软件，不知道谁在响 | `IMMDeviceEnumerator` → `IAudioSessionManager2::GetSessionEnumerator` → `IAudioSessionControl2::GetProcessId` + `IAudioMeterInformation::GetPeakValue`；`ISimpleAudioVolume::SetMute` 做**每会话静音** | **免管理员** | 已验证、实现最轻、演示效果最强（⚠️ 实测 2026-12-26：**静音后 `GetPeakValue` 不归零**，VU 归零要由 UI 按 `GetMute` 处理；`PID 0` 系统声音也能出声且归因不到进程）、零风险 → **V0.1 首选亮点（已拍板 Q1）** |
| **M6 独显上在跑什么** | 未玩游戏独显常亮、风扇起飞 | PDH `\GPU Engine(*)\Utilization Percentage`（实例名 `pid_<pid>_luid_0x..._engtype_<type>`）+ `Running Time` 差分 + DXGI `AdapterLuid`→型号 归因；显存用 `\GPU Process Memory` | **免管理员** | 差异化最强但误报风险最高（不能宣称"独显被唤醒"，只能说"独显上有活动"）；`NextValue` 单实例数十~数百 ms → 必须后台采样。**Phase 0 必过 spike** |
| **M7 摄像头/麦克风被谁用** | 怀疑后台偷看偷听 | `HKCU/HKLM\...\CapabilityAccessManager\ConsentStore\{microphone,webcam}`（`NonPackaged` 下 `LastUsedTimeStart/Stop`，FILETIME；`Stop==0` = 进行中）+（待验证）Core Audio Capture 会话做实时 | 免管理员 | 纯读零风险；**最大风险是文案**（必须写"上次使用记录"，不能写"正在偷看"）；注册表只留最近一次 |

#### 梯队 3 — P2（V0.2+ 视反馈决定）

| 模块 | 技术路径 | 延后理由 |
|---|---|---|
| 谁在写我的盘 | `GetProcessIoCounters` 差分（免提权）→ V0.2 再加 ETW `Kernel-File`（需提权）追踪具体文件 | 稳态采样类，容易变常驻 |
| 谁在偷跑流量 | ETW `Kernel-Network`（需提权）与 TCP 表快照 join；免提权备选 `GetPerTcpConnectionEStats`（待验证） | 同上 |
| 内存"对不上账" | `GetPerformanceInfo` + 进程 WorkingSet/Private/Shared + 内核池/共享提交/压缩内存 分解 | 属"解惑"型；且必须拒绝做"一键释放内存" |
| 谁在阻止关机/重启 | `EnumWindows` + `ShutdownBlockReasonQuery`（可跨进程） | 只有调用了原因 API 的程序才报得出；**绝不发 `WM_QUERYENDSESSION` 试探** |
| 谁在抢焦点/偷弹窗 | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`，"观察 10 秒"模式 | 需要新交互范式（观察模式），先做原型 |
| 谁占了串口 COM | 复用 M1 句柄深扫（查 `\Device\Serial*` 句柄） | 小众但有硬需求，成本几乎为零 |
| 单应用耗电排行 | SRUM/E3（`powercfg /srumutil` 导出解析） | 需提权 + 解析重 |
| 可疑后台进程提示 | 无窗口 + 高 GPU + 路径在 temp/AppData → 提示性标记 | 只能提示不能定性，措辞风险 |

#### 梯队 4 — 明确放弃（不纳入规划）

| 方向 | 放弃依据（已核实） |
|---|---|
| 谁在监听剪贴板 | 监听链在内核 `win32k`，用户态无枚举 API；强做需驱动/注入 → 报毒 |
| 谁占了全局热键 | 无枚举归属者的公开 API（最多试探某组合是否被占） |
| 内核级强断句柄 | 需驱动签名 + 高危 |
| 录制/共享屏幕归属 | 官方无"谁在采集"的 API；社区方案靠注册表残留 + 共享提示窗 + 进程名推断、且本质需要常驻托盘；与零常驻承诺冲突 → 最多做"打开即查此刻是否在录屏"，且待验证 |
| 键盘记录器检测 | 不可靠 + 制造恐慌 |
| 自启项体检（Autoruns-lite） | 会把产品拉进"优化大师"叙事，牺牲锐度 |
| 开机加速/清理/驱动管理 | 电脑管家心智，红线 |
| "时间机器"回放 | 必须常驻；Seismo 已占位。另立项目再议 |

### 2.3 跨模块能力（V0.1 必须有，成本低但决定口碑）

| 能力 | 说明 | 验收 |
|---|---|---|
| **C1 现场初检 Triage** | 启动 300 ms 内跑廉价探测器（音频会话、可移动盘占用、是否有活动电源请求、独显是否有活动、常见开发端口是否在监听）→ 首页直接给 0–3 张卡片 | 冷启动到首屏卡片 p95 ≤ 400 ms |
| **C2 诊断报告导出** | 一键复制 Markdown（环境 + 结论 + 证据表 + 已尝试动作），页脚一行"由 Whodunit 定位"（默认开、可关、提前告知） | 报告能直接贴进论坛且看得懂 |
| **C3 三档处置** | 优雅关闭（`WM_CLOSE`）→ 结束进程（二次确认）→ 释放句柄（**V0.1 不做**） | 保护名单（PID≤4、System、csrss、wininit、winlogon、lsass、smss、services、explorer、本进程）拦死 |
| **C4 解释字段** | 每条结论带"为什么"（掩码语义 / 请求类型 / 引擎类型 / 卷与卷策略） | 每个模块至少 1 个解释字段 |
| **C5 权限礼仪** | 默认免提权；结果不全就地说明；一键提权并**保留当前目标**；绝不静默提权 | 提权后不需要用户重新拖文件 |
| **C6 CLI + JSON** | `wth port 8080 --json`、`wth lock .\build --json`、`wth audio`、`wth tray?no`；`--kill` 需显式确认 | 与 GUI 共用 core；CI 里能跑 |

---

## 3. 技术方案

### 3.1 技术栈（数据来自 03 号文档）

**当前选择：Rust + CPUI 0.4.x（2026-12-26 Q3 拍板）**。本机框架对比见 `docs/spikes/ui-bakeoff.md`，当前 CPUI 原型见 `docs/spikes/ui-prototype.md`。下表保留此前筛选 Slint 时引用的第三方基准，作为历史记录；它并非当前实现的性能数据。

**原方案：Rust + Slint（已被 CPUI 取代）**

| 候选 | 二进制 | 页面 RSS | 暖启动首帧 | 结论 |
|---|---:|---:|---:|---|
| Slint（zsui 基准，Full App 档） | 9.84 MiB | 24.69 MiB | 70 ms | 历史候选 |
| Iced（同上） | 4.09 MiB | 21.00 MiB | 101 ms | 备选（表格/菜单人机工程较弱） |
| eframe/egui（同上） | 5.63 MiB | 100.32 MiB | 553 ms | ❌（另一基准测其为 12–17 MB，数据矛盾，但两份都不支持它最合适） |
| Tauri 2 / WebView2（同上） | 2.65 MiB* | 347.27 MiB | 421 ms | ❌ 量级不合格 |
| Win32 自绘（ZSUI 参照） | 1.27 MiB | 18.23 MiB | 65 ms | ⚠️ 退路（体积最优，需自研 UI 层） |

- Slint 许可已核实为三选一（Royalty-free / GPLv3 / 商业），官方 FAQ 明确自有源码可继续用 MIT/Apache；这是备选方案的历史调研。
- 当前 CPUI 采用 Apache-2.0 许可证；自有代码 MIT，发布时保留第三方许可信息。本机原型体积、启动与内存数据见 `docs/spikes/ui-prototype.md`。

### 3.2 架构

```
┌ crates/ui：CPUI GUI + CLI ──────────────────────────────┐
│ 首页廉价初检 / 模块卡片 / 深扫进度与取消 / 结果提示       │
└─────────────────────┬───────────────────────────────────┘
          ┌───────────▼────────────────────────────────┐
          │ crates/core：Windows 探测与结果类型          │
          │ handles / usb / ports / power / audio / gpu │
          │ elevate / process / probe                    │
          └───────────┬────────────────────────────────┘
                      │ 深扫单独启动本程序
          ┌───────────▼────────────────────────────────┐
          │ whodunit.exe --scan-worker（15 s 上限）       │
          └────────────────────────────────────────────┘
```

- 当前 `crates/core` 包含 Win32 FFI 和 `windows` crate，UI 不直接实现各类探测；GUI 与 CLI 同一 exe，核心探测可复用。
- 深扫在子进程中执行，带进度、取消和整体 15 s 上限；超时或权限不足时报告可能不全。USB 的 GUI/CLI 卷级扫描和提权重扫也使用此路径。
- GPU、音频和电源探测在后台线程生成数据，UI 读取快照。之前规划的统一 Finding/Action 契约仍未实现。

### 3.3 性能红线（进 CI 门禁）

| 指标 | 目标 | 硬门槛 |
|---|---|---|
| 单文件发布产物 | ≤ 12 MB | ≤ 20 MB |
| 冷启动 → 可交互 | ≤ 400 ms | ≤ 800 ms |
| 空窗工作集 | ≤ 40 MB | ≤ 80 MB |
| 空闲 CPU | ≈ 0% | ≤ 0.5% |
| 单次查询 p95（对应"3 秒"承诺） | ≤ 1.5 s | ≤ 3 s |
| 常驻进程 / 联网 / 驱动 | 0 / 0 / 0 | 红线 |

> 这些数字在应用内**本地**记录（不上传），发布前由脚本汇总成 `docs/perf.md`。

### 3.4 合规与杀软约束（写进代码规范，见 03 号文档 §3）

- 禁止：驱动/服务/钩子/注入、加壳压缩、自解压、读写系统文件、静默改启动项、读浏览器凭据、联网上报。
- V0.1 不实现"关闭远程句柄"。处置动作全部二次确认 + 保护名单 + 结果验证（如关句柄后复检文件是否可删）。
- 发布门禁：每次 release 用 VirusTotal 跑全部引擎并附结果截图；出现误报按微软提交入口申诉并在 issue 公开进度。
- **签名**：Defender 官方开发者 FAQ 明确"不接受开发者申请白名单"，只建议**用可信根证书稳定签名**。成本核实：Azure Artifact Signing（原 Trusted Signing）Basic **$9.99/月含 5,000 次签名**，但**个人开发者的公共信任证书目前仅限美国/加拿大**；**SignPath Foundation 对符合条件的开源项目免费**（要求 OSI 许可、无商业双授权、无恶意行为）。→ **开源 + SignPath 是我们最现实的签名路径**。

### 3.5 测试策略

| 层 | 内容 |
|---|---|
| 单元 | core 纯函数（合并/去重/风险分级/报告/CLI 解析）；含负样例 |
| 集成（真实进程） | 写锁进程必须被 RM 报出且进程退出后消失；只读持有着必须被深扫报出；播放中的进程必须出现在音频会话里；`PowerCreateRequest` 测试程序必须被电源模块报出 |
| 稳定性 | 句柄深扫在全表扫描期间有同步管道句柄时**不得挂起**（含构造样本） |
| 兼容 | **Win10 1904x（19044/19045）/ Win11 26200 双基线各跑一遍**（未公开 API 的主要风险面；19044 与 19045 同属 19041 平台，任一均可） |
| 安全 | 保护名单不得被绕过；`--kill` 无确认不得执行；报告不含敏感路径（默认脱敏 `%USERPROFILE%` 之外的用户名） |
| 体检 | 二进制体积/启动/RSS/p95 由脚本采集并与上一版对比 |

---

## 4. 阶段计划

> 不预设固定工期，但每个阶段有**退出条件**，不达标不进入下一阶段。

### Phase 0：验证与勘界（最关键的一个阶段）

**目标**：把所有"待验证"变成"已核实"；宁可在这里砍功能，也不要在 UI 里翻车。

1. **建仓与纪律**：仓库、`CONTRIBUTING`/`SECURITY` 已建；GitHub Actions 已包含 Windows 构建、单元测试、实际进程句柄回归、20 MiB 体积门禁与静态 CRT 门禁。VirusTotal 检测、签名与发布流程尚未落地。2026-12-30：发布候选 `dist/whodunit.exe` 的 Defender 自定义扫描（`MpCmdRun -ScanType 3 -File ... -DisableRemediation`）**found no threats**。2026-12-31 VirusTotal 首扫：**2/74 误报待申诉（Microsoft Wacatac.B!ml / SecureAge APEX Malicious），在线引擎门禁未通过**，详见 `docs/spikes/reports/virustotal-2026-12-31.md`。
2. **Spike A — 句柄深扫**（最大技术风险）
   - 过关：7 个场景全部符合预期（见 02 号文档 F1 的验收表）；全表扫描期间遇阻塞句柄不挂起；Defender 对**发布 exe** 自定义扫描 0 检出；非管理员/管理员结果差异符合预期。整盘扫描不作为发布门禁（2026-12-30 口径修正：整盘扫描检查的是个人机无关文件，不能证明本工具正确性）。
   - 产出：`docs/spikes/handle-scan.md`（耗时分布、命中率、误报、截断行为、预算取值建议）。
3. **Spike B — 电源四件套**（第二大风险）
   - 过关：`GetPowerRequestList` / `SystemWakeSource` / `WakeTimerList` 的结果与 `powercfg /requests|/lastwake|/waketimers` **逐条一致**；**Win10 1904x 与 Win11 26200 均通过**（✅ 2026-12-27：Win10 19044.3031 + Win11 26300 均已对照一致，见 `docs/spikes/win10-baseline.md`）。
   - 产出：`docs/spikes/power.md`。**若此 spike 不过 → M4 降级为"调用 powercfg 解析文本"方案或后移到 V0.2，绝不硬上。**
4. **Spike C — GPU 归因**
   - 过关：双显卡笔记本上，浏览器刷网页时独显无活动；跑 3D 应用时正确归因到 PID；LUID→型号映射正确；采样线程不卡 UI。
5. **Spike D — 音频会话**
   - 过关：多标签浏览器 + 播放器 + 静音的会话 三者状态区分正确；一键静音后 `GetMute=true`（⚠️ 实测 2026-12-26：**`GetPeakValue` 不会归零**，VU 视觉归零由 UI 按 `GetMute` 处理；`PID 0` 系统声音会话可能 Active 且带峰值且归因不到进程）；多输出设备（HDMI/蓝牙）都能枚举到；顺带验证 Capture 会话能否用于麦克风实时占用。
6. **基线样本库**：准备 10 个可复现的"真实占用"样本（PowerShell 写锁、只读打开、VS 构建锁、WSL/Docker、Excel 打开 U 盘文件、视频播放器、Vite 开发服、Hyper-V 保留端口、`PowerCreateRequest` 测试程序、Chrome 播放音频），全部脚本化 —— 它们同时是**自动化测试资产**。
7. **UI 栈验证**：采用 CPUI；卡片、滚动、音频会话、中文显示与启动实测见 `docs/spikes/ui-prototype.md`。虚拟化表格、右键菜单、深浅色、双语与 125%/150% DPI 验证仍待完成，并需重新测量完整 UI 的体积、启动及 RSS。
8. **竞品亲测**：把 PowerToys File Locksmith、Handle、wholock、TCPView、`powercfg` 在同样 10 个样本上跑一遍，产出**实测对比表**（这张表既是产品设计依据，也是未来首发帖最有说服力的素材）。

**退出条件**：Spike A/B 全过；C/D 至少 C 过；UI 栈实测进红线；10 个样本自动化可跑。

### Phase 1：V0.1 MVP 开发与内测

- **范围**：M1 文件锁 + M2 U 盘 + M3 端口 + M4 电源 + **1 个 P1 亮点（推荐 M5 谁在发声）** + C1–C6 跨模块能力 + 双语 UI。
- **交付形态**：绿色单文件 `whodunit.exe`；可选安装版（右键菜单为 HKCU 开关、完全可逆）；CLI 与 GUI 同体；**“关于 / 更多工具”页放 Fynx 主页 + Kyna Player / PinLaunch 简介入口**（温和导流，不做弹窗/横幅）。
- **权限体验**：默认普通权限启动；结果区就地提示“以管理员重扫可看到 N 个系统进程”；提权后保留上下文。
- **信任建设**：纯开源（推荐 MIT/Apache-2.0），README 顶部直接写"不常驻 / 不联网 / 不装驱动 / 不留服务"，并贴 VirusTotal 结果与构建说明。
- **内测**：找 5–8 个真实用户（至少 2 个非开发者）做 3 个任务的可用性测试——"删不掉的文件夹 / U 盘弹不出 / 谁在放音乐"，记下每一次犹豫的地方。
- **退出条件**：10 个基线样本全部在 GUI+CLI 通过；体积/启动/RSS/p95 进红线；**发布 exe 的 Defender 自定义扫描 0 检出 + 至少 2 家在线引擎（VirusTotal）0 误报**；有签名。整盘扫描不是门禁（只有干净虚拟机全套测试才可选）。

### Phase 2：社区首发与最小验证

- **首发素材（缺一不可）**：1 支 3 秒 GIF（U 盘）、1 张"问题→答案"截图、1 张与系统自带/PowerToys 的实测对比表、1 篇有诚意的作者帖（讲清为什么不做常驻、为什么开源、为什么不做清理）。
- **渠道**：V2EX 分享创造 → 小众软件 → HelloGitHub 投稿 → GitHub Trending 争取 → r/windows、r/software、r/sysadmin（需英文 README）→ winget/scoop 提交 → Show HN。
- **观察窗口**：首发后 30 天。

### Phase 3：决策分叉（用阈值判断，不靠感觉）

**继续投入（进 V0.2）**当且仅当以下 ≥ 3 条成立：
- GitHub Star ≥ 800 或 Release 下载 ≥ 5,000；
- 首发帖有效互动（不含灌水）≥ 80 条，且**≥ 5 条是具体的"能不能加 XX"诉求**；
- 至少 1 次自然二次传播（被非首发渠道的博主/月报收录）；
- 通过工具内链接跳转到 Fynx 主页/其他产品的点击 ≥ 300；
- 杀软误报反馈 ≤ 2 例且已闭环。

**收口（只留 Bug 修复）**当以下任一成立：
- 30 天 Star < 200 且下载 < 1,500；
- 评论区主流反应是"PowerToys / 系统自带 / 火绒已够用"且无具体新诉求；
- 出现无法闭环的杀软误报（核心引擎持续拦截）；
- 单次维护成本（Spike 级的 API 兼容适配）显著超过引流收益。

收口后的定位：作为 Fynx 免费小工具保留在官网作品集，研发精力转回主线产品（沿用 v1.0 的判断）。

---

## 5. 风险登记册

| # | 风险 | 概率 | 影响 | 缓解 |
|---|---|---|---|---|
| R1 | **杀软误报（HackTool 类）** | 中高 | 致命 | 3.4 的 10 条约束 + 签名 + VirusTotal 门禁 + 误报申诉 + Release 里公开检测结果 |
| R2 | "PowerToys / 系统自带已够用"的社区认知 | 高 | 高 | 不打"能查到"；打"解释 + 报告 + U 盘 + 电源 + 音频 + 独显"的组合；Phase 0 做实测对比表反驳 |
| R3 | 竞品同步扩张（wholock 加端口、PowerToys 修 bug、Seismo 抢心智） | 中 | 中 | 保持"问题导向 + 结案 + 报告"的定位差异；每版只加 1 模块换速度 |
| R4 | `NtQueryObject` 挂起 → 用户以为程序 froze | 中 | 高 | 子进程隔离 + 预算截断 + UI 明示进度与"结果可能不全" |
| R5 | 未公开 API 在 Win10/Win11 行为不同 | 中高 | 中 | Phase 0 双基线验证；powercfg 文本解析做降级路径 |
| R6 | 提权墙把大半用户挡在门外 | 中 | 中 | 免提权优先；就地说明 + 一键提权保留上下文；把"必须管理员"的项降级到 P2 |
| R7 | 用户预期"点了就能删掉/就能弹出" | 中 | 中 | 结果页解释"为什么不能删"；处置动作给三档；不承诺必然成功 |
| R8 | GPU 模块误报引发"我的电脑被黑了"恐慌 | 中 | 中 | 措辞降级（"独显上有活动"≠"被唤醒"）；无窗口 3D 活动只提示不定性 |
| R9 | 隐私模块文案被读成"正在被偷看" | 中 | 中 | 强制标注"上次使用记录"；`Stop==0` 才说"正在进行" |
| R10 | 签名成本/资格（个人无法用 Azure Artifact Signing 公共信任证书） | 高 | 中 | 开源 → SignPath Foundation；或先无签名 + 显著的风险说明 + 后续补 |
| R11 | 项目贪多变"全家桶"，失去锐度 | 中 | 高 | "每版最多 1 新模块"硬规则；首页永不放图表墙 |
| R12 | Windows 10 已于 2025-10 结束支持（消费者 ESU 至 2026-10） | — | 中 | 仍支持 Win10 19045 但不为 Win7/8 做适配；文档明确基线 |
| R13 | 商标/包名占用（Whodunit 为常见英文词） | 中 | 中 | 命名已定（不再摇摆）；发布前仍需查 winget ID / GitHub 同名仓 / 商标；若英文名被占，保留中文名「谁干的」、英文改用备选 Culprit |

---

## 6. 决策记录

| # | 决策 | 理由 | 状态 |
|---|---|---|---|
| D1 | 定位为"问题导向的结案器"，不做任务管理器 | 监控面板红海（Seismo/Procyon/TMOP/System Informer） | ✅ 建议采纳 |
| D2 | V0.1 亮点选 **M5 谁在发声** | 免管理员、技术已验证、演示效果最强（静音→VU 归零）、零合规风险 | ✅ **已拍板（2026-12-26，Q1）** |
| D3 | M6 独显不进 V0.1，除非 Phase 0 spike 全过 | 误报风险最高、需要双显卡测试硬件 | ✅ 建议采纳 |
| D4 | 独显技术路线改 PDH + DXGI（弃 NVML 为主） | 跨厂商、免提权、单一路径 | ✅ 建议采纳 |
| D5 | 深扫一律子进程隔离 + 预算截断 | 三家前车之鉴；可取消/可进度 | ✅ 建议采纳 |
| D6 | V0.1 不做"关闭远程句柄" | `handle.exe -c` 自带高危 + 杀软启发式 | ✅ 建议采纳 |
| D7 | 开源（**MIT**，2026-12-26 拍板） | 系统级工具的信任是唯一通货；且 SignPath 免费签名路径要求开源 | ✅ **已拍板（Q2）：MIT** |
| D8 | 技术栈 **Rust + CPUI**（2026-12-26 拍板；此前曾定 Slint，同日改为 CPUI） | 本机实测：CPUI 4.0 MB exe / 22 MB WS / **不碰 GPU**（Slint 12.3 MB / 87 MB / 走 GPU；GPUI 9.3 MB / 117–158 MB / D3D11），见 `docs/spikes/ui-bakeoff.md` | ✅ **已拍板（Q3）：Rust + CPUI** |
| D9 | 零常驻 / 零联网 / 零驱动 / 零遥测 | 品牌承诺与架构一致 | ✅ 建议采纳 |
| D10 | 产品名 / 仓库名 **`Whodunit`**（中文副名：谁干的） | 直译定位 + 自带"案件/嫌疑人/证据/结案"词汇体系 | ✅ **已拍板（2026-12-26 仓库改名 Whodunit）** |
| D11 | **打开即自动初检（做）**（2026-12-26 拍板） | “3 秒给出答案”的实现方式；启动时跑 5 个廉价探测器，守住 300 ms 预算 | ✅ **已拍板（Q5）：做（先上，看实测再调）** |

---

## 7. 待拍板（附推荐答案与理由）

> ✅ **5 个待拍板问题已全部关闭（第一次：Q4 命名 2026-12-26；第二批：Q1/Q2/Q3/Q5 同日拍板）**。以下保留推荐答案与理由备查。
> 拍板结果：**Q1 = M5“谁在发声”** 、**Q2 = 开源（MIT）** 、**Q3 = Rust（Slint GUI）** 、**Q5 = 做（先打开试试，看实测再调）**。
**Q1. V0.1 的 P1 亮点选谁？ → ✅ 已拍板（2026-12-26）：M5「谁在发声」。**
→ 原推荐：“谁在发声（M5）”：免管理员、技术路径已验证、实现量最小、演示效果最强（一键静音后电平条瞬间归零，是最适合 GIF 的 3 秒）；并且它天然打破“这只是个文件锁工具”的印象。
→ “独显（M6）”痛点更猛、差异化更大，但**误报会毁掉“3 秒可信”的口碑**，且需要双显卡机器做验证。建议 Phase 0 并行 spike，过了就进 V0.2 首发主打。

**Q2. 是否开源？ → ✅ 已拍板（2026-12-26）：开源，许可证 MIT。**
→ 原推荐：开源（MIT 或 Apache-2.0）。三条理由：① 用户要运行一个“能枚举全系统句柄、还能杀进程”的工具，开源是唯一有效的信任手段；② SignPath Foundation 的免费签名要求 OSI 许可且不接受商业双授权；③ GitHub 本身就是首要传播渠道。
→ 需接受的事实：Slint 的 Royalty-free 许可不影响我们自有代码保持 MIT（官方 FAQ 明确），但要在“关于”里落实署名；且代码会被抄——护城河在品牌与迭代速度，不在代码。
→ 落地：已加 `LICENSE`（MIT, 2026 Fynx），仓库已于 2026-12-26 转为 **public**。

**Q3. 技术栈？ → ✅ 已拍板（2026-12-26）：Rust + CPUI（UI 框架 CPUI 0.4.x，Apache-2.0；从最初的 Slint 改为 CPUI）。**
- 依据：本机三框架实测（`docs/spikes/ui-bakeoff.md`）—— CPUI 4.0 MB / 22 MB WS / 纯 CPU 不加载任何 GPU 栈；Slint 12.3 MB / 87 MB / GPU；GPUI 9.3 MB / 117–158 MB / 必须最新 stable。
- **风险与对策**：CPUI 才 4 周大（0.2→0.4 两周 6 个版本）→ ① 锁版本 0.4.3；② UI 层与 `crates/core`（探测）严格分离，换框架只动 `crates/ui`；③ 空间不足时退路 = Slint。
- 已落地：`crates/ui`（CPUI 原型，含“打开即自动初检”）+ `crates/core`，见 `docs/spikes/ui-prototype.md`。
→ 原推荐 Slint：Rust（首选）或 C++（若 Kyna Player 已是 C++/Slint，则优先复用工具链与 CI）。实测数据见 03 号文档 §1。Tauri/egui/WinUI 3 均有数据或工程理由排除。退路：Win32 自绘。
→ 全部 spike 代码（`spikes/spike0`）已经就是 Rust、零外部依赖，与拍板一致。

**Q4. 名称？ → ✅ 已拍板（2026-12-26）：仓库与产品定名 `Whodunit`，中文副名「谁干的」；原仓名 `who-the-hell` 停用。**
- 理由：英语"Whodunit"直译就是产品定位；好记；中英双关；自带"案件 / 嫌疑人 / 证据 / 结案"词汇体系（这是免费的产品人格）。
- 遗留事项（非阻塞）：发布前查 winget ID / GitHub 同名仓 / 商标；若英文名被占，保留中文名「谁干的」，英文改备选 `Culprit`。
- 具体落位：仓库 `Whodunit`、exe `whodunit.exe` CLI `wth`、winget ID 参照 `Fynx.Whodunit` 命名惯例。

**Q5. 是否需要"打开就自动初检"？ → ✅ 已拍板（2026-12-26）：做（“先打开试试”，按实测再调预算）。**
→ 原推荐要（这就是“3 秒”的实现方式）。代价是要接受“启动时跑 5 个廉价探测器”，所以必须守住 300 ms 预算与“廉价/昂贵”分级。

---

## 8. 证据索引

**竞品与痛点** → `docs/research/01-competitive-landscape.md`
- PowerToys File Locksmith 官方文档：<https://learn.microsoft.com/zh-cn/windows/powertoys/file-locksmith>
- 公开 issue：[#32962 不检测文件夹](https://github.com/microsoft/PowerToys/issues/32962)、[#32965 不报服务](https://github.com/microsoft/PowerToys/issues/32965)、[#21896](https://github.com/microsoft/PowerToys/issues/21896)、[#41515](https://github.com/microsoft/PowerToys/issues/41515)、[#22315 无 CLI](https://github.com/microsoft/PowerToys/issues/22315)
- Sysinternals Handle（"必须管理员"、`-c` 风险）：<https://learn.microsoft.com/zh-cn/sysinternals/downloads/handle>
- wholock（2026-11，MIT，三通道 + CLI）：<https://github.com/okazaki112/wholock>
- OFLH（文件/端口跨平台）：<https://oflh.karimzouine.com/zh>
- System Informer：<https://systeminformer.com/>｜Seismo：<https://github.com/chetanyatrehan/seismo>｜Procyon：<https://github.com/Bitfaring/Procyon>｜GpuSwitcher：<https://github.com/xavier111222/GpuSwitcher>
- V2EX 真实用户回答：《windows 系统解除文件夹占用用啥软件好》<https://www.v2ex.com/t/842096>
- 独显排查长文：<https://masha.cc/index.php/archives/5/>

**技术可行性** → `docs/research/02-winapi-feasibility.md`
- `NtQueryObject` 阻塞：PowerToys `NtdllExtensions.cpp`（主仓）／go-handle `queryobject.go`／StackOverflow《NtQueryObject hangs on object type number 30》
- RM 不支持目录 / error 5：StackOverflow《RmGetList consistently returning 0x5》《What processes have a lock on this folder》
- PDH `GPU Engine` 实例命名 + 免提权：Superspeed/社区多份实现（`docs.rs` 上 `gpuviewer-core`、`allot-sampler` 等）
- 电源：phnt `ntpoapi.h`（`SystemWakeSource=35`、`WakeTimerList=50`、`LastWakeTime=14`）、diversenok/Powercfg（`POWER_REQUEST_TYPE` 逆向）、StackOverflow《Possible to find all Windows processes preventing automatic sleep, w/o admin rights?》
- 音频：`IAudioSessionManager2` / `IAudioSessionControl2::GetProcessId` / `IAudioMeterInformation`（微软工程师博客 `matthewvaneerde` 示例）
- 隐私：CapabilityAccessManager `ConsentStore` 结构（DFIR Review、Velociraptor artifact、windowsforensics cheat sheet）
- 关机阻塞：`ShutdownBlockReasonQuery`（Win32 文档）+ `permissionBRICK/WhosBlockingMyWindowsShutdown`
- 内存账：微软 Q&A《已提交内存 80G，进程之和 40G，剩下的谁用了？》、RAMMap/PoolMon 分析文章

**栈与分发** → `docs/research/03-tech-stack-and-distribution.md`
- 性能基准：<https://github.com/qiu7824/zsui/blob/main/docs/ui-performance-matrix.md>、<https://github.com/aufkrawall/taskman/blob/main/BENCHMARKS.md>
- Slint 许可：<https://github.com/slint-ui/slint/blob/master/FAQ.md>、<https://slint.dev/pricing>
- 签名：<https://azure.microsoft.com/en-us/products/artifact-signing>（Basic $9.99/月、个人公共信任限美加）、<https://signpath.org/>（开源免费签名及其条件）
- Defender 官方态度：Microsoft Defender XDR《Software developer FAQ》（不接受开发者白名单请求，建议一致签名）
- Sysinternals 被误判证据：Trend Micro `HackTool.Win32.ProcExp.A`、Joe Sandbox `handle.exe` 报告、Microsoft Q&A 多起提问

**功能池与增长** → `docs/brainstorm/feature-backlog.md`
