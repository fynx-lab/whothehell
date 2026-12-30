//! M2 — 「U 盘 / 移动盘为何拔不出」：卷枚举（盘符 → 卷设备路径 + 卷序列号）+ 安全弹出。
//!
//! 思路（docs/research/02-winapi-feasibility.md §F2）：
//! - 可移动判定：`GetDriveTypeW == DRIVE_REMOVABLE(2)`（注意：有些 USB 硬盘会被识别成 FIXED，这是系统行为）
//! - 候选 USB 盘：同时看 DRIVE_REMOVABLE 与 STORAGE_DEVICE_DESCRIPTOR.BusTypeUsb；
//!   USB 硬盘经常是 DRIVE_FIXED，单看 GetDriveTypeW 会漏。
//! - 盘符 → 卷设备路径：`QueryDosDeviceW("E:")` → `\Device\HarddiskVolumeN`
//! - 卷序列号：`GetVolumeInformationW`（= `FileIdInfo.VolumeSerialNumber` 的低 32 位）
//!   → 交给 `handles::find_holders_on_volume(serial)` 找「有哪些进程的句柄落在这个卷上」
//! - 安全弹出：卷 IOCTL_STORAGE_GET_DEVICE_NUMBER → 枚举 GUID_DEVINTERFACE_DISK 匹配磁盘
//!   → SetupAPI 拿磁盘 devnode → CM_Get_Parent 取父设备（USB 设备）→ `CM_Request_Device_EjectW`；
//!   固定内部磁盘拒绝执行；移除策略读 DEVPKEY_Device_RemovalPolicy。
//!   真弹出只能用户显式点击/命令触发，不在探测/初检中自动执行。

#![allow(non_snake_case)]

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_IDW, CM_Get_DevNode_PropertyW, CM_Get_Parent, CM_Request_Device_EjectW,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, CM_DEVCAP_REMOVABLE, CR_ACCESS_DENIED, CR_INVALID_DEVNODE,
    CR_NO_SUCH_DEVNODE, CR_REMOVE_VETOED, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    PNP_VETO_TYPE, SETUP_DI_GET_CLASS_DEVS_FLAGS, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_Capabilities, DEVPKEY_Device_RemovalPolicy, DEVPROPTYPE};
use windows::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK;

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
const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x002D_1080;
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
    /// DEVPKEY_Device_RemovalPolicy（1=不允许意外移除 / 2=更好的性能 / 3=快速删除）
    pub removal_policy: Option<u32>,
}

/// 磁盘/父设备节点信息（用于安全弹出与移除策略展示）。
#[derive(Clone, Debug)]
pub struct DevNodeInfo {
    pub devnode: u32,
    pub instance_id: String,
    pub capabilities: Option<u32>,
    pub removable: bool,
    pub removal_policy: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct EjectionInfo {
    pub drive: String,
    pub device_number: u32,
    pub disk: DevNodeInfo,
    pub ancestors: Vec<DevNodeInfo>,
    pub target_devnode: u32,
}

impl EjectionInfo {
    pub fn removal_policy(&self) -> Option<u32> {
        self.disk
            .removal_policy
            .or_else(|| self.ancestors.iter().find_map(|n| n.removal_policy))
    }

    /// 实际传给 CM_Request_Device_EjectW 的节点（通常是 USB 父设备）。
    pub fn target_node(&self) -> &DevNodeInfo {
        if self.disk.devnode == self.target_devnode {
            &self.disk
        } else {
            self.ancestors
                .iter()
                .find(|n| n.devnode == self.target_devnode)
                .unwrap_or(&self.disk)
        }
    }
}

pub fn policy_label(value: u32) -> &'static str {
    match value {
        0 | 1 => "不允许意外移除（需要安全弹出）",
        2 => "更好的性能（需要安全弹出）",
        3 => "快速删除（默认可直接拔出）",
        _ => "未知策略",
    }
}

fn veto_label(veto: PNP_VETO_TYPE) -> &'static str {
    match veto.0 {
        1 => "旧式设备",
        2 => "等待关闭",
        3 => "Windows 应用",
        4 => "Windows 服务",
        5 => "仍有程序打开着设备上的文件/句柄",
        6 => "设备拒绝（常见：卷上仍有文件被打开或写入中）",
        7 => "驱动程序",
        8 => "非法设备请求",
        9 => "电源不足",
        10 => "设备不可禁用",
        11 => "旧式驱动",
        12 => "权限不足",
        13 => "设备已移除",
        _ => "未知原因",
    }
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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct StorageDeviceNumber {
    device_type: u32,
    device_number: u32,
    partition_number: u32,
}

