# 竞品与社区痛点调研（2026-12）

> 证据等级标注：**已核实**＝有公开文档 / issue / 实测数据；**强推断**＝来自多方间接证据；**待验证**＝仅有单点线索。
> 本文件只回答"别人做到哪一步了、用户到底在骂什么"，不做决策。决策见 `../plan.md`。

---

## 一、结论摘要（先看这 5 条）

1. **"文件被谁锁"这一格已经被填满**：除了 PowerToys File Locksmith / Sysinternals Handle+Process Explorer / LockHunter / 资源监视器，2026 年又冒出 `wholock`（C++ 单 exe，MIT，三通道锁定位 + CLI/JSON + 右键集成）和跨平台的 `OFLH`。**单项功能已无先发机会，只能拼"体验 + 覆盖广度"。**（已核实）
2. **"综合任务管理器"这一格也很挤且正在变挤**：`System Informer`（Process Hacker 后继）功能天花板极高；2026 年底又出现 `Seismo`（MIT，Windows，"会记住历史"，140 ms 打开 / 15 MB / 免提权）与 `Procyon`（三平台，按进程给 GPU/功耗）。**做"更好的任务管理器"是正面撞墙，必须避开。**（已核实）
3. **"电源/休眠/唤醒/NV 独显/谁在发声"这几格基本是空的**：只有 `powercfg /requests|/lastwake|/waketimers` 命令行，没有可视化工具；中文技术圈关于"独显莫名占用/风扇狂转"的排查长文（靠逐条命令手排）证明痛点强、工具缺位。（已核实）
4. **PowerToys File Locksmith 的公开缺陷正好是我的差异化清单**：不检测文件夹（#32962）、不报服务占用者（#32965）、识别不到某些锁（#21896/#41515）、无 CLI（#22315）。这些是官方仓库里挂着多年的 issue，**不是猜测**。（已核实）
5. **"工具类安全软件"最大的传播阻力是杀软误报**：Sysinternals 官方的 `handle.exe` / `Process Explorer` 至今仍被部分引擎标为 HackTool / 木马；Defender 没有面向开发者的"白名单计划"，官方只建议**持续、稳定的代码签名**来帮助研究员识别来源。（已核实，见 `03-tech-stack-and-distribution.md`）

---

## 二、竞品地图（按"用户的问题"分域，而不是按产品分）

### 2.1 域：谁锁了我的文件 / 文件夹

| 竞品 | 形态 | 事实（已核实） | 可攻击的空隙 |
|---|---|---|---|
| **PowerToys File Locksmith** | 微软官方，全家桶子模块，右键菜单入口 | 文档明确指出：选中目录会递归扫描其下所有文件；"由其他用户运行的进程无法被访问，结果可能不全"；需管理员才能扫全部。<br>Issue #32962《File Locksmith doesn't detect locked folders》；#32965《do not include service that locked a folder or file》；#21896《fails to recognize process locking files, but Windows 10 names the application》；#41515《doesn't work》；#22315《via commandline》长期 open | 依赖整个 PowerToys 安装（体积/常驻进程）；无 CLI；目录/服务场景漏报；无"为什么占用"的解释；无诊断报告导出 |
| **Sysinternals Handle / Process Explorer** | 命令行 + 独立 GUI | Handle 明确"必须具有管理权限才能运行"；`-c` 可关句柄但"微软警告这可能导致应用程序或系统不稳定"；Process Explorer 的 Find Handle or DLL 是标准解 | 多 exe 分散、UI 老派、交付形态不是"拖进去 3 秒出结论"；对普通用户门槛高 |
| **LockHunter** | 第三方免费 GUI，右键集成 | 可显示锁定进程、解锁/删除/重命名、结束进程 | 界面陈旧、口碑停留在老一代工具，英文为主，无中文社区热度 |
| **wholock（2026-11 新建）** | C++23 / CMake / 单 exe（/MT），MIT | RM + 句柄表 + 子进程隔离深扫三通道；Handle 明细、释放句柄、释放后删除；FileIdInfo 身份归一（8.3/硬链接/卷 GUID）；CLI `--json`；HKCU 右键集成；预算 25 s 截断并明示；自述限制：跳过符号链接目录、非 ASCII 路径按 ASCII 小写比对、非管理员结果可能不全、（Windows 10 19045+ / 11） | **只做文件锁一件事**；无 U 盘整卷视角；无端口/电源/音频；release 体积与 UI 观感未知；品牌/信任尚未建立 |
| **OFLH（Open File Lock Handle）** | 跨平台（Win/macOS/Linux）桌面 + 终端，开源 | 打"文件/文件夹/端口/整个驱动器"统一查找，`port:3000` 式语法，点击进程看父级 | 跨平台意味着 Windows 上不可能做深度原生功能（服务、句柄掩码、权限模型） |
| **Windows 资源监视器** | 系统自带 | CPU 页"关联的句柄"可搜索占用文件；网络页可看监听端口 | 需要用户知道去哪找；搜索慢；不做"一键处理" |

