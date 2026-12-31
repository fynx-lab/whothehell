# Competitive Landscape and User Pain Points (December 2026)

> Evidence level: **verified** = public docs/issues/measurements; **strong inference** = multiple independent signals; **to verify** = single lead.
> This document only records what others have built and what users complain about; decisions live in `../plan.md`.

## 1. Executive summary

1. **File-lock finding is crowded.** PowerToys File Locksmith, Sysinternals Handle/Process Explorer, LockHunter, Resource Monitor, plus newer tools such as `wholock` (C++ single exe, MIT, three-channel locking + CLI/JSON + context menu) and cross-platform `OFLH` already cover this space. A single-purpose file-lock clone has no first-mover advantage; differentiation must come from experience and breadth.
2. **Task managers are even more crowded.** System Informer (Process Hacker successor) has huge depth; 2026 also brought Seismo (MIT, Windows, history, 140 ms launch, ~15 MB, non-admin) and Procyon (cross-platform per-process GPU/power). Building “a better Task Manager” is head-on collision and should be avoided.
3. **Power/sleep/wake, dGPU activity, and audio attribution are mostly empty.** Users still rely on `powercfg /requests|/lastwake|/waketimers` and manual command-line troubleshooting. Chinese technical posts about unexplained dGPU activity and fans show a real pain point with no visual tool.
4. **PowerToys File Locksmith's open issues are our differentiation checklist:** does not detect locked folders (#32962), does not report services holding files (#32965), misses some locks (#21896/#41515), no CLI (#22315). These are long-standing public issues.
5. **The biggest distribution risk is AV false positives.** Sysinternals `handle.exe` and Process Explorer are still flagged by some engines as HackTool/Trojan. Defender offers no developer whitelist; Microsoft recommends consistent code signing so researchers can identify the publisher.

## 2. Competitive map

### 2.1 File/folder holders

| Competitor | Form | Verified facts | Gaps |
|---|---|---|---|
| PowerToys File Locksmith | Microsoft PowerToys module, context-menu entry | Recursively scans folders; “processes run by other users may be inaccessible”; admin needed for everything; issues #32962 folders, #32965 services, #21896 missed locks, #41515 does not work, #22315 no CLI | Requires full PowerToys install; no standalone CLI; folder/service gaps; no explanation of access mode or removable-action report |
| Sysinternals Handle / Process Explorer | CLI + standalone GUI | Handle requires admin; `-c` closes handles but Microsoft warns it can destabilize apps/system; Process Explorer Find Handle or DLL is the reference solution | Multiple executables, dated UX, not “drop file, get conclusion in 3 seconds”; hostile to normal users |
| LockHunter | Third-party free GUI | Shows locking processes, unlock/delete/rename, kill process | Dated UI, mostly English, low Chinese community presence |
| wholock (2026-11) | C++23, CMake, single exe (/MT), MIT | RM + handle table + child-process deep scan; handle details/release/delete; file-ID normalization; `--json`; HKCU context menu; 25 s budget with explicit truncation | Only file locks; no USB-volume view; no ports/power/audio; release size and UX unknown; brand not established |
| OFLH | Cross-platform desktop/terminal, open source | Unified file/folder/port/drive lookup, `port:3000` syntax, parent-process view | Cross-platform design limits native Windows depth (services, access masks, permissions) |
| Windows Resource Monitor | Built-in | CPU “Associated Handles” search; network listening ports | Users must know where to look; slow search; no one-click remediation |

**Conclusion:** file locks are the entry ticket and trust builder, not the sole differentiator. The explanation (read vs write, why delete fails) and the multi-scenario workflow matter more.

### 2.2 USB / removable drive ejection

