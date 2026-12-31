//! Spike B — 电源四件套验证程序（Whothehell Phase 0）
//!
//! 三个未公开 `NtPowerInformation` 信息类 + 一个公开语义类，全部走 phnt `ntpoapi.h` 的定义：
//!   - `LastWakeTime`(14)         out: ULONGLONG（InterruptTime，100ns）
//!   - `SystemWakeSource`(35)     out: PO_WAKE_SOURCE_INFO（上次唤醒来源）
//!   - `GetPowerRequestList`(45)  out: POWER_REQUEST_LIST（谁在要求保持唤醒）
//!   - `WakeTimerList`(50)        out: WAKE_TIMER_INFO[]（定时唤醒器）
//!
//! 子命令：`all` | `wake` | `lastwake` | `requests` | `timers` | `raw <class>`
//! 目标是能和 `powercfg /requests`、`/lastwake`、`/waketimers` 逐条对齐（管理员下）。

#![allow(non_snake_case)]
use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};

use spike0::*;

const LAST_WAKE_TIME: u32 = 14;
const SYSTEM_WAKE_SOURCE: u32 = 35;
const GET_POWER_REQUEST_LIST: u32 = 45;
const WAKE_TIMER_LIST: u32 = 50;

const REQUEST_KINDS: [&str; 6] = [
    "DisplayRequired",
    "SystemRequired",
    "AwayModeRequired",
    "ExecutionRequired",
    "PerfBoostRequired",
    "ActiveLockScreenRequired",
];

#[repr(C)]
#[derive(Clone, Copy)]
struct DiagnosticBuffer {
    Size: usize,
    CallerType: u32,
    // 4 字节对齐填充由 repr(C) 自动补
    OffsetA: usize, // 进程：ProcessImageNameOffset；设备：DeviceDescriptionOffset
    IdOrLow: u32,   // 进程：ProcessId；设备：DevicePathOffset 低 32 位
    TagOrHigh: u32, // 进程：ServiceTag；设备：DevicePathOffset 高 32 位
    ReasonOffset: usize,
}

