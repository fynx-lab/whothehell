# VirusTotal Release-Candidate Scan (2026-12-31)

## Tested artifact

- Path at scan time: `dist/whodunit.exe` (pre-rename build; after rename to Whothehell the binary must be re-uploaded and re-scanned)
- SHA-256: `19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5`
- Size: 5,280,768 bytes
- Type: PE32+ console x86-64, Rust Windows 64-bit executable (trid)
- VirusTotal: https://www.virustotal.com/gui/file/19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5

## Result: release gate NOT passed (2 / 74 detections)

| Stats | Count |
|---|---:|
| malicious | 2 |
| suspicious | 0 |
| undetected | 68 |
| harmless | 0 |
| timeout / failure | 0 |
| type-unsupported | 4 |

Detections:

| Engine | Version / signature update | Method | Result |
|---|---|---|---|
| Microsoft | 1.26110 / 20261231 | blacklist | `Trojan:Win32/Wacatac.B!ml` |
| APEX (SecureAge) | 6.859 / 20261228 | blacklist | `Malicious` |

The same file scanned by local Defender custom scan (`MpCmdRun -ScanType 3 -File ... -DisableRemediation`) returned `found no threats`.

## Comparison: older build

File: `spikes/win10-kit/bin/whodunit.exe` (2026-12-27, sha256 `34011af3f291a0acad2125a9e0288a0ca8337cfefdf7b59f49728cd2ced092b0`)

- VirusTotal: 1 / 74 malicious, only Microsoft `Trojan:Win32/Wacatac.B!ml`; 69 undetected, 4 type-unsupported.
- Microsoft's Wacatac detection existed before the recent features; this is a classic ML false positive on unsigned Rust executables (widely reported in Rust/Go/Tauri communities).
- APEX only flagged the current build; possibly related to added SetupAPI/CM device-eject and native query APIs, not evidence of malicious behavior.

## Assessment and action

- The project has no packing, obfuscation, self-extractor, drivers, injection, or networking, and is fully open source. Local Defender is clean; only VT ML/blacklist engines flag it. Highly likely false positives.
- However, the release gate requires zero online-engine false positives, so this build cannot be published as-is.
- Required actions:
  1. Submit false-positive reports to Microsoft Security Intelligence (include SHA-256 and GitHub source link);
  2. Submit to SecureAge (APEX) via its false-positive form or VirusTotal false-positive feedback;
  3. After SignPath signing, rebuild/scan; if ML still flags, submit again;
  4. After rename to Whothehell, use the new final hash for all submissions and record new VT results here.
- Re-scan and update this report before lifting the gate.

## Copy-paste false-positive submission info

- File name: `whothehell.exe` (new build; old hash below was `whodunit.exe`)
- New build SHA-256: to be computed after rename/signing
- Previous scanned SHA-256: `19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5`
- Detection: Microsoft `Trojan:Win32/Wacatac.B!ml`; SecureAge APEX `Malicious`
- Product: Whothehell — open-source MIT Windows diagnostic utility for finding processes holding files/USB volumes, ports, power requests, audio sessions and GPU activity.
- Source: https://github.com/fynx-lab/whothehell
- Notes: Rust static-linked small utility; no background service, network, driver, injection, packing or obfuscation; local Defender custom scan reports no threats; suspected ML heuristic false positive; please review and remove.
- Microsoft submission: https://www.microsoft.com/en-us/wdsi/filesubmission
- SecureAge false-positive form: https://www.secureage.com/jet-popup/false-positive-submission
- VirusTotal false-positive feedback: https://www.virustotal.com/gui/contact-us/false-positive
