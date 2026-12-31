//! M1 — 「谁占着这个文件 / 文件夹」：Restart Manager（通道 A）+ 句柄表深扫（通道 B）。
//!
//! 从 `spikes/spike0/src/bin/handlescan.rs` 移植（那套逻辑已在 Win11 26300 与 Win10 19044 双基线验证，
//! 见 docs/spikes/handle-scan.md 与 docs/spikes/win10-baseline.md）。要点：
//! - 通道 A（Restart Manager，官方，约 0.3–0.5 s）能报出运行中的 exe / 已加载模块 / 部分只读打开；
//!  目录不受支持（rc=5），交给通道 B；结果与通道 B 合并去重，`HolderSource` 标明来源。
//! - 通道 B 只查 `ObjectTypeIndex == File` 的句柄（索引**运行时解析**：Win11=42、Win10=37）；
//! - 身份匹配用 `(卷序列号 + FileId)`，**不做字符串比路径**；
//! - 可能阻塞的调用（`GetFileInformationByHandleEx(FileIdInfo)`、`NtQueryObject(ObjectName)`）都在
//!   独立工作线程里跑，主线程 `recv_timeout(50 ms)`，超时 `TerminateThread` 后重建线程；
//! - **按 PID 熔断**：同一 PID 超时 3 次后跳过它剩下的句柄（单个进程可有上百个阻塞句柄）；
//!   原先阈值 1 在 GitHub runner 上实测漏报（同一 PID 的 2 个句柄超时排在真正占用句柄之前）。
//! - `GrantedAccess` 黑名单只在“取名优化”里用，**不能**用于 find 必经路径（会漏报，实测 0x12019F 是写锁掩码）；
//! - 非管理员打不开的进程句柄如实计数（`open_failed`），UI 要提示“结果可能不全”。
//!
//! 生产隔离：plan D5 要求深扫走**子进程**隔离；`find_holders_subprocess` /
//! `run_scan_worker` 是 GUI、CLI 与提权重扫共用的生产路径。

#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[allow(dead_code)] // 只给  类“纯优化”场景用，find 的必经路径不能用（会漏报）
const BAD_ACCESS: [u32; 3] = [0x0012_019F, 0x0012_0189, 0x001A_019F];
const PER_PROBE_TIMEOUT: Duration = Duration::from_millis(50);
const MAX_PID_TIMEOUTS: u32 = 3;

// ---------------------------------------------------------------------------
// FFI
// ---------------------------------------------------------------------------

type HANDLE = *mut c_void;
type BOOL = i32;
type DWORD = u32;
type ULONG = u32;
type NTSTATUS = i32;
type PWSTR = *mut u16;
type LPCWSTR = *const u16;

