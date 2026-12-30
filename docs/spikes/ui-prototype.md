# UI 原型（CPUI）—「打开即自动初检」跑通记录

> 日期：2026-12-26 ｜ 机器：Win11 26300 ｜ 框架：**CPUI 0.4.3**（Q3 已拍板改用 CPUI，见 plan D8）
> 代码：`crates/core`（UI 无关探测层）+ `crates/ui`（CPUI 应用），workspace 根 `Cargo.toml`
> 截图：`docs/spikes/img/ui-prototype.png`

![原型截图](img/ui-prototype.png)

## 1. 已跑通的东西

| 项 | 状态 | 实测 |
|---|---|---|
| **打开即自动初检**（Q5） | ✅ 第一帧之前同步跑完，窗口出现即有答案 | 初检 **20–27 ms**（预算 300 ms）；**窗口出现 302–362 ms**（含 PowerShell `Start-Process` 开销） |
| 「谁在发声」（M5，V0.1 亮点） | ✅ 列出全部活动输出端点上的会话：进程 / PID / 状态 / 端点 / 平滑峰值条 / **每会话静音按钮** | 无播放时 3–5 个 Inactive 会话；chrome 出声时 Active 且峰值 0.37–0.63 |
| 静音 / 取消静音 | ✅ `ISimpleAudioVolume::SetMute`，按 `GetMute` 确认；文案已按实测写（“峰值不归零，以按钮为准”） | 点一下立刻重跑初检并刷新 |
| 后台刷新 | ✅ 线程每 ~0.7 s 跑一次初检，`Waker` 唤醒重绘（CPUI 的跨线程刷新方式） | — |
| 中文渲染 | ✅ 标题/正文/按钮中文全部正常（CPU 光栅 + 系统字体） | 见截图 |
| 拖放文件 | ✅ `ui.dropped_files()` 能拿到路径并列出（Phase 1 接句柄深扫） | 只显示路径，未扫描 |
| `PID 0` 系统声音 | ✅ 如实显示「系统声音（归因不到进程）」 | 与 Spike D 结论一致 |
| 内存 | ✅ | **WorkingSet 28.0–28.7 MB / Private 6.0–6.5 MB**（含音频会话 + 轮询线程） |
| exe 体积 | — | **5.08 MB**（CPUI 4.0 MB + core + windows-rs 音频特性） |

## 2. 代码结构（UI 与探测解耦）

```
Cargo.toml                workspace（crates/core, crates/ui）
crates/core/
  src/process.rs          Toolhelp 进程名快照（免提权）
  src/audio.rs            WASAPI：端点 / 会话 / 峰值 / SetMute（Spike D 的结论已写进注释）
  src/probe.rs            初检（2 个廉价探针，总预算 BUDGET_MS = 300.0）
crates/ui/
  src/main.rs             CPUI App：初检 → 卡片；后台刷新；静音；拖放占位
```

- **换 UI 框架只动 `crates/ui`**：`core` 不依赖任何 UI 类型。
- “昂贵探针”（句柄深扫 3.8–4.7 s）**不进初检**，留给用户给目标（拖文件）后才跑 —— 这是保住 300 ms 预算的关键。

## 3. 已知限制 / 下一步

- **句柄深扫（M1）还没接进来**：拖入文件目前只显示路径。下一步把 `spikes/spike0` 的 `handlescan` 逻辑收进 `crates/core::handles`（子进程隔离 + 50 ms 超时 + 按 PID 熔断），UI 上加“分析中”进度与预算提示。
- 峰值只是 0..1 原始值，还没映射到 0–100% 刻度；静音后按实测由 UI 把条压灰（当前由 `GetMute` 文案体现）。
- 多输出设备（HDMI/蓝牙）**同时**有会话的场景还没插设备测；麦克风（capture）会话未接进 UI。
- 未引 i18n（CPUI 自带 `set_language`/locale 能力，后续接双语）。
- 未做 `cpui::Options::icon`、安装/单文件打包、代码签名。
- `crates/ui` 目前用默认主题（深色）；CPUI 的深浅色切换与 125%/150% DPI 也需要在真机上验一遍。

## 4. 复现

```bash
cmd.exe /c "cd /d D:\Side\whodunit && C:\Users\zi\.cargo\bin\cargo.exe build --release"
# 启动 + 量内存/启动耗时 + 自动截图（PrintWindow）
powershell -NoProfile -ExecutionPolicy Bypass -File spikes\samples\run-ui-prototype.ps1
# 或直接跑
target\release\whodunit.exe
```

