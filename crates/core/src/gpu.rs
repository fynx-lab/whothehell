//! Spike C / M6 — 「谁在唤醒独立显卡」：PDH `\GPU Engine(*)\Utilization Percentage` + DXGI LUID → 型号。
//!
//! 路线（docs/research/02-winapi-feasibility.md §F6，plan D4）：
//! - PDH 计数器实例名形如 `pid_24200_luid_0x00000000_0x0000C4E1_phys_0_eng_0_engtype_3D`
//!   → 直接拿到 PID + 适配器 LUID + 引擎类型（3D/Copy/VideoDecode/VideoEncode/…）；
//! - `IDXGIFactory1::EnumAdapters1` + `GetDesc1` → LUID → 型号（`DXGI_ADAPTER_DESC1.Description`）；
//! - 全部免管理员（PDH + DXGI 都是普通用户可读）。
//!
//! ⚠️ 措辞红线（plan R8）：只能说「独显上有活动（哪个进程、哪个引擎、多少 %）」，
//! **不能**说「被唤醒」—— 无窗口的 3D 活动也要如实标成“无窗口”。

#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

// ---------------------------------------------------------------------------
// DXGI：适配器 + LUID
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct GpuAdapter {
    pub name: String,
    pub luid_high: i32,
    pub luid_low: u32,
    pub dedicated_mb: u64,
    pub vendor_id: u32,
    pub is_discrete: bool,
}

pub fn adapters() -> Vec<GpuAdapter> {
    let mut out = Vec::new();
    let Ok(factory): Result<IDXGIFactory1, _> = (unsafe { CreateDXGIFactory1() }) else {
        return out;
    };
    let mut i = 0u32;
    loop {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        i += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        let end = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end]);
        // 软件适配器（Microsoft Basic Render Driver）标志位 2
        if desc.Flags & 2 != 0 {
            continue;
        }
        let dedicated_mb = (desc.DedicatedVideoMemory / (1024 * 1024)) as u64;
        out.push(GpuAdapter {
            name,
            luid_high: desc.AdapterLuid.HighPart,
            luid_low: desc.AdapterLuid.LowPart,
            dedicated_mb,
            vendor_id: desc.VendorId,
            is_discrete: desc.VendorId != 0x8086 && dedicated_mb >= 1024,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// PDH
// ---------------------------------------------------------------------------

#[allow(non_camel_case_types)]
type PDH_HQUERY = isize;
#[allow(non_camel_case_types)]
type PDH_HCOUNTER = isize;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    szName: *mut u16,
    /// CStatus (u32) + 4 字节对齐填充 + union(double) —— 共 16 字节
    CStatus: u32,
    _pad: u32,
    double_value: f64,
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut PDH_HQUERY) -> u32;
    fn PdhAddEnglishCounterW(query: PDH_HQUERY, path: *const u16, user_data: usize, counter: *mut PDH_HCOUNTER) -> u32;
    fn PdhCollectQueryData(query: PDH_HQUERY) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: PDH_HCOUNTER,
        format: u32,
        buffer_size: *mut u32,
        item_count: *mut u32,
        item_buffer: *mut PdhFmtCounterValueItemW,
    ) -> u32;
    fn PdhCloseQuery(query: PDH_HQUERY) -> u32;
}

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const COUNTER_PATH: &str = "\\GPU Engine(*)\\Utilization Percentage";

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn wstr_len(p: *const u16) -> usize {
    if p.is_null() {
        return 0;
    }
    let mut n = 0usize;
    while n < 4096 && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    n
}

#[derive(Clone, Debug)]
pub struct GpuActivity {
    pub adapter: String,
    pub is_discrete: bool,
    pub luid_high: i32,
    pub luid_low: u32,
    pub pid: u32,
    pub process: String,
    /// (引擎类型, 采样窗口内最大利用率 %)
    pub engines: Vec<(String, f64)>,
    pub max_pct: f64,
}

#[derive(Clone, Debug)]
pub struct GpuReport {
    pub adapters: Vec<GpuAdapter>,
    pub activities: Vec<GpuActivity>,
    pub sample_seconds: f32,
    pub elapsed_ms: f64,
    pub error: Option<String>,
}

/// 实例名：`pid_<n>_luid_0x<high8>_0x<low8>_phys_<p>_eng_<e>_engtype_<type>`
fn parse_instance(name: &str) -> Option<(u32, i32, u32, String)> {
    let mut it = name.split('_');
    if it.next()? != "pid" {
        return None;
    }
    let pid: u32 = it.next()?.parse().ok()?;
    if it.next()? != "luid" {
        return None;
    }
    let high = u32::from_str_radix(it.next()?.trim_start_matches("0x"), 16).ok()? as i32;
    let low = u32::from_str_radix(it.next()?.trim_start_matches("0x"), 16).ok()?;
    // 找 engtype
    let rest: Vec<&str> = it.collect();
    let idx = rest.iter().position(|x| *x == "engtype")?;
    let eng = rest.get(idx + 1).copied().unwrap_or("?").to_string();
    Some((pid, high, low, eng))
}

