# Tech Stack, Signing, AV Risk and Distribution

## 1. UI stack measurements

Measured locally (see `docs/spikes/ui-bakeoff.md` for full numbers):

| Stack | Binary | Working set / RSS | First frame | GPU usage | Notes |
|---|---:|---:|---:|---|---|
| CPUI 0.4.x | ~4–5 MB | ~22–38 MB | fast (sub-100 ms class) | no GPU dependency observed | selected; Apache-2.0; lock version 0.4.3 |
| GPUI | ~9.3 MB | ~117–158 MB | requires latest stable | D3D11 | heavier memory |
| Slint | ~12.3 MB | ~87 MB | okay | GPU backed | larger binary/RSS |
| Tauri 2 / WebView2 | small exe but WebView runtime | ~330–365 MB | 400–900 ms | browser engine | rejected on memory/startup |
| egui/eframe | ~5.6 MB | ~100 MB | 553 ms | GPU | rejected |
| Win32 custom drawing | ~1.3 MB | ~18 MB | ~65 ms | none | fallback if CPUI becomes unsustainable |

CPUI risk mitigation: version pinned; UI in `crates/ui`, probing in `crates/core`; Slint or Win32 custom UI remains a fallback.

## 2. Licensing

- Project: MIT (`LICENSE`).
- CPUI: Apache-2.0; retain notices.
- Slint (if fallback used): Royalty-free / GPLv3 / commercial; official FAQ allows own source to stay MIT/Apache.
- Runtime crates: `windows` (MIT/Apache-2.0), `cpui` (Apache-2.0).

## 3. AV / Defender false positives

- User-mode diagnostic tools that enumerate handles/processes are frequently flagged as HackTool by heuristics. Sysinternals `handle.exe` and Process Explorer have public detections (`HackTool.Win32.ProcExp.A`, sandbox detections, Microsoft Q&A reports).
- Microsoft does not offer a developer whitelist; consistent code signing with a trusted certificate is the durable mitigation.
- Engineering constraints: no drivers/services/hooks/injection; no packing/obfuscation/self-extractor; no credential access; no silent startup changes; no network telemetry.
- Release workflow: custom-scan the release exe with Defender, scan with VirusTotal multi-engine, submit false positives to vendors, publish results with releases.
- Current status (2026-12-31): Defender custom scan clean; VirusTotal 68/74 clean, 2 false positives (`Microsoft Wacatac.B!ml`, `SecureAge APEX Malicious`) pending submission/re-scan. See `docs/spikes/reports/virustotal-2026-12-31.md`.

## 4. Code signing and distribution

- **SignPath Foundation** offers free signing for eligible OSI-licensed open-source projects without commercial dual licensing; this is the preferred route.
- **Azure Artifact Signing** (formerly Trusted Signing) Basic is $9.99/month for 5,000 signatures, but public trusted certificates for individual developers are currently limited to US/Canada.
- Distribution: single portable `whothehell.exe`, optional per-user installer (HKCU context-menu switch, fully reversible), CLI same executable. Later: winget/scoop manifests, GitHub Releases with SHA-256 and VirusTotal links.

## 5. Windows baselines and CRT

- Baseline machines: Windows 10 IoT Enterprise LTSC 2021 (19044) and Windows 11 26300.
- **Static CRT is mandatory.** Rust MSVC defaults to dynamic CRT; on clean Windows 10 the dynamic build failed silently at load time because `VCRUNTIME140.dll`/`api-ms-win-crt-*` were absent. `.cargo/config.toml` enforces `+crt-static`, and CI runs `dumpbin /dependents` to fail on dynamic CRT imports.
- Win10 findings: deep-scan `File` type index is 37 (Win11: 42) — must resolve at runtime; audio and power baselines pass; newer GPU/parallel/USB features still need Win10 revalidation.

## 6. Release gates

1. Build + unit tests + live handle regression + CRT gate + size gate (current exe ~5 MiB, hard limit 20 MiB) in CI.
2. Defender custom scan of release exe: 0 detections.
3. VirusTotal: 0 malicious / 0 suspicious; false positives must be submitted and cleared.
4. Signing (SignPath or equivalent).
5. Five real-user samples with ≥90% hit rate.
6. Win10/Win11 smoke tests on release candidate.