---

## 5. M1「谁占着这个文件 / 文件夹」已接入（2026-12-27）

![M1 结果截图](img/ui-scan-result.png)

扫描中（子进程隔离 + 进度 + 取消）：

![M1 扫描中](img/ui-scan-pending.png)

`spikes/spike0/src/bin/handlescan.rs` 的验证过的逻辑已移植到 `crates/core/src/handles.rs`（`find_holders(path)`），并接进 GUI：

- **入口**：把文件/文件夹**拖进窗口**；或在卡片里的输入框粘路径 → 点「分析」；启动时可以 `whodunit.exe <path>` 直接自动扫。
- **子进程隔离（plan D5，2026-12-27 起）**：深扫跑在 `whodunit.exe --scan-worker <path>` 子进程里，父进程读它的行协议（`PROGRESS` / `HOLDER` / `TIMEOUT` / `STATS`）；**可取消**（取消按钮 → kill 子进程，0.66 s 内返回）、**带进度**（每 1000 个句柄报一次：`已等 1.8 s，进度 58%：197000/337375 句柄`）、**崩溃不传染**；完成后 `Waker` 唤醒重绘。
- **结果卡片**：目标路径 + FileId；占用者表（PID / 进程 / 句柄 / 访问掩码 / `\Device\…` 对象名）；统计行（候选 / 命中 / 打不开的进程 / 复制失败 / 超时 / 熔断 PID / 跳过句柄 / 耗时）。
- **两条诚实提示**（自动根据统计出现）：
  - `open_failed > 0` → 「结果可能不全：有句柄属于当前权限打不开的进程 —— 以管理员重跑可看到更多」
  - `timeouts > 0` → 「有 N 个阻塞型句柄被放弃、并熔断了 K 个 PID（这些进程的剩余句柄未检查）」，并列出前 5 个样本（句柄 + 访问掩码）
- **无窗口命令行**（自动化/回归用）：
  - `whodunit.exe --scan <path>` → 同样内容的文本报告（走同一条子进程路径；`--cancel-ms N` 可验证取消）
  - `whodunit.exe --scan-worker <path>` → 子进程侧行协议（`TARGET`/`FILEID`/`ERROR`/`HOLDER`/`TIMEOUT`/`STATS` + `PROGRESS`）
  - `whodunit.exe --types` → `TypeIndexInfo { types, file_index, handles_total }`（本机 Win11：73 / 42 / ~33 万）

### 实测（Win11 26300，未提权，发布版）

| 项 | 值 |
|---|---|
| `--scan` 单个文件（写锁样本） | **4.16–4.46 s**（子进程版 4.30–4.46 s）；命中 1（`powershell.exe` handle `0x9a8` access `0x12019f`） |
| 取消（`--cancel-ms 600`） | **0.66 s** 返回「已取消（子进程被 kill）」 |
| 候选 File 句柄 | 26 197（比 handlescan 的 ~22 k 略多，因为这次机器上多跑了一个终端/VM） |
| 打不开的进程句柄 | 6 568 → UI 自动打出「结果可能不全」提示 |
| 阻塞超时 / 熔断 | 74 次 / 74 个 PID，跳过 1 630 句柄（TGitCache、msedgewebview2、chrome、herdr-core、OpenConsole、pwsh、Proxifier …） |
| 目录扫（无占用） | 耗时 4.16 s，命中 0（正常） |
| 不存在的路径 | 立即报错：`打不开目标（GetLastError=2）`，不会卡 4 s |
| 深扫同时 GUI 内存 | WorkingSet **30.7 MB** / Private **8.4 MB**（初检后 28.0 / 6.1 → 深扫期间只多 ~3 MB） |
| 窗口出现 | 449 ms |

## 6. M3「谁占着这个端口」已接入（2026-12-27）

![M3 端口卡片](img/ui-ports.png)

`crates/core/src/ports.rs`：`GetExtendedTcpTable` / `GetExtendedUdpTable`（`OWNER_PID`，**IPv4 + IPv6**，TCP + UDP），免管理员。

