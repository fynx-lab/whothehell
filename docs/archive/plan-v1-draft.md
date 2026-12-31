# Archived Original v1.0 Direction Draft

> Archived historical document. Current decisions live in `../plan.md`.

## Original direction

A lightweight Windows diagnostic utility for answering everyday “who is doing this?” questions:

1. File/folder locked by another process;
2. USB/removable drive cannot be ejected;
3. Port already in use;
4. Sleep blocked or unexpected wake;
5. Audio playing in the background / exclusive audio;
6. Discrete GPU active on a laptop without an obvious game.

## Early principles

- Native desktop stack (Rust/C++), no browser shell; instant startup and low memory.
- Portable single executable; optional installer with reversible context-menu integration.
- Normal-user first; explain when administrator is needed and request elevation only on demand.
- No resident PC-manager features: no memory “optimization”, junk cleaning, registry cleaning, boot boosting, or background monitoring.
- No high-risk implementation that triggers antivirus: no kernel drivers, global hooks, DLL injection, packing, or obfuscation.
- Build trust through open source, reproducible builds, clear privacy promises and signed releases.

## Early phased sketch

- **Phase 0**: prototype handle enumeration, Restart Manager, power APIs, ports and audio on Windows 10/11; measure UI stacks; evaluate AV detections.
- **Phase 1**: V0.1 MVP with file holders, USB holders/eject, ports, power and one highlight module (audio or GPU).
- **Phase 2**: launch on V2EX, GitHub, niche software communities and Reddit; gather feedback and downloads.
- **Phase 3**: either continue with one/two most requested modules or freeze as a small free Fynx utility if adoption is weak or AV false positives cannot be resolved.

## Early open questions (now closed)

- Which P1 highlight? → M5 audio sessions.
- Open source? → MIT.
- Stack? → Rust + CPUI 0.4.3.
- Name? → Whothehell (formerly Whodunit).
- Startup triage? → Yes, with a ~300 ms budget.

Many original technical assumptions were later corrected by measurements; see `../plan.md` and `../spikes/`.