/// 采样 `seconds` 秒的 GPU 引擎利用率，按 (适配器, PID, 引擎) 汇总。
pub fn sample(seconds: f32) -> GpuReport {
    let t0 = Instant::now();
    let adapters = adapters();
    let mut rep = GpuReport {
        adapters: adapters.clone(),
        activities: Vec::new(),
        sample_seconds: seconds,
        elapsed_ms: 0.0,
        error: None,
    };

    let mut query: PDH_HQUERY = 0;
    let path = wide(COUNTER_PATH);
    let rc = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
    if rc != 0 {
        rep.error = Some(format!("PdhOpenQueryW 失败（{rc:#x}）"));
        rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return rep;
    }
    let mut counter: PDH_HCOUNTER = 0;
    let rc = unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) };
    if rc != 0 {
        rep.error = Some(format!("PdhAddEnglishCounterW 失败（{rc:#x}）—— 这台机器可能没有 GPU Engine 计数器"));
        unsafe { PdhCloseQuery(query) };
        rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return rep;
    }

    // 首采（PDH 速率计数器需要两次采样）
    unsafe { PdhCollectQueryData(query) };

    // (pid, luid_high, luid_low, engine) -> max pct
    let mut agg: BTreeMap<(u32, i32, u32, String), f64> = BTreeMap::new();
    let deadline = Instant::now() + Duration::from_secs_f32(seconds.max(0.3));
    let mut first = true;
    loop {
        std::thread::sleep(Duration::from_millis(400));
        unsafe { PdhCollectQueryData(query) };
        if first {
            // 第一次 collect 只是建立基线，再采一次才有意义的值
            first = false;
        }
        // 读数组
        let mut size: u32 = 0;
        let mut count: u32 = 0;
        let rc = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut()) };
        if rc == PDH_MORE_DATA && size > 0 {
            let mut buf: Vec<u8> = vec![0u8; size as usize + 64];
            let mut size2 = buf.len() as u32;
            let mut count2: u32 = 0;
            let rc2 = unsafe {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size2, &mut count2, buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW)
            };
            if rc2 == 0 {
                let items = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const PdhFmtCounterValueItemW, count2 as usize) };
                for it in items {
                    let n = wstr_len(it.szName);
                    let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(it.szName, n) });
                    let Some((pid, high, low, eng)) = parse_instance(&name) else { continue };
                    let v = it.double_value;
                    if !v.is_finite() || v <= 0.0 {
                        continue;
                    }
                    let e = agg.entry((pid, high, low, eng)).or_insert(0.0);
                    if v > *e {
                        *e = v;
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    unsafe { PdhCloseQuery(query) };

    // 汇总 + 解析进程名/适配器名
    let names = crate::process::names();
    let mut by_proc: BTreeMap<(i32, u32, u32), GpuActivity> = BTreeMap::new();
    for ((pid, high, low, eng), pct) in agg {
        let adapter = adapters
            .iter()
            .find(|a| a.luid_high == high && a.luid_low == low)
            .cloned();
        let (aname, is_discrete) = match &adapter {
            Some(a) => (a.name.clone(), a.is_discrete),
            None => (format!("未知适配器 LUID {high:#x}:{low:#x}"), false),
        };
        let e = by_proc.entry((high, low, pid)).or_insert_with(|| GpuActivity {
            adapter: aname.clone(),
            is_discrete,
            luid_high: high,
            luid_low: low,
            pid,
            process: if pid == 0 { "System".into() } else { names.get(&pid).cloned().unwrap_or_else(|| "?".into()) },
            engines: Vec::new(),
            max_pct: 0.0,
        });
        if pct > e.max_pct {
            e.max_pct = pct;
        }
        // 同一进程同一引擎取最大
        match e.engines.iter_mut().find(|(k, _)| *k == eng) {
            Some((_, v)) => {
                if pct > *v {
                    *v = pct;
                }
            }
            None => e.engines.push((eng, pct)),
        }
    }
    let mut activities: Vec<GpuActivity> = by_proc.into_values().collect();
    for a in activities.iter_mut() {
        a.engines.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    }
    activities.sort_by(|x, y| y.max_pct.partial_cmp(&x.max_pct).unwrap_or(std::cmp::Ordering::Equal));
    rep.activities = activities;
    rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    rep
}

/// 让 rustc 不抱怨未用：c_void 保留给将来的其它 PDH 计数器签名
#[allow(dead_code)]
fn _unused(_p: *mut c_void) {}