- **入口**：卡片里输端口号 → 点「查端口」（启动时可用 `--port <N>` 预填并自动查）。
- **结果表**：协议/族、本地地址:端口、状态（LISTEN/ESTABLISHED/…）、PID、进程（Toolhelp 快照）。
- **CLI**：`whodunit.exe --ports <port>`、`whodunit.exe --listening`（前 60 条）。
- 没找到时如实写「没有进程占用（若你确定它起不来，可能是系统保留段 / Hyper-V / WinNAT —— 保留段诊断待接入）」。

### 实测（Win11 26300，免提权）

| 项 | 结果 |
|---|---|
| 样本 s10 监听 18083 | ✅ `TCP/v4 0.0.0.0:18083 LISTEN pid=71784 powershell.exe` |
| 端口 135 | ✅ `TCP/v4 0.0.0.0:135 LISTEN svchost.exe` + `TCP/v6 :::135 LISTEN`（v4/v6 两张表都拿到了） |
| `--listening` 抽样 | UDP/v4 0.0.0.0:53 svchost、UDP 172.28.64.1:67/68、UDP :::123（v6）… |
| **意外收获：保留段** | 试 5199 时 `TcpListener.Start()` 报 `WSAEACCES`——查 `netsh int ipv4 show excludedportrange protocol=tcp`：**5199 落在 5141–5240（Hyper-V/WinNAT 保留段）** → **保留段诊断已接入**（见下） |

### 保留段诊断（已做，2026-12-27）

![保留段诊断](img/ui-reserved-port.png)

- `ports::excluded_ranges()`：跑 `netsh int ipv4|ipv6 show excludedportrange protocol=tcp|udp` 四张表（免管理员；只解析数字列，不依赖本地化文案）；`reserved_for_port(port)` 判定命中。
- 端口没进程占用时，卡片自动查保留段：命中 → 「端口 5199 落在系统保留段：tcp/v4 5141-5240 —— 没有进程占用，这就是它起不来的原因（Hyper-V / WinNAT 等）；改端口或 netsh 释放」；不命中 → 「也不在系统保留段（可能是瞬时占用 / 防火墙 / 服务没起来）」。
- CLI：`whodunit.exe --excluded` 列出全量保留段；`--ports <port>` 也带保留段结论。
- **踩到的坑**：`netsh` 的参数必须是**单个 token** `protocol=tcp`；传 `protocol` `tcp` 两个参数会直接报「参数错误」（exit 1）—— 起初 `--excluded` 空输出就是这个原因。

### 还没做的（M3 剩余）

- ~~保留段诊断~~ ✅ 已做（见上）。
- **PID 4 / System 的端口**目前只写「System（内核驱动或 HTTP.sys）」占位，还没做 `GetOwnerModuleFromTcpEntry` / `netsh http show urlacl` 归因。
- 进程**路径/命令行**（`QueryFullProcessImageName` + `NtQueryInformationProcess(ProcessCommandLine)`，部分需提权）未接。
- 端口按状态过滤、按进程聚合、搜寻（现在只支持精确端口号）。

---

## 9. M4「谁阻止了睡眠 / 谁唤醒了它」已接入（2026-12-27）

`crates/core/src/power.rs`（从 `spikes/spike0` 的 powerscan 移植，双基线验证过的解析器）：

- **免提权也能拿的**：`LastWakeTime`(14)、`SystemWakeSource`(35)、`powercfg /devicequery wake_armed`（第 4 件）；
- **要管理员的**：`GetPowerRequestList`(45)、`WakeTimerList`(50) → 非管理员时如实写「需要管理员（STATUS_ACCESS_DENIED）」，与 `powercfg` 一致；
- **UI 规则（实测得到）**：45 只展示 `PowerRequestCount` 之和 > 0 的条目，并注明“共 N 条 / 已过滤 M 条零计数登记簿”；
- **时间换算**：`LastWakeTime` 是中断时间（100ns，自开机起）→ 换 UTC；若换算结果 = 开机时刻（±90 s）则显示「自本次开机以来没有唤醒记录」；
- 后台线程查一次（`powercfg` 子进程约 0.1–1.4 s，**不进 300 ms 初检**），完成后 `Waker` 唤醒。
- **CLI**：`whodunit.exe --power`。

### 实测（Win11 26300，非提权）

```
last_wake: 2572042077036 (100ns) = 257204.2s -> 2026-12-27 01:33:49 UTC (非开机时刻)
wake_sources: (空)
wake_armed: HID Keyboard Device ; HID-compliant mouse ; Realtek Gaming 2.5GbE Network ... ; USB4 路由器 (2.0)
power_requests: 需要管理员（STATUS_ACCESS_DENIED）
wake_timers: 需要管理员（STATUS_ACCESS_DENIED）
elapsed: 560–1415 ms
```

