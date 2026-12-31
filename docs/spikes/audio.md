# Spike D — Audio Sessions (M5 “Who is making sound?”)

> Status: **passed for core audio sessions (non-admin; multi-output and microphone capture validated by the user)**. Updated after the 2026-12-30 startup-probe optimization and mute-VU fix.
> Date: 2026-12-26 (initial spike), 2026-12-27/28 (real-device validation), 2026-12-30 (optimizations)
> Machine: `ZI-MSI`, Windows 11 **10.0.26300.10251**; non-admin. Win10 19044 enumeration passed in the baseline kit.

## 1. Key findings

| Question | Result |
|---|---|
| Works without admin? | ✅ Endpoint/session enumeration, peak meters and mute all work as a normal user |
| Can all active render endpoints be listed? | ✅ Must enumerate all endpoints, not only the default. With headphones connected the machine showed 3 active render endpoints (Realtek speakers, ToDesk virtual audio, Headphones) |
| Session states | `Active` / `Inactive` observed; `Expired` was not observed (sessions disappear soon after playback stops) |
| One-click mute | ✅ `ISimpleAudioVolume::SetMute(true)` works; `GetMute` becomes true while the session remains Active |
| Does `GetPeakValue` drop to zero after mute? | ❌ **No.** It measures pre-volume/pre-mute stream level: before/after mute it stayed at 0.3662 across 20 samples. The UI must force VU to zero using `GetMute` |
| PID 0 system sounds | ⚠️ Can be Active with a non-zero peak; cannot be attributed to a process. Label as “System sounds (cannot attribute to a process)” |
| Capture/microphone sessions | ✅ `audio::sessions(eCapture)` lists capture sessions; real mic use was validated with `spikes/samples/mic-test.html` |
| Session identity | `GetSessionInstanceIdentifier` is the stable dedupe key (a single process can have multiple sessions) |

## 2. Verified behavior

- Several output endpoints coexist; switching output moves sessions to the new endpoint.
- Real microphone capture: opening the browser test page caused a browser capture session with `Active` state and peak > 0; stopping returned to system-sound placeholders.
- Killing the playback process made its session disappear within ~3 seconds.
- Mute state is per session via `ISimpleAudioVolume`; the implementation selects sessions by PID or identity and does not change system volume.

## 3. Implementation notes

- Flow: `CoCreateInstance(MMDeviceEnumerator)` → `EnumAudioEndpoints(eRender/eCapture, DEVICE_STATE_ACTIVE)` → per endpoint `Activate(IAudioSessionManager2)` → `GetSessionEnumerator` → per session:
  - `IAudioSessionControl::GetState`
  - `IAudioSessionControl2::GetProcessId`
  - `ISimpleAudioVolume::GetMute/SetMute`
  - `IAudioMeterInformation::GetPeakValue`
  - `IAudioSessionControl2::GetSessionInstanceIdentifier`
- `windows` crate pitfalls: `eRender`/`eCapture` are module constants; `IAudioMeterInformation` is under `Media::Audio::Endpoints`; `PROPVARIANT` needs the `Variant` feature and manual `VT_LPWSTR`/`VT_BSTR` extraction; `SetMute` takes a raw `*const GUID` (`null()`).
- Device friendly names: `OpenPropertyStore(STGM_READ)` → `PKEY_Device_FriendlyName`.
- **Performance optimization (2026-12-30):** startup probe synchronously queries only render endpoints/sessions (~6–11 ms). Capture sessions moved to a background thread (~2 ms) after first frame. Process names are resolved per session PID with `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`, falling back to Toolhelp only if needed; this removed a full process snapshot from every audio refresh.
- **Mute/VU rule:** when `GetMute` is true, UI forces VU to `0.0` and displays “Muted”. The raw `GetPeakValue` is not zeroed by Windows.
- Startup first-frame values are recorded in `QuickCheck`; `--probe` prints render probe timings, session count, and background capture timings.

## 4. Remaining items

- [x] Multi-active-output and microphone capture validated by the user.
- [x] Mute VU visual zero and startup probe optimization.
- [ ] Multiple sessions in the same process (browser tabs) — not yet constructed.
- [ ] WASAPI exclusive mode — explicitly not promised for V0.1.
- [ ] dB/perceptual volume scale — UI currently shows raw 0..1 peak (plus smoothed value).
- [ ] Win10 19045 recheck with newer audio process-name lookup.

## 5. Reproduction

```bash
bash spikes/samples/run-spike-d.sh          # playback sample → sampling → mute → verify
whothehell.exe --capture                    # list capture sessions
whothehell.exe --probe                      # first-frame render probe + background capture timing
```
