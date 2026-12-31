# Whothehell — Windows Culprit Locator · Product Definition and Phased Plan

> **Version**: v2.2 (English, updated after rename to Whothehell)
> **History**: v2.1 research-complete plan; v1.0 draft archived at `docs/archive/plan-v1-draft.md`
> **Repository / product**: `fynx-lab/whothehell` (former name: `whodunit` / `who-the-hell`, retired)
> **Owner**: Fynx desktop product family — free trust-building tool
> **One-line principle**: native, user-mode compliant, no AV drama, focused on “find the culprit in 3 seconds”, **not a heavyweight PC manager**

## Document map

| File | Contents |
|---|---|
| `docs/plan.md` | This master plan: positioning, scope, architecture, phases, metrics, risks, decisions |
| `docs/research/01-competitive-landscape.md` | Competitive landscape and user pain points |
| `docs/research/02-winapi-feasibility.md` | API choices, elevation, pitfalls, acceptance |
| `docs/research/03-tech-stack-and-distribution.md` | UI stack measurements, licenses, signing, AV risk, distribution |
| `docs/brainstorm/feature-backlog.md` | Scored backlog and growth ideas |

---

## 1. Product definition

### 1.1 Positioning

A very small, modern, install-free native Windows **culprit locator**. When a file will not delete, a USB drive will not eject, a port will not start, the PC will not sleep or wakes by itself, the GPU is active, or something is playing audio — launch it, type nothing, and get **who + why + what to do** in about three seconds, then close it.

### 1.2 Role in the Fynx portfolio

- A free reputation and trust tool, not directly monetized.
- Builds trust (“tools from Fynx are clean”) and links gently to Fynx and its other products from an About page.
- Produces reusable Windows user-mode diagnostics code: handle enumeration, power requests, GPU attribution, Core Audio sessions, elevation helpers.

### 1.3 Target users

| User | Scenarios | Modules |
|---|---|---|
| Windows developers / power users | port conflicts, locked build directories, WSL/Docker holds, serial ports | ports, file holders |
| Laptop / desktop users | USB will not eject, sleep blocked, random wake, dGPU activity, unknown audio | USB, power, GPU, audio |
| Privacy-sensitive users | microphone/camera last-use history | privacy (future) |
| Everyone | “cannot delete this file” | file holders |

### 1.4 Principles

1. Problems first, dashboards second.
2. Zero-input first-pass triage; let the user drag/type only when needed.
3. Every result explains *why* (access masks, request types, engine types, LUID mapping).
4. Non-admin first; when elevation is needed, explain why, mark incomplete results, preserve context.
5. Zero background process, zero network, zero drivers, zero injection, zero telemetry.
6. Destructive actions: least-invasive option first, confirmation, protection list.
7. Honest gaps: report what could not be checked and why.
8. Every release is checked against AV false positives.
9. At most one new module per release.

### 1.5 Differentiation

Other tools give **data** (Task Manager, System Informer, handle, powercfg, netstat); Whothehell gives a **conclusion**. Existing file-lock tools are stronger on raw enumeration; our focus is explanation, report export, multi-scenario aggregation, and a fast three-second experience. No competitor combines file locks, USB ejection, ports, power, audio and GPU in one zero-install, zero-background tool.

### 1.6 Hard product exclusions

- No memory optimizer, cleaner, boot booster, driver manager, or always-on background monitor.
- No kernel drivers, global hooks, DLL injection, packing, obfuscation, or self-extracting wrapper.
- No Electron/WebView shell (measured ~300+ MB RSS and slow first frame).
- No tray app, startup entry, telemetry, or auto-updater (manual update check may be discussed for V0.2).
- No AV-evasion or keylogger-detection features.

---

## 2. Feature roadmap

### 2.1 Version envelope

| Version | Scope ceiling |
|---|---|
| V0.1 MVP | Four P0 modules + one highlight module + cross-module capabilities |
| V0.2 | At most +2 P1 modules, chosen by demand |
| V0.3+ | One module per release based on user feedback |

### 2.2 Modules

#### P0 — required for V0.1

