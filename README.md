# Whothehell

> **Who the hell is holding that file?**
> A Windows culprit locator that gives you *who + why + what to do* in about three seconds.
> Launch it, type nothing, close it when done.

- **Status**: 🔬 Phase 0/1 prototype. M1 (file/folder holders), M2 (USB drives), M3 (ports), M4 (power), M5 (audio sessions) and M6 (GPU activity) are implemented and have local validation records. M2 was validated on a real Ventoy USB drive (exFAT + FAT), including safe eject.
- **License**: [MIT](LICENSE).
- **Hard product rules**: zero background service, zero network, zero kernel drivers, zero injection, zero telemetry, not a PC manager.
- **Repository**: `https://github.com/fynx-lab/whothehell` (moved from the former `Whodunit` name).

## What it does

Whothehell is a diagnostic tool for questions such as:

- Why can't I delete or rename this file/folder?
- Why can't I safely remove this USB drive?
- Which process is using a port?
- What is preventing sleep, or what woke the machine?
- Which application is playing audio or using the microphone?
- Which process is using the GPU or holding dedicated VRAM?

It is intentionally **not** a persistent monitor, cleaner, service, driver, or antivirus product.

Current prototype coverage:

- **UI**: fixed header + CPUI tabs — **Overview** shows key status at a glance (sound, sleep blockers, removable drives, GPU) plus two charts: a live sound-activity line/area chart and a GPU top-5 utilisation/VRAM bar chart; detailed tables live in dedicated **Sound / Files / Ports / USB / Power / GPU / Startup probe** tabs.

| Module | Feature |
|---|---|
| M1 | File/folder holders: Restart Manager fast pass + 4-worker handle scan, admin rescan, timeout/circuit-breaker and permission warnings |
| M2 | USB volume recognition, file/volume holder scan, file/directory/RM grouping, removal policy, safe eject (`CM_Request_Device_EjectW`) |
| M3 | TCP/UDP + IPv4/IPv6 listening ports and Windows excluded port ranges |
| M4 | Last wake time, wake source, wake timers, power requests (with honest admin requirements) |
| M5 | WASAPI render/capture sessions, peak meters, per-session mute with VU forced to zero |
| M6 | GPU engine utilization, Running Time activity window, per-process dedicated VRAM and memory-only holders |
| CLI | Same executable as the GUI: `--scan`, `--usb-scan`, `--ports`, `--listening`, `--power`, `--probe`, `--gpu`, `--capture`, `--volumes`, `--eject-info`, `--eject`, ... |

## Project docs

| File | Contents |
|---|---|
| [`docs/plan.md`](docs/plan.md) | Master plan: positioning, principles, roadmap, architecture, phase exits, metrics, risks and open decisions |
| [`docs/research/01-competitive-landscape.md`](docs/research/01-competitive-landscape.md) | Competitive landscape and user pain points (PowerToys, Sysinternals, wholock, OFLH, System Informer, Seismo, Procyon, GpuSwitcher, ...) |
| [`docs/research/02-winapi-feasibility.md`](docs/research/02-winapi-feasibility.md) | Win32 feasibility notes: APIs, elevation rules, pitfalls, acceptance methods |
| [`docs/research/03-tech-stack-and-distribution.md`](docs/research/03-tech-stack-and-distribution.md) | GUI stack measurements, licensing, code signing, AV false positives, distribution, Windows baselines |
| [`docs/spikes/handle-scan.md`](docs/spikes/handle-scan.md) | Spike A: handle scan, Restart Manager comparison, blocking-handle pitfalls, parallel scan |
| [`docs/spikes/power.md`](docs/spikes/power.md) | Spike B: power APIs vs `powercfg`, elevation requirements, struct layout pitfalls |
| [`docs/spikes/audio.md`](docs/spikes/audio.md) | Spike D (M5): audio sessions, mute behavior, endpoints, microphone capture |
| [`docs/spikes/gpu.md`](docs/spikes/gpu.md) | Spike C (M6): PDH GPU Engine, Running Time, dedicated VRAM, DXGI LUID mapping |
| [`docs/spikes/ui-bakeoff.md`](docs/spikes/ui-bakeoff.md) | UI stack comparison: CPUI vs GPUI vs Slint |
| [`docs/spikes/ui-prototype.md`](docs/spikes/ui-prototype.md) | CPUI prototype log: initial probe, UI behavior, validation evidence |
| [`docs/spikes/usb.md`](docs/spikes/usb.md) | Ventoy USB tests, exFAT fallback, volume grouping and safe eject |
| [`docs/spikes/win10-baseline.md`](docs/spikes/win10-baseline.md) | Windows 10 19044 baseline, including the static CRT discovery |
| [`docs/spikes/reports/virustotal-2026-12-31.md`](docs/spikes/reports/virustotal-2026-12-31.md) | VirusTotal release-candidate scan and current false-positive gate status |
| [`docs/brainstorm/feature-backlog.md`](docs/brainstorm/feature-backlog.md) | Scored feature backlog and growth ideas |
| [`docs/archive/plan-v1-draft.md`](docs/archive/plan-v1-draft.md) | Archived original v1.0 direction draft |
| [`docs/real-samples-template.md`](docs/real-samples-template.md) | Template for collecting five real-user samples |

