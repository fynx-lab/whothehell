# Spike B — 电源四件套验证报告（Phase 0）

> 状态：**部分通过（Win11 非提权+提权、Win10 19044 提权均已对照 powercfg；非空唤醒历史已拿到）**
> 日期：2026-12-26 ｜ 机器：Windows 11 **10.0.26300.10251**
> 工具：`spikes/spike0/src/bin/powerscan.rs`（`NtPowerInformation` 直调，phnt `ntpoapi.h` 定义）
> 样本：`s06-power-request.ps1`（`PowerCreateRequest` + `PowerSetRequest`）、`s07-wake-timer.ps1`（`SetWaitableTimer(fResume=TRUE)`）
> 编排：`spikes/samples/run-spike-b.sh`（非提权）、`spikes/samples/run-elevated-spike.ps1`（提权，产出 `spikes/tmp/elevated.txt`）

---

## 1. 结论

| 子能力 | 信息类 | 非管理员 | 提权 | 结果 |
|---|---|---|---|---|
| 谁在要求保持唤醒 | `GetPowerRequestList` = **45** | ❌ `STATUS_ACCESS_DENIED (0xC0000022)` | ✅ **20 条**（见 §1.1） | 与 `powercfg /requests` **逐条一致** |
| 定时唤醒器 | `WakeTimerList` = **50** | ❌ `STATUS_ACCESS_DENIED` | ✅ **1 条**（powershell.exe，“30 分钟唤醒定时器”） | 与 `powercfg /waketimers` 一致（到期时刻见 §3.2） |
| 上次唤醒来源 | `SystemWakeSource` = **35** | ✅ 可用，`Count = 0` | ✅ 同样 `Count = 0` | 本机没有唤醒历史 |
| 上次唤醒时间 | `LastWakeTime` = **14** | ✅ 可用，`InterruptTime = 0` | ✅ 同样 0 | 与 `powercfg /lastwake` 的「唤醒历史记录计数 - 0」一致 |
| 可唤醒设备（第 4 件） | `powercfg /devicequery wake_armed` | ✅ **免提权** | ✅ | `HID Keyboard Device` / `HID-compliant mouse` / `Realtek Gaming 2.5GbE Family Controller` / `USB4 根路由器 (2.0)` |

### 1.1 提权下 `GetPowerRequestList` 与 `powercfg /requests` 对齐（2026-12-26）

`powerscan requests` 在提权下返回 **20 条**；`powercfg /requests` 只显示 **2 条**：

```
powercfg /requests                    powerscan（同一时刻）
SYSTEM:    [PROCESS] powershell.exe   [19] 进程 PID=40028 powershell.exe
           Whodunit spike B: hold…        请求=SystemRequired×1  reason: Whodunit spike B: hold system awake
执行:      [PROCESS] ChatGPT.exe      [18] 进程 PID=12960 ChatGPT.exe
           Electron                      请求=ExecutionRequired×1  reason: Electron
DISPLAY / AWAYMODE / PERFBOOST / ACTIVELOCKSCREEN: 无      → 对应槽位计数全为 0
```

**差异 = 0（在「有活动请求」的集合上）。** 多出来的 18 条是 **`PowerRequestCount` 全为 0 的“请求描述符”**（内核/驱动登记但当前没持有请求）：
`Sleep Idle State Disabled`、`Power Manager`、`NVIDIA Virtual Audio Device (WDM)`、`Nahimic mirroring device`、`ToDesk Virtual Audio`、`NVIDIA High Definition Audio`、`Realtek High Definition Audio`、`Intel® Smart Sound Technology for USB Audio / Bluetooth Audio / Digital Microphones`、`Nahimic Easy Surround device`、`\FileSystem\srvnet`（srvsvc.dll #106/#107）、`svchost.exe`(wiaservc.dll #9) ×2、`Weixin.exe`（无 reason，mask 0x3f 但计数 0）、`svchost.exe`(rasmans.dll #202)、`\FileSystem\rdbss`（wkssvc.dll #105）。

→ **UI 规则（与 powercfg 一致）**：**只显示 `PowerRequestCount` 之和 > 0 的条目**；零计数条目是系统/驱动登记簿，展示出来只会让用户懵。

同时验证了文档里的两条红线：
- **驱动/内核条目确实没有进程名** —— 只能如实显示「内核/驱动 [设备名] 设备实例路径 | reason: 资源字符串 mmres.dll #900」；
- 有进程名的条目能给出 `PID + 镜像路径 + reason`（S6 样本的 reason 原文被准确取回）。

---

## 2. 已验证的 API 细节（可直接抄进实现）