impl Default for DiagnosticBuffer {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PowerRequestV4 {
    SupportedRequestMask: u32,
    PowerRequestCount: [u32; 6],
    Diagnostic: DiagnosticBuffer,
}

fn main() {
    for (name, got, want) in layout_report() {
        if got != want {
            eprintln!("[FATAL] 结构体 {name} 尺寸不符：got={got} want={want}");
            std::process::exit(2);
        }
    }
    if size_of::<DiagnosticBuffer>() != 40 {
        eprintln!("[FATAL] DIAGNOSTIC_BUFFER 尺寸 = {}（应为 40）", size_of::<DiagnosticBuffer>());
        std::process::exit(2);
    }
    if size_of::<PowerRequestV4>() != 72 {
        eprintln!("[FATAL] POWER_REQUEST(V4) 尺寸 = {}（应为 72）", size_of::<PowerRequestV4>());
        std::process::exit(2);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("all");
    match cmd {
        "all" => {
            cmd_lastwake();
            println!();
            cmd_wake();
            println!();
            cmd_requests();
            println!();
            cmd_timers();
        }
        "lastwake" => cmd_lastwake(),
        "wake" => cmd_wake(),
        "requests" => cmd_requests(),
        "timers" => cmd_timers(),
        "raw" => {
            let class: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(45);
            cmd_raw(class);
        }
        _ => println!("用法：powerscan all | wake | lastwake | requests | timers | raw <class>"),
    }
}

/// 调 `NtPowerInformation` 拿输出缓冲；自动按 STATUS_BUFFER_TOO_SMALL / INFO_LENGTH_MISMATCH 扩容
fn query(class: u32, initial: usize) -> Result<(Vec<u8>, NTSTATUS), NTSTATUS> {
    let f = nt_power_information();
    let mut size = initial.max(4096);
    for _ in 0..6 {
        let mut buf: Vec<u8> = vec![0u8; size];
        let st = unsafe { f(class, std::ptr::null_mut(), 0, buf.as_mut_ptr() as *mut c_void, size as ULONG) };
        if st == STATUS_SUCCESS {
            buf.truncate(size);
            return Ok((buf, st));
        }
        if st == STATUS_INFO_LENGTH_MISMATCH || st == STATUS_BUFFER_OVERFLOW || (st as u32) == 0xC000_0023 /* STATUS_BUFFER_TOO_SMALL */ {
            size *= 4;
            continue;
        }
        return Err(st);
    }
    Err(STATUS_INFO_LENGTH_MISMATCH)
}

/// 缓冲内按偏移读一个 NUL 结尾宽字符串（越界返回 None）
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

/// 解析 DIAGNOSTIC_BUFFER（ 是它在整个输出缓冲里的绝对偏移）
///
/// 实测（Win11 26300 提权）： 字段**不是 sizeof(DIAGNOSTIC_BUFFER)=40**，
/// 而是「诊断块总字节数，含后面的变长字符串」——实测值 124 / 252 / 180 / 100 / 26x …
/// 所以只能校验  且 ，不能要求 == 40。
fn describe_diag(buf: &[u8], diag_off: usize) -> String {
    if diag_off + size_of::<DiagnosticBuffer>() > buf.len() {
        return "<诊断块越界>".into();
    }
    let d: DiagnosticBuffer = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(diag_off) as *const DiagnosticBuffer) };
    if d.Size < size_of::<DiagnosticBuffer>() || diag_off + d.Size > buf.len() {
        return format!("<诊断块尺寸异常 Size={} 可用={}>", d.Size, buf.len().saturating_sub(diag_off));
    }
    let (who, extra) = match d.CallerType {
        0 => {
            // 内核/驱动：union 里是设备描述偏移 + 设备路径偏移
            let path_off = (d.IdOrLow as u64) | ((d.TagOrHigh as u64) << 32);
            let desc = if d.OffsetA != 0 { wstr_at(buf, diag_off.wrapping_add(d.OffsetA)).unwrap_or_default() } else { String::new() };
            let path = if path_off != 0 { wstr_at(buf, diag_off.wrapping_add(path_off as usize)).unwrap_or_default() } else { String::new() };
            let mut s = String::from("内核/驱动");
            if !desc.is_empty() { s.push_str(&format!(" [{desc}]")); }
            if !path.is_empty() { s.push_str(&format!(" {path}")); }
            (s, String::new())
        }
        1 | 2 => {
            let img = wstr_at(buf, diag_off.wrapping_add(d.OffsetA)).unwrap_or_else(|| "<无镜像名>".into());
            let kind = if d.CallerType == 1 { "进程" } else { "共享服务进程" };
            (format!("{kind} PID={} {}", d.IdOrLow, img), String::new())
        }
        other => (format!("未知 CallerType={other}"), String::new()),
    };
    let _ = extra;
    let reason = if d.ReasonOffset != 0 {
        let ro = diag_off.wrapping_add(d.ReasonOffset);
        if ro + 32 <= buf.len() {
            let flags = u32::from_le_bytes([buf[ro], buf[ro + 1], buf[ro + 2], buf[ro + 3]]);
            let off1 = usize::from_le_bytes(buf[ro + 8..ro + 16].try_into().unwrap());
            if flags & 1 != 0 {
                wstr_at(buf, ro.wrapping_add(off1)).unwrap_or_else(|| format!("<reason flags={flags:#x} 无字符串>"))
            } else {
                let res_id = u16::from_le_bytes([buf[ro + 16], buf[ro + 17]]);
                let s = wstr_at(buf, ro.wrapping_add(off1)).unwrap_or_default();
                format!("<资源字符串 {s} #{res_id}>")
            }
        } else {
            "<reason 越界>".into()
        }
    } else {
        String::new()
    };
    if reason.is_empty() { who } else { format!("{who} | reason: {reason}") }
}

// ---------------------------------------------------------------------------

fn cmd_lastwake() {
    println!("== LastWakeTime (class 14) ==");
    let boot = boot_time_epoch();
    match query(LAST_WAKE_TIME, 64) {
        Ok((buf, _)) => {
            let v = u64::from_le_bytes(buf[0..8].try_into().unwrap());
            let secs = v as f64 / 10_000_000.0;
            println!("InterruptTime 原值 : {v} (100ns) = {:.3} s", secs);
            let epoch = boot + Duration::from_secs_f64(secs);
            println!("换算为本地时间   : {}", fmt_unix(epoch));
            println!("（配合 SystemWakeSource 判断上次是哪种源唤醒的）");
        }
        Err(st) => println!("[FAIL] NtPowerInformation(14) → 0x{:08X}{}", st as u32, hint(st)),
    }
}

