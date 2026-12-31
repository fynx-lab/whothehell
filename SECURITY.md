# Security Policy

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's [Privately report a vulnerability](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability) flow (Security → Report a vulnerability in the repository), or email the repository owner `z4none` through the public GitHub email address.

Please include: Windows version (`winver`), admin status, reproduction steps, and raw output from `whothehell --scan <path>` or `--power`.

We aim to send an initial response within 48 hours.

## In scope

Whothehell's design rules are **zero background processes, zero network, zero drivers, zero injection, zero telemetry** (see `docs/plan.md`). Under those boundaries, the following are security issues:

- **Elevation path**: `ShellExecuteW runas` launching `--elevated-worker`, argument quoting, temporary output files (`%TEMP%\whothehell-elev-*.txt`) — injection, race conditions, privilege misuse, pre-planted files, argument hijacking, or leaking another user's data.
- **Information disclosure**: sensitive paths/usernames leaking into logs, reports, command lines, or temp files.
- **Denial of service**: a child process or malicious handle hanging the scanner/elevated worker, unbounded memory, recursion or buffer overflows.
- **AV/EDR-relevant behavior**: behavior that could reasonably classify the tool as a HackTool (product risk R1 in `docs/plan.md`).
- **Dependencies**: `cargo audit`-level vulnerabilities (runtime dependencies are currently `windows` and `cpui`).

## Out of scope (by design)

- Enumerating system handles, listing processes, and muting audio sessions are core features, not privilege escalations. Whothehell does **not** close remote handles, kill processes, modify system settings, install services, stay resident, or access the network.
- It runs as a normal user by default; admin rescan happens only after an explicit click and a single UAC prompt.
- An unsigned release executable may trigger SmartScreen; signing plans are tracked in `docs/plan.md` risk R10.

## Elevation result files

The elevated worker uses a random-GUID temporary filename, writes the full result in the same directory, flushes it, and renames it into place. The parent accepts the result only when it contains an elevation marker and a complete end record. Reports are deleted after reading; abnormal termination may leave temp files. The marker detects misuse/truncation but does not replace Windows file access controls.

## Supported versions

Security fixes are accepted for the latest release on `main` only. The project is currently in Phase 0/1 prototype stage and has no long-term-support branch.
