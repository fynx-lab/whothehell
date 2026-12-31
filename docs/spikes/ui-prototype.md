# CPUI Prototype and Validation Log

> Status: working prototype on Windows 11 26300; single `whothehell.exe` (~5 MiB) with GUI + CLI. Local performance: first-frame probe ~6–11 ms, window visible ~0.2–0.3 s in the `Start-Process` measurement, working set ~38–45 MB depending on GPU sampling phase.
> UI language is currently Chinese; English UI/i18n, theme and DPI verification are still pending decisions. Product/repo name is Whothehell (formerly Whodunit in older entries).

## 1. Current UI

The app uses a compact **tabbed layout** built with CPUI 0.4.3: a fixed header and eight tabs — **Overview, Sound, Files, Ports, USB, Power, GPU, Startup probe**. The Overview shows only key status at a glance; detailed tables and diagnostics live in their own tabs, which scroll independently.

### Overview tab

- One compact overview card (“At a glance”) with four status rows: **Sound** (top active session + peak, quick mute/unmute when attributable, Details), **Sleep/Wake** (active request count and top requesters or requires-administrator), **Removable drives** (detected partitions and removal policy or none detected), **GPU activity** (top active process and percentage, or memory-only holder).
- Quick-jump buttons: file/folder locked, port owner, USB won't eject.
- Muted note: first-frame probe is cheap; detailed timings are on the Startup probe tab.
- **Sound activity chart**: a live line/area chart under the summary card plots up to 90 samples of render peak level (about 63 s at the ~0.7 s refresh interval, slow decay 0.82 between samples, muted sessions excluded) with 0.0/0.5/1.0 grid lines, gradient fill and a current-point marker. Header shows current value, session peak and approximate duration.
- **GPU Top 5 chart**: a horizontal bar chart under the sound chart; when engine activity exists it shows top 5 processes by max utilization with a rounded relative scale (10–100%); when there is no engine activity it switches to top 5 dedicated-VRAM holders by relative VRAM. Values are shown right-aligned; labels are truncated with an ellipsis when needed.
- Screenshots (current UI language is Chinese): docs/spikes/img/ui-overview.png, ui-tab-sound.png, ui-tab-gpu.png.

### Detail tabs

1. **Sound**: sessions across all active render endpoints with process/PID/state/endpoint, smoothed peak bar, exact peak or “Muted” when `GetMute` is true, mute/unmute button; below it a capture/microphone section (background-probed) and timing note.
2. **Files**: path input + Analyze button, drag-and-drop, progress with elapsed time and cancel, holder table, admin rescan button, statistical warnings (inaccessible processes, timeouts/circuit breaker), Restart Manager note. Volume scans group file handles / directory handles / Restart Manager entries and show Explorer-specific advice.
3. **Ports**: port input, matching TCP/UDP IPv4/IPv6 entries, or reserved/excluded range explanation when no process owns it.
4. **USB**: drive list (removable or USB-bus volumes), refresh button, volume label/filesystem/serial/BusType/device path, removal policy, Find holders and Safe eject (with confirm step), volume-scan instructions.
5. **Power**: wake time/source, armed wake devices, power request/timer data; admin-only fields labeled honestly with Requires administrator.
6. **GPU**: DXGI adapters with VRAM/LUID/discrete or integrated, then active processes: adapter, PID, process, engine percentages, dedicated VRAM and Running Time active ms; memory-only holders are listed with “no engine activity”.
7. **Startup probe**: render endpoint and render-session timings + background capture timing.
8. **Fixed header**: product name, first-frame probe badge, budget warning if over 300 ms, non-admin badge, tagline, last action/error text.

Tab content scrolls inside `ui.scroll().w_fill().h_fill()`; forgetting `.w_fill().h_fill()` on `ui.scroll()` collapsed the page to blank in early testing. CPUI’s built-in `ui.tabs(...).line()` handles keyboard and mouse tab switching.

## 2. Startup probe (Q5)

