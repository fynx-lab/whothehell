//! M4 — 「谁阻止了睡眠 / 谁唤醒了它」：`NtPowerInformation` 四件套 + `powercfg /devicequery wake_armed`。
//!
//! 从 `spikes/spike0/src/bin/powerscan.rs` 移植（已在 Win11 26300 + Win10 19044 上对照 `powercfg` 逐条验证，
//! 见 docs/spikes/power.md 与 docs/spikes/win10-baseline.md）。
//!
//! **权限事实（实测）**：
//! - `LastWakeTime`(14) / `SystemWakeSource`(35) / `powercfg /devicequery wake_armed` → **免提权**；
//! - `GetPowerRequestList`(45) / `WakeTimerList`(50) → 非管理员返回 `STATUS_ACCESS_DENIED`，**必须提权**（与 `powercfg` 一致）。
//! - 45 返回的条目里**只有 `PowerRequestCount` 之和 > 0 的才是"正在阻止睡眠"**（实测 20 条里只有 2 条非零；
//!   `powercfg /requests` 也只列那几条）——零计数的是内核/驱动登记簿，不能照搬给用户。

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::time::Instant;

// ---------------------------------------------------------------------------
// FFI（ntdll 动态解析；kernel32 静态链接）
// ---------------------------------------------------------------------------

type ULONG = u32;
type NTSTATUS = i32;
type LPCWSTR = *const u16;

const STATUS_SUCCESS: NTSTATUS = 0;
const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = 0xC000_0004_u32 as i32;
const STATUS_BUFFER_OVERFLOW: NTSTATUS = 0x8000_0005_u32 as i32;
const STATUS_BUFFER_TOO_SMALL: NTSTATUS = 0xC000_0023_u32 as i32;
const STATUS_ACCESS_DENIED: NTSTATUS = 0xC000_0022_u32 as i32;

const LAST_WAKE_TIME: u32 = 14;
const SYSTEM_WAKE_SOURCE: u32 = 35;
const GET_POWER_REQUEST_LIST: u32 = 45;
const WAKE_TIMER_LIST: u32 = 50;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: LPCWSTR) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn GetTickCount64() -> u64;
}

type NtPowerInformationFn = unsafe extern "system" fn(ULONG, *mut c_void, ULONG, *mut c_void, ULONG) -> NTSTATUS;

fn npi() -> Option<NtPowerInformationFn> {
    let mut dll: Vec<u16> = "ntdll.dll".encode_utf16().collect();
    dll.push(0);
    let m = unsafe { LoadLibraryW(dll.as_ptr()) };
    if m.is_null() {
        return None;
    }
    let p = unsafe { GetProcAddress(m, b"NtPowerInformation\0".as_ptr()) };
    if p.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute(p) })
    }
}

fn query(class: u32, initial: usize) -> Result<Vec<u8>, NTSTATUS> {
    let f = npi().ok_or(STATUS_ACCESS_DENIED)?;
    let mut size = initial.max(4096);
    for _ in 0..6 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let st = unsafe { f(class, std::ptr::null_mut(), 0, buf.as_mut_ptr() as *mut c_void, size as ULONG) };
        if st == STATUS_SUCCESS {
            return Ok(buf);
        }
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW || st == STATUS_BUFFER_TOO_SMALL {
            size *= 4;
            continue;
        }
        return Err(st);
    }
    Err(STATUS_INFO_LENGTH_MISMATCH)
}

