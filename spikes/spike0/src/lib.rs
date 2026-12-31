//! Whothehell Phase 0 — 共享 Win32/NT FFI 声明。
//!
//! 设计约束：
//! - **零外部依赖**（不引 windows-sys/windows crate），纯 `extern "system"` 声明，全部按 x64 布局手写；
//! - kernel32 直接静态链接（Rust std 已经链了它）；ntdll / rstrtmgr 走 `LoadLibraryW + GetProcAddress`，
//!   不依赖 SDK 的 import lib 是否在默认搜索路径里，也方便后续做 API 缺失降级。
#![allow(non_snake_case, non_upper_case_globals, dead_code, clippy::all)]

use std::ffi::c_void;
use std::sync::OnceLock;

pub type HANDLE = *mut c_void;

/// 跨线程传递句柄用的包装（裸指针默认不是 Send）
#[derive(Clone, Copy)]
pub struct SendHandle(pub HANDLE);
unsafe impl Send for SendHandle {}
pub type BOOL = i32;
pub type DWORD = u32;
pub type ULONG = u32;
pub type NTSTATUS = i32;
pub type WCHAR = u16;
pub type PWSTR = *mut u16;
pub type LPCWSTR = *const u16;

pub const STATUS_SUCCESS: NTSTATUS = 0;
pub const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = 0xC000_0004_u32 as i32;
pub const STATUS_BUFFER_OVERFLOW: NTSTATUS = 0x8000_0005_u32 as i32;

pub const PROCESS_DUP_HANDLE: DWORD = 0x0040;
pub const DUPLICATE_SAME_ACCESS: DWORD = 0x0000_0002;
pub const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;

pub const FILE_READ_ATTRIBUTES: DWORD = 0x0080;
pub const FILE_SHARE_ALL: DWORD = 0x0000_0007;
pub const OPEN_EXISTING: DWORD = 3;
pub const FILE_FLAG_BACKUP_SEMANTICS: DWORD = 0x0200_0000;
pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

/// `GetFileInformationByHandleEx` 的 `FileIdInfo`
pub const FileIdInfo: i32 = 18;

