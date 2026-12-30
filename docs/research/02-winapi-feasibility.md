# 功能技术可行性核查表（Win32 级）

> 用途：给每个候选功能钉死"用哪个 API、要不要提权、坑在哪、怎么验"。
> 证据等级：**已核实**＝有官方文档或公开实测；**强推断**＝多源间接证据；**待验证**＝Phase 0 必须跑通才能进版本。
> 相关：`../plan.md`（决策）、`../brainstorm/feature-backlog.md`（候选池）。

图例：`A` = 需要管理员；`!` = 会导致挂起/崩溃/误报的高风险点；`※` = 公开文档缺失（未公开 API 或行为依赖）。

---

## F1 文件 / 文件夹被谁锁定  — P0

**目标**：拖入文件或目录 → 3 秒内给出"谁占着 + 怎么占的 + 怎么处理"。

**通道 A（快，官方）**：Restart Manager
- `RmStartSession` → `RmRegisterResources` → `RmGetList` → `RmEndSession`（`rstrtmgr.dll`）。
- 已核实限制：
  - **不支持目录**（传目录常直接返回 `ERROR_ACCESS_DENIED(5)`，这是 PowerToys 与社区共同踩到的坑）；
  - 只覆盖"重启管理器意义上的占用"（写锁、模块加载）。⚠️ **实测修正（2026-12-26，Spike A）**：**只读共享打开（`FileAccess=Read` + `FileShare.ReadWrite`）RM 也会报出该 PID**（原写“只读共享句柄看不见”不成立）；见 `../spikes/handle-scan.md` §3.1；
  - 第三方文件系统过滤驱动会遮蔽结果（社区 issue 明确提到 error 5 与过滤驱动的关联）；
  - 返回结构 `RM_PROCESS_INFO` 给出 PID、应用名、服务短名、应用类型（Service/Critical）。
- 何时失败：`ERROR_MORE_DATA` 需先拿 `pnProcInfoNeeded` 再重取（标准写法）。

**通道 B（补盲，未公开但稳定）**：句柄表
- `NtQuerySystemInformation(SystemExtendedHandleInformation)` 取全系统句柄；对每个句柄 `DuplicateHandle(PROCESS_DUP_HANDLE)` 到本进程再 `NtQueryObject`。
- 已核实的高风险点：
  1. **`NtQueryObject(ObjectNameInformation)` 会永久阻塞**（同步管道等句柄；社区有大量案例，含具体 `GrantedAccess` 掩码如 `0x1A019F`、对象类型编号 30 等）；
  2. 不能靠"跳过 pipe 类型"绕过——`GetFileType` 同样可能阻塞（旧 mailing list 记录）；
  3. 因此必须**先按 `ObjectTypeIndex` 过滤（只查 File 类型）**，且**必须在隔离的执行体里调用并允许超时放弃**。
  - ⚠️ **实测修正（2026-12-26，Spike A）**：
    - **`GetFileInformationByHandleEx(FileIdInfo)` 本身也会永久阻塞**（不只是 `NtQueryObject`）；阻塞样本见 `../spikes/handle-scan.md` §4。→ FileId 探测同样要进可超时/可放弃的执行体；
    - **`GrantedAccess` 黑名单不能用于 `find` 的必经路径**：`0x12019F` / `0x120089` 既是阻塞句柄的掩码也是**真实文件句柄**的掩码（按黑名单跳会直接漏报）；只能当 `all` 类纯优化场景的加速手段；
    - 需**按 PID 熔断**（单进程可有上百个阻塞句柄；无熔断时 `find` 要 30.5 s，加熔断+50 ms 超时降到 3.8 s）；
    - 提权后仍约 2 200 个句柄打不开（提权不是“全部”）。
- 已核实的两种工程解法：
  - PowerToys：在专门的原生线程里跑 `NtQueryObject`，超时则判死锁；
  - go-handle：cgo 起的原生线程，管道超时后**杀掉该线程**；
  - wholock：**子进程隔离深扫**，预算（默认 25 s）后截断并向后端明示"结果不全"。
- 本项目选择：**子进程隔离 + 预算 + 可取消**（理由：最不易把主进程拖死；天然支持进度条与"取消"；崩溃不传染）。

**文件身份必须按文件系统能力选择**：优先 `GetFileInformationByHandleEx(FileIdInfo)`（卷序列号 + 128 位文件 ID）；2026-12-29 在 Ventoy exFAT 卷上实测此调用返回 **ERROR_INVALID_PARAMETER(87)**，故对 87/50/1 回退 `GetFileInformationByHandle`（卷序列号 + 64 位文件索引），并把两种 ID 表示成不同类型，不跨格式比较。旧版索引为 0 时不声称能精确匹配。两次调用都应在有超时的执行体中运行。朴素路径字符串比对会在 8.3 短名、硬链接、符号链接和卷 GUID 路径上漏检；详见 `../spikes/usb.md`。