// ---------------------------------------------------------------------------
// 结构（x64 布局；DIAGNOSTIC_BUFFER=40、POWER_REQUEST(V4)=72、WAKE_TIMER_INFO=64）
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DiagnosticBuffer {
    Size: usize,
    CallerType: u32,
    OffsetA: usize,
    IdOrLow: u32,
    TagOrHigh: u32,
    ReasonOffset: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PowerRequestV4 {
    SupportedRequestMask: u32,
    PowerRequestCount: [u32; 6],
    Diagnostic: DiagnosticBuffer,
}

const REQUEST_KINDS: [&str; 6] = [
    "DISPLAY",
    "SYSTEM",
    "AWAYMODE",
    "EXECUTION",
    "PERFBOOST",
    "ACTIVELOCKSCREEN",
];

fn wstr_at(buf: &[u8], off: usize) -> Option<String> {
    if off == 0 || off + 2 > buf.len() || off % 2 != 0 {
        return None;
    }
    let mut v: Vec<u16> = Vec::new();
    let mut p = off;
    while p + 2 <= buf.len() && v.len() < 1024 {
        let c = u16::from_le_bytes([buf[p], buf[p + 1]]);
        if c == 0 {
            break;
        }
        v.push(c);
        p += 2;
    }
    Some(String::from_utf16_lossy(&v))
}

/// 解析 DIAGNOSTIC_BUFFER：注意 `Size` 是「诊断块总字节数，含尾部字符串」（不是 sizeof=40）
fn describe_diag(buf: &[u8], diag_off: usize) -> String {
    if diag_off + 40 > buf.len() {
        return "<诊断块越界>".into();
    }
    let d: DiagnosticBuffer = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(diag_off) as *const DiagnosticBuffer) };
    if d.Size < 40 || diag_off + d.Size > buf.len() {
        return format!("<诊断块尺寸异常 Size={}>", d.Size);
    }
    let who = match d.CallerType {
        0 => {
            let path_off = (d.IdOrLow as u64) | ((d.TagOrHigh as u64) << 32);
            let desc = if d.OffsetA != 0 { wstr_at(buf, diag_off.wrapping_add(d.OffsetA)).unwrap_or_default() } else { String::new() };
            let path = if path_off != 0 { wstr_at(buf, diag_off.wrapping_add(path_off as usize)).unwrap_or_default() } else { String::new() };
            let mut s = String::from("内核/驱动");
            if !desc.is_empty() {
                s.push_str(&format!(" [{desc}]"));
            }
            if !path.is_empty() {
                s.push_str(&format!(" {path}"));
            }
            s
        }
        1 | 2 => {
            let img = wstr_at(buf, diag_off.wrapping_add(d.OffsetA)).unwrap_or_else(|| "<无镜像名>".into());
            let kind = if d.CallerType == 1 { "进程" } else { "共享服务进程" };
            format!("{kind} PID={} {}", d.IdOrLow, img)
        }
        other => format!("未知 CallerType={other}"),
    };
    let reason = if d.ReasonOffset != 0 {
        let ro = diag_off.wrapping_add(d.ReasonOffset);
        if ro + 32 <= buf.len() {
            let flags = u32::from_le_bytes([buf[ro], buf[ro + 1], buf[ro + 2], buf[ro + 3]]);
            let off1 = usize::from_le_bytes(buf[ro + 8..ro + 16].try_into().unwrap());
            if flags & 1 != 0 {
                wstr_at(buf, ro.wrapping_add(off1)).unwrap_or_default()
            } else {
                let res_id = u16::from_le_bytes([buf[ro + 16], buf[ro + 17]]);
                let s = wstr_at(buf, ro.wrapping_add(off1)).unwrap_or_default();
                format!("<资源字符串 {s} #{res_id}>")
            }
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    if reason.is_empty() { who } else { format!("{who} | reason: {reason}") }
}

// ---------------------------------------------------------------------------
// 公开结果类型
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PowerRequest {
    /// 非零的请求类型与计数，例如 `[("SYSTEM", 1)]`
    pub kinds: Vec<(String, u32)>,
    pub who: String,
    pub reason: String,
    /// 该条目的请求计数之和（=0 的内核/驱动登记簿不出现在列表里）
    pub total: u32,
    pub kind_hint: String,
}

#[derive(Clone, Debug)]
pub struct PowerReport {
    pub elapsed_ms: f64,
    pub elevated_like: bool,
    /// 中断时间原值（100ns）；0 = 自本次开机以来没有唤醒记录
    pub last_wake_raw: u64,
    pub wake_sources: Vec<String>,
    /// 仅「正在阻止」的请求（count>0）
    pub requests: Vec<PowerRequest>,
    /// 45 返回的全部条目数（含零计数登记簿），用于说明“过滤掉多少”
    pub requests_total_entries: usize,
    /// 唤醒定时器（提权下才有）
    pub timers: Vec<String>,
    /// `powercfg /devicequery wake_armed`（免提权）
    pub wake_armed: Vec<String>,
    /// 哪些子项因为没提权被拒
    pub denied: Vec<&'static str>,
}

// ---------------------------------------------------------------------------
// 主入口
// ---------------------------------------------------------------------------

pub fn report() -> PowerReport {
    let start = Instant::now();
    let mut rep = PowerReport {
        elapsed_ms: 0.0,
        elevated_like: false,
        last_wake_raw: 0,
        wake_sources: Vec::new(),
        requests: Vec::new(),
        requests_total_entries: 0,
        timers: Vec::new(),
        wake_armed: Vec::new(),
        denied: Vec::new(),
    };

    // ---- 14: LastWakeTime（免提权）----
    if let Ok(buf) = query(LAST_WAKE_TIME, 64) {
        if buf.len() >= 8 {
            rep.last_wake_raw = u64::from_le_bytes(buf[0..8].try_into().unwrap());
        }
    }

    // ---- 35: SystemWakeSource（免提权）----
    if let Ok(buf) = query(SYSTEM_WAKE_SOURCE, 4096) {
        let count = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
        for i in 0..count {
            let o = 4 + i * 4;
            if o + 4 > buf.len() {
                break;
            }
            let off = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap()) as usize;
            if off + 8 > buf.len() {
                continue;
            }
            let ty = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
            let desc = match ty {
                0 => wstr_at(&buf, off + 8).unwrap_or_else(|| "<设备>".into()),
                1 => match u32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap()) {
                    0 => "电源键".into(),
                    1 => "睡眠键".into(),
                    2 => "RTC（定时/CMOS）".into(),
                    3 => "DozeToHibernate".into(),
                    x => format!("Fixed#{x}"),
                },
                2 | 3 => format!("{}：{}", if ty == 2 { "定时器" } else { "推断定时器" }, describe_diag(&buf, off + 8)),
                4 => match u32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap()) {
                    0 => "Internal:DozeToHibernate".into(),
                    1 => "Internal:PredictedUserPresence".into(),
                    x => format!("Internal#{x}"),
                },
                other => format!("未知唤醒源类型 {other}"),
            };
            rep.wake_sources.push(desc);
        }
    }

    rep.wake_sources.retain(|s| !s.trim().is_empty()); // 实测出现过 1 条空描述（Count=1 但无源信息）

    // ---- 45: GetPowerRequestList（要管理员）----
    match query(GET_POWER_REQUEST_LIST, 8192) {
        Ok(buf) => {
            rep.elevated_like = true;
            let count = usize::from_le_bytes(buf[0..8].try_into().unwrap());
            rep.requests_total_entries = count;
            for i in 0..count {
                let o = 8 + i * 8;
                if o + 8 > buf.len() {
                    break;
                }
                let off = usize::from_le_bytes(buf[o..o + 8].try_into().unwrap());
                if off + 72 > buf.len() {
                    continue;
                }
                let r: PowerRequestV4 = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const PowerRequestV4) };
                let diag_off = off + 32;
                let mut kinds: Vec<(String, u32)> = Vec::new();
                let mut total = 0u32;
                for (k, name) in REQUEST_KINDS.iter().enumerate() {
                    let n = r.PowerRequestCount[k];
                    if n > 0 {
                        kinds.push((name.to_string(), n));
                        total += n;
                    }
                }
                if total == 0 {
                    continue; // 零计数 = 内核/驱动登记簿，与 powercfg /requests 一样不展示
                }
                let raw = describe_diag(&buf, diag_off);
                let (who, reason) = match raw.split_once(" | reason: ") {
                    Some((w, rs)) => (w.to_string(), rs.to_string()),
                    None => (raw, String::new()),
                };
                rep.requests.push(PowerRequest {
                    kinds,
                    who,
                    reason,
                    total,
                    kind_hint: format!("{:#x}", r.SupportedRequestMask),
                });
            }
        }
        Err(st) => {
            if st == STATUS_ACCESS_DENIED {
                rep.denied.push("谁在阻止睡眠（GetPowerRequestList）");
            }
        }
    }

    // ---- 50: WakeTimerList（要管理员）----
    match query(WAKE_TIMER_LIST, 8192) {
        Ok(buf) => {
            rep.elevated_like = true;
            let mut off = 0usize;
            let mut n = 0usize;
            loop {
                if off + 64 > buf.len() || n > 64 {
                    break;
                }
                let next = usize::from_le_bytes(buf[off..off + 8].try_into().unwrap());
                let due = i64::from_le_bytes(buf[off + 8..off + 16].try_into().unwrap());
                if next == 0 && due == 0 && buf[off..off + 64].iter().all(|b| *b == 0) {
                    break; // 空表时内核仍给 1 条全零
                }
                let diag = describe_diag(&buf, off + 24);
                let due_str = if due > 0 {
                    format!("剩余 {:.0} 分钟", due as f64 / 10_000_000.0 / 60.0)
                } else {
                    "已过期/相对".into()
                };
                rep.timers.push(format!("{due_str} · {diag}"));
                n += 1;
                if next == 0 {
                    break;
                }
                off += next;
            }
        }
        Err(st) => {
            if st == STATUS_ACCESS_DENIED {
                rep.denied.push("唤醒定时器（WakeTimerList）");
            }
        }
    }

    // ---- 第 4 件：powercfg /devicequery wake_armed（免提权）----
    if let Ok(out) = std::process::Command::new("powercfg").args(["/devicequery", "wake_armed"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            // 中文/英文的“无”输出 & 错误提示都不算设备
            if l == "无" || l.eq_ignore_ascii_case("none") || l.contains("需要管理员") || l.contains("requires") {
                continue;
            }
            rep.wake_armed.push(l.to_string());
        }
    }

    rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    rep
}