→ **顺手抽到了第一份非空唤醒历史**（`LastWakeTime` 从 0 变 257204.2 s，换算 09:33:49 本地；与 `powercfg /lastwake` 的计数 1 / 唤醒源 0 一致）—— 详见 `power.md` §4。

### 还没做的（M4 剩余）

- **提权视角的 UI**：非管理员时 45/50 只显示「需要管理员」，还没做「一键提权保留上下文」按钮（plan C5 权限礼仪）。
- `[DRIVER]` 条目的展示规则（本机提权下 `powercfg /requests` 没有任何 drv 条目，无真实数据）。
- 唤醒源**非空**（某个设备/定时器真唤醒）的样本仍未遇到。
- 事件日志（Kernel-Power 42/1/107）时间线未接。

---

## 10. 权限礼仪 C5 — 一键提权 + 保留上下文（2026-12-27）

`crates/core/src/elevate.rs`：

- `is_elevated()`（`OpenProcessToken` + `GetTokenInformation(TokenElevation)`）；
- `run_elevated_worker(kind, arg, outfile)`：**`ShellExecuteW(..., "runas", ...)`** 拉起提权后的自己：
  - `whodunit.exe --elevated-worker scan  "<path>" "<outfile>"` → 写手柄行协议文件（首行 `ELEVATED 1/0`）
  - `whodunit.exe --elevated-worker power ""       "<outfile>"` → 写电源行协议文件
- 父进程后台线程 `wait_for_outfile`（90 s）轮询 outfile，读到后 `parse_wire_text` 并送回 UI；
  **UAC 被点「否」**（`ShellExecuteW` 返回 5 = SE_ERR_ACCESSDENIED）时返回错误，**不反复弹**。
- UI：
  - M1 卡片结果下方：「**以管理员重扫**」按钮（仅非提权时显示）；提权完成后目标行多标【管理员结果】，**结果覆盖在原位（保留当前路径/上下文）**；
  - M4 卡片：非提权且有 `denied` 时显示「**以管理员刷新电源**」，提权后 45/50 直接补齐；
  - 顶部显示提权失败/取消原因（如 `UAC 被拒绍（SE_ERR_ACCESSDENIED）`）。
- CLI 验证入口：`whodunit.exe --elevated-power`、`whodunit.exe --elevated-scan <path>`（会弹 UAC）。

### 实测（Win11 26300，经 ShellExecuteW runas 真实弹 UAC）

```
whodunit --elevated-power
  elevated_power: requests=2 timers=0 denied=[]
  [SYSTEMx1] 内核/驱动 [\FileSystem\rdbss]  <资源字符串 wkssvc.dll #105>
  [EXECUTIONx1] 进程 PID=12960 …ChatGPT.exe  Electron

whodunit --elevated-scan <锁住的 s01 样本>
  worker 提权: 是
  占用者: 78252 powershell.exe 0x920 0x12019f …\e2.txt
  统计: 候选 25677 · 命中 1 · 打不开 5754 · 复制失败 13 · 超时 82 · 熔断 82 个 PID / 跳过 2095 句柄 · 5349 ms
```

- 提权后 `denied` 清空、45 返回真实的请求（含 kernel/驱动类型与进程类型）——与 12-26 提权对照结果一致（当天 ChatGPT Electron + powershell S6 样本）。
- 提权 worker 自报 `ELEVATED 1`，确认真的在提权上下文里跑。

### 提权降幅疑点 —— **已解决（2026-12-27）**：得自己启用 SeDebugPrivilege

**现象**：`--elevated-scan`（ShellExecuteW runas）的「打不开」只从非提权的 **6080 → 5754**（降 5%），
而同一天用 `Start-Process -Verb RunAs powershell` 拉起的提权进程跑的是 **5979 → 2235**（降 63%），
两边都自报 ELEVATED=High IL。

**排查**：把两种提权进程的 `whoami /priv` 对比（`whodunit --elevated-whoami` vs `spikes/samples/spawn-whoami-ps.ps1`）：

| | ShellExecuteW runas 的我们 | Start-Process -Verb RunAs 的 PowerShell |
|---|---|---|
| Mandatory Label | High | High |
| **SeDebugPrivilege** | **已禁用** | **已启用** |

