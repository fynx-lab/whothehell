# Win32 Feasibility Notes

Each feature area lists APIs, elevation needs, pitfalls, and acceptance checks. Implementation status: all P0 modules plus M5/M6 are implemented as prototypes; some edge cases remain open.

## F1 File/folder holders — P0

- Deep scan path: `NtQuerySystemInformation(SystemExtendedHandleInformation=64)` → filter `ObjectTypeIndex == File` (index resolved at runtime: Win11=42, Win10 19044=37) → `DuplicateHandle` → `NtQueryObject(ObjectNameInformation)` / `GetFileInformationByHandleEx(FileIdInfo)` for identity.
- File identity: `GetFileInformationByHandleEx(FileIdInfo)` returns volume serial + 128-bit file ID; `GetFileInformationByHandle` is a legacy fallback when the extended call returns error 87/50/1 (exFAT validates this path). Compare identity, never path strings (8.3 names, hardlinks, volume GUIDs).
- **Critical pitfall:** both `GetFileInformationByHandleEx(FileIdInfo)` and `NtQueryObject(ObjectName)` can block forever on certain handles (sync pipes, some redirected handles). Run probes in disposable worker threads, `recv_timeout(50 ms)`, terminate and recreate on timeout, and circuit-break per PID after repeated timeouts (current threshold 3).
- **Do not filter candidates by access mask:** `0x12019F`/`0x120089` are both common blocking-handle masks and real file-holder masks; filtering causes false negatives.
- Restart Manager: `RmStartSession` / `RmRegisterResources` / `RmGetList` / `RmEndSession` (dynamic load `rstrtmgr.dll`). Fast (~0.3–0.5 s), reports running exes/modules and write locks; directories return rc=5. Merge with deep scan and mark source.
- Production path: deep scan runs in a child process with progress, cancel, and 15 s hard timeout. Four worker threads scan handles partitioned by PID in ~2.2–2.5 s locally.
- Inaccessible processes: non-admin sees ~6,300 unreadable handles; elevated ~2,350. Report counts and example PIDs honestly.
- Acceptance: write lock, read-only open, directory CWD, WSL hold, pure Section mapping (known gap), running exe (Restart Manager), release-after-close.

## F2 USB / removable drives — P0

- Volume discovery: `GetDriveTypeW` + `QueryDosDeviceW` + `GetVolumeInformationW`; `CreateFileW("\\\\.\\F:", 0, share, ...)` + `IOCTL_STORAGE_QUERY_PROPERTY(StorageDeviceProperty)` → `STORAGE_DEVICE_DESCRIPTOR.BusType` (7 = USB). USB HDDs may report `DRIVE_FIXED`, so include BusType USB in candidates.
- Volume scan: reuse handle deep scan matching `FileIdentity` serial against volume serial. Group results as file handles / directory handles / Restart Manager entries; classify directories with `FILE_ATTRIBUTE_DIRECTORY`.
- Safe eject: `IOCTL_STORAGE_GET_DEVICE_NUMBER` on `\\.\F:` → physical disk number → enumerate `GUID_DEVINTERFACE_DISK` with SetupAPI, match `STORAGE_DEVICE_NUMBER.DeviceNumber`, obtain disk devnode, take parent with `CM_Get_Parent` (USB device), call `CM_Request_Device_EjectW` on the parent; read `DEVPKEY_Device_RemovalPolicy` (1 no-surprise/no-removal, 2 orderly, 3 surprise/quick-removal). Never auto-eject; require explicit user action/confirmation. Refuse internal fixed disks.
- Validated: Ventoy F: exFAT + G: FAT, BusType 7; exFAT legacy FileId fallback; S1 write lock and S2 read-only file/volume detection; grouping; GUI safe eject success; S1 write-lock eject veto; D: fixed disk refusal. Directory handles held by `explorer.exe`/`arke.exe` did not prevent ejection.
- Not done: forced dismount (`FSCTL_LOCK_VOLUME`/`FSCTL_DISMOUNT_VOLUME`), policy=2 hardware sample, fixed-USB external SSD validation.

## F3 Ports — P0

- `GetExtendedTcpTable` / `GetExtendedUdpTable` with `OWNER_PID_ALL`, both IPv4 and IPv6. `QueryFullProcessImageName` for process names; command line requires admin and is not implemented yet.
- PID 4 can only be described as System/kernel/HTTP.sys unless module attribution is added.
- Differentiator: when no process owns the port, query excluded/reserved ranges (`GetExcludedPortRange` or netsh equivalent / HNS state) and explain Hyper-V/WSL/WinNAT reservations.
- Acceptance: listening sample detected; reserved range gives explanation instead of false empty result.

## F4 Sleep/wake — P0