| Module | Pain | Approach | Privilege | Constraints |
|---|---|---|---|---|
| **M1 File/folder holders** | cannot delete/rename/move | Restart Manager + deep handle scan (`NtQuerySystemInformation`, `DuplicateHandle`, `NtQueryObject`), isolated child process, budget, cancel | normal user (admin improves coverage) | RM does not support directories; `NtQueryObject` and `FileIdInfo` can block forever; use worker-thread timeout and per-PID circuit breaker; do not filter candidates by access mask; compare identity by file ID |
| **M2 USB / removable drives** | “device is in use” with no culprit | volume serial → scan handles on that volume; group file/dir/RM holders; removal policy; `CM_Request_Device_Eject` on the USB parent devnode | normal user; admin for service holders | `explorer.exe` must never be killed; directory handles do not necessarily block eject; fixed internal disks are refused |
| **M3 Ports** | local service won't start | `GetExtendedTcpTable` / `GetExtendedUdpTable` for v4+v6, process attribution, reserved/excluded port-range diagnosis | normal user; admin for path/command-line details | PID 4 is kernel/HTTP.sys; “nobody is listening but it fails” is often a Windows excluded range |
| **M4 Sleep/wake** | wakes at night, sleep blocked | `NtPowerInformation`: power request list, wake source, last wake time, wake timers; `powercfg` parsing/fallback | `GetPowerRequestList` and `WakeTimerList` require admin; last wake/wake source and `wake_armed` do not | display only requests with non-zero `PowerRequestCount`; `[DRIVER]` entries have no process; verify on Win10/Win11 |

#### P1 — one for V0.1, others later

| Module | Approach | Privilege | Notes |
|---|---|---|---|
| **M5 Who is making sound** ⭐ selected | `IMMDeviceEnumerator`, `IAudioSessionManager2`, `IAudioSessionControl2::GetProcessId`, `IAudioMeterInformation::GetPeakValue`, `ISimpleAudioVolume::SetMute` | none | selected as V0.1 highlight; mute is per session; `GetPeakValue` is pre-mute so the UI must force VU to zero when `GetMute` is true; PID 0 system sounds can be active but cannot be attributed |
| **M6 GPU activity** | PDH `\GPU Engine(*)\Utilization Percentage`, `\GPU Engine(*)\Running Time`, `\GPU Process Memory(*)\Dedicated Usage`; DXGI adapter LUID → name | none | wording rule: “activity on the GPU”, never “woke the GPU”; sample in a background thread; filters counter overflow anomalies |
| **M7 Camera/mic last use** | CapabilityAccessManager ConsentStore registry history; optional Core Audio capture session liveness | none | wording must say “last used”, not “currently spying” |

#### P2 — later

Disk I/O by process, per-connection network accounting, memory accounting, shutdown blockers, foreground-window stealing, serial ports, SRUM energy ranking, suspicious background-process hints. See `docs/brainstorm/feature-backlog.md`.

#### Explicitly out of scope

Clipboard listener attribution, global hotkey owner enumeration, kernel-level handle breaking, screen-recording attribution, keylogger detection, Autoruns-style startup review, boot optimization, time-machine replay.

### 2.3 Cross-module capabilities

| Capability | Description | Acceptance |
|---|---|---|
| C1 Startup triage | cheap render/audio probe runs before the first frame; 300 ms budget | fast first frame, no deep scan in startup |
| C2 Report export | copyable report with environment + conclusion + evidence + attempted actions | paste-ready into forums/issues |
| C3 Tiered remediation | graceful close → terminate process → close handle (not in V0.1) | protection list and confirmations enforced |
| C4 Explanation fields | access masks, request kinds, engine types, volume policy | every module has at least one explanation |
| C5 Elevation etiquette | default non-admin; explicit click; single UAC; preserve target | no silent elevation; no repeated UAC prompts |
| C6 CLI + JSON | same executable as GUI | useful for automation and CI |

---

## 3. Technical design

### 3.1 Stack

**Rust + CPUI 0.4.3** (selected over Slint/GPUI; CPUI is Apache-2.0, app code MIT). Local measurements are in `docs/spikes/ui-bakeoff.md` and `docs/spikes/ui-prototype.md`: a single release exe around 5 MiB, fast first frame, no GPU dependency.

### 3.2 Architecture

```
crates/ui (CPUI GUI + CLI)
  startup probe / module cards / scan progress & cancel / result rendering
        |
crates/core (Windows probing and result types)
  handles / usb / ports / power / audio / gpu / probe / elevate / process
        |
whothehell.exe --scan-worker (15 s hard timeout)
```