→ 提权本身没问题，差的是 **SeDebugPrivilege 有没有启用**（提权 token 默认把它放在“已禁用”状态；
PowerShell 那个上下文把它启用了，我们直接 ShellExecuteW 的没有）。

**修复**：`elevate::enable_debug_privilege()`（`LookupPrivilegeValueW` + `AdjustTokenPrivileges`，
顺带 SeBackup/SeRestore），在 `--elevated-worker` 开头调用（只在已提权时生效）。

**修复后实测（同一路径、同一时刻）**：

| 方式 | 候选 | 打不开 | 耗时 |
|---|---|---|---|
| 非提权 `--scan` | 25 117 | **6 102** | 5.26 s |
| `--elevated-scan`（worker 自启 SeDebug） | 25 242 | **2 401** | 5.73 s |

→ 与 12-26 提权对照的 2 235 同一量级（剩下 ~2 400 是受保护进程 / PPL，提权也打不开）。
→ **「以管理员重扫」的承诺数字更新：约 6 100 → 约 2 400**（而不是之前临时看到的 5 750）。

> 教训：**“提权了” ≠ “什么都能打开”**。要动 Process 句柄的提权工具，必须显式启用 SeDebugPrivilege；
> 而且这种差异只看 ELEVATED 标记是发现不了的，必须比对两种提权上下文的 token 权限。

### 还没做（C5 剩余）

- UAC 被拒后的重试引导文案与“以管理员重新启动整个程序”入口。
- 提权后 M4 的 `wake_armed` / event log 部分未重查（只重查了 45/50）。
- 提权 worker 的输出文件在 `%TEMP%\whodunit-elev-*.txt`，正常读完即删；异常残留未清理。

---

### 2026-12-28：可靠性复查

- 提权输出先写到随机 GUID 命名的同目录临时文件，写完整并刷新后再重命名为结果路径；父进程校验 `ELEVATED=1` 与结束记录后才采用结果。`ShellExecuteW` 参数按 Windows 的反斜杠/引号规则逐个引用，覆盖带空格、中文、空参数和尾部反斜杠。结果标记是完整性检查，不是强身份认证。
- 深扫子进程退出后等待 stdout 读取线程读到 EOF 再收齐结果，替换原先固定等待 20 ms 的时序猜测；连续切换目标时取消旧扫描，进度和提权结果按任务编号校验，旧任务不再覆盖新目标。
- 4 个针对性测试通过（Windows 实际参数解析、提权结果完整写入、旧扫描/旧提权结果隔离）；本机 `--scan` 连续 3 次完整收到统计行，取消命令返回“已取消”。
- U 盘检测新增 `IOCTL_STORAGE_QUERY_PROPERTY` 的存储总线类型：有些 USB 硬盘被报告为 `DRIVE_FIXED`，现在只要 BusType=USB 仍列为候选；内置 C:/D:/E: 得到 BusType=17（NVMe），Z: 网络盘无总线信息。2026-12-29 **Ventoy U 盘 F:/G: 均实测 BusType=7**，其文件占用验证见 [报告](usb.md)；**2026-12-30 已接安全弹出与移除策略，GUI 二次确认后在 F: 成功弹出，S1 写锁时拒绝**。

## 11. M2「U 盘 / 移动盘为何拔不出」（第一步：盘符→卷→谁占着这个卷）2026-12-27

**2026-12-29 实盘复测补充**：Ventoy U 盘 F:（exFAT）与 G:（FAT）均识别为 USB 总线。F: 的扩展 FileId API 返回 Windows 错误 87，已通过 `GetFileInformationByHandle` 后备查询修复；写锁命中与释放后消失已验证。详见 [Ventoy 实盘报告](usb.md)。本节下方为最初未插盘时的历史样本。

![U 盘卡片](img/ui-usb.png)

`crates/core/src/usb.rs` + `handles::find_holders_on_volume()`：