**结论**：文件锁是"入场券"而非"卖点"。它在 V0.1 里承担的是**信任建立**与**解释能力**（凭什么是它占了、占的是读还是写、为什么删不掉），而不是差异化主战场。

### 2.2 域：U 盘 / 移动硬盘弹不出

- 搜索结果里**没有**任何 2025–2026 年的现代工具专门打这个场景；用户仍被导向"关掉资源管理器试试""重启""火绒/360 的粉碎功能""IObit Unlocker""去资源监视器翻"（V2EX 帖《windows 系统解除文件夹占用用啥软件好》回复即真实样本）。（已核实）
- 平台侧要点：Windows 10 1809 之后 U 盘默认"快速删除"策略，多数情况不需要安全弹出；真正的"设备正在使用中"来自持有着的句柄或未落盘的写缓存。（强推断，Phase 0 复核）
- 已知高频元凶：`explorer.exe`（缩略图/预览/属性页）、杀软实时扫描、同步盘（OneDrive/坚果云）、终端/编辑器的工作目录、正在播放的影音文件。（强推断，Phase 0 用样本清单验证）

**结论**：**"U 盘弹不出 → 我告诉你谁占用 → 一键静默释放 → 自动弹出"** 是这个产品里最像"魔法"的 3 秒体验，也是中文社区最容易传播的一条。代价极低（复用句柄深扫），优先级应不低于文件锁。

### 2.3 域：端口被谁占用

- 成熟方案：`GetExtendedTcpTable` / `GetExtendedUdpTable` + `TCP_TABLE_OWNER_PID_ALL`，文档齐全，实现难度最低。（已核实）
- 竞品：TCPView、资源监视器、netstat、oflh；开发者还常用 `netstat -ano | findstr`。（已核实）
- **真正的差异化在"不是进程占用"的那一半工单**：Hyper-V / WSL / Docker 通过 `netsh int ipv4 show excludedportrange protocol=tcp` 保留的端口段，会让"我明明没跑东西"的程序照样 bind 失败（`EACCES`/WSAEACCES）。（强推断：属长期已知现象，Phase 0 复核 Win11 26100/26200 行为）
  → 如果工具在"查不到占用进程"时直接给出诊断："该端口落在系统保留段 50000–50059（Hyper-V/WinNAT），**没有任何进程占用**，请换端口或调整 `netsh int ipv4 add excludedportrange`"，这是**开发者会拍案叫绝**的一击，目前没有工具这么做。

### 2.4 域：谁阻止了休眠 / 谁唤醒了它

| 能力 | 现有出口 | 事实 |
|---|---|---|
| 电源请求（谁在申请保持唤醒/点亮屏幕） | 仅 `powercfg /requests` | 官方命令行选项存在于 powercfg；**需要管理员权限**（StackOverflow 多年提问确认无免提权公开 API）；底层是 `NtPowerInformation(GetPowerRequestList)` 等**未公开**信息类，已有社区逆向（diversenok/Powercfg）把结构与 `POWER_REQUEST_TYPE` 枚举公开出来（DISPLAY / SYSTEM / AWAYMODE / EXECUTION / PERFBOOST / ACTIVELOCKSCREEN）。 |
| 上次唤醒来源 | `powercfg /lastwake` | 对应 `NtPowerInformation(SystemWakeSource=35)` / `LastWakeTime=14`（phnt `ntpoapi.h` 有定义） |
| 定时唤醒器 | `powercfg /waketimers` | 对应 `WakeTimerList=50`，phnt 注释为 `WAKE_TIMER_INFO` 列表 |
| 可唤醒设备（网卡/鼠标/键盘） | `powercfg /devicequery wake_armed` | 无 GUI |
| 单应用耗电归因 | 设置里的"电池使用情况" | 底层是 SRUM / Energy Estimation Engine（E3），`powercfg /srumutil` 可导出，需管理员 |

**结论**：这里**没有竞品，只有命令行**。而且"笔记本合盖发烫/半夜自己亮屏/风扇狂转"在中文技术圈有大量自述式排查长文（如 masha.cc 的 Honor MagicBook + RTX 2050 逐项排查记录），说明用户是**靠手工艺在排障**。这是本产品最强的差异化叙事入口。

### 2.5 域：谁在偷偷用我的独立显卡

