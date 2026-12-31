# Spike A — Handle Deep Scan Validation

> Status: **partially passed / largely complete**: Win11 non-admin + elevated and Win10 19044 baselines done; Restart Manager channel restored in production; four-worker parallel scan ~2.2–2.5 s; 5 real-user samples still open. Defender full-disk scan is not a gate.
> Date: 2026-12-26 (initial), updated through 2026-12-30. Machine: `ZI-MSI`, Windows 11 10.0.26300.10251 (x64).
> Tool: `spikes/spike0` / production `crates/core/src/handles.rs`.

## 1. Key facts

| Question | Result |
|---|---|
| `NtQuerySystemInformation(SystemExtendedHandleInformation=64)` | Works; 280k–320k total handles; buffer grows from 4 MB to 11–24 MB on mismatch |
| Object type index | 73 types; `File` = **42 on Win11**, **37 on Win10 19044**; resolve at runtime |
| Identity matching | Volume serial + file ID (`FileIdInfo`; legacy `GetFileInformationByHandle` fallback for exFAT errors 87/50/1); never path strings |
| Blocking handles | Both `NtQueryObject(ObjectName)` and `GetFileInformationByHandleEx(FileIdInfo)` can block forever; run in disposable probe threads with 50 ms timeout, `TerminateThread`, rebuild worker |
| Circuit breaker | 3 timeouts per PID (raised from 1 after CI found a real false negative); Git runner had two timed-out handles before the real holder |
| Production isolation | Deep scan in child process with progress, cancel and 15 s hard timeout |
| Restart Manager | Fast official channel (~0.3–0.5 s); running exe/DLL and read-only/write opens; directories return rc=5; merged with deep scan and source-tagged |
| Non-admin coverage | ~6,300 inaccessible handles; elevated ~2,350; always report partial results honestly |
| Scan time | Serial 6.6–7.1 s → 4 PID-partitioned workers **2.2–2.5 s** non-admin |

## 2. Samples

| Sample | What it does |
|---|---|
| `s01-write-lock.ps1` | `FileShare.None` write lock |
| `s02-readonly-open.ps1` | read-only handle with read/write sharing |
| `s03-dir-lock.ps1` | child process working directory = target directory |
| `s04-wsl-hold.sh` | file held from WSL; holder appears as `dllhost.exe` COM surrogate |
| `s05-sync-pipe.ps1` | synchronous named pipe that can block object queries |
| `s08-mmap.ps1` | true pure Section mapping (Win32 CreateFileMapping then close file handle) |

## 3. Channel comparison

| Scenario | Restart Manager (A) | Handle deep scan (B) |
|---|---|---|
| S1 write lock | ✅ hit (95–380 ms depending machine/path) | ✅ `0x12019f` |
| S2 read-only open | ✅ also hit (55–386 ms) | ✅ `0x120089` |
| S3 directory CWD | ❌ rc=5 | ✅ child CWD handle `0x100020` |
| S4 WSL hold | ✅ reports `dllhost.exe` | ✅ same |
| Running exe | ✅ **needed**: reports process | ❌ misses (no File handle) |
| Directory/file holders production | source `rm` / `handle` / `both` | |

WSL holding files: Windows sees `dllhost.exe` (COM surrogate), not `wslhost.exe`/`vmmem`; UI copy must explain this proxy so users do not blindly kill an unrelated-looking process.

## 4. Pitfalls (must keep in production)

1. `FileIdInfo` itself can block; never call it outside the timed probe worker.
2. Do not filter candidates by `GrantedAccess` mask: `0x12019F` and `0x120089` are both blocking masks and real holder masks (filtering caused misses).
3. Per-PID circuit breaker is required: one process (e.g. TortoiseGit cache) can contribute hundreds of blocking handles.
4. PowerShell 5.1 scripts must be UTF-8 with BOM.
5. `NtQueryObject(ObjectTypesInformation)` entry stride = `104 + align8(TypeName.MaximumLength)`; starting offset 8; verified by cross-checking type indices.
6. `MpCmdRun -Scan -ScanType 3 -File <exe> -DisableRemediation` works as non-admin custom scan; 2026-12-30 release exe custom scan found no threats. Full-disk scan is not a release gate.
7. Test fixtures must clean child processes (e.g. `s03-dir-lock.ps1` starts a child; killing only the parent leaves a ghost holder).
8. Pure Section mapping: real sample produced 0 hits in deep scan (only File type scanned); file deletion still worked locally while mapped, so priority is low. Running EXEs/DLLs remain covered by Restart Manager.

## 5. Production evolution (2026-12-30)

- **Restart Manager restored**: production had only the deep scan and missed running executables. Added dynamic `rstrtmgr.dll` calls; `find_holders_progress` runs RM first and merges by PID. `HolderSource` distinguishes `Handle`, `RestartManager`, `Both`.
- GUI partial result: `ScanEvent::Partial` displays RM hits around 0.4 s while the deep scan is still running; a later completion overwrites with merged results. If the deep scan is cancelled/times out, the RM partial hits are preserved.
- Wire protocol: HOLDER source column + `RMCHECK` metadata; `OPENFAIL` parsing bug fixed so examples of inaccessible processes reach GUI/CLI.
- Parallel scan: `scan_bucket()` partitions candidate File handles by PID into 4 workers; same-PID handles stay in one worker, preserving the 3-timeout breaker. Main thread reports progress every 30 ms; worker panic is caught and reported as an incomplete result.

### Performance evidence

| Scenario | Serial | 4-worker parallel |
|---|---:|---:|
| `--scan README.md` | ~6.6–7.1 s | 2150 / 2209 / 2498 ms |
| `--usb-scan D:` | ~6.6–7.0 s | 2135 ms (212 holders) |
| S1 write-lock sample | ~6.9 s | 2262 ms (`both`, handle `0x960`, access `0x12019f`) |
| Running copy of `whothehell.exe` | ~7.1 s | 2496 ms (`source=rm`) |

Typical stats stay comparable: ~30k candidate handles, ~6.4k inaccessible, ~100 timeouts, 3 circuit-broken PIDs / ~398 skipped handles. The 3 s hard target is met locally.

### Same-name history note

Earlier docs used the project name Whodunit; the current product/repo name is Whothehell. Legacy report numbers remain valid for the same codebase before the rename.

## 6. Remaining

- [ ] Five real-user samples (≥90% hit rate).
- [ ] More holder shapes: delete-pending, network-share handles; pure Section mapping known limitation.
- [ ] Expose the list of circuit-broken PIDs in a more actionable UI hint (counts and sample are shown; full list is truncated).
- [ ] Revalidate new parallel scanner and RM merge on Win10.

## 7. Reproduction

```powershell
whothehell.exe --scan "D:\path\to\target"
whothehell.exe --scan "D:\lock" --cancel-ms 300
whothehell.exe --usb-scan D:
whothehell.exe --diagnose-pid-file <pid> "D:\path\to\file"
```