- `crates/core` owns Win32 FFI and the `windows` crate; UI does not directly probe.
- The GUI and CLI are the same executable.
- Deep handle scans, elevated rescans, and USB volume scans run in a child process with progress, cancellation, and a 15 s overall timeout.
- GPU, audio capture, power, and volume enumeration run in background threads; UI renders snapshots.
- A unified Finding/Action contract from earlier drafts is not yet implemented; current code uses module-specific structs.

### 3.3 Performance gates

| Metric | Target | Hard limit |
|---|---:|---:|
| Single-file release artifact | ≤ 12 MB | ≤ 20 MB |
| Cold start → interactive | ≤ 400 ms | ≤ 800 ms |
| Empty-window working set | ≤ 40 MB | ≤ 80 MB |
| Idle CPU | ≈ 0% | ≤ 0.5% |
| Single query p95 | ≤ 1.5 s | ≤ 3 s |
| Background processes / network / drivers | 0 / 0 / 0 | hard rule |

Current local measurements: release exe ~5.0 MiB; first-frame probe ~6–11 ms; M1 parallel deep scan ~2.2–2.5 s; working set ~38–45 MB depending on GPU sampling phase. A release-time `docs/perf.md` is still to be produced.

### 3.4 Compliance and AV constraints

- No drivers/services/hooks/injection, no packing, no self-extracting archive, no browser credential access, no silent startup changes, no network reporting.
- V0.1 does not close remote handles. Any destructive action needs confirmation, protection list, and verification.
- Release gate: Defender custom scan of the release exe (0 detections), VirusTotal multi-engine scan (0 malicious / 0 suspicious; false positives must be submitted and cleared), and signing.
- Signing path: SignPath Foundation for eligible open-source projects; alternatively Azure Artifact Signing if eligible.
- Defender custom scan on the release exe passed on 2026-12-30; the 2026-12-31 VirusTotal scan currently reports 2/74 false positives (`Microsoft Wacatac.B!ml`, `SecureAge APEX Malicious`), pending submission/signing/re-scan. See `docs/spikes/reports/virustotal-2026-12-31.md`.

### 3.5 Test strategy

| Layer | Contents |
|---|---|
| Unit | current 12 tests: wire protocol/source/is_dir, Restart Manager self-hit, GPU instance parsing, process name lookup, elevation result integrity/argument parsing, grouping, scan generation, VU mute behavior |
| Integration (real processes) | live cross-process handle scan: hit while open, gone after close; write/read-only samples; sample scripts for power/audio/ports |
| Stability | deep scan must not hang on blocking handles; 15 s child timeout |
| Compatibility | Win10 19044 + Win11 26300 baselines; Win10 local-disk baseline passed; new features still need Win10 rechecks |
| Security/AV | release exe scanning and false-positive tracking |
| Performance/size | CI size gate (20 MiB hard limit), CRT dependency gate, local perf measurements |

---

## 4. Phase plan

### Phase 0 — validation and scoping

Completed/validated: handle scan, power, audio, GPU spikes; Win10 19044 + Win11 26300 baselines; CPUI/GPUI/Slint comparison; scripted samples; Defender custom scan clean.

Still open:
- **Five real-user samples (≥90% hit rate)** — hard acceptance blocker; use `docs/real-samples-template.md`;
- VirusTotal false-positive resolution and signing (gate not yet passed);
- Win10 recheck of newer features (parallel scan, GPU memory/running time, audio process lookup, USB eject);
- Optional clean-VM validation;
- Remaining edge scenarios: delete-pending, network shares, pure Section mapping (known limitation), multi-GPU, Win10 GPU counters.

Exit criteria: Spike A/B pass; at least C (GPU) of C/D passes; UI measurements stay in limits; ten scripted samples pass; real-user hit rate ≥90%; online-engine gate passes; signed build.

### Phase 1 — V0.1 MVP and internal testing

Scope: M1 + M2 + M3 + M4 + M5 (highlight) + M6 (prototype implemented) + cross-module capabilities + chosen bilingual UI.

Delivery: single `whothehell.exe`; optional reversible per-user installer later; CLI same exe; About page with Fynx links.

Exit criteria: 10 scripted baseline samples pass in GUI+CLI; size/startup/RSS/p95 in limits; Defender custom scan + VirusTotal 0 false positives; signed binary; 5 real-user samples.

### Phase 2 — community launch

Assets: 3-second GIF, before/after screenshot, measured comparison against built-in tools/PowerToys, honest launch post. Channels: V2EX, niche software sites, HelloGitHub, GitHub Trending, Reddit, winget/scoop, Show HN. Observe 30 days.

