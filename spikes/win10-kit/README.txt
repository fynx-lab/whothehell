Whothehell — Windows 10 baseline kit (19044 / 19045) — v2 (static CRT)
======================================================================

v2 change: all executables use static CRT (+crt-static) and no longer depend on
VCRUNTIME140.dll / api-ms-win-crt-*. On a clean Win10 without the VC++ runtime,
v1 exited silently (blank sections in the report). v2 fixes that.

The report's "0. Environment" section now also prints whether vcruntime140.dll
exists and the sizes of the four executables in bin\.

This package does one thing: re-run the Phase 0 validation on a Windows 10
machine and produce a report file to send back.

Contents
  run-baseline.ps1    one-shot script; writes win10-baseline-<time>.txt beside it
  bin\                handlescan.exe / powerscan.exe / audioscan.exe / whothehell.exe
  samples\            holder samples (s01..s09)
  tmp\                temporary directory used by the script (safe to delete afterwards)

How to run (recommended: elevated PowerShell to validate more)
  1) Copy the whole win10-kit folder to any writable location on the Win10 machine
     (do not put it under Program Files).
  2) Open Start menu -> "Windows PowerShell (Admin)".
     (Non-admin also works; power items will show ACCESS_DENIED as expected.)
  3) In PowerShell:
        cd <location>\win10-kit
        powershell -NoProfile -ExecutionPolicy Bypass -File .\run-baseline.ps1
  4) Wait about a minute; the script prints the path of win10-baseline-xxxx.txt.
  5) Send that .txt file back.

What it runs
  0. Environment: product name, DisplayVersion, Build, UBR, elevation, Defender
     status, vcruntime140.dll presence, binary sizes. The script decides whether
     the OS is 19044/19045/1904x or not Win10.
  1. handlescan types   -> check whether the Win10 File type index is still 42
  2. Start s01/s02/s03 samples -> run channel A (Restart Manager) and channel B
     (handle table) for write lock / read-only / directory cases
  3. handlescan all --budget-ms 5000 -> full handle naming + budget truncation
  4. powerscan all + powercfg /lastwake /waketimers /requests /devicequery wake_armed
  5. audioscan devices / sessions
  (The first sample briefly opens a black PowerShell window; that is expected.)

Notes
  - Sample scripts must be UTF-8 with BOM (already true in this kit).
  - An "unknown publisher" SmartScreen prompt is expected for unsigned exes;
    choose "Run anyway".
  - You can delete tmp\ after the run.

Checking the Windows version manually
  - Run winver: "Version 22H2 (OS Build 19045.xxxx)" or "21H2 (19044.xxxx)".
  - Or PowerShell: [System.Environment]::OSVersion.Version
  - Or:
      reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v CurrentBuildNumber
      reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v DisplayVersion
  - 19044 = Win10 21H2 (includes LTSC 2021); 19045 = Win10 22H2 (last Win10 version).
    Both belong to the 19041 platform; 19044 is acceptable for this baseline.
