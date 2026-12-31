# Contributing to Whothehell

First, the scope (see `docs/plan.md` for details):

- **It is** a Windows culprit locator: it finds who is holding a file, blocking a USB eject, occupying a port, preventing sleep, playing audio, or using the GPU — and explains what to do.
- **It is not** a PC manager, background monitor, cleaner, service, driver, or telemetry client. **Zero background processes, zero network, zero drivers, zero injection, zero telemetry** are hard rules.

## Development environment

- Windows 10 1904x or Windows 11 (x64); Rust stable (≥ 1.89; CI uses current stable).
- Build: `cargo build --release --workspace` → `target/release/whothehell.exe` (single executable, static CRT).
- CLI smoke checks: `whothehell.exe --types`, `--scan <path>`, `--ports <port>`, `--power`, `--listening`.

## Three hard constraints

1. **Static CRT**: keep `+crt-static` in `.cargo/config.toml`. Release binaries must not depend on `VCRUNTIME140.dll` or `api-ms-win-crt-*.dll`; CI enforces this with `dumpbin`. Background: on a clean Windows 10 IoT LTSC machine, a dynamically linked CRT executable failed silently at load time and produced an empty baseline report.
2. **Never elevate silently**: elevation only happens after the user clicks “Rescan as administrator” / “Refresh”. A denied UAC prompt must be reported honestly and must not loop. The elevated worker must enable `SeDebugPrivilege` itself (see `docs/spikes/ui-prototype.md`).
3. **Report what you cannot see**: inaccessible processes, circuit-broken PIDs, missing counters, and filtered zero-count power requests must be shown as missing or partial — never guessed or presented as complete.

## Repository layout

| Path | Contents |
|---|---|
| `crates/core` | UI-independent probing: `handles`, `audio`, `ports`, `power`, `usb`, `gpu`, `probe`, `elevate`, `process` |
| `crates/ui` | CPUI application and CLI (`whothehell.exe`) |
| `spikes/` | Phase 0 validation tools and samples (`spike0`, `samples`, `win10-kit`) |
| `docs/` | Plan, research notes, spike reports and performance/risk records |

## Before committing

```powershell
cargo build --release --workspace
cargo test --workspace --release
# If probing logic changed, run the relevant sample under spikes/samples and compare CLI output.
```

`.ps1` scripts must remain **UTF-8 with BOM** so Windows PowerShell 5.1 does not parse them as GBK.

## Reporting issues

- Bugs/features: open an issue with Windows version (`winver`), admin/non-admin status, reproduction steps and raw `whothehell --scan` output.
- Security issues: follow `SECURITY.md`.