## Key decisions

| Topic | Decision |
|---|---|
| V0.1 highlight | **M5 — Who is making sound?** (WASAPI sessions, no admin required) |
| Open source | **Yes — MIT** (see [`LICENSE`](LICENSE)) |
| Stack | **Rust + CPUI** (UI framework; selected over Slint/GPUI after local measurements) |
| Name | **Whothehell** |
| Startup probe | **Yes** — cheap render/audio probe before first frame; target budget 300 ms |
| Architecture | Handle scanning always runs in an isolated child process; expensive probes stay out of the startup probe |

## Build and run

Requirements: Windows 10 1904x or Windows 11 (x64), Rust stable.

```powershell
cargo build --release --workspace
cargo test --workspace --release
```

The executable is `target/release/whothehell.exe` (single file, static CRT via `.cargo/config.toml`).

Useful CLI checks:

```powershell
.\target\release\whothehell.exe --probe
.\target\release\whothehell.exe --scan "D:\path\to\locked-file.txt"
.\target\release\whothehell.exe --usb-scan F:
.\target\release\whothehell.exe --eject-info F
.\target\release\whothehell.exe --gpu 2
```

## Current release-gate status

- ✅ Static CRT; release binary is ~5 MiB and passes the 20 MiB size gate.
- ✅ GitHub Actions: Windows release build, unit tests, live cross-process handle regression, size/CRT gates, CLI smoke.
- ✅ Local Defender custom scan of the release executable: `found no threats`.
- ⚠️ VirusTotal 2026-12-31: 68/74 undetected, 2 false-positive-style detections (`Microsoft: Trojan:Win32/Wacatac.B!ml`, `SecureAge APEX: Malicious`). False-positive submissions/signing and re-scan are pending; see the [VT report](docs/spikes/reports/virustotal-2026-12-31.md).
- ⏳ Still open: five real-user samples (target ≥90% hit rate), final release decisions (scope/bilingual/signing), and packaging/signing.

## Safety and privacy

- No background process, no network access, no telemetry, no driver, no injection, no file-content collection.
- Defaults to a normal user token. Elevation happens only after an explicit click and a single UAC prompt; the elevated worker enables `SeDebugPrivilege` itself.
- Missing data is reported as missing: inaccessible handles, circuit-broken PIDs, unavailable sensors and admin-only power data are labeled honestly.

## Development notes

- `spikes/spike0` contains early Rust spike tools; `spikes/samples` contains PowerShell/bash repro samples.
- `.ps1` files must stay **UTF-8 with BOM** for Windows PowerShell 5.1.
- The working directory may still be named `whodunit` on some machines from before the rename; scripts preserve local paths and use `whothehell.exe` for the product binary.