**权限**：`A` 部分。非管理员只能打开同用户进程；服务/系统进程需提权（PowerToys 文档同样写明"其他用户的进程无法访问，结果可能不全"）。

**验收方法（Phase 0 必做）**：
| 场景 | 期望 | 通道 |
|---|---|---|
| PowerShell 子进程写锁 → RM 应报出该 PID，退出后消失 | 命中 | A |
| 只读打开（`FileStream` 不写）——⚠️ **实测（2026-12-26）：RM 也会命中**（原写“报不出”不成立）；两通道都命中 | 命中 | A+B |
| Visual Studio 锁 `build/` 目录 | 命中目录 | B |
| WSL / Docker 持有文件 | 命中 | B（可能需要提权） |
| 全表扫描期间存在同步管道句柄 | **不得挂起**，按预算截断并提示 | B |
| Ventoy U 盘 F: exFAT，独占写锁→自然释放；只读共享文件→精确匹配 | ✅ 2026-12-29：扩展 FileId 返回 87 后回退旧版文件索引；卷扫描命中写锁，释放后消失，文件级只读句柄也命中 | B |
| 5 个真实用户样本（找 5 个人各复现一次自己的"删不掉"） | 命中率 ≥ 90% | A+B |

---

## F2 U 盘 / 移动硬盘为何无法弹出  — P0（复用 F1）

**思路**：盘符 → 卷设备路径 → 过滤"句柄路径落在该卷上"的所有进程 → 展示 → 处置 → 触发弹出。