```rust
const LAST_WAKE_TIME: u32 = 14;         // out: ULONGLONG（中断时间，100ns）
const SYSTEM_WAKE_SOURCE: u32 = 35;     // out: PO_WAKE_SOURCE_INFO
const GET_POWER_REQUEST_LIST: u32 = 45; // out: POWER_REQUEST_LIST
const WAKE_TIMER_LIST: u32 = 50;        // out: WAKE_TIMER_INFO[]（OffsetToNext 链式）
```

- `DIAGNOSTIC_BUFFER`（x64，**40 字节固定头**）：`Size(8) | CallerType(4)+pad(4) | OffsetA(8) | IdOrLow(4) | TagOrHigh(4) | ReasonOffset(8)`。
  - **`Size` 的语义是坑**：它**不是 sizeof(40)**，而是「诊断块总字节数，含尾部变长字符串」——实测 100 / 124 / 180 / 252 / 308 / 412 / 452 …。校验只能写 `Size >= 40 && diag_off + Size <= buf_len`，写 `== 40` 会把正常条目全判成异常（我第一版就是这么错的，20 条全被拒）。
  - `CallerType`：`0`=内核/驱动，`1`=进程，`2`=共享服务进程。
  - `CallerType 1/2`：`OffsetA` = 镜像路径偏移，`IdOrLow` = **PID**；`CallerType 0`：`OffsetA` = 设备描述偏移，`IdOrLow | TagOrHigh<<32` = 设备实例路径偏移。
  - 所有偏移都**相对诊断块起点**。
  - `ReasonOffset` → `COUNTED_REASON_CONTEXT_RELATIVE`：`Flags(4)+pad(4)+union(8)`；`Flags & 1` → 简单字符串（偏移相对该结构自身，如 `"Whodunit spike B: hold system awake"`、`"Electron"`）；否则 `{ResourceFileNameOffset, ResourceReasonId u16, StringCount, SubstitutionStringsOffset}`（如 `<资源字符串 mmres.dll #900>`、`c:\windows\system32\wiaservc.dll #9`）。
- `POWER_REQUEST`（V4）= **72 字节**：`SupportedRequestMask(4) | PowerRequestCount[6](24) | pad(4) | DIAGNOSTIC_BUFFER(40 @+32)`；6 个槽位 = `DisplayRequired, SystemRequired, AwayModeRequired, ExecutionRequired, PerfBoostRequired, ActiveLockScreenRequired`。**已用 hex dump 验证**（`--hex`）：有请求的条目 `mask=0x3f`，槽位 3/1 计数为 1；无请求的条目 `mask=0x12 / 0x1e`，槽位全 0。
- `POWER_REQUEST_LIST` = `COUNT(8) + COUNT × 8 字节偏移`（偏移相对输出缓冲起点）。
- `WAKE_TIMER_INFO` = **64 字节**：`OffsetToNext(8) | DueTime(8) | Period(4)+pad(4) | DIAGNOSTIC_BUFFER(40 @+24)`，`OffsetToNext` 相对**当前条目**。
- **`DueTime` 不是中断时间也不是 FILETIME**：提权实测值 `17767802256` → 1776.78 s ≈ **距查询时刻的剩余时间**（`powercfg /waketimers` 同一时刻报“18:28:58 过期”，样本是在 ~17:59 武装的 30 分钟定时器）。⚠️ 这个结论只基于单次观测（原计划的“隔 15 s 查两次比对”因 UAC 未确认没跑成），**仍需二次确认**。
- **空表时 `WakeTimerList` 仍返回 1 条全零条目**（`OffsetToNext=0, DueTime=0` 且 64 字节全 0），而 `powercfg /waketimers` 说“系统中不存在活动的唤醒计时器”→ 必须把全零条目当空表（已修）。
- `PO_WAKE_SOURCE_INFO` = `ULONG Count + ULONG Offsets[]`（32 位偏移）；条目头 `{Type u32, Size u32}`：0 设备(实例路径)、1 固定(电源键/睡眠键/RTC/DozeToHibernate)、2/3 定时器(`DIAGNOSTIC_BUFFER` @+8)、4 Internal。
- 缓冲不足按 `STATUS_INFO_LENGTH_MISMATCH / STATUS_BUFFER_TOO_SMALL` 扩容。

---

## 3. 样本实测