extern "system" {
    pub fn CloseHandle(h: HANDLE) -> BOOL;
    pub fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> HANDLE;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn DuplicateHandle(
        src_process: HANDLE,
        src_handle: HANDLE,
        dst_process: HANDLE,
        dst_handle: *mut HANDLE,
        access: DWORD,
        inherit: BOOL,
        options: DWORD,
    ) -> BOOL;
    pub fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> HANDLE;
    pub fn Process32FirstW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    pub fn Process32NextW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    pub fn TerminateThread(thread: HANDLE, exit_code: DWORD) -> BOOL;
    pub fn CreateFileW(
        name: LPCWSTR,
        access: DWORD,
        share: DWORD,
        security: *mut c_void,
        disposition: DWORD,
        flags: DWORD,
        template: HANDLE,
    ) -> HANDLE;
    pub fn GetFileInformationByHandleEx(
        file: HANDLE,
        class: i32,
        info: *mut c_void,
        size: DWORD,
    ) -> BOOL;
    pub fn GetFinalPathNameByHandleW(file: HANDLE, buf: PWSTR, len: DWORD, flags: DWORD) -> DWORD;
    pub fn LoadLibraryW(name: LPCWSTR) -> *mut c_void;
    pub fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

// ---------------------------------------------------------------------------
// 结构体（全部按 x64 布局；有 size_of 断言在 `sanity_checks()` 里）
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UnicodeString {
    pub Length: u16,
    pub MaximumLength: u16,
    pub Buffer: PWSTR,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProcessEntry32W {
    pub dwSize: DWORD,
    pub cntUsage: DWORD,
    pub th32ProcessID: DWORD,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: DWORD,
    pub cntThreads: DWORD,
    pub th32ParentProcessID: DWORD,
    pub pcPriClassBase: i32,
    pub dwFlags: DWORD,
    pub szExeFile: [WCHAR; 260],
}

impl Default for ProcessEntry32W {
    fn default() -> Self {
        // SAFETY: 全零是合法初值（指针为 null、数组为 0）。
        let mut v: Self = unsafe { std::mem::zeroed() };
        v.dwSize = std::mem::size_of::<Self>() as DWORD;
        v
    }
}

/// `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX`
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HandleEntryEx {
    pub Object: usize,
    pub UniqueProcessId: usize,
    pub HandleValue: usize,
    pub GrantedAccess: ULONG,
    pub CreatorBackTraceIndex: u16,
    pub ObjectTypeIndex: u16,
    pub HandleAttributes: ULONG,
    pub Reserved: ULONG,
}

/// `SYSTEM_HANDLE_INFORMATION_EX`（变长尾部）
#[repr(C)]
pub struct HandleInfoEx {
    pub NumberOfHandles: usize,
    pub Reserved: usize,
    pub Handles: [HandleEntryEx; 1],
}

/// `FILE_ID_INFO`
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct FileIdInfoData {
    pub VolumeSerialNumber: u64,
    pub FileId: [u8; 16],
}

/// `OBJECT_TYPE_INFORMATION`（OBJECT_TYPES_INFORMATION 里的定长头部）
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ObjectTypeInformation {
    pub TypeName: UnicodeString,
    pub TotalNumberOfObjects: ULONG,
    pub TotalNumberOfHandles: ULONG,
    pub TotalPagedPoolUsage: ULONG,
    pub TotalNonPagedPoolUsage: ULONG,
    pub TotalNamePoolUsage: ULONG,
    pub TotalHandleTableUsage: ULONG,
    pub HighWaterNumberOfObjects: ULONG,
    pub HighWaterNumberOfHandles: ULONG,
    pub HighWaterPagedPoolUsage: ULONG,
    pub HighWaterNonPagedPoolUsage: ULONG,
    pub HighWaterNamePoolUsage: ULONG,
    pub HighWaterHandleTableUsage: ULONG,
    pub InvalidAttributes: ULONG,
    pub GenericMapping: [ULONG; 4],
    pub ValidAccessMask: ULONG,
    pub SecurityRequired: u8,
    pub MaintainHandleCount: u8,
    pub TypeIndex: u8,
    pub ReservedByte: u8,
    pub PoolType: ULONG,
    pub DefaultPagedPoolCharge: ULONG,
    pub DefaultNonPagedPoolCharge: ULONG,
}

// ---------------------------------------------------------------------------
// 动态解析 ntdll / rstrtmgr 导出
// ---------------------------------------------------------------------------

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

pub fn load_proc(dll: &str, func: &str) -> *mut c_void {
    let dll_w = wide(dll);
    let module = unsafe { LoadLibraryW(dll_w.as_ptr()) };
    if module.is_null() {
        panic!("LoadLibraryW({dll}) failed");
    }
    let name = format!("{func}\0");
    let p = unsafe { GetProcAddress(module, name.as_ptr()) };
    if p.is_null() {
        panic!("GetProcAddress({dll}!{func}) failed");
    }
    p
}

pub type NtQuerySystemInformationFn =
    unsafe extern "system" fn(ULONG, *mut c_void, ULONG, *mut ULONG) -> NTSTATUS;
pub type NtQueryObjectFn =
    unsafe extern "system" fn(HANDLE, ULONG, *mut c_void, ULONG, *mut ULONG) -> NTSTATUS;
pub type NtPowerInformationFn =
    unsafe extern "system" fn(ULONG, *mut c_void, ULONG, *mut c_void, ULONG) -> NTSTATUS;

pub fn nt_query_system_information() -> NtQuerySystemInformationFn {
    static F: OnceLock<usize> = OnceLock::new();
    let p = *F.get_or_init(|| load_proc("ntdll.dll", "NtQuerySystemInformation") as usize);
    unsafe { std::mem::transmute(p) }
}

pub fn nt_query_object() -> NtQueryObjectFn {
    static F: OnceLock<usize> = OnceLock::new();
    let p = *F.get_or_init(|| load_proc("ntdll.dll", "NtQueryObject") as usize);
    unsafe { std::mem::transmute(p) }
}

pub fn nt_power_information() -> NtPowerInformationFn {
    static F: OnceLock<usize> = OnceLock::new();
    let p = *F.get_or_init(|| load_proc("ntdll.dll", "NtPowerInformation") as usize);
    unsafe { std::mem::transmute(p) }
}

// ---------------------------------------------------------------------------
// 小工具
// ---------------------------------------------------------------------------

/// UTF-16（带/不带 NUL）→ String
pub fn utf16_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// 固定缓冲里取 NUL 结尾的宽字符串指针
pub fn wstr_to_string(p: LPCWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while len < 4096 {
        let c = unsafe { *p.add(len) };
        if c == 0 {
            break;
        }
        len += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

pub fn to_wide_nul(s: &str) -> Vec<u16> {
    wide(s)
}

pub fn last_error() -> DWORD {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as DWORD
}

/// 进程表：pid → exe 名（Toolhelp 快照，免提权）
pub fn process_names() -> std::collections::HashMap<u32, String> {
    use std::collections::HashMap;
    let mut map = HashMap::new();
    map.insert(0u32, "System Idle Process".to_string());
    map.insert(4u32, "System".to_string());
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return map;
        }
        let mut e = ProcessEntry32W::default();
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                map.insert(e.th32ProcessID, utf16_to_string(&e.szExeFile));
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

/// `sanity_checks` 里做结构体尺寸自检，跑 spike 时先打印，
/// 布局不对会立刻暴露（结构体错了意味着数据全垃圾）。
pub fn layout_report() -> Vec<(&'static str, usize, usize)> {
    vec![
        ("UnicodeString", std::mem::size_of::<UnicodeString>(), 16),
        ("HandleEntryEx", std::mem::size_of::<HandleEntryEx>(), 40),
        ("ProcessEntry32W", std::mem::size_of::<ProcessEntry32W>(), 568),
        ("FileIdInfoData", std::mem::size_of::<FileIdInfoData>(), 24),
        ("ObjectTypeInformation", std::mem::size_of::<ObjectTypeInformation>(), 104),
    ]
}
