# Feature Brainstorm and Priority Pool

> This is a candidate pool, not a commitment list. Items that entered a release are tracked in `../plan.md`; this file keeps ideas and why they were kept or rejected.
> Scoring: `Pain` (×1.2), `Spread/demo` (×1.0), `Novelty` (×1.0), `Ease` (×1.0), `No-admin/no-resident` (×0.8), `Safety/low FP` (×1.2).
> ≥24 = P0 candidate; 20–24 = P1; 15–20 = P2; <15 archived.

## 1. Candidate pool (by score)

| # | Idea | Pain | Spread | New | Easy | No-admin | Safe | Total | Verdict |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| 1 | Who is making sound / one-click mute | 4 | 5 | 4 | 5 | 5 | 5 | **28.8** | P0 ✅ V0.1 highlight (M5) |
| 2 | One-click diagnostic report export (Markdown) | 3 | 5 | 4 | 5 | 5 | 5 | **27.6** | P0 ✅ cross-module |
| 3 | USB won't eject: who holds it + safe eject | 5 | 5 | 5 | 4 | 3 | 4 | **27.2** | P0 ✅ |
| 4 | Who owns a port (including reserved-range diagnosis) | 4 | 3 | 3 | 5 | 5 | 5 | **25.8** | P0 ✅ |
| 5 | GPU activity attribution (PDH + DXGI LUID) | 5 | 5 | 4 | 3 | 5 | 3 | **25.6** | P1/P0 prototype implemented |
| 6 | Camera/mic last-used app (ConsentStore) | 4 | 4 | 3 | 5 | 5 | 4 | **25.6** | P1 |
| 7 | CLI + JSON | 4 | 4 | 3 | 5 | 5 | 4 | **25.6** | P0 ✅ cross-module |
| 8 | Startup triage | 4 | 5 | 5 | 3 | 4 | 3 | **24.6** | P0 ✅ UX core |
| 9 | Memory accounting explanation | 4 | 3 | 2 | 4 | 5 | 5 | **23.8** | P1 |
| 10 | Who is writing to disk (I/O counters) | 4 | 4 | 2 | 4 | 5 | 4 | **23.6** | P1 |
| 11 | Focus stealing / popup watcher | 3 | 4 | 4 | 4 | 5 | 3 | **23.2** | P2 |
| 12 | File/folder locked by whom | 5 | 4 | 2 | 3 | 4 | 4 | **23.0** | P0 ✅ entry ticket |
| 13 | Shutdown blockers | 4 | 4 | 4 | 3 | 4 | 3 | **22.6** | P1 |
| 14 | VRAM usage per process | 4 | 3 | 3 | 3 | 5 | 4 | **22.6** | P1 (implemented with GPU) |
| 15 | Sleep blockers / wake source / wake timers | 5 | 5 | 5 | 2 | 2 | 2 | **22.0** | P0 ✅ |
| 16 | Suspicious background process hint | 3 | 4 | 3 | 4 | 5 | 2 | **21.0** | P2 (hint only) |
| 17 | Serial COM port holder | 3 | 3 | 5 | 3 | 3 | 3 | **20.6** | P2 (reuse handle scan) |
| 18 | Time-machine replay (“what stuttered just now”) | 5 | 5 | 2 | 2 | 2 | 3 | **20.2** | ❌ V0.1 (requires resident process) |
| 19 | Network bandwidth per process | 4 | 4 | 3 | 2 | 4 | 2 | **19.4** | P2 |
| 20 | Screen recording/sharing right now | 4 | 5 | 4 | 1 | 2 | 2 | **18.8** | P2 (unverified, needs resident) |
| 21 | Change graphics preference for an app | 3 | 3 | 2 | 3 | 4 | 3 | **18.4** | P2 |
| 22 | Autoruns-lite | 3 | 3 | 1 | 4 | 4 | 3 | **18.4** | ❌ delayed (cleaner vibe) |
| 23 | Idle CPU / DPC attribution | 3 | 3 | 3 | 2 | 3 | 3 | **17.6** | P2 |
| 24 | Per-app energy ranking (SRUM/E3) | 4 | 4 | 3 | 1 | 1 | 3 | **17.2** | P2 |
| 25 | Proxy/DNS/default-browser changes | 3 | 3 | 3 | 2 | 3 | 2 | **16.4** | P2 (guardian, not locator) |
| 26 | Notification/taskbar noise | 2 | 2 | 3 | 2 | 4 | 3 | **16.2** | archived |
| 27 | Periodic CPU wake source | 3 | 3 | 5 | 1 | 1 | 2 | **15.8** | archived |
| 28 | Global hotkey owner | 3 | 3 | 0 | 1 | 3 | 3 | **13.6** | ❌ no enumeration API |
| 29 | Boot-time slowdown | 3 | 2 | 1 | 2 | 3 | 2 | **13.4** | ❌ cleaner vibe |
| 30 | Registry/junk/memory “optimizer” | 2 | 1 | 0 | 4 | 5 | 1 | **12.6** | ❌ red line |
| 31 | Keylogger detection | 3 | 5 | 1 | 1 | 2 | 0 | **12.2** | ❌ unreliable/fear-mongering |
| 32 | Clipboard listener enumeration | 3 | 5 | 0 | 0 | 1 | 1 | **10.6** | ❌ no public API, needs driver/injection |

Scores are discussion aids, not mechanical decisions. File locks (23.0) score lower due to difficulty/hang risks but remain a required entry ticket. Power (22.0) scores lower on ease/permissions but has maximum pain/spread/novelty and is the biggest differentiator if spikes pass.

## 2. Cross-module capabilities

- **C1 Startup triage**: within the first ~300 ms run only cheap probes (active audio sessions, removable-volume status, power request flags, GPU activity hints, common dev ports) and show 0–3 “maybe you want to fix this” cards. Never run handle deep scans or Restart Manager in the startup probe.
- **C2 Diagnostic report export**: environment + conclusion + evidence table (PID/process/path/access mask/request type/engine) + attempted actions. Footer “Located by Whothehell” is on by default, explain clearly to the user, and can be disabled.
- **C3 Tiered remediation**: graceful close (`WM_CLOSE`) → terminate process (confirmation) → close handle (not in V0.1). Protection list includes PID ≤ 4, System, csrss, wininit, winlogon, lsass, smss, services, explorer, self.
- **C4 Explanation fields**: every conclusion carries evidence (access mask, request type, engine type, volume policy).
- **C5 Elevation etiquette**: normal user first; explain gaps; one-click elevation preserving current target; no silent elevation.
- **C6 CLI + JSON**: same core as GUI; automation friendly.

## 3. Product wording and positioning

Use a “case / suspect / evidence / conclusion” vocabulary instead of “monitoring” or “optimization”: always “who + why + what to do”. The tool should feel like a fast private detective, not a dashboard or a PC manager.
