//! Spike A — 句柄深扫验证程序（Whothehell Phase 0）
//!
//! 子命令：
//!   types                       打印 ObjectTypeIndex → 类型名映射（校验结构体布局/索引可用）
//!   rm <path>...                通道 A：Restart Manager（官方，快）
//!   find <path>...              通道 B：句柄表深扫，按 (卷序列号 + FileId) 精确匹配目标
//!   all [--budget-ms N] [--top N]  通道 B：枚举全部 File 类型句柄并取名（演示预算/超时/截断）
//!
//! 关键安全设计（见 docs/research/02-winapi-feasibility.md F1）：
//!  1. 只查 `ObjectTypeIndex == File` 的句柄（用 NtQueryObject(ObjectTypesInformation) 动态取索引）；
//!  2. `GrantedAccess` 黑名单命中则直接跳过（同步管道会永久阻塞 `NtQueryObject(ObjectNameInformation)`）；
//!  3. 取名调用放在独立工作线程，`recv_timeout` 到点即 `TerminateThread` 并换新线程（生产版按 plan D5 用子进程隔离）；
//!  4. 身份匹配用 `GetFileInformationByHandleEx(FileIdInfo)`，不做字符串比路径；
//!  5. 全表扫描有总预算，超预算截断并明确告知"结果不全"。

use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use spike0::*;

/// 已知会卡死 NtQueryObject 的 GrantedAccess 掩码（社区案例：同步命名管道）
const BAD_ACCESS: [u32; 3] = [0x0012_019F, 0x0012_0189, 0x001A_019F];

