# Spike B — Power / Sleep / Wake APIs

> Status: **passed for the four power data sources on Win11 (non-admin + elevated) and Win10 19044 (elevated)**; non-empty wake history still not observed on the two local machines.
> Date: 2026-12-26 (Win11), 2026-12-27 (Win10 baseline). Machine: Windows 11 10.0.26300.10251.
> Tool: `spikes/spike0/src/bin/powerscan.rs` (`NtPowerInformation` direct calls, phnt `ntpoapi.h` definitions).
> Samples: `s06-power-request.ps1` (`PowerCreateRequest` + `PowerSetRequest`), `s07-wake-timer.ps1` (`SetWaitableTimer(fResume=TRUE)`).

## 1. Results

| Sub-feature | Info class | Non-admin | Elevated | Result |
|---|---|---|---|---|
| Who requests keeping awake | `GetPowerRequestList = 45` | ❌ `STATUS_ACCESS_DENIED (0xC0000022)` | ✅ e.g. 20 raw entries | Matches `powercfg /requests` entry-for-entry |
| Wake timers | `WakeTimerList = 50` | ❌ `STATUS_ACCESS_DENIED` | ✅ found powershell sample timer | Matches `powercfg /waketimers` |
| Last wake source | `SystemWakeSource = 35` | ✅ available (`Count = 0` here) | ✅ | No wake history on test machine |
| Last wake time | `LastWakeTime = 14` | ✅ available | ✅ | Consistent with `powercfg /lastwake` |
| Wake-armed devices | `powercfg /devicequery wake_armed` | ✅ no admin required | ✅ | Examples: HID keyboard/mouse, Realtek NIC, USB4 root router |

### Active requests vs descriptors

With elevation, `GetPowerRequestList` returned 20 entries while `powercfg /requests` showed 2 active requests. The extra 18 had `PowerRequestCount == 0` (registered descriptors from drivers/services). **UI rule: display only entries whose summed `PowerRequestCount > 0`**; this makes our output match `powercfg`.

Verified:
- Driver/kernel entries have no process name; show the device/reason resource honestly, e.g. `mmres.dll #900`.
- Process entries provide `PID + image path + reason`; the `s06` sample reason was preserved exactly.

## 2. Struct/API pitfalls

```rust
const LAST_WAKE_TIME: u32 = 14;         // out: ULONGLONG interrupt time (100 ns)
const SYSTEM_WAKE_SOURCE: u32 = 35;     // out: PO_WAKE_SOURCE_INFO
const GET_POWER_REQUEST_LIST: u32 = 45; // out: POWER_REQUEST_LIST
const WAKE_TIMER_LIST: u32 = 50;        // out: WAKE_TIMER_INFO[] (OffsetToNext chain)
```

- `DIAGNOSTIC_BUFFER` is a 40-byte fixed header: `Size | CallerType | OffsetA | IdOrLow | TagOrHigh | ReasonOffset`.
  - **`Size` includes trailing variable-length strings**, so values observed were 100/124/180/252/308/412/452, not 40. Validate with `Size >= 40 && diag_off + Size <= buf_len`; checking `== 40` rejects valid entries.
  - `CallerType`: 0 = kernel/driver, 1 = process, 2 = shared service process.
  - For caller 1/2: `OffsetA` points to image path, `IdOrLow` is PID. For caller 0: `OffsetA` is device description, `IdOrLow | TagOrHigh<<32` is device instance path offset.
  - All offsets are relative to the diagnostic block.
  - `ReasonOffset` → `COUNTED_REASON_CONTEXT_RELATIVE`: if flags bit 0 set, simple string offset relative to the struct; otherwise resource file offset + resource ID + substitution strings.
- An all-zero `WakeTimerList` entry can appear when there are no timers (observed empty table returns one zeroed entry); filter it.
- `powercfg` text parsing is used as a cross-check/fallback. On Win11 `GetPowerRequestList` returned 20 raw entries; filtering non-zero counts yields exactly the same entries as `powercfg`.
- Win10 19044: classes 45/50 also required admin and succeeded; 7 descriptors all had count 0 and filtered to empty, matching `powercfg /requests` “none”. Struct layout matched across versions.

## 3. UI rules

- Show last wake source/time and wake-armed devices without admin; mark request list/timers as “requires administrator” when denied.
- Only render entries with positive active counts.
- Never claim per-process power consumption; no public API gives live per-process mWh.
- `[DRIVER]` entries have no process name; display that honestly.

## 4. Remaining

- [ ] Wake timer `DueTime` semantic confirmation with `probe-timers2.ps1` (needs elevated run).
- [ ] Non-empty wake history sample (`SystemWakeSource` / `LastWakeTime` non-zero) on a machine that actually slept/woke.
- [ ] `[DRIVER]` power entries real sample; current local machines show none.
- [ ] If an undocumented class returns `STATUS_NOT_IMPLEMENTED`, fallback to parsing `powercfg` text only (parser not yet implemented).

## 5. Reproduction

```bash
bash spikes/samples/run-spike-b.sh
powershell -File spikes/samples/run-elevated-spike.ps1
whothehell.exe --power
```