- 路径与设备归因：`QueryDosDevice`（`E:` → `\Device\HarddiskVolumeN`）+ 卷 GUID 路径 `\\?\Volume{GUID}\`；`GetDriveType == DRIVE_REMOVABLE` 是线索，USB 硬盘也可能报告 `DRIVE_FIXED`。现已补 `IOCTL_STORAGE_QUERY_PROPERTY` 查询 `STORAGE_DEVICE_DESCRIPTOR.BusType=7`（USB），Ventoy F:/G: 双分区实测识别成功。查询失败时保持“未知”，不能推断不是 USB。
- 弹出/卸载：`CM_Request_Device_Eject`（SetupAPI/CfgMgr32，走"安全删除硬件"；可能弹系统对话框）或 Shell 的 `IContextMenu` 调"弹出"动词。※ 精确调用路径待验证。
- 高级动作（V0.2）：`FSCTL_LOCK_VOLUME` + `FSCTL_DISMOUNT_VOLUME` 可**强行卸载卷**——本质等同"拔盘"，必须重警告 + 默认关闭。
- 已知高频元凶（`!` 不要建议"结束 explorer"）：
  - `explorer.exe`（缩略图/预览/属性页/打开的资源管理器窗口）→ 正确处置是**关窗口/关预览**，或提供"重启 explorer"（属于系统级动作，需确认）；
  - 杀软实时扫描、同步盘、终端/编辑器的工作目录、正在播放的媒体文件。
- 免提权可行路径：同用户进程扫描；服务占用需提权。
- 已核实的策略差异：Windows 10 1809+ 对可移动盘默认"快速删除"策略，此时**不需要安全弹出**（强推断，需在 Win10/11 上各验一次），可作为解释型文案："你的盘是快速删除策略，理论上可以直接拔；系统提示占用是因为有进程在写。"

**验收**：a) 打开 `E:\video.mp4` 播放 → 报出播放器；b) 资源管理器停在 `E:\` 并选中文件 → 报出 explorer 并给出正确处置建议；c) 无占用时"弹出"成功；d) 提权后能报出服务占用者。

---

## F3 端口被谁占用  — P0

- `GetExtendedTcpTable(TCP_TABLE_OWNER_PID_ALL)` / `GetExtendedUdpTable`，**IPv4 与 IPv6 两张表都要查**（`TCP_TABLE_OWNER_PID_ALL` 含 LISTENER 与 ESTABLISHED）。
- 进程信息：`QueryFullProcessImageName`（路径）+ `NtQueryInformationProcess(ProcessCommandLineInformation)` 或 WMI（**命令行为常见刚需**，开发者要区分 `node.exe` 是哪个项目）。
- `!` PID 4（System）占端口时，`OWNER_PID` 只能告诉你"System"；要归因到具体驱动/服务需 `GetOwnerModuleFromTcpEntry`（`A`）或结合 `netsh http show urlacl` / HTTP.sys 服务推断。文案上给"System（内核驱动或 HTTP.sys）"比谎报一个服务名更好。
- **差异化：无主端口诊断**。查不到占用进程时，检查系统保留端口段：`netsh int ipv4 show excludedportrange protocol=tcp` 的等价实现（`GetExcludedPortRange`？※ 待验证；退路是调用 `netsh` 解析或读 `HKLM\SYSTEM\CurrentControlSet\Services\hns\State` / WinNAT 配置）。结论示例："该端口在系统保留段 50000–50059（Hyper-V/WinNAT），**没有进程占用**"。
- 权限：`A` 仅"路径/命令行补全 + 服务归因"需要。
- 风险：极低。做成 V0.1 里最先交付、用来打通 UI/CLI/测试管线的模块。

---

## F4 谁阻止了休眠 / 谁唤醒了电脑  — P0

| 子能力 | 主路径 | 权限 | 已知事实 |
|---|---|---|---|
| 电源请求（谁在要求保持唤醒/亮屏） | `NtPowerInformation(GetPowerRequestList)` ※ | `A`（`powercfg /requests` 需管理员，社区多年确认无免提权公开 API） | 结构由社区逆向公开：`POWER_REQUEST_TYPE` = DISPLAY / SYSTEM / AWAYMODE / EXECUTION / PERFBOOST(4) / ACTIVELOCKSCREEN(5)；每条请求带 reason 字符串（老程序常常为空） |
| 上次唤醒来源 | `NtPowerInformation(SystemWakeSource=35)` ※ + `LastWakeTime=14` | 待验证 | phnt 有定义；`powercfg /lastwake` 即此路径 |
| 定时唤醒器 | `NtPowerInformation(WakeTimerList=50)` ※ | 待验证 | phnt 定义 `WAKE_TIMER_INFO`，可能含创建进程 |
| 可唤醒设备 | `powercfg /devicequery wake_armed` 等价 | 待验证 | 网卡/鼠标/键盘/定时器"唤醒武装"是半夜自唤醒的头号来源 |
| 唤醒/睡眠事件时间线 | 事件日志 `Microsoft-Windows-Kernel-Power`（ID 42 进入睡眠/1 唤醒/107 唤醒源） | 读日志通常免提权 | 可直接检索，成本低，用作证据链 |
| 单应用耗电归因 | SRUM / Energy Estimation Engine（`powercfg /srumutil`） | `A` | 属"统计"而非"实时定位"，放到 P2 |

**工程策略**：主路径用 `NtPowerInformation`（免起子进程、结构化），**同时**保留 `powercfg` 文本解析作为交叉校验与降级路径；两者结果在测试里必须一致，否则以 `powercfg` 为准并在 UI 上标注降级原因。

**`!` 两条红线**：
1. **不伪造"某进程耗了多少 mWh"**。没有公开 API 能给出单进程实时功耗；只有 E3 的事后估计。文案只写"正在申请保持唤醒（DISPLAY）"这类**可核实**陈述。
2. `powercfg /requests` 里的 `[DRIVER]` 条目没有进程名，要如实展示"某驱动持有请求"，不要瞎填进程。

**验收**：
- 用 `PowerCreateRequest` + `PowerSetRequest(PowerRequestSystemRequired)` 写一个 20 行测试程序 → 工具必须报出它 + reason；
- 播放本地视频（浏览器/播放器会持 DISPLAY 请求）→ 必须报出；
- `powercfg /requests` 与工具输出逐条对齐（差异 = 0）；
- 在 **Win10 19045 与 Win11 26200 各跑一遍**（未公开信息类跨版本行为是最大不确定点）。

---

## F5 谁在发声 / 独占音频  — P1（推荐进 V0.1）

- 路径（已核实，与系统音量合成器同源）：`IMMDeviceEnumerator::GetDefaultAudioEndpoint` → `Activate(IAudioSessionManager2)` → `GetSessionEnumerator` → 每会话 `QueryInterface(IAudioSessionControl2)::GetProcessId` + `QueryInterface(IAudioMeterInformation)::GetPeakValue`。
- 已核实：**免管理员**；微软工程师博客有完整示例；社区实现一致。
- 必做细节：
  - **枚举所有活动 render 端点**（HDMI/蓝牙耳机/USB 声卡），不只默认设备，否则"我明明在响却没显示"；
  - 一个进程可有**多个会话**（多标签页/多窗口）→ 按 PID 聚合，但保留会话明细与"静音"粒度；
  - 状态：`AudioSessionStateActive` / `Inactive` / `Expired`；挂起未播放的会话不要显示成"正在发声"（用 `GetPeakValue > 0` 或状态双条件）；
  - ⚠️ **实测修正（2026-12-26，Spike D）**：**静音后 `GetPeakValue` 不会归零**（0.3662 → 0.3662，20 次采样一致；电平表在音量/静音之前）。→ “一键静音后 VU 归零”必须**由 UI 按 `GetMute` 主动处理**，不能等 API 自己归零；
  - ⚠️ **实测修正**：**`PID 0`（系统声音）会话也会 Active 且带峰值**（winmm/`PlaySound` 类路径归因不到进程）→ 文案写“系统声音（无法归因到具体程序）”，不要写“Windows 提示音”；
  - 强杀播放进程后会话 3 s 内直接消失（`Expired` 实际未观测到）。以上详见 `../spikes/audio.md`。
  - 会话标识：`GetSessionInstanceIdentifier` 用于稳定去重；`ISimpleAudioVolume::SetMute` 做**每会话静音**（不动系统音量）。
- 扩展（待验证）：把 `DataFlow` 换成 `Capture` 枚举**麦克风占用**，可作为"谁在偷开麦"的实时补充（比注册表强，注册表只有上次记录）。
- 边界：**独占模式**（WASAPI exclusive）拿不到普通会话；不要在 V0.1 承诺"检测独占"。V0.1 只承诺"正在出声 + 一键静音"。

---

## F6 谁在唤醒了独立显卡  — P1（Phase 0 必须 spike）

**已经修正的技术路线**（原草案写 NVML，弃用）：

1. **每进程 GPU 引擎利用率**：PDH `\GPU Engine(*)\Utilization Percentage`。
   - 实例名格式：`pid_<pid>_luid_0x<high>_0x<low>_phys_<n>_eng_<n>_engtype_<type>`（已核实，多份开源实现一致）。
   - 已核实：**不需要提权**；`NextValue()` 单实例耗时可达数十~数百毫秒 → **必须后台采样线程 + 不可变快照**，绝不能在 UI 线程里读。
   - 更稳的做法：同时读 `Running Time`（累计 100 ns），用两次采样的**差分**推算利用率，规避速率计数器抖动。
2. **适配器归因**：`IDXGIAdapter` / `IDXGIFactory1::EnumAdapters` → `DXGI_ADAPTER_DESC::AdapterLuid` 与 `Description`，把实例名里的 `luid_0x...` 映射到"Intel UHD / NVIDIA RTX 2050"。**这是区分集显与独显的关键**，也是"谁唤醒了独显"这个结论唯一的干净来源。
3. **显存**：`\GPU Process Memory(*)\Dedicated Usage` / `Shared Usage`（※ 实例命名待 Phase 0 核实）。
4. 可选增强：NVML 查温度/功耗/显存（仅 N 卡，做降级增强，不做依赖）。

**结论化输出**（差异化所在）：
- "独显（NVIDIA RTX 2050）上正在运行：`chrome.exe`（3D 引擎 2.1%，显存 120 MB）"；
- "**无窗口的 3D 活动**"标记：该 PID 无可见顶层窗口却有 3D/Compute 引擎活动 → 提示可能是后台服务、硬件加速或挖矿，**只提示不指控**；
- "候选噪音"说明：`dwm.exe` / `NVDisplay.Container.exe` / Windows 终端的 GPU 加速常驻会长期占用集显，默认折叠。

**`!` 别硬承诺**：没有公开、稳定的 API 查询"某适配器此刻是否处于 D3 休眠"，"独显被唤醒"只能从**有进程在独显的引擎上有活动**来推断。UI 措辞用"独显上有活动"，不写"独显被唤醒"。

**验收**：双显卡笔记本上 a) 只开浏览器刷网页 → 独显引擎上应为空或 < 1%；b) 开一个 Unity/游戏/渲染 → 正确归因到该进程；c) 连续采样 10 分钟，UI 线程无卡顿。

---

## F7 摄像头 / 麦克风调用记录  — P1（可延后）

- 已核实：`HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{microphone,webcam}`；桌面应用位于 `NonPackaged\<路径，反斜杠被替换为 #>`；值 `LastUsedTimeStart` / `LastUsedTimeStop`（FILETIME，UTC）。**`Stop == 0` 表示会话仍在进行**。
- 也有 `HKLM\...\CapabilityAccessManager\ConsentStore`（系统级/服务）——两处都要读。
- 局限（必须在 UI 里写出来）：注册表**只保存最近一次会话**；UWP 在 `Packages\<PFN>` 下；Windows 11 另有 SQLite 历史库（※ 待验证）。
- 免提权、纯读、零风险。**唯一风险是文案**：把"上次使用时间"写成"正在偷看"会立刻翻车。

