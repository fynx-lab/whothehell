# USB / Removable Drive Tests (Ventoy F: exFAT / G: FAT)

2026-12-29, Windows 11 26300. Only temporary files on the F: data partition were created/deleted; G: (VTOYEFI) was read-only enumerated. No forced dismount.

## Device recognition

`whothehell.exe --volumes` shows F: `REMOVABLE`, exFAT, Ventoy, serial `0x4e210000`, BusType 7 (USB); G: `REMOVABLE`, FAT, VTOYEFI, serial `0x223cf3f8`, BusType 7 (USB). Same physical drive, two partitions.

## Bug found and fixed: exFAT FileId fallback

Initial `--usb-scan F:` returned 0 holders while S1 write lock was active. `GetFileInformationByHandleEx(FileIdInfo)` failed on exFAT with Windows error **87 (ERROR_INVALID_PARAMETER)**.

Fix: when FileIdInfo returns 87/50/1, fall back inside the timed probe worker to `GetFileInformationByHandle` and build a legacy identity `(32-bit volume serial, 64-bit file index)`. Extended and legacy identities are different types and never compared across formats. If the legacy file index is 0, do not claim exact file matching; use volume-level scan.

## Results after fix

| Scenario | Result |
|---|---|
| F: before fix | 0 hits; not proof of scanning |
| F: S1 write lock | hit `powershell.exe` PID 93540, handle `0x920`, access `0x12019f`, path `\Device\HarddiskVolume10\whodunit-usb-….txt` |
| After S1 exits | target file handle disappeared; other volume handles remain |
| F: S2 read-only | `vol=0x4e210000 legacy-index=0x1eaaa0`, hit `powershell.exe` PID 79312 / access `0x120089` |
| G: VTOYEFI | `--usb-scan G:` runs, no test file handle created |

## Regression script (2026-12-30)

After inserting a real USB drive (choose a writable data partition; do **not** use VTOYEFI):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\spikes\samples\run-usb-test.ps1 -Drive F
```

The script creates one temp file on the target partition and deletes it. It verifies:

1. `--volumes` sees the drive and marks USB bus/removable;
2. file-level `--scan` hits the current PowerShell PID under S1 write lock;
3. volume-level `--usb-scan F:` hits the PID and object name contains the test file;
4. after release the PID is gone;
5. S2 read-only file open is still detected (validates exFAT legacy FileId fallback);
6. cleanup.

If the drive root is not writable, add `-TestDirectory F:\writable-folder`. Logic self-test on D: (NTFS) passes all checks except USB/removable classification (expected).

GUI manual check: start `s01-write-lock.ps1 -Path F:\hold.txt -HoldSeconds 120`, launch `whothehell.exe`, click “Refresh volumes”, then “Find holders” on the drive; result appears in the M1 card. Close holder and scan again → gone.

### 2026-12-30 real-device run

- F: REMOVABLE exFAT Ventoy serial `0x4e210000`, BusType 7; G: REMOVABLE FAT VTOYEFI. Runs performed both elevated and non-elevated: **all 6 checks PASS** in both.
- FileId after fix: `vol=0x4e210000 legacy-index=0x1eab20 / 0x1eaba0`.
- S1 write lock: powershell handle `0x80c`/`0xa40`, access `0x12019f`, source `both`; RM ~380 ms; total 2.35 s non-admin / 2.9 s elevated.
- Volume scan F: hits test file plus existing holders: `explorer.exe` (directory handles for volume root, `\files`, `\.fseventsd`, `\.Spotlight-V100`) and `arke.exe` (volume root directory handle).
- After release: 0 holders (~2.33 s non-admin).
- S2 read-only: powershell handle `0xa8c`/`0xae4`, access `0x120089`, source `both`; total 2.65 s non-admin / 3.3 s elevated.
- Non-admin stats: ~6,321–6,326 inaccessible handles, 106–107 timeouts, 4 circuit-broken PIDs / 399 skipped handles; all checks still PASS.
- **Windows built-in “Safely Remove Hardware” succeeded while `explorer.exe` and `arke.exe` held directory/root handles.** Directory handles are not a hard blocker; copy must not tell users they must kill Explorer.

### Volume result grouping and Explorer wording (2026-12-30)

- `Holder.is_dir: Option<bool>` added; for matched handles a timed `GetFileInformationByHandle` checks `FILE_ATTRIBUTE_DIRECTORY`. Wire protocol adds a 7th field `1/0/-`; backward compatible.
- CLI `--usb-scan` adds `Kind` (`file`/`dir`/`-`). GUI groups volume results into:
  - File handles (may block write/delete)
  - Directory handles (Explorer / working directory / indexer)
  - Restart Manager (running apps / loaded modules)
- Explorer guidance: directory/root handles do not necessarily block eject; if Windows refuses, close the Explorer window/preview — **never end explorer.exe**. Other directory-handle processes: close the app or change directory if eject is refused.
- Local D: volume test: `explorer.exe` (access `0x100081`) classified `dir`; `powershell.exe` S1 classified `file`; `wslhost.exe` (`0x100020`, no read-attributes access) classified `-` honestly.

## Safe eject implementation and real F: validation (2026-12-30)

- Flow: open `\\.\F:` → `IOCTL_STORAGE_GET_DEVICE_NUMBER` → enumerate `GUID_DEVINTERFACE_DISK` with SetupAPI, match `STORAGE_DEVICE_NUMBER.DeviceNumber` → disk devnode → `CM_Get_Parent` (USB device) → `CM_Request_Device_EjectW`.
- Removal policy: `CM_Get_DevNode_PropertyW(DEVPKEY_Device_RemovalPolicy)`. D: internal disk = 1 (no surprise removal); real Ventoy F: = 3 (quick removal).
- CLI: `--eject-info <drive>` prints disk/parent chain, removable/capabilities, policy and target devnode without ejecting; `--eject <drive>` performs eject. Internal fixed disks are refused (D: validated).
- GUI: USB card shows removal policy; “Safe eject” button requires a second “Confirm eject” click; warns that the whole USB device and all partitions are removed. Success/failure (including PNP veto type/name) shown in top action message.
- `FSCTL_LOCK_VOLUME`/`FSCTL_DISMOUNT_VOLUME` forced dismount not implemented (planned V0.2, default off).

### Real-device results

- `--eject-info F`: disk devnode 3 `USBSTOR\DISK&VEN_TOSHIBA&PROD_TRANSMEMORY...` removable=false caps=16 policy=3; parent devnode 4 `USB\VID_0930&PID_6544...` removable=true caps=148 policy=3 → target parent devnode 4; policy 3 (quick removal). Confirms selecting the USB parent, not the disk node.
- **GUI safe eject succeeded** on Ventoy F: with explorer/arke directory handles present; drive (multi-partition) removed.
- **S1 write lock refuses eject as expected**: `--eject F` returns `System refused eject (Device): STORAGE\Volume\_??_USBSTOR#Disk&Ven_TOSHIBA&…` (PNP_VetoDevice). Error now shows the actual USB parent target ID and explains that PNP_VetoDevice usually means files on the volume are still open or being written.
- `--eject D` refusal verified.
- Optional follow-up: release S1 then run `--eject F` successfully via CLI (same `eject_volume` code path as GUI).

## Remaining

- Fixed USB external SSD/HDD (`DRIVE_FIXED` + BusTypeUsb) real-device validation.
- Removal policy value 2 (“Better performance”) hardware sample.
- Cross-user / admin-vs-non-admin ejection comparison.
- Forced volume dismount (`FSCTL_LOCK_VOLUME` / `FSCTL_DISMOUNT_VOLUME`) for V0.2.
