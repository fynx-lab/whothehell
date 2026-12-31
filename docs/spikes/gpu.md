# Spike C / M6 — GPU Attribution

> Status: **passed on Windows 11 26300 with dual GPUs, non-admin**. Running Time activity and dedicated VRAM were added on 2026-12-30.
> Machine: RTX 5080 Laptop GPU (vendor `0x10de`, 16003 MB) + Intel Graphics (`0x8086`, 128 MB).
> Tooling: `crates/core/src/gpu.rs` — PDH `\GPU Engine(*)\Utilization Percentage`, `\GPU Engine(*)\Running Time`, `\GPU Process Memory(*)\Dedicated Usage`; DXGI `EnumAdapters1` + `GetDesc1`.
> CLI: `whothehell.exe --gpu [seconds]` (default 2.0 s); GUI card “Who is using the GPU (discrete / integrated)”.

## 1. Findings

- PDH instance names encode `pid`, adapter `LUID`, and engine type: `pid_<pid>_luid_0x<high>_0x<low>_phys_<n>_eng_<e>_engtype_<type>`.
- DXGI maps adapter LUIDs to names and dedicated VRAM.
- No admin required. Sampling takes ~2.2–3.4 s including the baseline collect and 400 ms steps; runs in a background thread and never enters the 300 ms startup probe.
- Attribution works per process and per adapter: in a real game workload `Overwatch.exe` was attributed to the NVIDIA adapter (3D 36.6%, Copy 14.6%), while `FlClash.exe`, `herdr-app.exe`, and `explorer.exe` were on Intel integrated graphics. Browsing alone did not put Chrome on the dGPU.
- **Running Time** (`\GPU Engine(*)\Running Time`) is cumulative in 100 ns units. Differences between collections convert to active ms; observed values match utilization magnitude (e.g. dwm 33.5% → 559 ms in the window; kyna_player 16.9% → 326 ms; Overwatch 7.1% → 119 ms).
  - Some engines return garbage near `1.8446744e19` (near `u64` overflow), and single-interval jumps can exceed wall-clock time. The sampler ignores values ≥ `1e14` and caps per-engine deltas at `elapsed × 2 + margin`; otherwise one-second windows produced impossible values such as Chrome “active 145 s”.
- **Dedicated VRAM** (`\GPU Process Memory(*)\Dedicated Usage`) is in bytes, keyed by `(pid, LUID)`. The sampler takes the maximum in the window.
  - Real example: ComfyUI `python.exe` held ~11.6 GB dedicated VRAM with **zero engine activity**. A utilization-only view misses this completely.
  - To avoid noise, memory-only processes are included when `dedicated_bytes ≥ 32 MiB`; active processes are always included with their VRAM.
  - Ordering: active entries first (activity if `max_pct > 0` or `running_ms > 0`), sorted by max utilization; then memory-only entries by VRAM; then PID.
- Wording rule: say “activity on the discrete GPU”, never “woke the GPU”. Windowless 3D activity is shown as a factual entry, not a verdict.

## 2. Example output

```
Adapter: Intel(R) Graphics  luid=0x00000000:0x000127c7  vram=128 MB integrated
Adapter: NVIDIA GeForce RTX 5080 Laptop GPU  luid=0x00000000:0x00015594  vram=16003 MB discrete
Activities / VRAM:
  pid=2488   dwm.exe        Intel(R) Graphics       3D 33.5% max 33.5%   active=559 ms
  pid=24328  QQ.exe         NVIDIA RTX 5080 Laptop Copy 1.2% / 3D 0.3% max 1.2% vram=262.6 MB active=23 ms
  pid=69048  python.exe     NVIDIA RTX 5080 Laptop memory only (no engine activity) vram≈11887 MB active=0 ms
```

## 3. Implementation notes

- Create one PDH query; add all three counters with `PdhAddEnglishCounterW`. If Running Time or Process Memory is unavailable, keep the basic utilization path and emit a warning.
- Call `PdhCollectQueryData` once for baseline, then sample every 400 ms and read arrays with `PdhGetFormattedCounterArrayW(PDH_FMT_DOUBLE)`.
- Allocate result buffers as `Vec<u64>` to guarantee 8-byte alignment; use `PDH_MORE_DATA` sizing.
- The first Running Time baseline is read before the loop; each subsequent collect computes per-engine deltas against the previous map.
- `DXGI` adapter enumeration skips Microsoft Basic Render Driver (`Flags & 2`).
- `Running Time` and memory sampling can be absent on older Windows builds; the report includes warnings instead of failing the whole sample.

## 4. Remaining

- [x] Running Time differential and per-process dedicated VRAM.
- [ ] Win10 19044 validation of GPU Engine / Running Time / GPU Process Memory.
- [ ] Multi-GPU simultaneous workload polish (current sorting is per process, adapter noted in output).
- [ ] Re-measure GUI working memory after GPU sampling (observed ~38–45 MB vs ~30 MB baseline); check whether PDH buffers can be released sooner.
- [ ] More wording/UX review for memory-only holders.

## 5. Reproduction

```powershell
whothehell.exe --gpu 2.5
```