- `probe::quick_check()` runs synchronously before the first frame: active render endpoints + render sessions only.
- `probe::capture_check()` runs in an independent background thread immediately after first frame; result updates the capture section.
- Background refresh threads wake the UI with `Waker` about every 700 ms.
- **2026-12-30 optimization**: process attribution for audio changed from full Toolhelp process snapshot to per-PID `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`, with lazy Toolhelp fallback only if a PID cannot be queried. First-frame probe dropped from ~71–78 ms (render + capture + Toolhelp) to ~6–11 ms; background capture ~2 ms.
- CLI `whothehell.exe --probe` prints first-frame probe timings, endpoint/session counts, and background capture timings for regression.
- `muted_session_vu_is_forced_to_zero` unit test covers the mute-VU rule.

## 3. M1 deep scan and Restart Manager

- Deep scan runs in `whothehell.exe --scan-worker <target>` with progress, cancel, and a **15 s hard timeout**; stdout line protocol transfers report data.
- **Parallel scan (2026-12-30)**: `scan_into()` partitions File candidate handles by PID into four workers; same PID stays in one worker, preserving the 3-timeout circuit breaker. Main thread reports progress every 30 ms. Worker panic is caught and reported as “incomplete result”.
- Timing: serial 6.6–7.1 s → parallel **2.15–2.50 s** non-admin (`README.md`, D: volume, S1 lock, running exe); volume scan D: ~2.13 s; S1 lock ~2.26 s.
- **Restart Manager fast pass**: background thread runs `find_holders_restart_manager()` first; when hits exist it sends `ScanEvent::Partial` around 0.4 s, so the GUI displays running-exe/module results before the deep scan finishes. Final deep result overwrites/merges. If deep scan is cancelled/timed out, previously displayed RM hits are preserved (unit test `cancelled_deep_scan_keeps_restart_manager_partial`).
- Running executable validation: a copied running `whothehell.exe` is found by Restart Manager (`source=rm`) whereas old deep-scan-only build returned 0 holders.
- Wire protocol preserves `HolderSource` (`handle`/`rm`/`both`), `is_dir`, `OPENFAIL`, `RMCHECK`; backwards compatible with old wire text.
- Holder grouping for volume scans (file/dir/RM) is tested by `volume_results_are_grouped_by_file_dir_and_rm`.
- Drag-and-drop currently scans the first dropped path; multiple dropped paths are listed but not queued.
- Known first-scan behavior: 4-worker progress total is candidate File handles (~30k), not total system handles (~365k).

## 4. M3 ports

- `GetExtendedTcpTable` / `GetExtendedUdpTable` with `OWNER_PID_ALL`, IPv4 and IPv6, TCP states, process names from Toolhelp; UI and `--ports N` / `--listening` share core.
- Reserved/excluded ranges are queried; when a port has no owner but is inside an excluded range, UI explains Hyper-V/WSL/WinNAT reservation instead of claiming nobody uses it.
- Process path/command-line attribution is not implemented yet (requires admin for some fields).

## 5. M2 USB

- Drive list: `GetDriveTypeW`, `QueryDosDeviceW`, `GetVolumeInformationW`, `IOCTL_STORAGE_QUERY_PROPERTY` BusType; candidates are removable or USB-bus (covers USB hard disks reported as FIXED).
- Volume scan uses volume serial and deep handle scan; results grouped into file handles, directory handles and Restart Manager entries.
- Real-device validation: Ventoy F: exFAT / G: FAT identified with BusType 7; exFAT legacy file-ID fallback fixed; S1 write lock and S2 read-only detected at file and volume level; release-after-close verified; non-admin and elevated runs both pass.
- Removal policy read from `DEVPKEY_Device_RemovalPolicy`: D: internal = 1; Ventoy F: = 3 (quick removal).
- Safe eject: disk devnode via device number + SetupAPI, `CM_Get_Parent` USB parent, `CM_Request_Device_EjectW`; fixed internal disks refused. GUI requires explicit “Safe eject” → “Confirm eject”; CLI `--eject-info` / `--eject`.
- Real eject: GUI confirm succeeded on F: with explorer/arke directory handles present; S1 write lock refused with `PNP_VetoDevice`; D: refused. Error message shows actual USB parent target node and explains PNP_VetoDevice.
- Explorer guidance: directory handles do not necessarily block eject; close Explorer windows/preview if refused; never end explorer.exe. Other directory-handle holders: close app/change directory only if eject refused.

## 6. M4 power