- `NtPowerInformation` classes: `PowerRequestList`, `SystemWakeSource` (35), `LastWakeTime` (14), `WakeTimerList` (50).
- Verified: `GetPowerRequestList` and `WakeTimerList` return `STATUS_ACCESS_DENIED` without admin; wake source/last wake and `powercfg /devicequery wake_armed` work as normal user. UI must label admin-only data honestly.
- Display only entries with `PowerRequestCount > 0` (matches `powercfg`); show request kinds and reason string. `[DRIVER]` entries have no process.
- `powercfg` text parsing is a fallback/cross-check; undocumented API differences between Win10/Win11 must be validated on both baselines.
- Acceptance: `powercfg /requests|/lastwake|/waketimers` match; sample `PowerCreateRequest` program appears; `WakeTimerList` `DueTime` semantics need a second confirmation.

## F5 Audio sessions — P1 / V0.1 highlight

- `IMMDeviceEnumerator::EnumAudioEndpoints` (all active render/capture endpoints), `Activate(IAudioSessionManager2)`, `GetSessionEnumerator`, `IAudioSessionControl2::GetProcessId`, `IAudioSessionControl::GetState`, `ISimpleAudioVolume::GetMute/SetMute`, `IAudioMeterInformation::GetPeakValue`.
- Verified non-admin; all endpoints must be enumerated (default endpoint misses HDMI/Bluetooth/virtual devices).
- `GetPeakValue` is pre-mute; after mute it remains unchanged. UI must force VU to zero when `GetMute` is true.
- PID 0 sessions can be active with peak but cannot be attributed to a process.
- `GetSessionInstanceIdentifier` is the dedupe key (one process can have multiple sessions).
- Startup probe runs only render endpoints/sessions (~6–11 ms); capture enumeration runs on a background thread (~2 ms) after first frame.
- Per-session mute uses `ISimpleAudioVolume::SetMute`; no system volume changes.
- Acceptance: multi-output endpoints, mic capture active while recording, mute state verified via `GetMute`, VU visually zero when muted.

## F6 GPU — P1

- PDH `\GPU Engine(*)\Utilization Percentage`; instance name `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>_eng_<e>_engtype_<type>` gives PID, LUID, engine type without admin.
- Map LUID to adapter via DXGI `IDXGIFactory1::EnumAdapters1` + `GetDesc1`.
- `\GPU Engine(*)\Running Time` is cumulative 100 ns units; take differences between samples to compute active milliseconds. Filter values near 64-bit overflow and deltas larger than wall-clock interval × 2 (observed garbage `1.8446744e19` and impossible jumps).
- `\GPU Process Memory(*)\Dedicated Usage` gives per-process dedicated VRAM; include memory-only processes ≥32 MiB. Windows 11 local test found an idle ComfyUI Python process holding ~11.6 GB VRAM with zero engine activity.
- Wording: “activity on dGPU”, never “dGPU was woken”. Sample in background thread; never block UI.
- Acceptance: browser-only workload does not show dGPU activity; 3D app attributed to PID/adapter; VRAM and active ms plausible; Win10 validation still open.

## F7 Camera/microphone history — P1 optional

- `HKCU/HKLM\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{microphone,webcam}`; `NonPackaged\<path with backslashes replaced by #>`; `LastUsedTimeStart/Stop` FILETIME; `Stop == 0` means in use.
- Registry stores only the last use; must say “last used”, not “currently spying”.
- Capture audio sessions can supplement live microphone usage.

## F8 Shutdown blockers — P2

`ShutdownBlockReasonQuery(hwnd)` across `EnumWindows` reads reason strings registered by apps; programs that only veto without registering a reason cannot be named. Never send `WM_QUERYENDSESSION` just to probe.

## F9 Disk/network/energy — P2

- `GetProcessIoCounters` is free and cheap; ETW `Microsoft-Windows-Kernel-File` requires admin.
- ETW `Kernel-Network` requires admin; `GetPerTcpConnectionEStats` may provide per-connection bytes without admin (needs validation).
- SRUM/E3 energy data is historical and admin-only.

## F10 Memory accounting — P2

`GetPerformanceInfo`, `GlobalMemoryStatusEx`, `GetProcessMemoryInfo`, `NtQuerySystemInformation(SystemMemoryListInformation)` explain commit/kernel pools/shared/compressed memory. Never offer “free memory”.

## F11 Deferred/never

- Serial COM owners: fall back to F1 handle scan for `\Device\Serial*`.
- Screen recording attribution: no official live API; registry + overlay heuristics are unreliable and conflict with zero-background rule.
- Keylogger detection, clipboard listener enumeration, global hotkey enumeration, kernel handle breaking: unreliable or requires drivers/injection; do not build.

## References

- PowerToys `NtdllExtensions.cpp`, go-handle `queryobject.go`, StackOverflow discussions on `NtQueryObject` hangs.
- Restart Manager docs and StackOverflow reports of rc=5 on directories.
- phnt `ntpoapi.h` for `NtPowerInformation` classes; diversenok/Powercfg for request types.
- Microsoft audio session samples, CapabilityAccessManager DFIR notes, `ShutdownBlockReasonQuery` documentation.