| 样本 | 结果 |
|---|---|
| `s06-power-request.ps1`（`PowerCreateRequest` + `PowerSetRequest(SystemRequired)`，reason `"Whodunit spike B: hold system awake"`） | ✅ 建请求成功；提权下 `powerscan` 报出 **PID=40028 / SystemRequired×1 / reason 原文**，与 `powercfg /requests` 的 SYSTEM 段一致。**注意**：脚本里 `GetLastError` 读的是成功后的陈旧值（203），判成功要看句柄非空/非 -1 |
| `s07-wake-timer.ps1`（`CreateWaitableTimer` + `SetWaitableTimer(fResume=TRUE)`，30 分钟后） | ✅ **武装不需要管理员**（err=0）；提权下 `WakeTimerList` 报出该 powershell 进程的定时器，与 `powercfg /waketimers` 对应 |
| `powerscan all`（非提权） | 14/35 成功；45/50 `ACCESS_DENIED` |
| `powerscan all`（提权） | 45 返回 20 条（2 条有效）、50 返回 1 条、14/35 为 0；解析器无崩溃 |
| `powercfg /lastwake` | 「唤醒历史记录计数 - 0」→ 与 `LastWakeTime=0`、`SystemWakeSource.Count=0` 自洽 |
| `powercfg /waketimers`、`/requests` | 非提权：提示需要管理员；提权：可用（与上面一致） |
| `powercfg /devicequery wake_armed` | 免提权可用（4 个设备） |

### 3.2 `WakeTimerList` 与 `powercfg /waketimers` 的对照

```
powerscan（提权）: [0] due=17767802256 period=0s  进程 PID=70224 \Device\HarddiskVolume6\...\powershell.exe
powercfg /waketimers: [PROCESS] \Device\HarddiskVolume6\...\powershell.exe 设置的计时器在 18:28:58 过期(位于 2026/12/26 上)。
```
同一条定时器、同一个进程 → **对齐成功**；`due` 的语义见 §2（剩余时间，需二次确认）。

---

## 4. 还没做的（退出条件未满足部分）

- [x] **提权对照**（2026-12-26 已做：requests / waketimers 与 `powercfg` 逐条对齐；差异 = 0）
- [x] **非空唤醒历史（2026-12-27 拿到）**：本机睡过/被唤醒后 `LastWakeTime` 从 0 变成 **2572042077036**（100ns）→ 换算 **2026-12-27 01:33:49 UTC（本地 09:33:49）**，不是开机时刻（开机 = 2026-12-24 02:07:05 UTC，中断时间 ≈ 272 000 s；差 15 000 s）→ 换算结果与时间线自洽。同期 `powercfg /lastwake` = **唤醒历史记录计数 1 / 唤醒源计数 0**，与我们的 `SystemWakeSource.Count = 0` 一致。→ 「LastWakeTime 非零」路径已验证，且与 powercfg 的计数一致（powercfg 不直接给时间，给不了更细的对齐）；唤醒源非空（某个设备/定时器真唤醒）仍未验。
- [x] **Win10 19044 基线**（2026-12-27）：提权下 45 成功返回 **7 条**（全部 `PowerRequestCount=0`，过滤后与 `powercfg /requests` 全「无」一致，差异 0）、50 成功返回 0 条（与 `/waketimers` 一致）、14/35 为 0（与 `/lastwake` 一致）；**结构体布局跨版本一致，45/50 同样要管理员** —— 详见 `win10-baseline.md`
- [ ] `DueTime` 语义二次确认（提权会话内隔 15 s 查两次：`probe-timers2.ps1` 已写好，UAC 未确认没跑成）。
- [ ] `[DRIVER]` 条目：本机提权下 `powercfg /requests` **没有任何 [DRIVER] 条目**（内核条目计数全 0），所以“驱动持有请求”的展示规则仍未在真实数据上验证。
- [ ] 降级路径：若 45/50 在某些版本返回 `STATUS_NOT_IMPLEMENTED`，按 plan 回退 `powercfg` 文本解析（解析器还没写）。

---

## 5. 给产品的提醒（复核后的红线）

1. **不要承诺“电源模块免管理员”**：45/50 与 `powercfg` 一样要提权（已实测）。文案写成“需要管理员，才能看到谁在阻止休眠”；`LastWakeTime`/`SystemWakeSource` 与 `devicequery wake_armed` 这三件是免提权的，可以先展示。
2. **空状态比有数据更常见**：`LastWakeTime=0` 要显示“自本次开机以来没有唤醒记录”，不要显示 1970 或空白。
3. **只显示 count > 0 的请求**；零计数的描述符是登记簿，直接照搬会让用户看到 20 条里 18 条是废话（`powercfg` 只显示 2 条正是这个道理）。

---

## 6. 复现

```bash
# 非提权
bash spikes/samples/run-spike-b.sh
# 提权（UAC 需要确认）：跑完看 spikes/tmp/elevated.txt
bash spikes/samples/launch-elevated.sh run-elevated-spike.ps1 elevated.txt 240
# 单独提权探测 WakeTimerList 的 DueTime 语义
bash spikes/samples/launch-elevated.sh probe-timers2.ps1 timers-probe2.txt 240
```