const STATUS_SUCCESS: NTSTATUS = 0;
const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = 0xC000_0004_u32 as i32;
const STATUS_BUFFER_OVERFLOW: NTSTATUS = 0x8000_0005_u32 as i32;
const PROCESS_DUP_HANDLE: DWORD = 0x0040;
const DUPLICATE_SAME_ACCESS: DWORD = 0x0000_0002;
const FILE_READ_ATTRIBUTES: DWORD = 0x0080;
const FILE_SHARE_ALL: DWORD = 0x0000_0007;
const OPEN_EXISTING: DWORD = 3;
const FILE_FLAG_BACKUP_SEMANTICS: DWORD = 0x0200_0000;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
const FILE_ID_INFO_CLASS: i32 = 18;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UnicodeString {
    Length: u16,
    MaximumLength: u16,
    Buffer: PWSTR,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HandleEntryEx {
    Object: usize,
    UniqueProcessId: usize,
    HandleValue: usize,
    GrantedAccess: ULONG,
    CreatorBackTraceIndex: u16,
    ObjectTypeIndex: u16,
    HandleAttributes: ULONG,
    Reserved: ULONG,
}

#[repr(C)]
struct HandleInfoEx {
    NumberOfHandles: usize,
    Reserved: usize,
    Handles: [HandleEntryEx; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FileIdInfoData {
    VolumeSerialNumber: u64,
    FileId: [u8; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileIdentity {
    Extended(FileIdInfoData),
    /// GetFileInformationByHandle supports volumes whose FileIdInfo query returns ERROR_INVALID_PARAMETER.
    Legacy { serial: u32, index: u64 },
}

impl FileIdentity {
    fn serial(self) -> u32 {
        match self {
            Self::Extended(info) => info.VolumeSerialNumber as u32,
            Self::Legacy { serial, .. } => serial,
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Extended(info) => format!("vol={:#x} id={}", info.VolumeSerialNumber, hex(&info.FileId)),
            Self::Legacy { serial, index } => format!("vol={serial:#x} legacy-index={index:#x}"),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectTypeInformation {
    TypeName: UnicodeString,
    TotalNumberOfObjects: ULONG,
    TotalNumberOfHandles: ULONG,
    TotalPagedPoolUsage: ULONG,
    TotalNonPagedPoolUsage: ULONG,
    TotalNamePoolUsage: ULONG,
    TotalHandleTableUsage: ULONG,
    HighWaterNumberOfObjects: ULONG,
    HighWaterNumberOfHandles: ULONG,
    HighWaterPagedPoolUsage: ULONG,
    HighWaterNonPagedPoolUsage: ULONG,
    HighWaterNamePoolUsage: ULONG,
    HighWaterHandleTableUsage: ULONG,
    InvalidAttributes: ULONG,
    GenericMapping: [ULONG; 4],
    ValidAccessMask: ULONG,
    SecurityRequired: u8,
    MaintainHandleCount: u8,
    TypeIndex: u8,
    ReservedByte: u8,
    PoolType: ULONG,
    DefaultPagedPoolCharge: ULONG,
    DefaultNonPagedPoolCharge: ULONG,
}

#[link(name = "kernel32")]
extern "system" {
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> HANDLE;
    fn GetCurrentProcess() -> HANDLE;
    fn DuplicateHandle(
        src_process: HANDLE,
        src_handle: HANDLE,
        dst_process: HANDLE,
        dst_handle: *mut HANDLE,
        access: DWORD,
        inherit: BOOL,
        options: DWORD,
    ) -> BOOL;
    fn TerminateThread(thread: HANDLE, exit_code: DWORD) -> BOOL;
    fn CreateFileW(
        name: LPCWSTR,
        access: DWORD,
        share: DWORD,
        security: *mut c_void,
        disposition: DWORD,
        flags: DWORD,
        template: HANDLE,
    ) -> HANDLE;
    fn GetFileInformationByHandleEx(file: HANDLE, class: i32, info: *mut c_void, size: DWORD) -> BOOL;
    fn GetFileInformationByHandle(file: HANDLE, info: *mut c_void) -> BOOL;
    fn LoadLibraryW(name: LPCWSTR) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

type NtQuerySystemInformationFn = unsafe extern "system" fn(ULONG, *mut c_void, ULONG, *mut ULONG) -> NTSTATUS;
type NtQueryObjectFn = unsafe extern "system" fn(HANDLE, ULONG, *mut c_void, ULONG, *mut ULONG) -> NTSTATUS;

fn load_proc(dll: &str, func: &str) -> Option<*mut c_void> {
    let mut dll_w: Vec<u16> = dll.encode_utf16().collect();
    dll_w.push(0);
    let module = unsafe { LoadLibraryW(dll_w.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let name = format!("{func}\0");
    let p = unsafe { GetProcAddress(module, name.as_ptr()) };
    if p.is_null() { None } else { Some(p) }
}

fn nqsi() -> Option<NtQuerySystemInformationFn> {
    load_proc("ntdll.dll", "NtQuerySystemInformation").map(|p| unsafe { std::mem::transmute(p) })
}

fn nqo() -> Option<NtQueryObjectFn> {
    load_proc("ntdll.dll", "NtQueryObject").map(|p| unsafe { std::mem::transmute(p) })
}

// ---------------------------------------------------------------------------
// 通道 A：Restart Manager（rstrtmgr.dll，动态解析）
// 官方 API：快（数百 ms），能报出运行中的 exe / 已加载模块 / 部分只读打开；
// 对目录不支持（RmRegisterResources 返回 5），仍由句柄深扫覆盖。
// ---------------------------------------------------------------------------

type UINT = u32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RmUniqueProcess {
    dwProcessId: DWORD,
    ProcessStartTime: [DWORD; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    Process: RmUniqueProcess,
    strAppName: [u16; 256],
    strServiceShortName: [u16; 64],
    ApplicationType: i32,
    AppStatus: ULONG,
    TSSessionId: DWORD,
    bRestartable: BOOL,
}

impl Default for RmProcessInfo {
    fn default() -> Self {
        let mut v: Self = unsafe { std::mem::zeroed() };
        v.ApplicationType = -1;
        v
    }
}

type RmStartSessionFn = unsafe extern "system" fn(*mut DWORD, DWORD, *mut u16) -> DWORD;
type RmRegisterResourcesFn =
    unsafe extern "system" fn(DWORD, UINT, *const LPCWSTR, UINT, *const RmUniqueProcess, UINT, *const LPCWSTR) -> DWORD;
type RmGetListFn = unsafe extern "system" fn(DWORD, *mut UINT, *mut UINT, *mut RmProcessInfo, *mut DWORD) -> DWORD;
type RmEndSessionFn = unsafe extern "system" fn(DWORD) -> DWORD;

#[derive(Clone, Debug)]
struct RmHit {
    pid: u32,
    process: String,
    service: String,
    application_type: i32,
}

#[derive(Clone, Debug, Default)]
struct RmResult {
    hits: Vec<RmHit>,
    ms: f64,
    error: Option<String>,
}

fn utf16_fixed(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn restart_manager(path: &str) -> RmResult {
    let started = Instant::now();
    let mut out = RmResult::default();
    // Restart Manager 对目录返回 ERROR_ACCESS_DENIED，不当作故障，交给句柄深扫。
    if std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false) {
        out.ms = started.elapsed().as_secs_f64() * 1000.0;
        out.error = Some("目录不受 Restart Manager 支持（已用句柄深扫）".into());
        return out;
    }
    let (Some(p_start), Some(p_reg), Some(p_get), Some(p_end)) = (
        load_proc("rstrtmgr.dll", "RmStartSession"),
        load_proc("rstrtmgr.dll", "RmRegisterResources"),
        load_proc("rstrtmgr.dll", "RmGetList"),
        load_proc("rstrtmgr.dll", "RmEndSession"),
    ) else {
        out.ms = started.elapsed().as_secs_f64() * 1000.0;
        out.error = Some("无法加载 Restart Manager（rstrtmgr.dll）".into());
        return out;
    };
    let f_start: RmStartSessionFn = unsafe { std::mem::transmute(p_start) };
    let f_reg: RmRegisterResourcesFn = unsafe { std::mem::transmute(p_reg) };
    let f_get: RmGetListFn = unsafe { std::mem::transmute(p_get) };
    let f_end: RmEndSessionFn = unsafe { std::mem::transmute(p_end) };

    let mut session: DWORD = 0;
    let mut key = [0u16; 33];
    let rc = unsafe { f_start(&mut session, 0, key.as_mut_ptr()) };
    if rc != 0 {
        out.ms = started.elapsed().as_secs_f64() * 1000.0;
        out.error = Some(format!("RmStartSession 失败（错误码 {rc}）"));
        return out;
    }

    let file = wide(path);
    let ptrs = [file.as_ptr() as LPCWSTR];
    let rc = unsafe { f_reg(session, 1, ptrs.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) };
    if rc != 0 {
        unsafe { f_end(session) };
        out.ms = started.elapsed().as_secs_f64() * 1000.0;
        out.error = Some(format!("RmRegisterResources 失败（错误码 {rc}）"));
        return out;
    }

    let mut needed: UINT = 0;
    let mut count: UINT = 0;
    let mut reasons: DWORD = 0;
    let mut rc = unsafe { f_get(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reasons) };
    let mut list: Vec<RmProcessInfo> = Vec::new();
    if rc == 234 {
        // ERROR_MORE_DATA：先拿数量，再按所需容量取列表。
        let cap = needed.max(count);
        list = vec![RmProcessInfo::default(); cap as usize];
        count = cap;
        rc = unsafe { f_get(session, &mut needed, &mut count, list.as_mut_ptr(), &mut reasons) };
        if rc == 0 {
            list.truncate(count as usize);
        } else {
            list.clear();
            out.error = Some(format!("RmGetList 失败（错误码 {rc}）"));
        }
    } else if rc != 0 {
        out.error = Some(format!("RmGetList 失败（错误码 {rc}）"));
    }
    unsafe { f_end(session) };

    for p in &list {
        let app = utf16_fixed(&p.strAppName);
        let service = utf16_fixed(&p.strServiceShortName);
        let process = if !app.trim().is_empty() {
            app.trim().to_string()
        } else if !service.trim().is_empty() {
            service.trim().to_string()
        } else {
            "?".into()
        };
        out.hits.push(RmHit {
            pid: p.Process.dwProcessId,
            process,
            service: service.trim().to_string(),
            application_type: p.ApplicationType,
        });
    }
    out.ms = started.elapsed().as_secs_f64() * 1000.0;
    out
}

// ---------------------------------------------------------------------------
// 公开类型
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderSource {
    /// 仅句柄表深扫命中
    Handle,
    /// 仅 Restart Manager 报告（典型：运行中的 exe / 已加载 DLL，没有 File 句柄可扫）
    RestartManager,
    /// 两条通道都命中
    Both,
}

impl HolderSource {
    pub fn as_str(self) -> &'static str {
        match self {
            HolderSource::Handle => "handle",
            HolderSource::RestartManager => "rm",
            HolderSource::Both => "both",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "rm" => HolderSource::RestartManager,
            "both" => HolderSource::Both,
            _ => HolderSource::Handle,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Holder {
    pub pid: u32,
    pub process: String,
    pub handle: usize,
    pub access: u32,
    pub object_name: String,
    pub source: HolderSource,
    /// 句柄指向目录时为 Some(true)；仅对匹配到的句柄查询，且同样在可控超时的 probe 线程里做
    pub is_dir: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct FindReport {
    pub target: String,
    pub file_id: String,
    pub holders: Vec<Holder>,
    pub candidates: usize,
    pub dup_failed: usize,
    pub open_failed: usize,
    pub timeouts: usize,
    pub circuit_pids: usize,
    pub circuit_skipped: usize,
    /// 被熔断（跳过）的 PID 与它触发超时的样本，UI 要如实提示「这些进程的句柄没查完」
    pub timeout_samples: Vec<(u32, String, usize, u32)>,
    /// 打不开的进程示例（去重，最多 12 个）：(pid, 进程名)
    pub open_failed_pids: Vec<(u32, String)>,
    pub elapsed_ms: f64,
    /// 通道 A（Restart Manager）是否成功执行（目录不支持，卷级扫描也不适用）
    pub rm_checked: bool,
    /// Restart Manager 原始返回的进程数（与深扫合并前）
    pub rm_hits: usize,
    pub rm_ms: f64,
    pub rm_error: Option<String>,
    pub error: Option<String>,
    /// 被用户取消（子进程被 kill）
    pub cancelled: bool,
}

// ---------------------------------------------------------------------------
// 句柄表枚举 / 类型索引映射
// ---------------------------------------------------------------------------

fn enumerate_handles() -> Vec<HandleEntryEx> {
    let Some(f) = nqsi() else { return Vec::new() };
    let mut size: usize = 4 << 20;
    for _ in 0..8 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let mut ret: ULONG = 0;
        let st = unsafe { f(64, buf.as_mut_ptr() as *mut c_void, size as ULONG, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW {
            size = (ret as usize).max(size * 2);
            continue;
        }
        if st != STATUS_SUCCESS {
            return Vec::new();
        }
        let hdr = buf.as_ptr() as *const HandleInfoEx;
        let count = unsafe { (*hdr).NumberOfHandles };
        let ptr = unsafe { (*hdr).Handles.as_ptr() };
        return unsafe { std::slice::from_raw_parts(ptr, count) }.to_vec();
    }
    Vec::new()
}

/// ObjectTypeIndex → 类型名（`NtQueryObject(ObjectTypesInformation=3)`）
fn object_type_map() -> HashMap<u16, String> {
    let Some(f) = nqo() else { return HashMap::new() };
    let mut size: usize = 256 << 10;
    for _ in 0..6 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let mut ret: ULONG = 0;
        let st = unsafe { f(std::ptr::null_mut(), 3, buf.as_mut_ptr() as *mut c_void, size as ULONG, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW {
            size = (ret as usize).max(size * 2);
            continue;
        }
        if st != STATUS_SUCCESS {
            return HashMap::new();
        }
        let mut map = HashMap::new();
        let n = unsafe { *(buf.as_ptr() as *const ULONG) } as usize;
        let mut off = 8usize;
        for _ in 0..n {
            if off + 104 > buf.len() {
                break;
            }
            let info = unsafe { *(buf.as_ptr().add(off) as *const ObjectTypeInformation) };
            let name = if info.TypeName.Buffer.is_null() || info.TypeName.Length == 0 {
                String::new()
            } else {
                let s = unsafe { std::slice::from_raw_parts(info.TypeName.Buffer, (info.TypeName.Length / 2) as usize) };
                String::from_utf16_lossy(s)
            };
            map.insert(info.TypeIndex as u16, name);
            let stride = 104 + ((info.TypeName.MaximumLength as usize + 7) & !7);
            off += stride;
        }
        return map;
    }
    HashMap::new()
}

fn file_type_index() -> Option<u16> {
    object_type_map().into_iter().find(|(_, v)| v == "File").map(|(k, _)| k)
}

// ---------------------------------------------------------------------------
// 可超时的工作线程（FileId 探测 / 取名）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}

#[derive(Clone, Default)]
struct ProbeResult {
    id: Option<FileIdentity>,
    name: Option<String>,
    is_dir: Option<bool>,
}
const WANT_NAME: u8 = 1;
const WANT_FILEID: u8 = 2;
const WANT_DIR: u8 = 4;

struct Probe {
    jobs: Option<mpsc::SyncSender<(SendHandle, u8)>>,
    results: Option<mpsc::Receiver<ProbeResult>>,
    raw_thread: Option<HANDLE>,
}

impl Probe {
    fn new() -> Self {
        let mut q = Probe { jobs: None, results: None, raw_thread: None };
        q.spawn_worker();
        q
    }

    fn spawn_worker(&mut self) {
        let (job_tx, job_rx) = mpsc::sync_channel::<(SendHandle, u8)>(0);
        let (res_tx, res_rx) = mpsc::channel::<ProbeResult>();
        let jh = std::thread::Builder::new()
            .name("whothehell-handle-probe".into())
            .spawn(move || {
                while let Ok((SendHandle(h), flags)) = job_rx.recv() {
                    let mut res = ProbeResult::default();
                    if flags & WANT_FILEID != 0 {
                        res.id = file_id_of_handle(h);
                    }
                    if flags & WANT_NAME != 0 {
                        res.name = query_object_name(h);
                    }
                    if flags & WANT_DIR != 0 {
                        res.is_dir = is_directory_handle(h);
                    }
                    if res_tx.send(res).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn probe worker");
        use std::os::windows::io::AsRawHandle;
        self.raw_thread = Some(jh.as_raw_handle() as HANDLE);
        std::mem::forget(jh);
        self.jobs = Some(job_tx);
        self.results = Some(res_rx);
    }

    /// None = 超时（工作线程已被杀并重建）
    fn probe(&mut self, h: HANDLE, flags: u8, timeout: Duration) -> Option<ProbeResult> {
        let tx = match &self.jobs {
            Some(tx) => tx,
            None => return Some(ProbeResult::default()),
        };
        if tx.send((SendHandle(h), flags)).is_err() {
            return Some(ProbeResult::default());
        }
        let rx = self.results.as_ref().unwrap();
        match rx.recv_timeout(timeout) {
            Ok(v) => Some(v),
            Err(_) => {
                if let Some(t) = self.raw_thread.take() {
                    unsafe { TerminateThread(t, 1) };
                }
                self.jobs = None;
                self.results = None;
                self.spawn_worker();
                None
            }
        }
    }
}

fn query_object_name(h: HANDLE) -> Option<String> {
    let f = nqo()?;
    let mut buf: Vec<u8> = vec![0u8; 64 << 10];
    let mut ret: ULONG = 0;
    let st = unsafe { f(h, 1, buf.as_mut_ptr() as *mut c_void, buf.len() as ULONG, &mut ret) };
    if st != STATUS_SUCCESS {
        return None;
    }
    let us = unsafe { *(buf.as_ptr() as *const UnicodeString) };
    if us.Buffer.is_null() || us.Length == 0 {
        return None;
    }
    let s = unsafe { std::slice::from_raw_parts(us.Buffer, (us.Length / 2) as usize) };
    Some(String::from_utf16_lossy(s))
}

fn file_id_of_handle(h: HANDLE) -> Option<FileIdentity> {
    let mut info = FileIdInfoData::default();
    let ok = unsafe {
        GetFileInformationByHandleEx(h, FILE_ID_INFO_CLASS, &mut info as *mut _ as *mut c_void, std::mem::size_of::<FileIdInfoData>() as DWORD)
    };
    if ok != 0 {
        return (info.VolumeSerialNumber != 0 || info.FileId != [0u8; 16])
            .then_some(FileIdentity::Extended(info));
    }
    let error = std::io::Error::last_os_error().raw_os_error();
    // exFAT on the test Ventoy disk returns ERROR_INVALID_PARAMETER (87) for FileIdInfo.
    // Only try the older API for unsupported-information errors; a pipe or denied handle
    // has other errors and must not take an extra potentially blocking call.
    if !matches!(error, Some(87 | 50 | 1)) {
        return None;
    }
    // BY_HANDLE_FILE_INFORMATION is 13 DWORDs. Index 7 = dwVolumeSerialNumber,
    // 11/12 = nFileIndexHigh/Low (Windows SDK fileapi.h).
    let mut legacy = [0u32; 13];
    if unsafe { GetFileInformationByHandle(h, legacy.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let serial = legacy[7];
    let index = (u64::from(legacy[11]) << 32) | u64::from(legacy[12]);
    (serial != 0).then_some(FileIdentity::Legacy { serial, index })
}

fn is_directory_handle(h: HANDLE) -> Option<bool> {
    let mut legacy = [0u32; 13];
    if unsafe { GetFileInformationByHandle(h, legacy.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    // BY_HANDLE_FILE_INFORMATION.dwFileAttributes 在偏移 0，FILE_ATTRIBUTE_DIRECTORY=0x10。
    Some(legacy[0] & 0x10 != 0)
}

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// 目标路径 → FileId（目录用 FILE_FLAG_BACKUP_SEMANTICS 打开）
fn target_file_id(path: &str) -> Result<FileIdentity, String> {
    let w = wide(path);
    let h = unsafe {
        CreateFileW(w.as_ptr(), FILE_READ_ATTRIBUTES, FILE_SHARE_ALL, std::ptr::null_mut(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("打不开目标（GetLastError={}）——路径不存在或没有读属性权限", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)));
    }
    let id = file_id_of_handle(h);
    let error = std::io::Error::last_os_error();
    unsafe { CloseHandle(h) };
    id.ok_or_else(|| format!("取 FileId 失败（GetLastError={error}）"))
}

// ---------------------------------------------------------------------------
// 进程句柄缓存
// ---------------------------------------------------------------------------

struct ProcHandles {
    cache: HashMap<u32, Option<HANDLE>>,
}
impl ProcHandles {
    fn new() -> Self {
        ProcHandles { cache: HashMap::new() }
    }
    fn open(&mut self, pid: u32) -> Option<HANDLE> {
        if let Some(v) = self.cache.get(&pid) {
            return *v;
        }
        let h = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
        let opt = if h.is_null() { None } else { Some(h) };
        self.cache.insert(pid, opt);
        opt
    }
    fn dup(&mut self, pid: u32, handle: usize) -> Option<HANDLE> {
        let ph = self.open(pid)?;
        let mut out: HANDLE = std::ptr::null_mut();
        let ok = unsafe { DuplicateHandle(ph, handle as HANDLE, GetCurrentProcess(), &mut out, 0, 0, DUPLICATE_SAME_ACCESS) };
        if ok == 0 || out.is_null() { None } else { Some(out) }
    }
}
impl Drop for ProcHandles {
    fn drop(&mut self) {
        for (_, h) in self.cache.iter() {
            if let Some(h) = h {
                unsafe { CloseHandle(*h) };
            }
        }
    }
}

// ---------------------------------------------------------------------------
// find_holders —— 主入口（阻塞；UI 在后台线程调用）
// ---------------------------------------------------------------------------

/// 找出「谁占着这个文件 / 文件夹」。返回的报告自带统计（含“结果可能不全”的依据）。
pub fn find_holders(target: &str) -> FindReport {
    find_holders_progress(target, &mut |_, _| {})
}

/// 同 []，但每扫过 ~1000 个候选回调一次进度 
pub fn find_holders_progress(target: &str, progress: &mut dyn FnMut(usize, usize)) -> FindReport {
    let start = Instant::now();
    let mut rep = FindReport { target: target.to_string(), ..Default::default() };

    // 归一化 + 取 FileId
    let canon = std::fs::canonicalize(target)
        .map(|x| x.to_string_lossy().trim_start_matches("\\\\?\\").to_string())
        .unwrap_or_else(|_| target.to_string());
    rep.target = canon.clone();
    let tid = match target_file_id(&canon) {
        Ok(id) => id,
        Err(e) => {
            rep.error = Some(e);
            rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            return rep;
        }
    };
    rep.file_id = tid.describe();
    if matches!(tid, FileIdentity::Legacy { index: 0, .. }) {
        rep.error = Some("文件系统未提供可用于精确匹配的文件 ID；可按盘符执行卷级扫描".into());
        rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        return rep;
    }

    // 通道 A：Restart Manager 先跑（数百 ms），能直接报出运行中的 exe / 已加载模块。
    let rm = restart_manager(&canon);
    scan_into(&mut rep, &start, progress, |id| id == Some(tid));
    apply_rm_result(&mut rep, &rm);
    rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    rep
}

fn apply_rm_result(rep: &mut FindReport, rm: &RmResult) {
    rep.rm_checked = rm.error.is_none();
    rep.rm_hits = rm.hits.len();
    rep.rm_ms = rm.ms;
    rep.rm_error = rm.error.clone();
    let mut rm_seen = HashSet::new();
    for hit in &rm.hits {
        if !rm_seen.insert(hit.pid) {
            continue;
        }
        if let Some(existing) = rep.holders.iter_mut().find(|h| h.pid == hit.pid) {
            existing.source = HolderSource::Both;
            if existing.process == "?" && hit.process != "?" {
                existing.process = hit.process.clone();
            }
        } else {
            let description = if !hit.service.is_empty() {
                format!("Restart Manager：服务 {}（无 File 句柄）", hit.service)
            } else if hit.application_type == 4 {
                "Restart Manager：Explorer 窗口（无 File 句柄可扫）".to_string()
            } else {
                "Restart Manager：运行中的程序或已加载模块（无 File 句柄可扫）".to_string()
            };
            rep.holders.push(Holder {
                pid: hit.pid,
                process: hit.process.clone(),
                handle: 0,
                access: 0,
                object_name: description,
                source: HolderSource::RestartManager,
                is_dir: None,
            });
        }
    }
}

/// 只跑通道 A（Restart Manager）：GUI 用它在深扫子进程启动后先快速展示运行中的 exe /
/// 已加载模块；最终仍由完整深扫结果覆盖/合并。目录或 RM 不支持时返回空。
pub fn find_holders_restart_manager(target: &str) -> FindReport {
    let start = Instant::now();
    let mut rep = FindReport { target: target.to_string(), ..Default::default() };
    let canon = std::fs::canonicalize(target)
        .map(|x| x.to_string_lossy().trim_start_matches("\\\\?\\").to_string())
        .unwrap_or_else(|_| target.to_string());
    rep.target = canon.clone();
    match target_file_id(&canon) {
        Ok(id) => rep.file_id = id.describe(),
        Err(e) => {
            rep.error = Some(e);
            rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            return rep;
        }
    }
    let rm = restart_manager(&canon);
    apply_rm_result(&mut rep, &rm);
    rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    rep
}

/// 卷级扫描（M2 U 盘用）：找出「句柄落在该卷上」的所有持有者。
///  =  返回的卷序列号（=  的低 32 位）。
pub fn find_holders_on_volume(volume_serial: u32, progress: &mut dyn FnMut(usize, usize)) -> FindReport {
    let start = Instant::now();
    let mut rep = FindReport { target: format!("vol:{volume_serial}"), ..Default::default() };
    scan_into(&mut rep, &start, progress, |id| {
        id.map(|i| i.serial() == volume_serial).unwrap_or(false)
    });
    rep
}

pub fn diagnose_pid_file(pid: u32, path: &str) -> String {
    use std::fmt::Write as _;
    let expected = target_file_id(path);
    let mut out = format!("target-id={expected:?}\n");
    let Some(file_idx) = file_type_index() else { return out + "File type index unavailable" };
    let entries = enumerate_handles();
    let candidates: Vec<_> = entries.iter().filter(|e| e.UniqueProcessId == pid as usize && e.ObjectTypeIndex == file_idx).collect();
    let mut procs = ProcHandles::new();
    let opened = procs.open(pid).is_some();
    let _ = writeln!(out, "pid={pid} file-type={file_idx} entries={} opened={opened}", candidates.len());
    let mut q = Probe::new();
    let mut dup_ok = 0;
    let mut ids = 0;
    let mut matches = 0;
    let mut timeouts = 0;
    for e in candidates {
        let Some(dup) = procs.dup(pid, e.HandleValue) else { continue };
        dup_ok += 1;
        let result = q.probe(dup, WANT_FILEID, PER_PROBE_TIMEOUT);
        if let Some(v) = result {
            if let Some(id) = v.id {
                ids += 1;
                if expected.as_ref().is_ok_and(|want| *want == id) {
                    matches += 1;
                    let _ = writeln!(out, "match handle={:#x} identity={id:?}", e.HandleValue);
                } else if ids <= 3 {
                    let _ = writeln!(out, "sample handle={:#x} identity={id:?}", e.HandleValue);
                }
            }
        } else {
            timeouts += 1;
        }
        unsafe { CloseHandle(dup) };
    }
    let _ = writeln!(out, "duplicate={dup_ok} identities={ids} matches={matches} timeouts={timeouts}");
    out
}

/// 并行探测的工作线程数（按 PID 分组，保持同一 PID 的熔断语义不变）。
const SCAN_WORKERS: usize = 4;

#[derive(Clone, Copy)]
struct FileCandidate {
    handle: usize,
    access: u32,
}

#[derive(Default)]
struct ScanLocal {
    holders: Vec<Holder>,
    candidates: usize,
    dup_failed: usize,
    open_failed: usize,
    timeouts: usize,
    circuit_pids: usize,
    circuit_skipped: usize,
    timeout_samples: Vec<(u32, String, usize, u32)>,
    open_failed_pids: Vec<(u32, String)>,
}

/// 一个工作线程处理一组 PID 的全部 File 候选句柄。
fn scan_bucket(
    bucket: Vec<(u32, Vec<FileCandidate>)>,
    names: &HashMap<u32, String>,
    matched: &(dyn Fn(Option<FileIdentity>) -> bool + Sync),
    done: &std::sync::atomic::AtomicUsize,
) -> ScanLocal {
    let mut out = ScanLocal::default();
    let mut procs = ProcHandles::new();
    let mut q = Probe::new();
    let mut name_cache_q = Probe::new();
    let mut pid_timeouts: HashMap<u32, u32> = HashMap::new();
    let mut skip_pids: HashSet<u32> = HashSet::new();
    let mut open_failed_seen: HashSet<u32> = HashSet::new();

    for (pid, items) in bucket {
        for e in items {
            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if skip_pids.contains(&pid) {
                out.circuit_skipped += 1;
                continue;
            }
            out.candidates += 1;
            let dup = match procs.dup(pid, e.handle) {
                Some(h) => h,
                None => {
                    if procs.open(pid).is_none() {
                        out.open_failed += 1;
                        if open_failed_seen.insert(pid) {
                            out.open_failed_pids.push((pid, names.get(&pid).cloned().unwrap_or_else(|| "?".into())));
                        }
                    } else {
                        out.dup_failed += 1;
                    }
                    continue;
                }
            };
            let r = q.probe(dup, WANT_FILEID, PER_PROBE_TIMEOUT);
            let id = match &r {
                Some(x) => x.id,
                None => {
                    out.timeouts += 1;
                    out.timeout_samples.push((pid, names.get(&pid).cloned().unwrap_or_else(|| "?".into()), e.handle, e.access));
                    let c = pid_timeouts.entry(pid).or_insert(0);
                    *c += 1;
                    if *c >= MAX_PID_TIMEOUTS {
                        skip_pids.insert(pid);
                    }
                    unsafe { CloseHandle(dup) };
                    continue;
                }
            };
            if matched(id) {
                let is_dir = match q.probe(dup, WANT_DIR, PER_PROBE_TIMEOUT) {
                    Some(x) => x.is_dir,
                    None => None,
                };
                let obj = match name_cache_q.probe(dup, WANT_NAME, PER_PROBE_TIMEOUT) {
                    Some(x) => x.name.unwrap_or_else(|| "<无名>".into()),
                    None => "<取名超时>".into(),
                };
                out.holders.push(Holder {
                    pid,
                    process: names.get(&pid).cloned().unwrap_or_else(|| "?".into()),
                    handle: e.handle,
                    access: e.access,
                    object_name: obj,
                    source: HolderSource::Handle,
                    is_dir,
                });
            }
            unsafe { CloseHandle(dup) };
        }
    }
    out.circuit_pids = skip_pids.len();
    out
}

/// 句柄表深扫的公共内核：matched 决定一个候选句柄是否算命中（FileId 精确匹配 / 卷序列号匹配）。
fn scan_into(
    rep: &mut FindReport,
    start: &Instant,
    progress: &mut dyn FnMut(usize, usize),
    matched: impl Fn(Option<FileIdentity>) -> bool + Sync,
) {
    let Some(file_idx) = file_type_index() else {
        rep.error = Some("拿不到 File 类型索引（ObjectTypesInformation 解析失败）".into());
        rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        return;
    };
    let entries = enumerate_handles();
    let names = crate::process::names();

    // 按 PID 分组：同一 PID 的超时熔断只在同一工作线程内发生，避免跨线程重复探测阻塞句柄。
    let mut groups: HashMap<u32, Vec<FileCandidate>> = HashMap::new();
    for e in &entries {
        if e.ObjectTypeIndex != file_idx {
            continue;
        }
        let pid = e.UniqueProcessId as u32;
        if pid == 0 {
            continue;
        }
        groups.entry(pid).or_default().push(FileCandidate { handle: e.HandleValue, access: e.GrantedAccess });
    }
    let mut groups_vec: Vec<(u32, Vec<FileCandidate>)> = groups.into_iter().collect();
    groups_vec.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let total: usize = groups_vec.iter().map(|(_, v)| v.len()).sum();

    // 按候选句柄数贪心分桶（大 PID 优先），让阻塞探测耗时尽量均衡。
    let mut buckets: Vec<Vec<(u32, Vec<FileCandidate>)>> = (0..SCAN_WORKERS).map(|_| Vec::new()).collect();
    let mut loads = [0usize; SCAN_WORKERS];
    for g in groups_vec {
        let idx = (0..SCAN_WORKERS).min_by_key(|&i| loads[i]).unwrap_or(0);
        loads[idx] += g.1.len();
        buckets[idx].push(g);
    }

    if total == 0 {
        progress(0, 0);
        rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        return;
    }

    let done = std::sync::atomic::AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel::<ScanLocal>();
    let (locals, worker_panicked): (Vec<ScanLocal>, bool) = std::thread::scope(|scope| {
        let mut joins = Vec::new();
        for bucket in buckets {
            let tx = tx.clone();
            let names_ref = &names;
            let matched_ref = &matched;
            let done_ref = &done;
            joins.push(scope.spawn(move || {
                let local = scan_bucket(bucket, names_ref, matched_ref, done_ref);
                let _ = tx.send(local);
            }));
        }
        drop(tx);
        let expected = joins.len();
        let mut locals = Vec::with_capacity(expected);
        let mut disconnected = false;
        while locals.len() < expected {
            std::thread::sleep(Duration::from_millis(30));
            progress(done.load(std::sync::atomic::Ordering::Relaxed).min(total), total);
            loop {
                match rx.try_recv() {
                    Ok(l) => locals.push(l),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if disconnected {
                break;
            }
        }
        let mut panicked = false;
        for j in joins {
            if j.join().is_err() {
                panicked = true;
            }
        }
        while let Ok(l) = rx.try_recv() {
            locals.push(l);
        }
        (locals, panicked)
    });
    progress(total, total);
    if worker_panicked && rep.error.is_none() {
        rep.error = Some("扫描工作线程异常，结果可能不全".into());
    }

    for l in locals {
        rep.holders.extend(l.holders);
        rep.candidates += l.candidates;
        rep.dup_failed += l.dup_failed;
        rep.open_failed += l.open_failed;
        rep.timeouts += l.timeouts;
        rep.circuit_pids += l.circuit_pids;
        rep.circuit_skipped += l.circuit_skipped;
        rep.timeout_samples.extend(l.timeout_samples);
        rep.open_failed_pids.extend(l.open_failed_pids);
    }
    rep.holders.sort_by(|a, b| {
        a.pid
            .cmp(&b.pid)
            .then_with(|| a.handle.cmp(&b.handle))
            .then_with(|| a.access.cmp(&b.access))
    });
    rep.timeout_samples.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    rep.timeout_samples.truncate(10);
    rep.open_failed_pids.sort_by_key(|x| x.0);
    rep.open_failed_pids.dedup_by_key(|x| x.0);
    rep.open_failed_pids.truncate(12);
    rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
}


fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

// ---------------------------------------------------------------------------
// 诊断用：类型索引表（`handlescan types` 的核心数据）
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct TypeIndexInfo {
    pub types: usize,
    pub file_index: Option<u16>,
    pub handles_total: usize,
}

pub fn type_index_info() -> TypeIndexInfo {
    let map = object_type_map();
    let entries = enumerate_handles();
    TypeIndexInfo {
        types: map.len(),
        file_index: map.into_iter().find(|(_, v)| v == "File").map(|(k, _)| k),
        handles_total: entries.len(),
    }
}

// ---------------------------------------------------------------------------
// 子进程隔离（plan D5）：父进程把「扫哪个路径」交给 ，
// 读它的 stdout（行协议），可取消（kill 子进程）、带进度、崩溃不传染。
// 线程版（find_holders）保留： 的单元测试与将来 CLI 直接用。
// ---------------------------------------------------------------------------

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;

/// 父进程侧：跑一次子进程深扫。
/// - ：置 true → 立即 kill 子进程，返回  的报告；
/// - ：子进程的第 1000/2000/… 个句柄进度。
pub fn find_holders_subprocess(path: &str, cancel: &AtomicBool, on_progress: &mut dyn FnMut(usize, usize)) -> FindReport {
    let start = Instant::now();
    let mut rep = FindReport { target: path.to_string(), ..Default::default() };
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            rep.error = Some(format!("拿不到自身 exe 路径：{e}"));
            return rep;
        }
    };
    let mut child = match std::process::Command::new(&exe)
        .arg("--scan-worker")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            rep.error = Some(format!("起子进程失败：{e}"));
            return rep;
        }
    };
    let (line_tx, line_rx) = std_mpsc::channel::<String>();
    let reader_thread = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if line_tx.send(line).is_err() {
                    break;
                }
            }
        })
    });
    let apply = |line: &str, rep: &mut FindReport| -> bool {
        let mut it = line.split('\t');
        match it.next() {
            Some("TARGET") => rep.target = it.next().unwrap_or("").to_string(),
            Some("FILEID") => rep.file_id = it.next().unwrap_or("").to_string(),
            Some("ERROR") => rep.error = Some(it.next().unwrap_or("").to_string()),
            Some("HOLDER") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let process = it.next().unwrap_or("").to_string();
                let handle = it.next().and_then(|v| usize::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let access = it.next().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let object_name = it.next().unwrap_or("").to_string();
                let source = HolderSource::parse(it.next().unwrap_or("handle").trim());
                let is_dir = match it.next().unwrap_or("-").trim() {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                };
                rep.holders.push(Holder { pid, process, handle, access, object_name, source, is_dir });
            }
            Some("OPENFAIL") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let name = it.next().unwrap_or("").to_string();
                rep.open_failed_pids.push((pid, name));
            }
            Some("RMCHECK") => {
                rep.rm_checked = it.next().unwrap_or("0") == "1";
                rep.rm_hits = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                rep.rm_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                let err = it.next().unwrap_or("");
                if !err.is_empty() { rep.rm_error = Some(err.to_string()); }
            }
            Some("TIMEOUT") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let name = it.next().unwrap_or("").to_string();
                let handle = it.next().and_then(|v| usize::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let access = it.next().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                rep.timeout_samples.push((pid, name, handle, access));
            }
            Some("STATS") => {
                let mut n = || it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                rep.candidates = n();
                let _hits = n();
                rep.open_failed = n();
                rep.dup_failed = n();
                rep.timeouts = n();
                rep.circuit_pids = n();
                rep.circuit_skipped = n();
                rep.elapsed_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                return true;
            }
            _ => {}
        }
        false
    };
    let mut finished = false;
    let mut killed_by_cancel = false;
    let mut killed_by_timeout = false;
    const HARD_TIMEOUT: Duration = Duration::from_secs(15);
    loop {
        // 先把已到的行都吃掉
        while let Ok(line) = line_rx.try_recv() {
            if let Some(rest) = line.strip_prefix("PROGRESS ") {
                let mut p = rest.split(' ');
                let done = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let total = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                on_progress(done, total);
            } else if apply(&line, &mut rep) {
                finished = true;
            }
        }
        if (!finished && start.elapsed() > HARD_TIMEOUT) || (cancel.load(Ordering::SeqCst) && !finished) {
            let _ = child.kill();
            if cancel.load(Ordering::SeqCst) && !finished {
                killed_by_cancel = true;
            } else {
                killed_by_timeout = true;
            }
            // 收尸
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() && rep.error.is_none() {
                    rep.error = Some(format!("扫描子进程退出异常：{status}"));
                }
                break;
            }
            Err(e) => {
                rep.error = Some(format!("等待扫描子进程失败：{e}"));
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
        }
    }
    // 管道读到 EOF 后再收取剩余行；不能靠固定睡 20 ms 猜最后一行是否送达。
    if let Some(reader) = reader_thread {
        let _ = reader.join();
    }
    while let Ok(line) = line_rx.try_recv() {
        if let Some(rest) = line.strip_prefix("PROGRESS ") {
            let mut p = rest.split(' ');
            let done = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let total = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            on_progress(done, total);
        } else if apply(&line, &mut rep) {
            finished = true;
        }
    }
    if killed_by_cancel {
        rep.cancelled = true;
        if rep.error.is_none() {
            rep.error = Some("已取消".into());
        }
    } else if killed_by_timeout {
        if rep.error.is_none() {
            rep.error = Some("整体超时 15 s，已终止子进程（结果不全）".into());
        }
    } else if !finished && rep.error.is_none() {
        rep.error = Some("子进程没有给出 STATS（可能崩溃）".into());
    }
    if rep.elapsed_ms == 0.0 {
        rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    }
    rep
}

/// 子进程侧（）：跑深扫并把结果按行协议写到 stdout。
pub fn run_scan_worker(path: &str) {
    use std::io::Write;
    // 提权父进程创建的 worker 不假设特权位已继承；需要时显式启用 SeDebug。
    if crate::elevate::is_elevated() {
        let _ = crate::elevate::enable_debug_privilege();
    }
    let out = std::io::stdout();
    let mut w = out.lock();
    // "vol:<serial>" → 卷级扫描（M2 U 盘）；否则按路径找占用者
    let rep = if let Some(rest) = path.strip_prefix("vol:") {
        let serial: u32 = rest.trim().parse().unwrap_or(0);
        find_holders_on_volume(serial, &mut |done, total| {
            let _ = writeln!(w, "PROGRESS {done} {total}");
            let _ = w.flush();
        })
    } else {
        find_holders_progress(path, &mut |done, total| {
            let _ = writeln!(w, "PROGRESS {done} {total}");
            let _ = w.flush();
        })
    };
    let _ = w.write_all(wire_text(&rep).as_bytes());
    let _ = w.flush();
}

// ---------------------------------------------------------------------------
// 行协议（子进程 / 提权 worker 共用）：把 FindReport 写成 text，或从 text 解回
// ---------------------------------------------------------------------------

pub fn wire_text(rep: &FindReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("TARGET\t{}\n", rep.target));
    out.push_str(&format!("FILEID\t{}\n", rep.file_id));
    if let Some(e) = &rep.error {
        out.push_str(&format!("ERROR\t{}\n", e.replace('\t', " ").replace('\n', " ")));
    }
    for h in &rep.holders {
        out.push_str(&format!(
            "HOLDER\t{}\t{}\t{:#x}\t{:#x}\t{}\t{}\t{}\n",
            h.pid,
            h.process.replace('\t', " "),
            h.handle,
            h.access,
            h.object_name.replace('\t', " "),
            h.source.as_str(),
            match h.is_dir {
                Some(true) => "1",
                Some(false) => "0",
                None => "-",
            }
        ));
    }
    for (pid, name, handle, access) in &rep.timeout_samples {
        out.push_str(&format!("TIMEOUT\t{}\t{}\t{:#x}\t{:#x}\n", pid, name.replace('\t', " "), handle, access));
    }
    for (pid, name) in &rep.open_failed_pids {
        out.push_str(&format!("OPENFAIL\t{}\t{}\n", pid, name.replace('\t', " ")));
    }
    if rep.rm_checked || rep.rm_hits > 0 || rep.rm_error.is_some() {
        out.push_str(&format!(
            "RMCHECK\t{}\t{}\t{:.3}\t{}\n",
            if rep.rm_checked { 1 } else { 0 },
            rep.rm_hits,
            rep.rm_ms,
            rep.rm_error.as_deref().unwrap_or("").replace('\t', " ").replace('\n', " ")
        ));
    }
    out.push_str(&format!(
        "STATS\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.3}\n",
        rep.candidates,
        rep.holders.len(),
        rep.open_failed,
        rep.dup_failed,
        rep.timeouts,
        rep.circuit_pids,
        rep.circuit_skipped,
        rep.elapsed_ms
    ));
    out
}

pub fn parse_wire_text(text: &str) -> FindReport {
    let mut rep = FindReport::default();
    for line in text.lines() {
        let mut it = line.split('\t');
        match it.next() {
            Some("TARGET") => rep.target = it.next().unwrap_or("").to_string(),
            Some("FILEID") => rep.file_id = it.next().unwrap_or("").to_string(),
            Some("ERROR") => rep.error = Some(it.next().unwrap_or("").to_string()),
            Some("HOLDER") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let process = it.next().unwrap_or("").to_string();
                let handle = it.next().and_then(|v| usize::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let access = it.next().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let object_name = it.next().unwrap_or("").to_string();
                let source = HolderSource::parse(it.next().unwrap_or("handle").trim());
                let is_dir = match it.next().unwrap_or("-").trim() {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                };
                rep.holders.push(Holder { pid, process, handle, access, object_name, source, is_dir });
            }
            Some("TIMEOUT") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let name = it.next().unwrap_or("").to_string();
                let handle = it.next().and_then(|v| usize::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                let access = it.next().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
                rep.timeout_samples.push((pid, name, handle, access));
            }
            Some("OPENFAIL") => {
                let pid = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let name = it.next().unwrap_or("").to_string();
                rep.open_failed_pids.push((pid, name));
            }
            Some("RMCHECK") => {
                rep.rm_checked = it.next().unwrap_or("0") == "1";
                rep.rm_hits = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                rep.rm_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                let err = it.next().unwrap_or("");
                if !err.is_empty() { rep.rm_error = Some(err.to_string()); }
            }
            Some("STATS") => {
                let mut n = || it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                rep.candidates = n();
                let _hits = n();
                rep.open_failed = n();
                rep.dup_failed = n();
                rep.timeouts = n();
                rep.circuit_pids = n();
                rep.circuit_skipped = n();
                rep.elapsed_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
            }
            _ => {}
        }
    }
    rep
}

/// 提权 worker（）：写行协议文件
pub fn write_wire_file(rep: &FindReport, path: &str) -> std::io::Result<()> {
    let head = format!("ELEVATED\t{}\n", if crate::elevate::is_elevated() { 1 } else { 0 });
    crate::elevate::write_result_file(path, &(head + &wire_text(rep)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder(pid: u32, source: HolderSource) -> Holder {
        Holder {
            pid,
            process: "sample.exe".into(),
            handle: if source == HolderSource::RestartManager { 0 } else { 0x40 },
            access: if source == HolderSource::RestartManager { 0 } else { 0x12019f },
            object_name: "obj".into(),
            source,
            is_dir: if source == HolderSource::Handle { Some(false) } else { None },
        }
    }

    #[test]
    fn wire_roundtrip_preserves_sources_and_restart_manager_metadata() {
        let rep = FindReport {
            target: r"D:\tmp\a.txt".into(),
            file_id: "vol=1 id=2".into(),
            holders: vec![
                holder(10, HolderSource::Handle),
                holder(20, HolderSource::RestartManager),
                holder(30, HolderSource::Both),
            ],
            open_failed_pids: vec![(99, "protected.exe".into())],
            rm_checked: true,
            rm_hits: 2,
            rm_ms: 345.678,
            ..Default::default()
        };
        let text = wire_text(&rep);
        let back = parse_wire_text(&text);
        assert_eq!(back.holders.len(), 3);
        assert_eq!(back.holders[0].source, HolderSource::Handle);
        assert_eq!(back.holders[1].source, HolderSource::RestartManager);
        assert_eq!(back.holders[2].source, HolderSource::Both);
        assert_eq!(back.holders[2].handle, 0x40);
        assert_eq!(back.holders[0].is_dir, Some(false));
        assert_eq!(back.holders[1].is_dir, None);
        assert_eq!(back.open_failed_pids, vec![(99, "protected.exe".into())]);
        assert!(back.rm_checked);
        assert_eq!(back.rm_hits, 2);
        assert!((back.rm_ms - 345.678).abs() < 0.01);
        assert_eq!(back.error, None);
        // Old workers without the source column still parse as handle-scan holders.
        let legacy = "TARGET\ta\nFILEID\tid\nHOLDER\t7\tpwsh.exe\t0x10\t0x120089\tobj\nSTATS\t1\t1\t0\t0\t0\t0\t0\t1.0\n";
        let old = parse_wire_text(legacy);
        assert_eq!(old.holders.len(), 1);
        assert_eq!(old.holders[0].source, HolderSource::Handle);
        assert_eq!(old.holders[0].is_dir, None);
        assert!(!old.rm_checked);
    }

    #[test]
    fn restart_manager_reports_current_test_exe() {
        let exe = std::env::current_exe().unwrap();
        let result = restart_manager(&exe.to_string_lossy());
        assert!(result.error.is_none(), "Restart Manager error: {:?}", result.error);
        let me = std::process::id();
        assert!(
            result.hits.iter().any(|h| h.pid == me),
            "Restart Manager did not report current test process {me}: {:?}",
            result.hits
        );
    }
}