/// 卷句柄 → IOCTL_STORAGE_GET_DEVICE_NUMBER（物理磁盘号）。
fn volume_device_number(drive: &str) -> Option<u32> {
    let device = wide(&format!(r"\\.\{drive}"));
    let handle = unsafe {
        CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_ALL,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut number = StorageDeviceNumber::default();
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            std::ptr::null(),
            0,
            &mut number as *mut _ as *mut c_void,
            std::mem::size_of::<StorageDeviceNumber>() as DWORD,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    unsafe { CloseHandle(handle) };
    (ok != 0).then_some(number.device_number)
}

fn devnode_id(devnode: u32) -> String {
    let mut buf = [0u16; 512];
    let cr = unsafe { CM_Get_Device_IDW(devnode, &mut buf, 0) };
    if cr != CR_SUCCESS {
        return "?".into();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn devnode_u32_property(devnode: u32, key: &windows::Win32::Foundation::DEVPROPKEY) -> Option<u32> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut value = 0u32;
    let mut size = 4u32;
    let cr = unsafe {
        CM_Get_DevNode_PropertyW(
            devnode,
            key,
            &mut prop_type,
            Some(&mut value as *mut u32 as *mut u8),
            &mut size,
            0,
        )
    };
    if cr == CR_SUCCESS && size >= 4 { Some(value) } else { None }
}

fn devnode_info(devnode: u32) -> DevNodeInfo {
    let capabilities = devnode_u32_property(devnode, &DEVPKEY_Device_Capabilities);
    DevNodeInfo {
        devnode,
        instance_id: devnode_id(devnode),
        capabilities,
        removable: capabilities.map(|c| c & CM_DEVCAP_REMOVABLE.0 != 0).unwrap_or(false),
        removal_policy: devnode_u32_property(devnode, &DEVPKEY_Device_RemovalPolicy),
    }
}

/// 按卷的物理磁盘号枚举 GUID_DEVINTERFACE_DISK，匹配出磁盘 devnode。
fn find_disk_devnode(drive: &str) -> Result<(u32, DevNodeInfo, u32), String> {
    let target_number = volume_device_number(drive).ok_or_else(|| format!("无法读取 {drive} 的存储设备号（可能需要管理员或设备不支持）"))?;
    let flags = SETUP_DI_GET_CLASS_DEVS_FLAGS(DIGCF_PRESENT.0 | DIGCF_DEVICEINTERFACE.0);
    let h = unsafe { SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_DISK), PCWSTR::null(), None, flags) }
        .map_err(|e| format!("SetupDiGetClassDevsW 失败：{e}"))?;
    let mut found: Option<(u32, DevNodeInfo, u32)> = None;
    for i in 0.. {
        let mut iface = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInterfaces(h, None, &GUID_DEVINTERFACE_DISK, i, &mut iface) }.is_err() {
            break;
        }
        let mut needed = 0u32;
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(h, &iface, None, 0, Some(&mut needed), None)
        };
        if needed == 0 {
            continue;
        }
        let mut words = vec![0u64; (needed as usize + 7) / 8 + 1];
        let detail = words.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe { (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        let mut devinfo = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(h, &iface, Some(detail), needed, None, Some(&mut devinfo))
        }
        .is_err()
        {
            continue;
        }
        // SP_DEVICE_INTERFACE_DETAIL_DATA_W: cbSize(4) 后紧跟宽字符 DevicePath。
        let path_u16 = unsafe {
            std::slice::from_raw_parts(
                (words.as_ptr() as *const u8).add(4) as *const u16,
                (needed as usize).saturating_sub(4) / 2,
            )
        };
        let end = path_u16.iter().position(|&c| c == 0).unwrap_or(path_u16.len());
        let path = String::from_utf16_lossy(&path_u16[..end]);
        let path_w = wide(&path);
        let handle = unsafe {
            CreateFileW(
                path_w.as_ptr(),
                0,
                FILE_SHARE_ALL,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            continue;
        }
        let mut number = StorageDeviceNumber::default();
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                std::ptr::null(),
                0,
                &mut number as *mut _ as *mut c_void,
                std::mem::size_of::<StorageDeviceNumber>() as DWORD,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        unsafe { CloseHandle(handle) };
        if ok != 0 && number.device_number == target_number {
            let info = devnode_info(devinfo.DevInst);
            found = Some((devinfo.DevInst, info, target_number));
            break;
        }
    }
    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(h);
    }
    found.ok_or_else(|| format!("找不到 {drive} 对应的物理磁盘设备节点（设备号 {target_number}）"))
}