fn cmd_wake() {
    println!("== SystemWakeSource (class 35) ==");
    match query(SYSTEM_WAKE_SOURCE, 4096) {
        Ok((buf, _)) => {
            let count = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
            println!("唤醒源条目数：{count}");
            for i in 0..count {
                let o = 4 + i * 4;
                if o + 4 > buf.len() {
                    break;
                }
                let off = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap()) as usize;
                if off + 8 > buf.len() {
                    println!("  [{i}] 偏移 {off:#x} 越界");
                    continue;
                }
                let ty = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
                let size = u32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap());
                let desc = match ty {
                    0 => wstr_at(&buf, off + 8).unwrap_or_else(|| "<无实例路径>".into()),
                    1 => {
                        let v = u32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap());
                        match v {
                            0 => "PowerButton".into(),
                            1 => "SleepButton".into(),
                            2 => "Rtc（定时器/CMOS）".into(),
                            3 => "DozeToHibernate".into(),
                            x => format!("Fixed#{x}"),
                        }
                    }
                    2 | 3 => format!("[T{}] {}", if ty == 2 { "定时器" } else { "推断定时器" }, describe_diag(&buf, off + 8)),
                    4 => {
                        let v = u32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap());
                        match v {
                            0 => "Internal:DozeToHibernate".into(),
                            1 => "Internal:PredictedUserPresence".into(),
                            x => format!("Internal#{x}"),
                        }
                    }
                    other => format!("未知类型 {other}"),
                };
                println!("  [{i}] type={ty} size={size} → {desc}");
            }
            if count == 0 {
                println!("  （空：系统未记录到唤醒源，常见于桌面长期不休眠/刚启动）");
            }
        }
        Err(st) => println!("[FAIL] NtPowerInformation(35) → 0x{:08X}{}", st as u32, hint(st)),
    }
}

fn cmd_requests() {
    let hex = std::env::args().any(|a| a == "--hex");
    println!("== GetPowerRequestList (class 45) ==");
    match query(GET_POWER_REQUEST_LIST, 8192) {
        Ok((buf, _)) => {
            let count = usize::from_le_bytes(buf[0..8].try_into().unwrap());
            println!("电源请求条目数：{count}");
            if count == 0 {
                println!("  （当前没有任何进程/驱动持有电源请求）");
            }
            for i in 0..count {
                let o = 8 + i * 8;
                if o + 8 > buf.len() {
                    break;
                }
                let off = usize::from_le_bytes(buf[o..o + 8].try_into().unwrap());
                if off + size_of::<PowerRequestV4>() > buf.len() {
                    println!("  [{i}] 偏移 {off:#x} 越界/尺寸异常");
                    continue;
                }
                let r: PowerRequestV4 = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const PowerRequestV4) };
                let diag_off = off + 32; // SupportedRequestMask(4) + Count[6](24) + 4 pad
                let kinds: Vec<String> = REQUEST_KINDS
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| r.PowerRequestCount[*k] > 0)
                    .map(|(k, n)| format!("{n}×{}", REQUEST_KINDS[k]))
                    .collect();
                println!("  [{i}] mask={:#04x} 请求={} ", r.SupportedRequestMask, if kinds.is_empty() { "—".to_string() } else { kinds.join(",") });
                println!("       {}", describe_diag(&buf, diag_off));
                if hex && i < 4 {
                    let end = (off + 128).min(buf.len());
                    let hx: Vec<String> = buf[off..end].chunks(8).map(|c| c.iter().map(|b| format!("{b:02X}")).collect::<String>()).collect();
                    println!("       HEX({}..{}) {}", off, end, hx.join(" "));
                }
                if std::env::var("SPIKE_DEBUG").is_ok() {
                    let raw = &buf[diag_off..diag_off + 40];
                    println!("       raw diag: {}", raw.iter().map(|b| format!("{b:02X}")).collect::<String>());
                }
            }
        }
        Err(st) => println!("[FAIL] NtPowerInformation(45) → 0x{:08X}{}", st as u32, hint(st)),
    }
}