- `usb::volumes()`：枚举 C:–Z: → `GetDriveTypeW`（REMOVABLE/FIXED/REMOTE/CDROM…）、`QueryDosDeviceW`→卷设备路径、
  `GetVolumeInformationW`→卷标/文件系统/**卷序列号**；
  另用 `IOCTL_STORAGE_QUERY_PROPERTY` 读 `STORAGE_DEVICE_DESCRIPTOR.BusType`：部分 USB 移动硬盘报告为 `DRIVE_FIXED`，
  现在也能以 USB 总线识别。读取失败标为“未知”，不能据此断言没有 USB 磁盘；没有卷序列号则禁止卷扫描；
- `handles::find_holders_on_volume(serial)`：把句柄深扫的匹配条件从「FileId 精确等于目标」换成
  「FileIdInfo.VolumeSerialNumber == 该卷序列号」→ 列出**句柄落在这个卷上的所有进程/路径**
  （为此把深扫循环抽成了公共 `scan_into(rep, start, progress, matched)`，FileId 与卷两种匹配共用）；
- 子进程 worker `--scan-worker` 支持 `vol:<serial>` 前缀（同样有进度/取消/超时）；
- UI 卡片「U 盘 / 移动盘为何拔不出」：显示可移动卷列表 + 「刷新卷列表」+ 每个卷一个「查占用者」
  （结果出现在「谁占着这个文件」卡片，目标显示 `vol:<序列号>`）；没插 U 盘时如实写「没有检测到可移动磁盘」；
- CLI：`whodunit --volumes`、`whodunit --usb-scan <盘符>`。

### 实测（Win11，无 U 盘插入）

```
whodunit --volumes
C:  FIXED     NTFS   系统   serial=0xd4f1a767  \Device\HarddiskVolume6
D:  FIXED     NTFS   Work   serial=0xfab609f9  \Device\HarddiskVolume2
E:  FIXED     NTFS   Data   serial=0xacbf7b90  \Device\HarddiskVolume3
Z:  REMOTE    NTFS   Nas    serial=0x39241406  \Device\Mup\DfsClient;…\192.168.31.111\Nas

whodunit --usb-scan D     （无明显可移动盘，拿 D: 验证机制）
卷 D: · FIXED · NTFS · serial=0xfab609f9 · \Device\HarddiskVolume2 · removable=false
占用者: herdr-app.exe 0x728 0x100081 \Device\HarddiskVolume2\Side\app-moe\.git
         herdr-app.exe 0x77c …\Side\OpenMontage\.git   pwsh.exe …   arke.exe …（多条）
```

→ 这份最初的验证只覆盖了内置 NTFS 卷。**Ventoy U 盘 F: exFAT 现已实测并修复扩展 FileId 不支持的问题**，见 [实盘报告](usb.md)。

### 还没做（M2 剩余）

- ~~**安全弹出**~~ ✅ 2026-12-30 已接 `CM_Request_Device_EjectW`（磁盘 devnode → `CM_Get_Parent` USB 父设备）并在 F: 实测：GUI 二次确认成功弹出；S1 写锁时拒绝弹出。详细见 `usb.md`；`FSCTL_LOCK/DISMOUNT_VOLUME` 强卸仍未接（V0.2，默认关）。
- ~~**快速删除策略判定**~~ ✅ 2026-12-30 已接 `DEVPKEY_Device_RemovalPolicy`：D: 内部盘=1，F: U 盘=3（快速删除，可默认直接拔出）；UI/`--volumes` 均展示。
- **explorer.exe 的处置建议**（关闭窗口/预览，**不能建议杀 explorer**）**2026-12-30 已上 UI**（卷级结果出现 explorer.exe 时的专项文案）；
- **卷级结果分组** **2026-12-30 已做**：`Holder.is_dir` 区分文件/目录句柄，UI 分“文件句柄 / 目录句柄 / Restart Manager”三组，CLI 新增 `Kind` 列；无法查属性的句柄（如 `wslhost.exe` 的 `0x100020`）如实标 `-`。实盘与 D: 卷验证见 `usb.md`。
- F: exFAT 的文件级与卷级扫描已验；G: FAT 只读枚举已验，未在 EFI 分区写入测试文件；USB 固定盘仍待设备验证。

---

## 14. capture（麦克风）会话上卡片（2026-12-27）

- `probe::quick_check` 新增 capture 探针（`audio::sessions(eCapture)`）→ `QuickCheck.capture_sessions`；
- UI 音频卡片新增「麦克风（capture）会话」区：进程/状态/端点/峰值，注明**只有 Active 且峰值 > 0 才算「有人在用麦」**；
  空闲时只有系统声音占位（归因不到进程）；
- CLI：`whodunit --capture`；
- 实测：本机 3 个 capture 会话（全是系统声音 Inactive）；当时**初检从 20–30 ms 升到 71 ms**
  （仍远低于 300 ms 预算；capture 枚举 + 端点扩容是成本）；GUI 内存跳到 ~38 MB（GPU 后台采样 + PDH 缓冲）；
  → **2026-12-30 已把 capture 拆到首帧后的后台探测，并去除整机进程快照；首帧回到约 10 ms，见 §16**。
- 待验：真实 app 占用麦克风（Teams / 微信 / 浏览器录音）→ 需要你开一次麦；
- 另注：本次截图里出现了 `Headphones (Realtek(R) Audio)` 活动端点（看起来你插了耳机）—— 多输出并存场景可以验了。

---

## 15. 其它 UI 改动

- 整页包了 `ui.scroll().w_fill().h_fill()`：四张卡片总高度超过窗口时可滚动（**注意**：CPUI 的 `ui.scroll()` 不写 `.w_fill().h_fill()` 会塔缩成一片空白 —— 踩过一次）。
- 命令行位置参数修正：`--port 18083` 的 `18083` 不再被当成「初始扫描目标」（早期会把 18083 当路径去扫，报 GetLastError=2）。
- 截图工具：`spikes/samples/shot-scrolled.ps1`（启动后发 PgDn 滚到底再 PrintWindow 截图）。

## 8. M1 剩余待办

- ~~子进程隔离（plan D5）~~ ✅ 已做（见上）；~~进度~~ / ~~取消~~ ✅ 已做。
- **拖入即扫只取了第一个文件**（多选拖入时其余只列路径，不排队扫）。
- ~~`open_failed` 具体名单~~ ✅ 2026-12-27 已加（最多 12 个 PID+进程名示例，在「结果可能不全」提示里展示）。
- 还没做“以管理员重扫”按钮（需提权流程）。
- ~~子进程整体超时~~ ✅ 2026-12-27 已加：`find_holders_subprocess` 有 **15 s 硬上限**，超时 kill 子进程并报「整体超时 15 s，已终止子进程（结果不全）」。

---

## 13. M6 / Spike C「谁在用 GPU（独显/核显）」已接入（2026-12-27）

- ：PDH （EN 计数器名）+ DXGI  做 LUID→型号；
  实例名  → PID/LUID/引擎一把拿；
- UI 卡片「谁在用 GPU（独显 / 核显）」：列出适配器（显存/LUID/独显 or 核显）+ 2 s 采样的进程活动（引擎 × %，按 max% 降序）
  + 「刷新 GPU 采样」按钮；采样在后台线程（约 3.4 s），**不进 300 ms 初检**；
- CLI：；
- 详细报告与实测（Overwatch.exe 独显 3D 36.6%、QQ Copy、核显上的 FlClash/herdr-app/explorer、System Copy 0.4%）见 ****。

---

## 16. 首帧初检优化 + 静音 VU 归零（2026-12-30）

- **首帧只同步输出侧**：`probe::quick_check()` 只查活动 render 端点 + render 会话；capture 枚举拆为 `probe::capture_check()`，由 UI 独立后台线程在首帧后立即探测并汇入（`Whodunit.capture`）。
- **音频归因不再拉整机进程表**：`audio::sessions` 改为按会话 PID 调 `process::name_for_pid`（`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`）；仅在个别 PID 查询失败时惰性回退 Toolhelp 快照。
- **本机实测**：`whodunit --probe` 首帧初检 **约 10–11 ms**（3 个活动端点、4 个输出会话）；麦克风后台探测 **约 2 ms**（3 个 capture 会话）；GUI 截图徽标显示 9.6 ms；窗口可见 274 ms（脚本 Start-Process 口径），WorkingSet 38.2 MB。
- **静音 VU**：渲染会话 `muted == true` 时 UI 强制显示 0 并标「已静音」，不再展示静音前的 `GetPeakValue`；新增单元测试 `muted_session_vu_is_forced_to_zero`。
- **CLI**：新增 `whodunit --probe`，输出首帧探针明细、会话数与后台 capture 耗时/明细（便于回归和性能对比）。
- 说明：首帧 10 ms 是本机暖机后多次实测；冷启动或系统忙时可能高几十毫秒，仍远低于 300 ms 预算。

---

## 17. M1 补回 Restart Manager：运行中 exe 不再漏报（2026-12-30）

- **问题**：旧版产品只跑了句柄深扫（通道 B），漏接了已验证的 Restart Manager（通道 A）。把 released `whodunit.exe` 复制到 `spikes/tmp/running-whodunit.exe` 并启动后，对它 `--scan` 返回“占用者（无）”，耗时约 7.2 s —— 运行中的程序明明无法被覆盖/删除。
- **修复**：`crates/core/src/handles.rs` 新增 `restart_manager()`（动态加载 `rstrtmgr.dll`），`find_holders_progress()` 先跑 RM 再跑深扫；`Holder` 新增 `source: HolderSource`（`handle` / `rm` / `both`），命令行和 GUI 表格显示来源；RM-only 行的句柄/访问掩码显示 `-`。线协议新增 source 列与 `RMCHECK` 元数据行，旧格式兼容。
- **GUI 快路径**：后台线程先用 `find_holders_restart_manager()`，有命中的话约 0.4 s 就发 `ScanEvent::Partial`；此时深扫子进程仍在跑（截图里进度 1.7 s、尚未完成），界面已经显示目标/FileId 与 RM 占用行；深扫完成后再用完整结果覆盖。取消/超时/失败时保留已展示的 RM 真实命中，不用空失败报告覆盖（单测覆盖）。
- **实测对照**（非管理员）：运行中的副本 → `source=rm`，命中其 PID（RM 约 384 ms）；S1 写锁与 S2 只读打开 → `source=both`，保留深扫句柄与 access；S3 目录锁 → RM 不支持目录，深扫仍以 `source=handle` 命中。完整 CLI 输出与 harness 详见 `docs/spikes/handle-scan.md` §3.6。
- **单测**：`restart_manager_reports_current_test_exe`、`wire_roundtrip_preserves_sources_and_restart_manager_metadata`、`cancelled_deep_scan_keeps_restart_manager_partial`。
- 顺带修复：子进程行协议解析器漏解 `OPENFAIL`，现在 GUI/CLI 能拿到打不开进程的示例名单。

---

## 18. M6 GPU 扩充：显存占用 + Running Time 活跃毫秒（2026-12-30）

- `crates/core/src/gpu.rs` 新增两个 PDH 计数器（同一个 query）：`\GPU Engine(*)\Running Time` 与 `\GPU Process Memory(*)\Dedicated Usage`；缺某个计数器时降级并在报告中给出 warning。
- 新增字段：`GpuActivity.running_ms`（窗口内引擎活跃时间，100 ns 差额换算）、`GpuActivity.dedicated_bytes`（窗口内最大专用显存）；`GpuReport.warnings`。
- 排序：有活动（利用率或活跃时间）优先按 max% 降序；仅显存占用的进程（≥32 MiB）按显存降序排在后面。
- CLI `--gpu` 每行输出 `vram=… MB active=… ms`；GUI 卡片每行显示专用显存与活跃毫秒，仅显存进程显示「仅占显存（无引擎活动）」。
- 实测：ComfyUI 的 `python.exe` 占着约 11.6 GB 独显专用显存但无引擎活动，旧版完全看不到，新版列出；dwm 33.5% 窗口内活跃 559 ms、kyna_player 16.9% → 326 ms，与利用率量级一致；多次采样未再出现“1 秒活跃 145 秒”的异常值（已过滤计数器溢出/超墙钟跳变）。
- 单测：`parses_engine_and_memory_instance_names`；详细边界见 `docs/spikes/gpu.md`。

---

## 19. M1 深扫并行化：4 路 PID 分桶，2.2–2.5 s 回到 3 s 硬门槛（2026-12-30）

- `handles::scan_into()` 不再在主线程串行等待所有阻塞 probe：按 PID 分组后贪心分配到 4 个工作线程（同 PID 全部句柄在同一线程，保留 3 次超时熔断语义，不重复探测同 PID 的阻塞句柄）。
- 主线程每 30 ms 通过 `progress(done, total)` 刷新子进程进度（现在 total 为 File 候选句柄数）；线程间用 channel 回传局部结果，主线程合并排序；工作线程 panic 通过 `join()` 捕获并报“结果可能不全”，不会无限等待。
- 本机实测：`--scan README.md` **2150 / 2209 / 2498 ms**（旧串行 6.6–7.1 s）；`--usb-scan D:` **2135 ms**；S1 写锁 **2262 ms** 仍以 `both` 命中；运行中的副本 **2496 ms** 仍由 Restart Manager 命中。
- 统计与语义保持：候选约 30 000、打不开约 6 400、超时约 100、熔断 3 个 PID / 跳过约 398 句柄；CI 真句柄回归、卷级扫描和单测全部通过。详见 `handle-scan.md` §3.7。