---

## F8 谁在阻止关机 / 重启  — P2（有差异化但需谨慎）

- 已核实：`ShutdownBlockReasonQuery(hwnd)` 可**跨进程**读取某窗口通过 `ShutdownBlockReasonCreate` 注册的原因字符串 → `EnumWindows` 枚举顶层窗口逐个查即可。
- 局限：**只有调用了 `ShutdownBlockReasonCreate` 的程序才有原因**；返回 `FALSE` 拒绝 `WM_QUERYENDSESSION` 的老程序查不到名字。
- `!` 绝不要为了探测而真发 `WM_QUERYENDSESSION`（会触发对方的关闭流程/数据丢失风险）。
- 现有同类项目（`WhosBlockingMyWindowsShutdown`）已证明这条路径可取，但它是轮询窗口的玩具级方案；做成"打开即查 + 说清理由 + 无法确定时如实说明"即可领先。

---

## F9 谁在写我的硬盘 / 吃我的网速 / 耗我的电池  — P2（持续采样类）

| 能力 | 路径 | 权限 | 备注 |
|---|---|---|---|
| 每进程累计读写 | `GetProcessIoCounters` | 免 | 免提权、极便宜；差分即速率。**V0.2 的性价比之王** |
| 正在写的文件路径 | ETW `Microsoft-Windows-Kernel-File` | `A` | 重型；做成"采样 10 秒"的一次性动作，不做常驻 |
| 每进程网络速率 | ETW `Microsoft-Windows-Kernel-Network` | `A` | 已核实 ETW 只报 connect/send，不报"某进程开始监听"，需与 `GetExtendedTcpTable` 快照 join |
| 每连接累计字节 | `GetPerTcpConnectionEStats` | 免 | ※ 需先启用 ESTATS 收集，行为待验证；能成则免提权拿到"谁在偷跑流量"的静态版 |
| 单应用耗电 | SRUM / E3（`powercfg /srumutil`） | `A` | 事后估计，非实时；解析成本高，放最后 |