fn main() {
    // 结构体布局自检：x64 下任一尺寸不符直接退出，避免把垃圾数据当结论
    for (name, got, want) in layout_report() {
        if got != want {
            eprintln!("[FATAL] 结构体 {name} 尺寸不符：got={got} want={want}");
            std::process::exit(2);
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    match cmd {
        "types" => cmd_types(),
        "rm" => cmd_rm(&args[1..]),
        "find" => cmd_find(&args[1..]),
        "all" => cmd_all(&args[1..]),
        _ => {
            println!("用法：handlescan types | rm <path>... | find <path>... | all [--budget-ms N] [--top N]");
        }
    }
}

// ===========================================================================
// 基础：枚举系统句柄表 / 类型索引映射
// ===========================================================================

fn enumerate_handles() -> (Vec<HandleEntryEx>, usize) {
    let nqsi = nt_query_system_information();
    let mut size: usize = 4 << 20; // 4 MB 起步
    for _ in 0..8 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let mut ret: ULONG = 0;
        let st = unsafe { nqsi(64 /* SystemExtendedHandleInformation */, buf.as_mut_ptr() as *mut c_void, size as ULONG, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW {
            size = (ret as usize).max(size * 2);
            continue;
        }
        if st != STATUS_SUCCESS {
            eprintln!("[FATAL] NtQuerySystemInformation(64) → 0x{:08X}", st as u32);
            std::process::exit(3);
        }
        let hdr = buf.as_ptr() as *const HandleInfoEx;
        let count = unsafe { (*hdr).NumberOfHandles };
        let entries_ptr = unsafe { (*hdr).Handles.as_ptr() };
        let entries = unsafe { std::slice::from_raw_parts(entries_ptr, count) }.to_vec();
        return (entries, size);
    }
    (Vec::new(), size)
}

/// ObjectTypeIndex → 类型名。走 `NtQueryObject(ObjectTypesInformation=3)`。
/// 布局：ULONG NumberOfTypes + 4 字节对齐填充 + OBJECT_TYPE_INFORMATION[]，
/// 每个条目后紧跟其 TypeName 的宽字符缓冲（8 字节对齐）。
fn object_type_map() -> HashMap<u16, String> {
    let nqo = nt_query_object();
    let mut size: usize = 256 << 10;
    for _ in 0..6 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let mut ret: ULONG = 0;
        let st = unsafe { nqo(std::ptr::null_mut(), 3, buf.as_mut_ptr() as *mut c_void, size as ULONG, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW {
            size = (ret as usize).max(size * 2);
            continue;
        }
        if st != STATUS_SUCCESS {
            eprintln!("[WARN] NtQueryObject(ObjectTypesInformation) → 0x{:08X}", st as u32);
            return HashMap::new();
        }
        let mut map = HashMap::new();
        let n = unsafe { *(buf.as_ptr() as *const ULONG) } as usize;
        let mut off = 8usize; // ULONG + 对齐填充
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

// ===========================================================================
// 带超时的探测工作线程
//
// 实测（2026-12-26，Win11 26300）：不只是 ，
// ** 也会在同步命名管道句柄上永久阻塞**
// （见 docs/spikes/handle-scan.md「新增坑」一节，样本句柄 PID 15340 handle 0xe1c access 0x120089）。
// 因此把「FileId 探测」也放进可超时/可放弃的工作线程里。
// ===========================================================================

#[derive(Clone, Default)]
struct ProbeResult {
    id: Option<FileIdInfoData>,
    name: Option<String>,
}

/// flags 位：1 = 取名（NtQueryObject ObjectNameInformation），2 = 取 FileId
const WANT_NAME: u8 = 1;
const WANT_FILEID: u8 = 2;

struct Probe {
    jobs: Option<mpsc::SyncSender<(SendHandle, u8)>>,
    results: Option<mpsc::Receiver<ProbeResult>>,
    raw_thread: Option<HANDLE>,
    timeouts: usize,
}

impl Probe {
    fn new() -> Self {
        let mut q = Probe {
            jobs: None,
            results: None,
            raw_thread: None,
            timeouts: 0,
        };
        q.spawn_worker();
        q
    }

    fn spawn_worker(&mut self) {
        let (job_tx, job_rx) = mpsc::sync_channel::<(SendHandle, u8)>(0);
        let (res_tx, res_rx) = mpsc::channel::<ProbeResult>();
        let jh = std::thread::Builder::new()
            .name("probe-worker".into())
            .spawn(move || {
                while let Ok((SendHandle(h), flags)) = job_rx.recv() {
                    let mut res = ProbeResult::default();
                    if flags & WANT_FILEID != 0 {
                        res.id = file_id_of_handle(h);
                    }
                    if flags & WANT_NAME != 0 {
                        res.name = query_object_name(h);
                    }
                    if res_tx.send(res).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn probe worker");
        self.raw_thread = Some(jh.as_raw_handle() as HANDLE);
        std::mem::forget(jh); // 超时路径靠 TerminateThread 收尸
        self.jobs = Some(job_tx);
        self.results = Some(res_rx);
    }

    /// 返回 None = 超时（工作线程已被杀并重建）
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
                self.timeouts += 1;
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

///  —— 对同步管道等句柄会永久阻塞，只能在可放弃的线程里调
fn query_object_name(h: HANDLE) -> Option<String> {
    let nqo = nt_query_object();
    let mut buf: Vec<u8> = vec![0u8; 64 << 10];
    let mut ret: ULONG = 0;
    let st = unsafe { nqo(h, 1 /* ObjectNameInformation */, buf.as_mut_ptr() as *mut c_void, buf.len() as ULONG, &mut ret) };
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

// ===========================================================================
// 句柄复制小工具
// ===========================================================================

struct ProcHandles {
    cache: HashMap<u32, Option<HANDLE>>,
}

impl ProcHandles {
    fn new() -> Self {
        ProcHandles { cache: HashMap::new() }
    }
    /// 打开目标进程（PROCESS_DUP_HANDLE），失败缓存 None（非管理员时会大量失败）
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
        let ok = unsafe {
            DuplicateHandle(ph, handle as HANDLE, GetCurrentProcess(), &mut out, 0, 0, DUPLICATE_SAME_ACCESS)
        };
        if ok == 0 || out.is_null() {
            None
        } else {
            Some(out)
        }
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

fn file_id_of_handle(h: HANDLE) -> Option<FileIdInfoData> {
    let mut info = FileIdInfoData::default();
    let ok = unsafe {
        GetFileInformationByHandleEx(h, FileIdInfo, &mut info as *mut _ as *mut c_void, std::mem::size_of::<FileIdInfoData>() as DWORD)
    };
    if ok == 0 {
        None
    } else if info.VolumeSerialNumber == 0 && info.FileId == [0u8; 16] {
        None
    } else {
        Some(info)
    }
}

/// 目标路径 → FileId（目录用 FILE_FLAG_BACKUP_SEMANTICS 打开）
fn target_file_id(path: &str) -> Result<FileIdInfoData, String> {
    let w = to_wide_nul(path);
    let h = unsafe { CreateFileW(w.as_ptr(), FILE_READ_ATTRIBUTES, FILE_SHARE_ALL, std::ptr::null_mut(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, std::ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("CreateFileW 失败（GetLastError={}）", last_error()));
    }
    let id = file_id_of_handle(h);
    unsafe { CloseHandle(h) };
    id.ok_or_else(|| "GetFileInformationByHandleEx(FileIdInfo) 失败".to_string())
}

// ===========================================================================
// 子命令实现
// ===========================================================================

fn cmd_types() {
    let (entries, buf_bytes) = enumerate_handles();
    let types = object_type_map();
    let mut counts: HashMap<u16, usize> = HashMap::new();
    for e in &entries {
        *counts.entry(e.ObjectTypeIndex).or_insert(0) += 1;
    }
    println!("句柄表：{} 条（缓冲 {} KB）", entries.len(), buf_bytes / 1024);
    println!("类型索引映射：{} 项", types.len());
    let mut rows: Vec<(u16, String, usize)> = counts
        .iter()
        .map(|(idx, c)| (*idx, types.get(idx).cloned().unwrap_or_else(|| "<未知>".into()), *c))
        .collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2));
    println!("{:<6} {:<24} {:>8}", "Index", "Type", "Handles");
    for (idx, name, c) in rows.iter().take(25) {
        println!("{:<6} {:<24} {:>8}", idx, name, c);
    }
    match types.iter().find(|(_, v)| v.as_str() == "File") {
        Some((idx, _)) => println!("\nFile 类型索引 = {idx}（句柄数 {}）", counts.get(idx).copied().unwrap_or(0)),
        None => println!("\n[FAIL] 类型映射里找不到 \"File\" —— 布局假设可能有误"),
    }
}

fn cmd_all(args: &[String]) {
    let mut budget_ms: u64 = 25_000;
    let mut top: usize = 25;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--budget-ms" => {
                budget_ms = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(budget_ms);
                i += 2;
            }
            "--top" => {
                top = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(top);
                i += 2;
            }
            _ => i += 1,
        }
    }
    let start = Instant::now();
    let (entries, buf_bytes) = enumerate_handles();
    let types = object_type_map();
    let file_idx = types.iter().find(|(_, v)| v.as_str() == "File").map(|(k, _)| *k);
    let file_idx = match file_idx {
        Some(v) => v,
        None => {
            eprintln!("[FATAL] 拿不到 File 类型索引");
            std::process::exit(4);
        }
    };
    println!("句柄表 {} 条（{} KB），File 索引 = {}，预算 {} ms", entries.len(), buf_bytes / 1024, file_idx, budget_ms);

    let names = process_names();
    let mut procs = ProcHandles::new();
    let mut q = Probe::new();
    let deadline = start + Duration::from_millis(budget_ms);
    let per_query = Duration::from_millis(50); // 50ms：正常 probe 微秒级，超 50ms 必然是阻塞型句柄
    let mut skip_pids: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut skipped_by_circuit = 0usize;

    let mut total_file = 0usize;
    let mut skipped_bad = 0usize;
    let mut dup_failed = 0usize;
    let mut named = 0usize;
    let mut unnamed = 0usize;
    let mut timeouts = 0usize;
    let mut truncated = false;
    let mut rows: Vec<(u32, String, usize, u32, String)> = Vec::new();

    for e in &entries {
        if e.ObjectTypeIndex != file_idx {
            continue;
        }
        let pid = e.UniqueProcessId as u32;
        // PID 0/4（内核）无用户态可复制句柄来源；非管理员时大量系统进程打不开
        if pid == 0 {
            continue;
        }
        if skip_pids.contains(&pid) {
            skipped_by_circuit += 1;
            continue;
        }
        if BAD_ACCESS.contains(&e.GrantedAccess) {
            skipped_bad += 1;
            continue;
        }
        total_file += 1;
        if Instant::now() >= deadline {
            truncated = true;
            break;
        }
        let dup = match procs.dup(pid, e.HandleValue) {
            Some(h) => h,
            None => {
                dup_failed += 1;
                continue;
            }
        };
        match q.probe(dup, WANT_NAME, per_query) {
            Some(ProbeResult { name: Some(n), .. }) => {
                named += 1;
                rows.push((pid, names.get(&pid).cloned().unwrap_or_else(|| "?".into()), e.HandleValue, e.GrantedAccess, n));
            }
            Some(_) => unnamed += 1,
            None => {
                timeouts += 1;
                skip_pids.insert(pid); // all 模式对每个 PID 只容忍 1 次超时
            }
        }
        unsafe { CloseHandle(dup) };
    }
    let elapsed = start.elapsed();
    rows.sort_by(|a, b| a.4.cmp(&b.4));
    println!("{:<7} {:<24} {:<10} {:<10} Path", "PID", "Process", "Handle", "Access");
    for (pid, pname, hv, acc, name) in rows.iter().take(top) {
        println!("{:<7} {:<24} {:<10} {:<10} {}", pid, trunc(pname, 24), format!("{hv:#x}"), format!("{acc:#x}"), name);
    }
    println!("\n--- 统计 ---");
    println!("File 类型句柄（PID>0） : {}", total_file);
    println!("  已取名               : {}", named);
    println!("  无名（已关闭/无权限） : {}", unnamed);
    println!("  黑名单跳过           : {}", skipped_bad);
    println!("  复制失败（多为无权限） : {}", dup_failed);
    println!("  超时（线程被杀）      : {}", timeouts);
    println!("  熔断跳过句柄          : {}", skipped_by_circuit);
    println!("预算截断               : {}", if truncated { "是（结果不全）" } else { "否" });
    println!("耗时                   : {:.0} ms（预算 {} ms）", elapsed.as_secs_f64() * 1000.0, budget_ms);
}

fn cmd_find(args: &[String]) {
    let trace = args.iter().any(|a| a == "--trace");
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if paths.is_empty() {
        eprintln!("用法：handlescan find <path> [<path>...]");
        std::process::exit(1);
    }
    let start = Instant::now();
    let (entries, _) = enumerate_handles();
    let types = object_type_map();
    let file_idx = match types.iter().find(|(_, v)| v.as_str() == "File") {
        Some((k, _)) => *k,
        None => {
            eprintln!("[FATAL] 拿不到 File 类型索引");
            std::process::exit(4);
        }
    };
    let names = process_names();
    let mut procs = ProcHandles::new();

    // 每个目标先算 FileId（失败则退回字符串匹配）
    let mut targets: Vec<(String, Option<FileIdInfoData>, String)> = Vec::new();
    for p in &paths {
        let canon = std::fs::canonicalize(p)
            .map(|x| x.to_string_lossy().trim_start_matches("\\\\?\\").to_string())
            .unwrap_or_else(|_| (*p).clone());
        match target_file_id(&canon) {
            Ok(id) => targets.push((canon, Some(id), String::new())),
            Err(e) => {
                eprintln!("[WARN] 目标 {} 取 FileId 失败：{}（退回路径字符串匹配）", canon, e);
                targets.push((canon, None, String::new()));
            }
        }
    }

    let mut matched: Vec<(String, u32, String, usize, u32, String)> = Vec::new();
    let mut dup_failed = 0usize;
    let mut not_inspectable = 0usize;
    let mut opened_procs_failed = 0usize;
    let mut candidates = 0usize;
    let mut q = Probe::new();
    let mut timeout_detail: Vec<(u32, String, usize, u32)> = Vec::new();
    let mut timeouts = 0usize;
    // 熔断：同一 PID 累计超时达到阈值后跳过它剩余的全部句柄
    // （实测 TGitCache.exe 一个进程就有上百个阻塞句柄，否则扫描被 100ms×N 拖到 30 秒以上）
    const MAX_PID_TIMEOUTS: u32 = 1;
    let mut pid_timeouts: HashMap<u32, u32> = HashMap::new();
    let mut skip_pids: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut skipped_by_circuit = 0usize;
    for e in &entries {
        if e.ObjectTypeIndex != file_idx {
            continue;
        }
        let pid = e.UniqueProcessId as u32;
        if pid == 0 {
            continue;
        }
        // 注意：这里**不**按 GrantedAccess 黑名单跳过。实测该掩码（0x12019F / 0x120089）
        // 在真实文件句柄上同样出现（S1 写锁样本就是 0x12019F），跳过会直接漏报；
        // 阻塞由 probe 的超时机制兜住。
        if skip_pids.contains(&pid) {
            skipped_by_circuit += 1;
            continue;
        }
        candidates += 1;
        if trace && candidates % 200 == 0 {
            eprintln!("[trace] candidates={candidates} pid={pid} handle={:#x}", e.HandleValue);
        }
        if trace {
            eprintln!("[t] pid={} h={:#x} acc={:#x}", pid, e.HandleValue, e.GrantedAccess);
        }
        let dup = match procs.dup(pid, e.HandleValue) {
            Some(h) => h,
            None => {
                // PID 4（System 进程）句柄、受保护进程、其他用户进程都会走到这里
                if procs.open(pid).is_none() {
                    opened_procs_failed += 1;
                } else {
                    dup_failed += 1;
                }
                continue;
            }
        };
        if trace { eprintln!("[t]   dup ok -> probe(fileid)..."); }
        let want_id = targets.iter().any(|t| t.1.is_some());
        let probe_res = q.probe(dup, if want_id { WANT_FILEID } else { WANT_NAME }, Duration::from_millis(50));
        let id = match &probe_res {
            Some(r) => r.id,
            None => {
                timeouts += 1;
                timeout_detail.push((pid, names.get(&pid).cloned().unwrap_or_else(|| "?".into()), e.HandleValue, e.GrantedAccess));
                let c = pid_timeouts.entry(pid).or_insert(0);
                *c += 1;
                if *c >= MAX_PID_TIMEOUTS {
                    skip_pids.insert(pid);
                }
                unsafe { CloseHandle(dup) };
                continue;
            }
        };
        if trace { eprintln!("[t]   probe -> id={:?}", id.is_some()); }
        let mut name_cache: Option<String> = match &probe_res {
            Some(r) => r.name.clone(),
            None => None,
        };
        for (tpath, tid, _) in targets.iter() {
            let hit = match (tid, &id) {
                (Some(t), Some(g)) => t == g,
                _ => {
                    // 退回：NT 路径与 Win32 路径都归一化成小写后做后缀比对
                    if name_cache.is_none() {
                        name_cache = q.probe(dup, WANT_NAME, Duration::from_millis(50)).and_then(|r| r.name);
                    }
                    match &name_cache {
                        Some(n) => {
                            let n_l = n.to_lowercase();
                            let t_l = tpath.to_lowercase();
                            n_l.ends_with(&format!("\\{}", t_l)) || n_l == t_l
                        }
                        None => false,
                    }
                }
            };
            if hit {
                let nm = match &name_cache {
                    Some(n) => n.clone(),
                    None => match q.probe(dup, WANT_NAME, Duration::from_millis(50)) {
                        Some(r) => r.name.unwrap_or_else(|| "<无名>".into()),
                        None => "<超时>".into(),
                    },
                };
                matched.push((
                    tpath.clone(),
                    pid,
                    names.get(&pid).cloned().unwrap_or_else(|| "?".into()),
                    e.HandleValue,
                    e.GrantedAccess,
                    nm,
                ));
                not_inspectable += 0;
            }
        }
        unsafe { CloseHandle(dup) };
    }

    println!("目标：");
    for (p, id, _) in &targets {
        println!(
            "  {}  →  FileId {}",
            p,
            match id {
                Some(i) => format!("vol={:#x} id={}", i.VolumeSerialNumber, hex(&i.FileId)),
                None => "<无>".into()
            }
        );
    }
    println!("\n占用者（通道 B：句柄表）：");
    if matched.is_empty() {
        println!("  （无匹配）");
    } else {
        println!("  {:<7} {:<24} {:<10} {:<10} {}", "PID", "Process", "Handle", "Access", "ObjectName");
        for (_, pid, pname, hv, acc, nm) in &matched {
            println!("  {:<7} {:<24} {:<10} {:<10} {}", pid, trunc(pname, 24), format!("{hv:#x}"), format!("{acc:#x}"), nm);
        }
    }
    println!("\n--- 统计 ---");
    println!("候选 File 句柄            : {}", candidates);
    println!("复制失败                  : {}", dup_failed);
    println!("打不开的目标进程（无权限） : {}", opened_procs_failed);
    println!("命中                      : {}", matched.len());
    println!("探测超时（线程被杀后跳过） : {}", timeouts);
    println!("熔断跳过的 PID              : {}（阈值 {} 次/进程），跳过句柄 {}", skip_pids.len(), MAX_PID_TIMEOUTS, skipped_by_circuit);
    for (pid, pname, hv, acc) in timeout_detail.iter().take(10) {
        println!("    ! pid={pid} {pname} handle={:#x} access={:#x}", hv, acc);
    }
    println!("耗时                      : {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    let _ = not_inspectable;
}

// ===========================================================================
// 通道 A：Restart Manager
// ===========================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RmUniqueProcess {
    dwProcessId: DWORD,
    ProcessStartTime: [DWORD; 2], // FILETIME
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    Process: RmUniqueProcess,
    strAppName: [WCHAR; 256],
    strServiceShortName: [WCHAR; 64],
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

type RmStartSessionFn = unsafe extern "system" fn(*mut DWORD, DWORD, *mut WCHAR) -> DWORD;
type RmRegisterResourcesFn = unsafe extern "system" fn(DWORD, UINT, *const LPCWSTR, UINT, *const RmUniqueProcess, UINT, *const LPCWSTR) -> DWORD;
type RmGetListFn = unsafe extern "system" fn(DWORD, *mut UINT, *mut UINT, *mut RmProcessInfo, *mut DWORD) -> DWORD;
type RmEndSessionFn = unsafe extern "system" fn(DWORD) -> DWORD;
type UINT = u32;

fn cmd_rm(args: &[String]) {
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if paths.is_empty() {
        eprintln!("用法：handlescan rm <path> [<path>...]");
        std::process::exit(1);
    }
    let start = Instant::now();
    let f_start: RmStartSessionFn = unsafe { std::mem::transmute(load_proc("rstrtmgr.dll", "RmStartSession")) };
    let f_reg: RmRegisterResourcesFn = unsafe { std::mem::transmute(load_proc("rstrtmgr.dll", "RmRegisterResources")) };
    let f_get: RmGetListFn = unsafe { std::mem::transmute(load_proc("rstrtmgr.dll", "RmGetList")) };
    let f_end: RmEndSessionFn = unsafe { std::mem::transmute(load_proc("rstrtmgr.dll", "RmEndSession")) };

    let mut session: DWORD = 0;
    let mut key = [0u16; 33];
    let rc = unsafe { f_start(&mut session, 0, key.as_mut_ptr()) };
    if rc != 0 {
        eprintln!("[FATAL] RmStartSession 失败 rc={rc}");
        std::process::exit(5);
    }
    let files: Vec<Vec<u16>> = paths.iter().map(|p| to_wide_nul(p)).collect();
    let ptrs: Vec<LPCWSTR> = files.iter().map(|f| f.as_ptr()).collect();
    let rc = unsafe { f_reg(session, ptrs.len() as UINT, ptrs.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) };
    if rc != 0 {
        println!("RmRegisterResources → 错误码 {}（目录不受支持时常见 5=ERROR_ACCESS_DENIED）", rc);
        unsafe { f_end(session) };
        return;
    }
    let mut needed: UINT = 0;
    let mut count: UINT = 0;
    let mut reasons: DWORD = 0;
    let mut rc = unsafe { f_get(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reasons) };
    let mut list: Vec<RmProcessInfo> = Vec::new();
    if rc == 234 /* ERROR_MORE_DATA */ {
        count = needed;
        list = vec![RmProcessInfo::default(); count as usize];
        rc = unsafe { f_get(session, &mut needed, &mut count, list.as_mut_ptr(), &mut reasons) };
        list.truncate(count as usize);
    }
    println!("Restart Manager 返回 rc={} 命中 {} 条（重启原因位 {:#x}）", rc, list.len(), reasons);
    if !list.is_empty() {
        println!("  {:<7} {:<32} {:<24} {}", "PID", "App", "Service", "Type");
        for p in &list {
            let app = utf16_to_string(&p.strAppName);
            let svc = utf16_to_string(&p.strServiceShortName);
            let ty = match p.ApplicationType {
                0 => "Unknown",
                1 => "MainWindow",
                2 => "OtherWindow",
                3 => "Service",
                4 => "Explorer",
                5 => "Console",
                1000 => "Critical",
                _ => "?",
            };
            println!("  {:<7} {:<32} {:<24} {}", p.Process.dwProcessId, trunc(&app, 32), trunc(&svc, 24), ty);
        }
    }
    unsafe { f_end(session) };
    println!("耗时 : {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
}

fn trunc(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        format!("{}…", chars[..n.saturating_sub(1)].iter().collect::<String>())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

// 让 `AsRawHandle` 的导入不报未使用（仅 Windows 目标使用）
#[allow(dead_code)]
fn _unused(h: &std::fs::File) -> isize {
    h.as_raw_handle() as isize
}
