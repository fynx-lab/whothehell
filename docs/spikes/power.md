# Spike B — 电源四件套验证报告（Phase 0）

> 状态：**未通过（仅完成了非提权视角的第一轮实测）** —— 提权对照、Win10 19045 基线、`powercfg` 逐条对齐都还没做。
> 日期：2026-12-26 ｜ 机器：Windows 11 **10.0.26300.10251**，当前进程**未提权**
> 工具：`spikes/spike0/src/bin/powerscan.rs`（`NtPowerInformation` 直调，`ntpoapi.h` 定义）
> 样本：`s06-power-request.ps1`（`PowerCreateRequest`）、`s07-wake-timer.ps1`（`SetWaitableTimer(fResume=TRUE)`）
> 编排：`spikes/samples/run-spike-b.sh`

---

## 1. 结论

| 子能力 | 信息类 | 非管理员能否用 | 实测结果 |
|---|---|---|---|
| 谁在要求保持唤醒 | `GetPowerRequestList` = **45** | ❌ **`STATUS_ACCESS_DENIED (0xC0000022)`** | 与 `powercfg /requests` 同样要管理员（一致） |
| 定时唤醒器 | `WakeTimerList` = **50** | ❌ **`STATUS_ACCESS_DENIED (0xC0000022)`** | 与 `powercfg /waketimers` 同样要管理员（一致） |
| 上次唤醒来源 | `SystemWakeSource` = **35** | ✅ 可（未提权返回 `STATUS_SUCCESS`） | `Count = 0`（本机没有唤醒源记录） |
| 上次唤醒时间 | `LastWakeTime` = **14** | ✅ 可 | `InterruptTime = 0` → 即"上次唤醒 = 开机时刻"（换算得开机时间 2026-12-24 02:07:05 UTC），与 `powercfg /lastwake` 的「没有历史记录 - 0」**一致** |
| 可唤醒设备（第 4 件） | `powercfg /devicequery wake_armed` | ✅ **免提权** | 输出可用：`HID Keyboard Device` / `HID-compliant mouse` / `Realtek Gaming 2.5GbE Family Controller` / `USB4 路由器 (2.0)` |

**对 plan 的直接含义：**

1. **"电源四件套"在非管理员下只有 2 件拿得到**（`LastWakeTime`、`SystemWakeSource`），另 2 件（requests / waketimers）**必须提权** —— 与 `powercfg` 一致，不是靠未公开 API 就能绕开的。所以 M4 的**免提权承诺要修正**：F4 至少一半能力在"提权后"档位，必须在 UI 上按 §3.3 的提权分级展示。
2. **提权后可以直接用结构化 API，不必解析 `powercfg` 文本** —— 待提权对照确认（本轮无法验证解析正确性，因为拿不到非空数据）。
3. `powercfg /devicequery wake_armed` 是**免提权可用**的一手数据（第 4 件用命令即可），可作为"半夜自己醒"的头号解释来源。
4. 本机**睡眠/唤醒历史为空**（`LastWakeTime=0`、`Count=0`、`powercfg /lastwake` 无记录）→ 这台机器上**验证不了非空路径**。要么等它睡一次，要么换一台真有睡眠记录的机器，否则「逐条对齐」这条验收在结构上根本无从比对。

---

## 2. 已验证的 API 细节（可直接抄进实现）

`ntpoapi.h`（phnt）的类号与结构（x64 布局已用 `size_of` 断言）：

```rust
const LAST_WAKE_TIME: u32 = 14;        // out: ULONGLONG（中断时间，100ns）
const SYSTEM_WAKE_SOURCE: u32 = 35;    // out: PO_WAKE_SOURCE_INFO
const GET_POWER_REQUEST_LIST: u32 = 45;// out: POWER_REQUEST_LIST
const WAKE_TIMER_LIST: u32 = 50;       // out: WAKE_TIMER_INFO[]（OffsetToNext 链式）
```

