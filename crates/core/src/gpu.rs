//! Spike C / M6 — 「谁在用 GPU（独显/核显）」：PDH GPU Engine + GPU Process Memory + DXGI LUID → 型号。
//!
//! 路线（docs/research/02-winapi-feasibility.md §F6，plan D4）：
//! - PDH 计数器实例名形如 `pid_24200_luid_0x00000000_0x0000C4E1_phys_0_eng_0_engtype_3D`
//!   → 直接拿到 PID + 适配器 LUID + 引擎类型（3D/Copy/VideoDecode/VideoEncode/…）；
//! - `\GPU Engine(*)\Running Time` 做差 → 窗口内 GPU 引擎活跃毫秒数（区分持续占用与刷一下）；
//! - `\GPU Process Memory(*)\Dedicated Usage` → 每个进程的专用显存占用（也能发现只占显存、无引擎活动的进程）；
//! - `IDXGIFactory1::EnumAdapters1` + `GetDesc1` → LUID → 型号（`DXGI_ADAPTER_DESC1.Description`）；
//! - 全部免管理员（PDH + DXGI 都是普通用户可读）。
//!
//! ⚠️ 措辞红线（plan R8）：只能说「独显上有活动（哪个进程、哪个引擎、多少 %）」，
//! **不能**说「被唤醒」—— 无窗口的 3D 活动也要如实标成“无窗口”。

#![allow(non_snake_case)]

use std::collections::BTreeMap;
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
const COUNTER_PATH: &str = r"\GPU Engine(*)\Utilization Percentage";
const COUNTER_RUNNING: &str = r"\GPU Engine(*)\Running Time";
const COUNTER_MEMORY: &str = r"\GPU Process Memory(*)\Dedicated Usage";
/// 只有显存占用、没有引擎利用率的进程：至少 32 MiB 才单独展示，避免刷屏。
const MEMORY_ONLY_MIN_BYTES: u64 = 32 * 1024 * 1024;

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

/// 实例名前缀：`pid_<n>_luid_0x<high>_0x<low>_phys_<p>[...]`
fn parse_pid_luid(name: &str) -> Option<(u32, i32, u32)> {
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
    Some((pid, high, low))
}

/// GPU Engine 实例名：`pid_<n>_luid_0x<high>_0x<low>_phys_<p>_eng_<e>_engtype_<type>`
fn parse_instance(name: &str) -> Option<(u32, i32, u32, String)> {
    let (pid, high, low) = parse_pid_luid(name)?;
    let rest: Vec<&str> = name.split('_').collect();
    let idx = rest.iter().position(|x| *x == "engtype")?;
    let eng = rest.get(idx + 1).copied().unwrap_or("?").to_string();
    Some((pid, high, low, eng))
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
    /// 采样窗口内该进程的 GPU 引擎活跃时间（Running Time 差额换算成 ms）
    pub running_ms: f64,
    /// `GPU Process Memory(*)\Dedicated Usage`（字节，窗口内最大观测值）
    pub dedicated_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct GpuReport {
    pub adapters: Vec<GpuAdapter>,
    pub activities: Vec<GpuActivity>,
    pub sample_seconds: f32,
    pub elapsed_ms: f64,
    pub error: Option<String>,
    pub warnings: Vec<String>,
}

fn add_pdh_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let w = wide(path);
    let mut counter: PDH_HCOUNTER = 0;
    let rc = unsafe { PdhAddEnglishCounterW(query, w.as_ptr(), 0, &mut counter) };
    if rc == 0 { Some(counter) } else { None }
}

/// 读取一个 PDH 数组计数器；处理 `PDH_MORE_DATA` 重试与对齐。
fn read_counter_array(counter: PDH_HCOUNTER, mut f: impl FnMut(&str, f64)) {
    let mut size: u32 = 0;
    let mut count: u32 = 0;
    let rc = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut())
    };
    if rc != PDH_MORE_DATA || size == 0 {
        return;
    }
    // 用 u64 分配保证 8 字节对齐；多留几项避免驱动写入超过声明 size。
    let mut words: Vec<u64> = vec![0u64; (size as usize + 7) / 8 + 8];
    let mut size2 = (words.len() * 8) as u32;
    let mut count2: u32 = 0;
    let rc2 = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size2,
            &mut count2,
            words.as_mut_ptr() as *mut PdhFmtCounterValueItemW,
        )
    };
    if rc2 != 0 {
        return;
    }
    let items = unsafe { std::slice::from_raw_parts(words.as_ptr() as *const PdhFmtCounterValueItemW, count2 as usize) };
    for it in items {
        let n = wstr_len(it.szName);
        if n == 0 {
            continue;
        }
        let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(it.szName, n) });
        f(&name, it.double_value);
    }
}