- `LastWakeTime`, `SystemWakeSource`, `GetPowerRequestList`, `WakeTimerList` via `NtPowerInformation`; wake-armed devices via `powercfg /devicequery wake_armed`; `powercfg` text parser as fallback/cross-check.
- Only `PowerRequestCount > 0` entries shown (matches `powercfg`).
- Non-admin: request list and wake timers labeled as requiring administrator; last wake/source and wake_armed still shown.
- `DIAGNOSTIC_BUFFER.Size` includes trailing variable strings; validation uses `Size >= 40` and bounds check.
- Admin refresh button: `ShellExecuteW runas` launches `--elevated-worker power`, writes result atomically, parent verifies `ELEVATED=1` and complete end record before displaying.

## 7. M5 audio

- Multi-endpoint render and capture enumeration; per-session identity from `GetSessionInstanceIdentifier`.
- Smoothed peak per instance id; muted sessions display forced zero VU and “Muted”.
- Real-device validation by user: multiple active render endpoints after plugging headphones, output switching followed, microphone capture in browser showed active capture session with peak > 0, stop returned to system-sound placeholders.
- Capture moved to background thread; main startup render probe ~6–11 ms.
- PID 0 system sounds shown as “System sounds (cannot attribute to process)”.
- 2026-12-30 process-name lookup optimization changed audio refresh from full process snapshot to per-session PID query.

## 8. M6 GPU

- PDH utilization + Running Time + per-process Dedicated Usage, DXGI adapter mapping.
- Running Time anomalies filtered (≥1e14 values and deltas larger than interval×2).
- Memory-only processes ≥32 MiB listed; real example: ComfyUI `python.exe` held ~11.6 GB dGPU VRAM with zero engine activity.
- Active entries sorted by max utilization; memory-only entries sorted by VRAM.
- GPU card text updated; UI screenshot verification for the lower scroll area still recommended (CLI validated extensively).

## 9. Elevation / C5 etiquette

- Default non-admin; UI shows gaps and offers “Rescan as administrator” / “Refresh power”.
- `ShellExecuteW runas` launches `whothehell.exe --elevated-worker <kind> <arg> <outfile>`.
- Elevated worker enables `SeDebugPrivilege` itself (ShellExecuteW token has it disabled). Elevated scan reduced inaccessible handles from ~6,100 to ~2,400 locally.
- Worker writes result atomically: random-GUID temp file in same directory, complete write/flush, then rename; parent verifies elevation marker and end record. Temp result is deleted after reading; abnormal exits may leave temp files.
- Argument quoting supports spaces, Chinese, quotes, empty arguments and trailing backslashes (unit tests).
- Elevated scan/power result priority is generation/request guarded so stale operations cannot overwrite newer state.
- Scan child stdout is drained to EOF before collecting result; cancellation kills the child; non-zero exit reports error.

## 10. Known limitations / remaining UI work

- Chinese UI only; English UI/bilingual behavior, dark/light themes and 125%/150% DPI verification still pending product decision.
- Virtualized tables/right-click menus not implemented; long lists rely on scrolling.
- Multi-file drag-and-drop only scans the first path.
- GPU/Power/USB card screenshots and layout checks at small window sizes need refresh after latest additions.
- The top-level display still uses raw peak values (0..1), no perceptual dB scale.
- Screenshot helper `shot-scrolled.ps1` accepts `-WaitMs`; earlier attempts to scroll via SendKeys were unreliable under the automation window.
- Working directory may still be named `whodunit` on developer machines; product binary is `whothehell.exe`.

## 11. Reproduction

```powershell
# Build
cargo build --release --workspace
# Measurements (local helper scripts)
powershell -File spikes/samples/run-ui-prototype.ps1 -WaitMs 1800
powershell -File spikes/samples/shot-scrolled.ps1 -WaitMs 4800 -PageDowns 3
# CLI probes
.\target\release\whothehell.exe --probe
.\target\release\whothehell.exe --scan "D:\path\to\file"
.\target\release\whothehell.exe --scan "D:\path\to\file" --cancel-ms 300
.\target\release\whothehell.exe --usb-scan F:
.\target\release\whothehell.exe --eject-info F
.\target\release\whothehell.exe --gpu 2
```
