//! M2 — 「U 盘 / 移动盘为何拔不出」：卷枚举（盘符 → 卷设备路径 + 卷序列号）。
//!
//! 思路（docs/research/02-winapi-feasibility.md §F2）：
//! - 可移动判定：`GetDriveTypeW == DRIVE_REMOVABLE(2)`（注意：有些 USB 硬盘会被识别成 FIXED，这是系统行为）
//! - 候选 USB 盘：同时看 DRIVE_REMOVABLE 与 STORAGE_DEVICE_DESCRIPTOR.BusTypeUsb；
//!   USB 硬盘经常是 DRIVE_FIXED，单看 GetDriveTypeW 会漏。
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
const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const BUS_TYPE_USB: u32 = 7;
const FILE_SHARE_ALL: u32 = 0x7;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn CreateFileW(
        name: *const u16, access: DWORD, share: DWORD, security: *mut c_void,
        disposition: DWORD, flags: DWORD, template: *mut c_void,
    ) -> *mut c_void;
    fn DeviceIoControl(
        device: *mut c_void, code: DWORD, input: *const c_void, input_size: DWORD,
        output: *mut c_void, output_size: DWORD, returned: *mut DWORD, overlapped: *mut c_void,
    ) -> BOOL;
    fn CloseHandle(handle: *mut c_void) -> BOOL;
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
    /// StorageDeviceProperty 的 BusType（7 = USB），可能因权限/驱动不支持而无法读取。
    pub bus_type: Option<u32>,
    pub usb_bus: bool,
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

/// 用只查询权限打开卷，读取 STORAGE_DEVICE_DESCRIPTOR.BusType（偏移 28）。
/// 不会锁卷或卸载卷；设备不支持查询时返回 None。
fn storage_bus_type(drive: &str) -> Option<u32> {
    let device = wide(&format!(r"\\.\{drive}"));
    let handle = unsafe {
        CreateFileW(device.as_ptr(), 0, FILE_SHARE_ALL, std::ptr::null_mut(),
                    OPEN_EXISTING, 0, std::ptr::null_mut())
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // STORAGE_PROPERTY_QUERY: PropertyId=StorageDeviceProperty(0), QueryType=PropertyStandardQuery(0).
    let query = [0u32; 3];
    let mut descriptor = [0u8; 64];
    let mut returned = 0;
    let ok = unsafe {
        DeviceIoControl(handle, IOCTL_STORAGE_QUERY_PROPERTY, query.as_ptr().cast(),
                        std::mem::size_of_val(&query) as u32, descriptor.as_mut_ptr().cast(),
                        descriptor.len() as u32, &mut returned, std::ptr::null_mut())
    };
    unsafe { CloseHandle(handle) };
    if ok == 0 || returned < 32 {
        return None;
    }
    Some(u32::from_le_bytes(descriptor[28..32].try_into().unwrap()))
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

        let bus_type = if matches!(t, DRIVE_FIXED | DRIVE_REMOVABLE) {
            storage_bus_type(&drive)
        } else {
            None
        };
        out.push(Volume {
            drive,
            device_path,
            label,
            file_system,
            serial,
            drive_type: type_name(t),
            removable: t == DRIVE_REMOVABLE,
            usb_bus: bus_type == Some(BUS_TYPE_USB),
            bus_type,
        });
    }
    out
}

/// 按盘符（"E" 或 "E:"）找卷
pub fn volume_by_drive(drive: &str) -> Option<Volume> {
    let d = drive.trim_end_matches('\\').trim_end_matches(':');
    volumes().into_iter().find(|v| v.drive.eq_ignore_ascii_case(&format!("{d}:")))
}