---

## F10 内存"对不上账"  — P2（解惑型，不是定位型）

- 可核实的数据来源：`GetPerformanceInfo`（Commit/物理/系统缓存/分页池/非分页池）、`GlobalMemoryStatusEx`、`NtQuerySystemInformation(SystemMemoryListInformation)`（standby/压缩内存，※ 待验证）、各进程 `GetProcessMemoryInfo`（WorkingSet/Private/Shared）。
- 已知的"差额"来源（微软 Q&A 与 RAMMap/PoolMon 文章都有说明）：内核池（分页+非分页）、驱动锁定内存、共享提交（即使没人用也计入提交）、压缩内存、文件缓存。
- 定位：把它做成"一张解释卡"，不叫"内存优化"。**绝不提供"一键释放内存"**（那是电脑管家心智，且会主动降低性能）。

---

## F11 其他已评估但本轮不做的方向

| 方向 | 技术结论 | 处理 |
|---|---|---|
| 谁占用串口 COM | 尝试 `CreateFile("COM3")` 失败即"被占用"但**拿不到占用者**；要拿占用者需回到 F1 句柄深扫（查 `\Device\Serial0` 句柄） | 复用 F1 即可，P2；先验证句柄名格式 |
| 谁在录屏/共享屏幕 | 有第三方库靠"Windows Graphics Capture 会话在注册表里留记录 + 共享提示条窗口 + cpthost.exe"判定；官方无"谁在采集"的 API；`SetWindowDisplayAffinity` 只能自保不能探测他方 | 待验证（注册表路径需实测）；且天生要**常驻**才有意义 → 与零常驻承诺冲突，最多做"打开即查" |
| 键盘记录器检测 | 无可靠用户态判定；误报会引发恐慌 | 不做 |
| 全局热键归属 | 无公开 API 枚举注册者（只能试探某组合是否被占） | 不做（原草案结论正确） |
| 剪贴板监听者枚举 | 监听链在内核 `win32k`，用户态只能查最后写入者；强查需驱动/注入 | 不做（原草案结论正确） |
| 抢占焦点 / 偷弹窗 | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` 免提权可抓，需"观察 10 秒"模式 | P2 候选，见 backlog |
| 偷偷加的自启项 | 纯读注册表/任务计划可行，但会把产品推向"优化大师"心智 | 不做（保留理由说明） |
| 内核级强断句柄 | 需驱动签名，且直接触发杀软红线 | 永不 |