/// 查询盘符对应的磁盘 devnode、父设备链、移除策略，并选择 CM_Request_Device_Eject 目标节点。
pub fn ejection_info(drive: &str) -> Result<EjectionInfo, String> {
    let d = drive.trim_end_matches('\\').trim_end_matches(':');
    let drive_name = format!("{d}:");
    let (disk_node, disk, device_number) = find_disk_devnode(&drive_name)?;
    let mut ancestors = Vec::new();
    let mut cur = disk_node;
    for _ in 0..8 {
        let mut parent = 0u32;
        let cr = unsafe { CM_Get_Parent(&mut parent, cur, 0) };
        if cr != CR_SUCCESS || parent == 0 || parent == cur || ancestors.iter().any(|n: &DevNodeInfo| n.devnode == parent) {
            break;
        }
        ancestors.push(devnode_info(parent));
        cur = parent;
    }
    // 与微软示例/Calibre eject.c 一致：对磁盘设备的父设备节点调用 CM_Request_Device_Eject；
    // 对 USB 存储来说父节点是 USB 设备，能一次弹出整块磁盘（含多分区 Ventoy）。
    let target_devnode = ancestors.first().map(|n| n.devnode).unwrap_or(disk_node);
    Ok(EjectionInfo {
        drive: drive_name,
        device_number,
        disk,
        ancestors,
        target_devnode,
    })
}

/// 安全弹出指定盘符所在的整个可移动设备（用户显式调用；固定内部磁盘会被拒绝）。
/// 成功返回弹出的设备信息；被拒绝时返回包含 PNP veto 类型/占用者名称的错误。
pub fn eject_volume(drive: &str) -> Result<EjectionInfo, String> {
    let vol = volume_by_drive(drive).ok_or_else(|| format!("找不到盘符 {drive} 对应的卷"))?;
    if !(vol.removable || vol.usb_bus) {
        return Err(format!(
            "{} 是 {} 内部磁盘，拒绝执行安全弹出（只允许可移动盘或 USB 总线磁盘）",
            vol.drive, vol.drive_type
        ));
    }
    let info = ejection_info(&vol.drive)?;
    let mut veto = PNP_VETO_TYPE(0);
    let mut veto_name = [0u16; 260];
    let cr = unsafe {
        CM_Request_Device_EjectW(
            info.target_devnode,
            Some(&mut veto as *mut PNP_VETO_TYPE),
            Some(&mut veto_name[..]),
            0,
        )
    };
    if cr == CR_SUCCESS {
        return Ok(info);
    }
    let end = veto_name.iter().position(|&c| c == 0).unwrap_or(veto_name.len());
    let name = String::from_utf16_lossy(&veto_name[..end]);
    let reason = match cr {
        CR_REMOVE_VETOED => {
            if name.is_empty() {
                format!("系统拒绝弹出（{}）", veto_label(veto))
            } else {
                format!("系统拒绝弹出（{}）：{}", veto_label(veto), name.trim())
            }
        }
        CR_ACCESS_DENIED => "权限不足（可能需要在管理员 PowerShell 中重试）".to_string(),
        CR_INVALID_DEVNODE | CR_NO_SUCH_DEVNODE => "设备节点已失效（可能已拔出）".to_string(),
        _ => format!("CONFIGRET {:#x}（{}）", cr.0, veto_label(veto)),
    };
    Err(format!(
        "安全弹出 {} 失败：{reason}；目标节点 {}",
        vol.drive,
        info.target_node().instance_id
    ))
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
        let candidate_usb = t == DRIVE_REMOVABLE || bus_type == Some(BUS_TYPE_USB);
        let removal_policy = if candidate_usb {
            ejection_info(&drive).ok().and_then(|info| info.removal_policy())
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
            removal_policy,
        });
    }
    out
}

/// 按盘符（"E" 或 "E:"）找卷
pub fn volume_by_drive(drive: &str) -> Option<Volume> {
    let d = drive.trim_end_matches('\\').trim_end_matches(':');
    volumes().into_iter().find(|v| v.drive.eq_ignore_ascii_case(&format!("{d}:")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ejection_info_uses_usb_parent_and_reports_policy() {
        let disk = DevNodeInfo {
            devnode: 3,
            instance_id: "USBSTOR\\DISK".into(),
            capabilities: Some(16),
            removable: false,
            removal_policy: Some(3),
        };
        let parent = DevNodeInfo {
            devnode: 4,
            instance_id: "USB\\VID_0930&PID_6544".into(),
            capabilities: Some(148),
            removable: true,
            removal_policy: Some(3),
        };
        let info = EjectionInfo {
            drive: "F:".into(),
            device_number: 2,
            disk,
            ancestors: vec![parent],
            target_devnode: 4,
        };
        assert_eq!(info.target_node().devnode, 4);
        assert!(info.target_node().instance_id.starts_with("USB\\VID_"));
        assert_eq!(info.removal_policy(), Some(3));
        assert_eq!(policy_label(3), "快速删除（默认可直接拔出）");
    }
}
