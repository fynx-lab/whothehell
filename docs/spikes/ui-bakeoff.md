# UI Stack Bake-off

> Measured on the local Windows 11 machine; hello-world/skeleton apps were built for CPUI, GPUI and Slint to compare binary size, memory, startup and loaded graphics DLLs.

## 1. Measured results

| Stack | Binary | Working set / private | Startup | Graphics stack loaded |
|---|---:|---:|---:|---|
| **CPUI 0.4.x** | ~4–5 MB | ~22 MB WS / 5.5 MB private (hello) | fast | **CPU only** (GDI/dwmapi; no D3D/OpenGL) |
| GPUI 0.3 | ~9.3 MB | 117–158 MB | requires current stable; heavier | D3D11/DirectComposition |
| Slint 1.x | ~12.3 MB | ~86.7 MB WS / 61 MB private | ~70 ms class | GPU (femtovg/Skia via OpenGL/D3D) |
| egui/eframe | ~5.6 MB | ~100 MB | ~553 ms | GPU |
| Tauri 2 / WebView2 | ~2.7 MB wrapper | ~347–365 MB | ~421 ms | browser engine |
| Win32 custom | ~1.3 MB | ~18 MB | ~65 ms | CPU fallback |

Additional observations:

- CPUI app did **not** appear in the GPU engine list; Slint/GPUI hello apps loaded `d3d11/d3d12/dxgi/opengl32` and Intel GPU driver DLLs, which would make the diagnostic tool show up in its own GPU report.
- CPUI is young (0.2→0.4 in 2.5 weeks, 6 releases), Apache-2.0, and has a 40+ component catalog (tables, trees, virtual lists, menus, toasts).
- Slint is mature and stable, but larger binary/RSS and GPU-backed; its license is Royalty-free / GPLv3 / commercial and requires attribution for the royalty-free option.
- GPUI is designed for large GPU editors (Zed); overkill for a small diagnostic utility.

## 2. Decision

**Rust + CPUI 0.4.3** was selected (2026-12-26). Risk mitigations:

1. Pin `cpui = "=0.4.3"` (workspace currently pins 0.4.3).
2. Keep all probing in `crates/core`, UI only in `crates/ui`; switching frameworks should not touch detection code.
3. Fallback: Slint or a minimal Win32 custom UI.

## 3. Reproduction

```powershell
cargo build --release --manifest-path spikes\ui-bakeoff\cpui-hello\Cargo.toml
cargo build --release --manifest-path spikes\ui-bakeoff\slint-hello\Cargo.toml
cargo build --release --manifest-path spikes\ui-bakeoff\gpui-hello\Cargo.toml
powershell -File spikes\ui-bakeoff\measure.ps1
powershell -File spikes\ui-bakeoff\modules.ps1
```

Note: Slint 1.19 std-widgets did not expose `ProgressBar` in the test setup; `Slider` was used as a substitute. Component names change across Slint releases.