- `DIAGNOSTIC_BUFFER` = **40 字节**（`Size` 自校验字段必须等于 40）：`Size(8) | CallerType(4)+pad(4) | OffsetA(8) | IdOrLow(4) | TagOrHigh(4) | ReasonOffset(8)`；`CallerType`：0=内核/驱动，1=进程，2=共享服务进程；进程场景 `OffsetA` 是**相对诊断块起点**的 `PWSTR` 偏移。
- `POWER_REQUEST`（V4，Win10 RS1+）= **72 字节**：`SupportedRequestMask(4) | PowerRequestCount[6](24) | pad(4) | DIAGNOSTIC_BUFFER(40 @32)`；6 个槽位顺序 = `DisplayRequired, SystemRequired, AwayModeRequired, ExecutionRequired, PerfBoostRequired, ActiveLockScreenRequired`。
- `POWER_REQUEST_LIST` = `COUNT(8) + COUNT × 8 字节偏移`（偏移相对输出缓冲起点）。
- `WAKE_TIMER_INFO` = **64 字节**：`OffsetToNext(8) | DueTime(8) | Period(4)+pad(4) | DIAGNOSTIC_BUFFER(40 @24)`。
- `PO_WAKE_SOURCE_INFO` = `ULONG Count + ULONG Offsets[]`（32 位偏移）；条目头 `{PO_WAKE_SOURCE_TYPE Type; ULONG Size}`，类型 0 设备(实例路径 WCHAR[])、1 固定(电源键/睡眠键/RTC/DozeToHibernate)、2/3 定时器(`DIAGNOSTIC_BUFFER` @+8)、4 Internal。
- 理由字符串 `COUNTED_REASON_CONTEXT_RELATIVE`：`Flags(4)+pad(4)+union(SimpleStringOffset @8)`，`Flags & 1` 时偏移处即简单字符串（**相对该 counted 结构自身**）。
- 读取 `NTSTATUS`：45/50 无权限返回 `0xC0000022`；缓冲不足要按 `STATUS_INFO_LENGTH_MISMATCH / STATUS_BUFFER_TOO_SMALL` 扩容。

---

## 3. 样本与工具实测

| 样本 | 结果 |
|---|---|
| `s06-power-request.ps1`（`PowerCreateRequest` + `PowerSetRequest(SystemRequired)`，带 reason `"Whodunit spike B: hold system awake"`） | ✅ 句柄创建成功（`handle=2500`）。⚠️ 脚本里 `GetLastError` 读的是成功后的陈旧值（203），**判定成功要看句柄非空/非 -1，不能看 err** —— 已在下轮修 |
| `s07-wake-timer.ps1`（`CreateWaitableTimer` + `SetWaitableTimer(fResume=TRUE)`，30 分钟后） | ✅ 武装成功（`err=0`，`handle=2444`）——**创建唤醒定时器不需要管理员** |
| `powerscan all`（非提权） | 14/35 成功，45/50 `ACCESS_DENIED`；所有解析器在空数据下未崩 |
| `powercfg /lastwake` | 「没有历史记录 - 0」→ 与 `LastWakeTime=0`、`SystemWakeSource.Count=0` 自洽 |
| `powercfg /waketimers`、`/requests` | 均提示需要管理员 → 与 `NtPowerInformation` 一致 |
| `powercfg /devicequery wake_armed` | 免提权可用（4 个设备，见 §1 表） |

---

## 4. 还没做的（退出条件未满足部分）

- [ ] **提权对照**：`run-spike-b.sh` 在管理员终端重跑；此时 `requests`/`timers` 才有数据，才能与 `powercfg /requests|/waketimers` **逐条对齐**（差异必须为 0）。
- [ ] **非空唤醒历史**：本机 `LastWakeTime=0`、`Count=0`，无历史可比 → 需要一台真的睡过/被唤醒过的机器（或等本机睡一次再跑）。
- [ ] **Win10 19045 基线**（未公开信息类跨版本行为是最大不确定点，R5）。
- [ ] `s06` 提权后确认：工具能否报出它 + reason（本轮看不到，因为 `GetPowerRequestList` 被拒）。
- [ ] `LastWakeTime`/`DueTime` 的时间基准核对（当前按 "开机时刻 + InterruptTime" 换算；需在非零数据上验证是不是同一个基准）。
- [ ] [DRIVER] 条目（无进程名的驱动请求）如何如实展示 —— 需在有驱动请求的机器上看。
- [ ] 提权降级路径：若 45 在某些版本返回"未实现"，按 plan 的预案退回 `powercfg` 文本解析（解析器还没写）。

---

## 5. 给产品的两条提醒（红线复核）

1. **不要承诺"电源模块免管理员"**：实测 45/50 与 `powercfg` 一样要提权。文案应写成"需要管理员，才能看到谁在阻止休眠"。
2. **`LastWakeTime=0` 要说人话**：不要显示 "1970" 或空白，应显示"自本次开机以来没有唤醒记录"。空数据是最常见状态（本机就是），空状态文案比有数据时的文案更重要。

---

## 6. 复现

```bash
bash spikes/samples/run-spike-b.sh          # 非提权：起 s06/s07 → powerscan all → powercfg 对照
# 提权（待做）：以管理员打开终端执行同一脚本，或直接跑：
#   spikes\spike0\target\release\powerscan.exe all
#   powercfg /requests & powercfg /waketimers & powercfg /lastwake
```
