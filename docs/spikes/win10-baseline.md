# Windows 10 19044 Baseline (v2, static CRT) — Passed

> Date: 2026-12-27. Target: `WIN10-TINY-ROOM`, Windows 10 IoT Enterprise LTSC 2021 (21H2, build 19044.3031, AMD64), elevated, Defender real-time protection enabled, `C:\Windows\System32\vcruntime140.dll` absent.
> Report: `win10-19044-baseline-v2.txt`; kit: `spikes/win10-kit/` v2 (static CRT).
> Comparison baseline: Windows 11 26300.10251 (`ZI-MSI`, RTX 5080 Laptop + Intel iGPU; non-admin and elevated runs).

## 1. Summary

- Win10 19044 passed the Phase 0 handle-scan and power spikes; behavior matched Win11.
- **Cross-version fact:** the `File` type index is **37 on Win10** and **42 on Win11** — it must be resolved at runtime, never hard-coded.
- **v1→v2 lesson:** the v1 report had empty output from our own executables because the dynamic CRT (`VCRUNTIME140.dll`) was missing on the clean machine. Switching to `+crt-static` made all 11 executable calls return `[exit=0]`. Single-exe zero-runtime-dependency is a hard build requirement, enforced by CI `dumpbin`.

## 2. Win10 19044 vs Win11 26300 comparison

### 2.1 Handle scan

| Item | Win10 19044 (elevated) | Win11 26300 (elevated / non-admin) |
|---|---|---|
| Total system handles | 39,033 | ~280,000–320,000 |
| Type map entries / `File` index | 67 / **37** | 73 / **42** |
| Candidate File handles (`find`) | 1,798–1,802 | ~22,100 |
| Inaccessible / duplicate failed | 444 / 0 | 2,235 (elevated), ~6,000 (non-admin) / 1–19 |
| Blocked probe timeouts | 1 (`powershell.exe`, `0x120189`) | 56–57 (non-admin), 70 (elevated) |
| Circuit-breaker skipped | 1 PID / 1 handle | 61–70 PIDs / ~1,100–1,350 handles |
| `find` duration | 371–429 ms | 3.8–4.7 s (serial spike); 2.2–2.5 s with parallel production scanner |

Restart Manager vs handle scan reproduced on Win10: S1 write lock matched by both (~95 ms RM; 429 ms B); S2 read-only matched by both (~55 ms RM; 371 ms B); S3 directory CWD returned RM rc=5 (12.6 ms) and was found by B (`0x100020`, 371 ms).

### 2.2 Power (elevated)

| Info class | Win10 19044 | Win11 26300 | Consistent? |
|---|---|---|---|
| `LastWakeTime`(14) | `0` | `0` | ✅ |
| `SystemWakeSource`(35) | Count 0 | Count 0 | ✅ |
| `GetPowerRequestList`(45) | success, 7 descriptors | success, 20 raw entries (2 active) | ✅ layout consistent |
| `WakeTimerList`(50) | success, 0 timers | success, 1 sample timer | ✅ |
| `powercfg /requests` | all none | SYSTEM: powershell; EXECUTION: ChatGPT | — |

All 7 Win10 entries had `PowerRequestCount == 0` (Power Manager, HD Audio `mmres.dll #900`, `\FileSystem\srvnet` etc.), so the UI filter correctly shows none, matching `powercfg /requests`.

### 2.3 Audio

Win10 enumerated 2 render endpoints (1 active speakers, 1 unplugged headphones), 2 capture endpoints and 1 inactive system-sound session. Win11 has 22 render endpoints. Enumeration works on both.

### 2.4 Other machine facts

- `powercfg /lastwake = 0`, no active wake timers, no wake-armed devices on the clean VM.
- Even elevated, 444 handles belonging to protected processes remained inaccessible — elevation is not “complete coverage”.

## 3. Fix record (v1 empty report → v2 pass)

- v1: 4 self-built executables produced no output on Win10; missing `VCRUNTIME140.dll` caused load-time silence.
- Fix: `.cargo/config.toml` sets `+crt-static`; `dumpbin /dependents` confirms only inbox DLLs remain. Kit v2 prints `[exit=N]`, checks `vcruntime140.dll` presence and lists binaries.

## 4. Exit status

| Item | Status |
|---|---|
| Spike A channel A/B comparison | ✅ Win10 + Win11 |
| Blocking handle non-hang | ✅ Win11; Win10 had one blocked probe and circuit-broke correctly |
| Spike B 45/50 availability | ✅ admin required on both, succeeded; 14/35 non-admin on Win11 |
| Audio enumeration on both baselines | ✅ |
| Win10 19044 baseline | ✅ |
| Still missing | five real-user samples; pure Section mapping, delete-pending, network shares; newer GPU/USB/audio features need Win10 recheck. Defender full-disk scan is not a release gate; custom scan of the release exe is clean. |

## 5. Build rule

**Release builds must use `+crt-static`.** CI enforces `dumpbin /dependents` rejection of `VCRUNTIME140*.dll` and `api-ms-win-crt-*.dll`.

## 6. Reproduction

```powershell
# On Win10, after extracting the baseline kit:
powershell -NoProfile -ExecutionPolicy Bypass -File .\run-baseline.ps1
```