- 竞品：`GpuSwitcher`（中文项目，已用**同一数据源** Windows GPU Engine 性能计数器展示"哪些程序正在吃独显 + 显存占用 + 利用率"，并按显卡偏好批量改写"图形性能首选项"）。→ 说明这条赛道**已经有人用对了技术路线**，且竞品做到了"处置"层（改 GPU 偏好）。（已核实）
- 数据源事实：Task Manager 的每进程 GPU 列就是 PDH `\GPU Engine(*)\Utilization Percentage`，实例名为 `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>_eng_<n>_engtype_<type>`；社区实现一致指出**该计数器不需要提权**、且 `NextValue()` 单次开销可达数十至数百毫秒，必须在后台线程采样并发布不可变快照。（已核实，多份开源实现互相印证）
- 另有第三方观察：用户侧 "System 进程 GPU 占用高 / 独显待机满载" 是高频困惑，微软 Q&A 与维修类博客大量出现。（已核实）

**结论**：原草案里"用 NVIDIA NVML 查 PID"的思路**应该改掉**——PDH + DXGI（用 LUID 映射到适配器名称，区分集显/独显）是**跨厂商、免提权、单一代码路径**的正解；NVML 只作为可选增强。差异化不再是"能查"，而是**结论化**："独显上现在只有 X 在用（3D 引擎 2%），其余 6 个候选进程都在集显上" + "无窗口的 3D 活动" 提示。

### 2.6 域：谁在发声 / 谁在独占耳机

- 事实：`IAudioSessionManager2::GetSessionEnumerator` + `IAudioSessionControl2::GetProcessId` + `IAudioMeterInformation::GetPeakValue` 是 Windows 音量合成器同源路径；微软工程师博客给过完整示例；社区实现一致确认**免管理员**。（已核实）
- 竞品：Windows 音量合成器（能看音量条，但**不给进程名/路径/窗口**，也不回答"这个会话是哪个程序"）；没有现代第三方"谁在响"工具。（已核实）
- 可扩展到**输入侧**：同一套 Core Audio 会话枚举换成 `DataFlow.Capture`，就能实时看到"哪些进程正在占用麦克风"。（待验证，Phase 0 复核）
- 相关竞品 `ScreenLight`（托盘常驻，红色眼睛提示"谁在录屏/截图/读键"）：说明"隐私可视化"有需求，但它选择**常驻托盘**，与我们的"零常驻"承诺冲突。（已核实）

### 2.7 域：隐私（摄像头/麦克风使用记录）

- 事实：`HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore`（以及 HKLM 对应键）下 `microphone` / `webcam` 子键，桌面应用在 `NonPackaged\<可执行路径，以 # 代替 \>`，值 `LastUsedTimeStart` / `LastUsedTimeStop`（FILETIME，UTC）；`End == 0` 表示会话仍在进行。DFIR 社区与 Velociraptor 均有成品取证依赖此键。（已核实）
- 局限：注册表**只保留最近一次会话**，窗口期短；Windows 11 另有 SQLite 历史库（待验证），7 天级记录要另找来源。
- 竞品 = Windows 11 设置里的"最近活动"（已内置）。（已核实）

**结论**：这是**加分项而非主战场**；做它必须诚实标注"这是最近一次记录，不代表此刻正在被访问"，否则容易被用户解读成"它现在在偷看我"的恐慌，反噬口碑。

### 2.8 域：综合监控（我们要主动避开）

| 竞品 | 事实 |
|---|---|
| **Windows 任务管理器 / 资源监视器** | 基线 |
| **System Informer**（Process Hacker 后继） | 免费开源、含内核驱动与内核级逻辑、进程/句柄/网络/服务/驱动全覆盖；第三方评测提醒"关句柄或杀系统进程可致崩溃" | 
| **Seismo**（2026-12，MIT） | "会记住历史"的任务管理器，自述 140 ms 打开、约 15 MB 内存、免提权、不联网 |
| **Procyon**（2026-10，MIT） | 轻量开源任务管理器，跨三平台，按进程展示 CPU/内存/磁盘/网络/GPU/功耗 |
| **TMOP**（2026-10，GPL-3.0） | 跨平台任务管理器 + 监控 |
| **GpuSwitcher** | 见 2.5 |

**结论**：监控面板是红海且正在被 MIT 系新秀低价化。**我们的入口必须是"问题"而不是"图表"**——这一点在 `../plan.md` 里被上升为核心产品原则。

---

## 三、社区痛点的原文证据（可直接用于文案）