fn cmd_timers() {
    println!("== WakeTimerList (class 50) ==");
    match query(WAKE_TIMER_LIST, 8192) {
        Ok((buf, _)) => {
            // WAKE_TIMER_INFO: OffsetToNext(8) DueTime(8) Period(4)+pad(4) DIAGNOSTIC_BUFFER(40 @24) = 64
            const REC: usize = 64;
            let mut off = 0usize;
            let mut n = 0usize;
            loop {
                if off + REC > buf.len() || n > 64 {
                    break;
                }
                let next = usize::from_le_bytes(buf[off..off + 8].try_into().unwrap());
                let due = i64::from_le_bytes(buf[off + 8..off + 16].try_into().unwrap());
                // 空表时内核仍返回 1 个全零条目（powercfg /waketimers 此时说"系统中不存在活动的唤醒计时器"）
                if next == 0 && due == 0 && buf[off..off + 64].iter().all(|b| *b == 0) {
                    break;
                }
                let period = u32::from_le_bytes(buf[off + 16..off + 20].try_into().unwrap());
                let boot = boot_time_epoch();
                let due_str = if due > 0 {
                    // DueTime 是中断时间（与 LastWakeTime 同基准）
                    fmt_unix(boot + Duration::from_secs_f64(due as f64 / 10_000_000.0))
                } else {
                    "已过期/相对时间".into()
                };
                let diag = describe_diag(&buf, off + 24);
                println!("  [{n}] due={due} ({due_str}) period={period}s  {diag}", );
                if std::env::var("SPIKE_DEBUG").is_ok() {
                    println!("      OffsetToNext = {next:#x} (= {next})");
                }
                n += 1;
                if next == 0 {
                    break;
                }
                // OffsetToNext 语义：内核给的是相对**当前条目**的偏移
                off += next;
                if next % 8 != 0 {
                    // 防御：不对齐则按绝对偏移试一次
                    if next + REC <= buf.len() && next > off {
                        off = next;
                    } else {
                        break;
                    }
                }
            }
            if n == 0 {
                println!("  （无定时唤醒器）");
            }
            println!("  解析条目数：{n}");
        }
        Err(st) => println!("[FAIL] NtPowerInformation(50) → 0x{:08X}{}", st as u32, hint(st)),
    }
}

fn cmd_raw(class: u32) {
    let t = Instant::now();
    match query(class, 4096) {
        Ok((buf, _)) => {
            let nz = buf.iter().rposition(|b| *b != 0).map(|i| i + 1).unwrap_or(0);
            println!("class={class} STATUS=0 非零字节数={nz}/{} 耗时={:.2}ms", buf.len(), t.elapsed().as_secs_f64() * 1000.0);
            let show = nz.min(96);
            println!("hex[0..{show}] = {}", buf[..show].iter().map(|b| format!("{b:02X}")).collect::<String>());
            println!("ascii = {}", buf[..show].iter().map(|b| if *b >= 32 && *b < 127 { *b as char } else { '.' }).collect::<String>());
        }
        Err(st) => println!("class={class} FAIL 0x{:08X}{}", st as u32, hint(st)),
    }
}

fn hint(st: NTSTATUS) -> &'static str {
    match st as u32 {
        0xC000_0022 => " (STATUS_ACCESS_DENIED — 需要管理员)",
        0xC000_000D => " (STATUS_INVALID_PARAMETER)",
        0xC000_0002 => " (STATUS_NOT_IMPLEMENTED)",
        0xC000_00BB => " (STATUS_NOT_SUPPORTED)",
        0xC000_0023 => " (STATUS_BUFFER_TOO_SMALL)",
        _ => "",
    }
}

/// 开机时刻（Unix epoch 秒），用 `QueryUnbiasedInterruptTime` 反推
fn boot_time_epoch() -> Duration {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let up = Duration::from_millis(unsafe { GetTickCount64() });
    now.checked_sub(up).unwrap_or(now)
}

fn fmt_unix(d: Duration) -> String {
    // 不引 chrono：自己算 UTC 年月日时分秒
    let secs = d.as_secs() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // 公历换算（Howard Hinnant 算法）
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}
