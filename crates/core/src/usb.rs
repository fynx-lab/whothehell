//! M2 — 「U 盘 / 移动盘为何拔不出」：卷枚举（盘符 → 卷设备路径 + 卷序列号）。
//!
//! 思路（docs/research/02-winapi-feasibility.md §F2）：
//! - 可移动判定：`GetDriveTypeW == DRIVE_REMOVABLE(2)`（注意：有些 USB 硬盘会被识别成 FIXED，这是系统行为）
//! - 盘符 → 卷设备路径：`QueryDosDeviceW("E:")` → `\Device\HarddiskVolumeN`
//! - 卷序列号：`GetVolumeInformationW`（= `FileIdInfo.VolumeSerialNumber` 的低 32 位）
//!   → 交给 `handles::find_holders_on_volume(serial)` 找「有哪些进程的句柄落在这个卷上」
//!
//! 还没做：`CM_Request_Device_Eject`（安全弹出）与 `FSCTL_LOCK/DISMOUNT_VOLUME`（强行卸载）；
//! 也没做“快速删除策略”判定（Win10 1809+ 可移动盘默认快速删除，这时不需要安全弹出，见 §F2）。

#![allow(non_snake_case)]

use std::ffi::c_void;

type BOOL = i32;
type DWORD = u32;

const DRIVE_UNKNOWN: u32 = 0;
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn QueryDosDeviceW(name: *const u16, target: *mut u16, max: u32) -> u32;
    fn GetVolumeInformationW(
        root: *const u16,
        vol_name: *mut u16,
        vol_size: u32,
        serial: *mut u32,
        max_comp: *mut u32,
        flags: *mut u32,
        fs: *mut u16,
        fs_size: u32,
    ) -> BOOL;
}

#[derive(Clone, Debug)]
pub struct Volume {
    /// 盘符，如 `E:`
    pub drive: String,
    /// 卷设备路径，如 `\Device\HarddiskVolume12`（失败为空）
    pub device_path: String,
    pub label: String,
    pub file_system: String,
    pub serial: u32,
    pub drive_type: &'static str,
    pub removable: bool,
}

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn type_name(t: u32) -> &'static str {
    match t {
        DRIVE_REMOVABLE => "REMOVABLE",
        DRIVE_FIXED => "FIXED",
        DRIVE_REMOTE => "REMOTE",
        DRIVE_CDROM => "CDROM",
        DRIVE_RAMDISK => "RAMDISK",
        DRIVE_NO_ROOT_DIR => "NO_ROOT_DIR",
        DRIVE_UNKNOWN => "UNKNOWN",
        _ => "?",
    }
}

/// 枚举所有有盘符的卷（C:..Z:）
pub fn volumes() -> Vec<Volume> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let root = format!("{drive}\\");
        let root_w = wide(&root);
        let t = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        if t == DRIVE_UNKNOWN || t == DRIVE_NO_ROOT_DIR {
            continue;
        }
        // QueryDosDeviceW("C:") → \Device\HarddiskVolumeN
        let name_w = wide(&drive);
        let mut target = vec![0u16; 512];
        let n = unsafe { QueryDosDeviceW(name_w.as_ptr(), target.as_mut_ptr(), target.len() as DWORD) } as usize;
        let device_path = if n > 1 {
            let s = String::from_utf16_lossy(&target[..n.saturating_sub(1)]);
            s.trim_end_matches('\0').to_string()
        } else {
            String::new()
        };

        let mut vol_name = vec![0u16; 261];
        let mut fs_name = vec![0u16; 261];
        let mut serial: u32 = 0;
        let mut max_comp: u32 = 0;
        let mut flags: u32 = 0;
        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                vol_name.as_mut_ptr(),
                261,
                &mut serial,
                &mut max_comp,
                &mut flags,
                fs_name.as_mut_ptr(),
                261,
            )
        };
        let (label, file_system) = if ok != 0 {
            (
                String::from_utf16_lossy(&vol_name[..vol_name.iter().position(|c| *c == 0).unwrap_or(0)]),
                String::from_utf16_lossy(&fs_name[..fs_name.iter().position(|c| *c == 0).unwrap_or(0)]),
            )
        } else {
            (String::new(), String::new())
        };

        out.push(Volume {
            drive,
            device_path,
            label,
            file_system,
            serial,
            drive_type: type_name(t),
            removable: t == DRIVE_REMOVABLE,
        });
    }
    out
}

/// 按盘符（"E" 或 "E:"）找卷
pub fn volume_by_drive(drive: &str) -> Option<Volume> {
    let d = drive.trim_end_matches('\\').trim_end_matches(':');
    volumes().into_iter().find(|v| v.drive.eq_ignore_ascii_case(&format!("{d}:")))
}

// 让 clippy 闭嘴：c_void 在上面 extern 里未直接用，但保留以便后续 FSCTL 调用
#[allow(dead_code)]
fn _unused(_p: *mut c_void) {}