/// 采样 `seconds` 秒：GPU 引擎利用率 + Running Time 差额 + 进程专用显存，
/// 按 (适配器, PID) 汇总。
pub fn sample(seconds: f32) -> GpuReport {
    let t0 = Instant::now();
    let adapters = adapters();
    let mut rep = GpuReport {
        adapters: adapters.clone(),
        activities: Vec::new(),
        sample_seconds: seconds,
        elapsed_ms: 0.0,
        error: None,
        warnings: Vec::new(),
    };

    let mut query: PDH_HQUERY = 0;
    let rc = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
    if rc != 0 {
        rep.error = Some(format!("PdhOpenQueryW 失败（{rc:#x}）"));
        rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return rep;
    }
    let Some(counter_util) = add_pdh_counter(query, COUNTER_PATH) else {
        rep.error = Some("PdhAddEnglishCounterW 失败 —— 这台机器可能没有 GPU Engine 计数器".into());
        unsafe { PdhCloseQuery(query) };
        rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return rep;
    };
    let counter_running = add_pdh_counter(query, COUNTER_RUNNING);
    if counter_running.is_none() {
        rep.warnings.push("Running Time 计数器不可用，GPU 活跃时间不显示".into());
    }
    let counter_memory = add_pdh_counter(query, COUNTER_MEMORY);
    if counter_memory.is_none() {
        rep.warnings.push("GPU Process Memory 计数器不可用，显存占用不显示".into());
    }

    // 首采建立速率基线。
    unsafe { PdhCollectQueryData(query) };
    let mut last_collect = Instant::now();

    // Running Time 是累计值：读取基线与后续每次采样做差（单位 100ns）。
    let mut prev_running: BTreeMap<(u32, i32, u32, String), f64> = BTreeMap::new();
    if let Some(c) = counter_running {
        read_counter_array(c, |name, v| {
            // 个别引擎实测出现 1.8446744e19（u64 溢出附近）的复位/垃圾值，直接排除。
            if v.is_finite() && v >= 0.0 && v < 1.0e14 {
                if let Some((pid, high, low, eng)) = parse_instance(name) {
                    prev_running.insert((pid, high, low, eng), v);
                }
            }
        });
    }

    // (pid, luid_high, luid_low, engine) -> max pct
    let mut agg: BTreeMap<(u32, i32, u32, String), f64> = BTreeMap::new();
    let mut running_100ns: BTreeMap<(u32, i32, u32), f64> = BTreeMap::new();
    let mut memory: BTreeMap<(u32, i32, u32), u64> = BTreeMap::new();
    let deadline = Instant::now() + Duration::from_secs_f32(seconds.max(0.3));
    loop {
        std::thread::sleep(Duration::from_millis(400));
        let collected_at = Instant::now();
        unsafe { PdhCollectQueryData(query) };
        // 单个引擎在两次采样间的活跃时间不可能超过墙钟时间；放宽到 2 倍以容忍计数粒度。
        let max_delta_100ns = collected_at.duration_since(last_collect).as_secs_f64() * 1.0e7 * 2.0 + 1.0e6;
        last_collect = collected_at;

        read_counter_array(counter_util, |name, v| {
            let Some((pid, high, low, eng)) = parse_instance(name) else { return };
            if !v.is_finite() || v <= 0.0 {
                return;
            }
            let e = agg.entry((pid, high, low, eng)).or_insert(0.0);
            if v > *e {
                *e = v;
            }
        });

        if let Some(c) = counter_running {
            let mut cur: BTreeMap<(u32, i32, u32, String), f64> = BTreeMap::new();
            read_counter_array(c, |name, v| {
                if v.is_finite() && v >= 0.0 && v < 1.0e14 {
                    if let Some((pid, high, low, eng)) = parse_instance(name) {
                        cur.insert((pid, high, low, eng), v);
                    }
                }
            });
            if !prev_running.is_empty() {
                for (key, &newv) in &cur {
                    if let Some(&oldv) = prev_running.get(key) {
                        let delta = newv - oldv;
                        // 忽略计数器复位/异常跳变（大于本次墙钟间隔允许值）。
                        if delta > 0.0 && delta <= max_delta_100ns {
                            let (pid, high, low, _) = key;
                            *running_100ns.entry((*pid, *high, *low)).or_insert(0.0) += delta;
                        }
                    }
                }
            }
            prev_running = cur;
        }

        if let Some(c) = counter_memory {
            read_counter_array(c, |name, v| {
                if !v.is_finite() || v <= 0.0 {
                    return;
                }
                if let Some((pid, high, low)) = parse_pid_luid(name) {
                    let bytes = v.round() as u64;
                    let e = memory.entry((pid, high, low)).or_insert(0);
                    if bytes > *e {
                        *e = bytes;
                    }
                }
            });
        }

        if Instant::now() >= deadline {
            break;
        }
    }
    unsafe { PdhCloseQuery(query) };

    // 汇总 + 解析进程名/适配器名
    let names = crate::process::names();
    let mut by_proc: BTreeMap<(i32, u32, u32), GpuActivity> = BTreeMap::new();
    let make_activity = |pid: u32, high: i32, low: u32| -> GpuActivity {
        let adapter = adapters.iter().find(|a| a.luid_high == high && a.luid_low == low);
        let (aname, is_discrete) = match adapter {
            Some(a) => (a.name.clone(), a.is_discrete),
            None => (format!("未知适配器 LUID {high:#x}:{low:#x}"), false),
        };
        GpuActivity {
            adapter: aname,
            is_discrete,
            luid_high: high,
            luid_low: low,
            pid,
            process: if pid == 0 {
                "System".into()
            } else {
                names.get(&pid).cloned().unwrap_or_else(|| "?".into())
            },
            engines: Vec::new(),
            max_pct: 0.0,
            running_ms: 0.0,
            dedicated_bytes: 0,
        }
    };

    for ((pid, high, low, eng), pct) in agg {
        let e = by_proc.entry((high, low, pid)).or_insert_with(|| make_activity(pid, high, low));
        if pct > e.max_pct {
            e.max_pct = pct;
        }
        match e.engines.iter_mut().find(|(k, _)| *k == eng) {
            Some((_, v)) => {
                if pct > *v {
                    *v = pct;
                }
            }
            None => e.engines.push((eng, pct)),
        }
    }

    for ((pid, high, low), bytes) in memory {
        if let Some(e) = by_proc.get_mut(&(high, low, pid)) {
            e.dedicated_bytes = bytes;
        } else if bytes >= MEMORY_ONLY_MIN_BYTES {
            let mut e = make_activity(pid, high, low);
            e.dedicated_bytes = bytes;
            by_proc.insert((high, low, pid), e);
        }
    }

    for ((pid, high, low), delta_100ns) in running_100ns {
        if let Some(e) = by_proc.get_mut(&(high, low, pid)) {
            e.running_ms = delta_100ns / 10_000.0; // 100ns -> ms
        }
    }

    let mut activities: Vec<GpuActivity> = by_proc.into_values().collect();
    for a in activities.iter_mut() {
        a.engines.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    }
    activities.sort_by(|x, y| {
        let x_active = x.max_pct > 0.0 || x.running_ms > 0.0;
        let y_active = y.max_pct > 0.0 || y.running_ms > 0.0;
        y_active
            .cmp(&x_active)
            .then_with(|| y.max_pct.partial_cmp(&x.max_pct).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| y.dedicated_bytes.cmp(&x.dedicated_bytes))
            .then_with(|| x.pid.cmp(&y.pid))
    });
    rep.activities = activities;
    rep.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_and_memory_instance_names() {
        assert_eq!(
            parse_instance("pid_24328_luid_0x00000000_0x00015594_phys_0_eng_0_engtype_3d"),
            Some((24328, 0, 0x00015594, "3d".to_string()))
        );
        assert_eq!(
            parse_pid_luid("pid_69048_luid_0x00000000_0x00015594_phys_0"),
            Some((69048, 0, 0x00015594))
        );
        assert_eq!(parse_pid_luid("pid_123_phys_1"), None);
    }
}