// ---------------------------------------------------------------------------
// 时间换算：LastWakeTime 是「中断时间」（100ns，自开机起）
// ---------------------------------------------------------------------------

fn fmt_utc(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

/// LastWakeTime（中断时间，100ns）→ (换算后的 UTC 字符串, 是否等于开机时刻即“无唤醒记录”)
pub fn wake_time_utc(last_wake_raw: u64) -> Option<(String, bool)> {
    if last_wake_raw == 0 {
        return None;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let boot = now.checked_sub(std::time::Duration::from_millis(unsafe { GetTickCount64() }))?;
    let wake = boot + std::time::Duration::from_secs_f64(last_wake_raw as f64 / 1e7);
    let wake_secs = wake.as_secs() as i64;
    let boot_secs = boot.as_secs() as i64;
    Some((fmt_utc(wake_secs), (wake_secs - boot_secs).abs() <= 90))
}

// ---------------------------------------------------------------------------
// 行协议（提权 worker 用）：PowerReport <-> text
// ---------------------------------------------------------------------------

pub fn wire_text(p: &PowerReport) -> String {
    let mut o = String::new();
    o.push_str(&format!("LAST_WAKE	{}
", p.last_wake_raw));
    for w in &p.wake_sources {
        o.push_str(&format!("WAKE_SOURCE	{}
", w.replace('\t', " ")));
    }
    for d in &p.wake_armed {
        o.push_str(&format!("WAKE_ARMED	{}
", d.replace('\t', " ")));
    }
    o.push_str(&format!("REQUESTS_TOTAL	{}
", p.requests_total_entries));
    for r in &p.requests {
        let kinds: Vec<String> = r.kinds.iter().map(|(k, n)| format!("{k}={n}")).collect();
        o.push_str(&format!("REQUEST	{}	{}	{}	{}
", kinds.join(","), r.total, r.who.replace('\t', " "), r.reason.replace('\t', " ")));
    }
    for t in &p.timers {
        o.push_str(&format!("TIMER	{}
", t.replace('\t', " ")));
    }
    for d in &p.denied {
        o.push_str(&format!("DENIED	{}
", d));
    }
    o.push_str(&format!("ELAPSED	{:.3}
", p.elapsed_ms));
    o
}

pub fn parse_wire_text(text: &str) -> PowerReport {
    let mut rep = PowerReport {
        elapsed_ms: 0.0,
        elevated_like: false,
        last_wake_raw: 0,
        wake_sources: Vec::new(),
        requests: Vec::new(),
        requests_total_entries: 0,
        timers: Vec::new(),
        wake_armed: Vec::new(),
        denied: Vec::new(),
    };
    for line in text.lines() {
        let mut it = line.split('\t');
        match it.next() {
            Some("LAST_WAKE") => rep.last_wake_raw = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            Some("WAKE_SOURCE") => rep.wake_sources.push(it.next().unwrap_or("").to_string()),
            Some("WAKE_ARMED") => rep.wake_armed.push(it.next().unwrap_or("").to_string()),
            Some("REQUESTS_TOTAL") => rep.requests_total_entries = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            Some("REQUEST") => {
                let kinds_raw = it.next().unwrap_or("");
                let total = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let who = it.next().unwrap_or("").to_string();
                let reason = it.next().unwrap_or("").to_string();
                let mut kinds = Vec::new();
                for kv in kinds_raw.split(',') {
                    if let Some((k, n)) = kv.split_once('=') {
                        kinds.push((k.to_string(), n.parse().unwrap_or(0)));
                    }
                }
                rep.requests.push(PowerRequest { kinds, who, reason, total, kind_hint: String::new() });
            }
            Some("TIMER") => rep.timers.push(it.next().unwrap_or("").to_string()),
            Some("DENIED") => rep.denied.push(match it.next().unwrap_or("") {
                "谁在阻止睡眠（GetPowerRequestList）" => "谁在阻止睡眠（GetPowerRequestList）",
                "唤醒定时器（WakeTimerList）" => "唤醒定时器（WakeTimerList）",
                _ => "x",
            }),
            Some("ELAPSED") => rep.elapsed_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            _ => {}
        }
    }
    rep.elevated_like = rep.denied.is_empty();
    rep
}
