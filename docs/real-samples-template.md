# Real-user sample collection (five humans, target hit rate ≥ 90%)

> Usage: send the “Message to the participant” section below to a real user. When they reply, fill in one row of the table (or let them fill it directly).
> Store collected records in `docs/spikes/real-samples/` or paste them into an issue/agent session for the sample library.
> Why real users: the remaining Phase 0 hard acceptance item is **five real-user samples with ≥90% hit rate**. Scripted samples (`s01`–`s10`) only cover cases we anticipated; real users hit antivirus, sync clients, thumbnails, USB drives, compilers, and other surprises.

---

## Message to the participant (copy/paste template)

```
Have you recently hit a situation where a file/folder could not be deleted or renamed,
a USB drive could not be ejected, or a port could not be started?

I am building a small Windows diagnostic tool (Whothehell) that should answer
"who is holding it + why + what to do" in about 3 seconds. It has no background service,
no network access, and is open source. I need five real cases to check accuracy — this takes
about 5 minutes:

1. What happened? (file could not be deleted / USB could not be ejected / port occupied / other)
2. What path was involved? File or folder? Local disk / USB / network share / sync folder?
3. What error did Windows show? (exact wording or a screenshot)
4. Can you still reproduce it? If yes, demonstrate it (I do not need file contents, only the error)
5. Are you using a normal account or an administrator account? Windows 10 or Windows 11?

(If you agree, I can watch you reproduce it and run the tool side by side; no file contents are collected.)
```

---

## Record table (one row per participant)

| ID | Scenario | Path type | Exact Windows error | Reproducible | Windows version | Admin? | Remote session allowed | Tool hit? | Notes |
|---|---|---|---|---|---|---|---|---|---|
| U1 |  |  |  |  |  |  |  |  |  |
| U2 |  |  |  |  |  |  |  |  |  |
| U3 |  |  |  |  |  |  |  |  |  |
| U4 |  |  |  |  |  |  |  |  |  |
| U5 |  |  |  |  |  |  |  |  |  |

Field notes:

- **Scenario**: file cannot be deleted / folder cannot be deleted / USB cannot be ejected / port won't start / other.
- **Path type**: local disk / USB / network share / sync folder (OneDrive, etc.) / WSL.
- **Tool hit?**: run `whothehell.exe <path>` (or drop the path into the GUI) and check whether the real culprit appears in the holder list.
- At least two participants should be non-developers.

Shortest path to run the tool:

```powershell
# Copy target\release\whothehell.exe to the participant's machine (single file).
whothehell.exe "D:\file-or-folder-that-will-not-delete"          # opens the GUI and scans automatically
# or
whothehell.exe --scan "D:\file-or-folder-that-will-not-delete"   # headless CLI output
```

Note: an unsigned executable may show the SmartScreen “Run anyway” prompt on first launch. The deep scan takes about 2–3 seconds with visible progress and cancellation. If the output says “results may be incomplete / N PIDs circuit-broken”, include the full output in the record — honesty about partial results is part of the acceptance criteria.