| 来源 | 关键内容 |
|---|---|
| V2EX《windows 系统解除文件夹占用用啥软件好》 | 真实回答分布：火绒文件夹粉碎 / 360 / IObit Unlocker / 资源监视器 CPU 栏"关联的句柄" / 重启 — **说明没有单一公认答案** |
| PowerToys issues #32962 / #32965 / #21896 / #41515 / #22315 | 官方工具在文件夹、服务、部分锁、CLI 场景的公开缺陷 |
| StackOverflow《Possible to find all Windows processes preventing automatic sleep, w/o admin rights?》《How to get powercfg -requests information without admin privilages》 | **"我不想为了查个信息就提权"** 是用户对现有唯一工具的明确抱怨 |
| masha.cc《Honor MagicBook RTX 2050 独显功耗排查总结》 | 用户为定位独显异常要手排中断风暴、DPC、Defender 扫描、Windows Update …**没有任何工具一键给出结论** |
| ourvlog《笔记本风扇突然狂转、机身发烫但 CPU 占用不高》 | "任务管理器的 CPU 百分比是全核平均" → 用户被默认视图误导，需要**别处找不到的解释** |
| Microsoft Q&A《System process in task manager using gpu 1 copy》 | 独显被系统进程唤醒的困惑反复出现 |
| comcomponent 博客《Windows 内存使用量——Working Set 与 Commit》 | "进程加起来 ≠ 已用内存"是持续存在的解释型需求（池/驱动锁定/共享提交） |

---

## 四、竞品对比矩阵（✕ 无 / △ 部分 / ● 完整）

| 能力 | PowerToys FL | Handle/ProcExp | LockHunter | wholock | OFLH | 资源监视器 | 系统 Informer | **我们（目标）** |
|---|---|---|---|---|---|---|---|---|
| 单文件免安装 | ✕ | △ | ✕ | ● | ✕ | ●（系统自带） | ✕ | **●** |
| 拖放即查（文件/目录多目标） | ✕ | ✕ | △ | ● | △ | ✕ | ✕ | **●** |
| 只读持有着（RM 盲区） | ✕ | ● | ✕ | ● | △ | △ | ● | **●** |
| 服务 / 跨用户可见性 | △ | ● | △ | △ | ✕ | △ | ● | **●（提权后）** |
| U 盘整卷占用 + 一键弹出 | ✕ | ✕ | ✕ | ✕ | △ | ✕ | ✕ | **●** |
| 端口占用 + 无主端口诊断 | ✕ | △ | ✕ | ✕ | ● | ● | ● | **●（含保留段诊断）** |
| 阻止睡眠 / 上次唤醒 / 定时唤醒 | ✕ | ✕ | ✕ | ✕ | ✕ | ✕ | △ | **●** |
| 谁在发声 / 一键静音 | ✕ | ✕ | ✕ | ✕ | ✕ | ✕ | △ | **●** |
| 独显在跑什么（跨厂商） | ✕ | ✕ | ✕ | ✕ | ✕ | ✕ | ● | **●（结论化）** |
| 摄像头/麦克风记录 | ✕ | ✕ | ✕ | ✕ | ✕ | ✕ | ✕ | **●（诚实标注）** |
| 解释"为什么"（掩码/类型/原因字符串） | ✕ | △ | ✕ | △ | ✕ | ✕ | ● | **●** |
| 诊断报告导出（求助即传播） | ✕ | ✕ | ✕ | △ | ✕ | ✕ | ✕ | **●** |
| CLI + JSON | ✕ | ● | ✕ | ● | ● | ✕ | ✕ | **●** |
| 零常驻 / 无驱动 / 无注入 | ●（但全家桶常驻） | ● | ● | ● | ● | ● | ✕（含驱动） | **●** |

---

## 五、必须持续盯的竞品

1. **wholock**（最像我们第一步的产品，2026-11 起点）— 看它是否扩到端口/电源/音频。
2. **Seismo**（"时间机器"式任务管理器）— 如果它把"回放上一次卡顿"做成体验标准，会挤压所有"当场排查"类工具的想象空间；也可能反过来教育市场。
3. **GpuSwitcher**（已实现 GPU 分配 + 处置）— 我们 GPU 模块的"处置"动作（改图形性能首选项）要评估是否做。
4. **PowerToys** — 一旦官方把 File Locksmith 的目录/服务缺陷修完并加上 CLI，我们的文件锁模块就只剩"解释 + 报告"优势。
5. **ScreenLight** — 若它从"录屏/键鼠"扩展到"麦克风/摄像头/音频"，与我们的隐私卡片正面重叠。

---

## 六、由此得到的 5 个产品结论

1. **不做"更好的任务管理器"，做"问题导向的结案器"**（一张卡片 = 一个真实世界的抱怨）。
2. **文件锁是入场券**，靠"解释能力 + 报告导出 + 0 配置体验"赢，不靠"能查到"。
3. **U 盘弹出、休眠/唤醒、独显归因、谁在发声** 是四块没人占的高地，也是传播素材。
4. **免提权路径优先**：能不 UAC 就不 UAC；必须提权时明确告知、一键提权并保留上下文（这本身就是竞品的公开抱怨）。
5. **每次发布都按"杀软误报"验收**：这条线上已经有 Sysinternals 的前车之鉴。