- No modern dedicated tool found for 2025–2026; users are still told to close Explorer, restart, use a cleaner/locker, or dig through Resource Monitor.
- Platform facts: since Windows 10 1809 removable drives default to “Quick removal” (no safe-eject requirement in most cases); “device is in use” comes from open handles or unflushed cache.
- Frequent culprits: `explorer.exe` (thumbnails/previews/properties), AV real-time scan, sync clients, terminals/editors using the drive as working directory, media players.
- **Product opportunity:** explain who is using the volume, show removal policy, and provide an explicit safe-eject action. Never advise killing `explorer.exe`.

### 2.3 Ports

- Standard path: `GetExtendedTcpTable` / `GetExtendedUdpTable` with `OWNER_PID_ALL`, IPv4 and IPv6.
- Competitors: TCPView, Resource Monitor, netstat, OFLH.
- **Differentiator:** when no process owns the port, diagnose Windows excluded/reserved ranges (Hyper-V/WSL/WinNAT) via `netsh int ipv4 show excludedportrange protocol=tcp` equivalent. This explains “nothing is running but bind fails with WSAEACCES” — no mainstream GUI does this.

### 2.4 Sleep/wake/power requests

- Existing output is `powercfg /requests|/lastwake|/waketimers`, all text-based; `/requests` requires admin.
- Community reverse engineering documents `NtPowerInformation(GetPowerRequestList)` and `POWER_REQUEST_TYPE`: DISPLAY, SYSTEM, AWAYMODE, EXECUTION, PERFBOOST, ACTIVELOCKSCREEN; each request has a reason string.
- Wake source is `SystemWakeSource=35`; last wake is `LastWakeTime=14`; wake timers are `WakeTimerList=50`; `powercfg /devicequery wake_armed` lists armed wake devices.
- Do not fabricate per-process energy usage; only E3/SRUM estimates exist and are historical. Show `[DRIVER]` requests honestly without inventing a process name.

### 2.5 Audio

- Nothing in the mainstream “culprit locator” space combines sound attribution with file/USB/port diagnostics.
- WASAPI session APIs are documented and non-admin. Key caveats verified locally: `GetPeakValue` is pre-mute and does not drop to zero when muted; PID 0 system sounds can be active and cannot be attributed; per-session identity comes from `GetSessionInstanceIdentifier`.
- Capture endpoints can additionally show microphone users.

### 2.6 GPU

- NVML is NVIDIA-only and not a portable solution. PDH `\GPU Engine(*)\Utilization Percentage` gives PID + LUID + engine type without admin; DXGI maps LUID to adapter name.
- GPU activity is useful for “why is the laptop fan spinning / dGPU active” but wording must stay factual: “GPU has activity”, not “GPU was woken”.
- `Running Time` and `GPU Process Memory(*)\Dedicated Usage` add sustained activity and VRAM-holder detail.

### 2.7 Other candidates

- Camera/microphone history: `CapabilityAccessManager\ConsentStore` registry (last-used timestamps; `Stop==0` means in use); risk is wording (“last used” vs “spying”).
- Shutdown blockers: `ShutdownBlockReasonQuery` across top-level windows; only apps that registered a reason can be named; never send `WM_QUERYENDSESSION` for probing.
- Disk/network counters: `GetProcessIoCounters` cheap; ETW Kernel-File/Network is heavy and admin; SRUM is historical.
- Memory accounting: explain commit/kernel pools/shared/compressed memory; never offer “free memory” button.

## 3. Pain-point evidence

- V2EX threads asking how to release locked folders show users recommending closing Explorer, reboot, cleaner apps, or manually searching Resource Monitor — evidence that no clear, trustworthy tool is widely known.
- PowerToys File Locksmith issues show gaps in folder/service detection and CLI automation.
- Public AV detections of Sysinternals tools show that trust/signing is as important as features.

## 4. Takeaways for Whothehell

1. Do not compete as a generic handle viewer or task manager.
2. Combine file holders + USB ejection + ports + power + audio + GPU into a fast, plain-language diagnostic flow.
3. Invest in explanations, incomplete-result honesty, safe-eject UX, and report export.
4. Treat Defender/VirusTotal false positives and signing as first-class release blockers.