### Phase 3 — decision gates

Continue to V0.2 if at least three: ≥800 stars or ≥5,000 release downloads; ≥80 meaningful thread interactions with ≥5 concrete feature requests; organic secondary coverage; ≥300 clicks to Fynx products; ≤2 AV false-positive reports and all closed.

Consolidate if: <200 stars and <1,500 downloads after 30 days; dominant feedback is “built-in tools/PowerToys are enough”; unresolved AV blocking; maintenance cost exceeds benefits.

---

## 5. Risk register

| # | Risk | Probability | Impact | Mitigation |
|---|---|---|---|---|
| R1 | AV false positives (HackTool-like behavior) | medium-high | fatal | compliance rules + signing + Defender/VT scanning + false-positive submissions + public reports |
| R2 | “PowerToys/built-in tools are enough” perception | high | high | focus on explanation, multi-module bundle, reports, USB/power/audio/GPU; measured comparison table |
| R3 | Competitors expand into the niche | medium | medium | problem-first positioning; one module per release |
| R4 | `NtQueryObject` hangs make app look frozen | medium | high | child-process isolation, budget, circuit breaker, honest partial warnings |
| R5 | Undocumented API differences Win10/Win11 | medium-high | medium | dual-baseline testing; powercfg fallback; feature flags/warnings |
| R6 | Elevation wall blocks users | medium | medium | non-admin first; explain; one-click elevation retaining context |
| R7 | Users expect “click = fix guaranteed” | medium | medium | explain why deletion/eject may fail; tiered actions; verify and report |
| R8 | GPU wording causes panic | medium | medium | “activity” not “woken”; distinguish memory-only holders |
| R9 | Privacy wording misread as live spying | medium | medium | say “last used” unless live state is confirmed |
| R10 | Signing cost/eligibility | high | medium | SignPath Foundation application; unsigned fallback with clear warning |
| R11 | Feature creep | medium | high | one new module per version; no dashboard-first UI |
| R12 | Windows 10 end of support | — | medium | support Win10 19045 as baseline; do not target Win7/8 |
| R13 | Name collisions | low-medium | medium | Whothehell chosen and checked; keep repo/package namespace under `fynx-lab` |

---

## 6. Decision log

| # | Decision | Status |
|---|---|---|
| D1 | Problem-oriented diagnostic tool, not a task manager | accepted |
| D2 | V0.1 highlight: M5 audio sessions | finalized (Q1) |
| D3 | M6 GPU not in V0.1 unless spike passes | superseded: prototype implemented and validated; shipping scope still to confirm |
| D4 | GPU path: PDH + DXGI, not NVML | accepted |
| D5 | Deep scans isolated in a child process with budget/cancel | accepted |
| D6 | No remote handle closing in V0.1 | accepted |
| D7 | Open source, MIT | finalized (Q2) |
| D8 | Rust + CPUI 0.4.3 | finalized (Q3) |
| D9 | Zero background/network/drivers/telemetry | accepted |
| D10 | Product/repo name `Whothehell` | finalized; repo moved to `fynx-lab/whothehell` |
| D11 | Startup automatic triage | finalized (Q5) |

---

## 7. Open product decisions

The original five naming/stack/open-source questions are closed. Still requiring owner decisions before release:

- Exact V0.1 scope: include M2/M6 in the V0.1 release or keep M6 as prototype/experimental?
- Bilingual UI in V0.1 (English UI vs Chinese UI + English docs)?
- SignPath signing application and publisher identity;
- VirusTotal workflow (API key or manual upload) and false-positive follow-up;
- LICENSE/package copyright attribution;
- Optional installer vs portable-only for V0.1.

---

## 8. Evidence index

- Competitive landscape: `docs/research/01-competitive-landscape.md`
- Win32 feasibility: `docs/research/02-winapi-feasibility.md`
- Stack/distribution/signing: `docs/research/03-tech-stack-and-distribution.md`
- Handle scan: `docs/spikes/handle-scan.md`
- Power: `docs/spikes/power.md`
- Audio: `docs/spikes/audio.md`
- GPU: `docs/spikes/gpu.md`
- USB: `docs/spikes/usb.md`
- UI stack/prototype: `docs/spikes/ui-bakeoff.md`, `docs/spikes/ui-prototype.md`
- Win10 baseline: `docs/spikes/win10-baseline.md`
- VirusTotal report: `docs/spikes/reports/virustotal-2026-12-31.md`
