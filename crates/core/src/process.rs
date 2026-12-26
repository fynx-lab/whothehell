//! 进程名快照（Toolhelp，免提权）。与 spikes/spike0 里验证过的实现相同。
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::ffi::c_void;

type HANDLE = *mut c_void;
type BOOL = i32;
type DWORD = u32;

const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

#[repr(C)]
struct ProcessEntry32W {
    dwSize: DWORD,
    cntUsage: DWORD,
    th32ProcessID: DWORD,
    th32DefaultHeapID: usize,
    th32ModuleID: DWORD,
    cntThreads: DWORD,
    th32ParentProcessID: DWORD,
    pcPriClassBase: i32,
    dwFlags: DWORD,
    szExeFile: [u16; 260],
}

impl Default for ProcessEntry32W {
    fn default() -> Self {
        let mut v: Self = unsafe { std::mem::zeroed() };
        v.dwSize = std::mem::size_of::<Self>() as DWORD;
        v
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> HANDLE;
    fn Process32FirstW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn Process32NextW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn CloseHandle(h: HANDLE) -> BOOL;
}

fn utf16_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// pid → exe 名（含 0 = System Idle Process、4 = System）
pub fn names() -> HashMap<u32, String> {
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
