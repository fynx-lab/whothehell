//! Spike D — 音频会话（M5「谁在发声」）验证程序（Whothehell Phase 0）
//!
//! 子命令：
//!   devices                     枚举所有 render / capture 端点（含状态、是否默认）
//!   sessions [--watch ms]       列当前输出会话（PID / 进程 / 状态 / 静音 / 峰值）
//!   capture                     列麦克风（capture）会话
//!   mute <pid> <on|off>         对指定 PID 的所有会话静音 / 取消静音（不动系统音量）
//!
//! 对应 02 号文档 F5 的验收点：多会话区分、一键静音后 GetPeakValue 归零、多输出设备枚举、
//! Capture 会话能否用于麦克风实时占用。全部走 WASAPI（`IMMDeviceEnumerator` /
//! `IAudioSessionManager2` / `IAudioSessionControl2` / `IAudioMeterInformation` / `ISimpleAudioVolume`）。

#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("sessions");
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if init.is_err() {
        eprintln!("[WARN] CoInitializeEx: {init:?}");
    }
    let r = match cmd {
        "devices" => cmd_devices(),
        "sessions" => cmd_sessions(eRender, &args[1..]),
        "caption" | "capture" => cmd_sessions(eCapture, &args[1..]),
        "mute" => cmd_mute(&args[1..]),
        _ => {
            println!("用法：audioscan devices | sessions [--watch ms] | capture [--watch ms] | mute <pid> <on|off>");
            Ok(())
        }
    };
    if let Err(e) = r {
        eprintln!("[FAIL] {e:?}");
        std::process::exit(1);
    }
}

// ---------------------------------------------------------------------------
// 公共：端点枚举 + 名称
// ---------------------------------------------------------------------------

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn device_name(device: &IMMDevice) -> String {
    unsafe {
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return "<无属性存储>".into();
        };
        let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) else {
            return "<无名称>".into();
        };
        let s = prop_to_string(&prop);
        if s.is_empty() { "<空名称>".into() } else { s }
    }
}

fn device_state_str(s: DEVICE_STATE) -> &'static str {
    match s.0 {
        1 => "ACTIVE",
        2 => "DISABLED",
        4 => "NOTPRESENT",
        8 => "UNPLUGGED",
        _ => "?",
    }
}

fn flow_str(f: EDataFlow) -> &'static str {
    match f {
        eRender => "render(输出)",
        eCapture => "capture(麦克风)",
        eAll => "all",
        _ => "?",
    }
}

/// (端点, 名称, 是否默认, 状态)
fn list_endpoints(flow: EDataFlow, states: DEVICE_STATE) -> Result<Vec<(IMMDevice, String, bool, DEVICE_STATE)>> {
    let en = enumerator()?;
    let coll = unsafe { en.EnumAudioEndpoints(flow, states) }?;
    let default_id = unsafe { en.GetDefaultAudioEndpoint(flow, eConsole) }.ok().and_then(|d| unsafe { d.GetId() }.ok());
    let default_id = default_id.map(|p| pwstr_owned(p));
    let n = unsafe { coll.GetCount() }?;
    let mut out = Vec::new();
    for i in 0..n {
        let dev = unsafe { coll.Item(i) }?;
        let state = unsafe { dev.GetState() }?;
        let id = pwstr_owned(unsafe { dev.GetId() }?);
        let name = device_name(&dev);
        let is_default = default_id.as_deref() == Some(id.as_str());
        out.push((dev, name, is_default, state));
    }
    Ok(out)
}

/// PWSTR → String（并释放 CoTaskMem）
fn pwstr_owned(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        s
    }
}

// ---------------------------------------------------------------------------
// devices
// ---------------------------------------------------------------------------

fn cmd_devices() -> Result<()> {
    for flow in [eRender, eCapture] {
        let eps = list_endpoints(flow, DEVICE_STATE(0x0F))?; // 包含未激活的，便于看状态
        println!("== {} 端点 {} 个 ==", flow_str(flow), eps.len());
        println!("  {:<4} {:<12} {}", "默认", "状态", "名称");
        for (_d, name, is_default, state) in &eps {
            println!("  {:<4} {:<12} {}", if *is_default { "★" } else { "" }, device_state_str(*state), name);
        }
    }
    println!("\n（注：枚举用 DEVICE_STATE_ACTIVE 才是「当前可用端点」；上面为了看状态把全部状态都列了）");
    Ok(())
}

// ---------------------------------------------------------------------------
// sessions
// ---------------------------------------------------------------------------

struct Row {
    endpoint: String,
    pid: u32,
    process: String,
    state: AudioSessionState,
    muted: bool,
    peak: f32,
    instance_id: String,
    display: String,
}

fn collect_sessions(flow: EDataFlow, names: &std::collections::HashMap<u32, String>) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    let eps = list_endpoints(flow, DEVICE_STATE_ACTIVE)?;
    for (dev, name, _is_default, _state) in eps {
        let mgr: IAudioSessionManager2 = match unsafe { dev.Activate(CLSCTX_ALL, None) } {
            Ok(m) => m,
            Err(e) => {
                eprintln!("[WARN] Activate(IAudioSessionManager2) 失败于「{name}」: {e:?}");
                continue;
            }
        };
        let en = unsafe { mgr.GetSessionEnumerator() }?;
        let n = unsafe { en.GetCount() }?;
        for j in 0..n {
            let ctrl: IAudioSessionControl = unsafe { en.GetSession(j) }?;
            let ctrl2: IAudioSessionControl2 = ctrl.cast()?;
            let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
            let state = unsafe { ctrl.GetState() }.unwrap_or(AudioSessionState(0));
            let muted = ctrl.cast::<ISimpleAudioVolume>().ok().and_then(|v| unsafe { v.GetMute() }.ok()).map(|b| b.as_bool()).unwrap_or(false);
            let peak = ctrl.cast::<IAudioMeterInformation>().ok().and_then(|m| unsafe { m.GetPeakValue() }.ok()).unwrap_or(0.0);
            let instance_id = unsafe { ctrl2.GetSessionInstanceIdentifier() }.map(pwstr_owned).unwrap_or_default();
            let display = unsafe { ctrl.GetDisplayName() }.map(pwstr_owned).unwrap_or_default();
            let process = if pid == 0 {
                "系统声音".to_string()
            } else {
                names.get(&pid).cloned().unwrap_or_else(|| "?".into())
            };
            rows.push(Row { endpoint: name.clone(), pid, process, state, muted, peak, instance_id, display });
        }
    }
    Ok(rows)
}

fn state_str(s: AudioSessionState) -> &'static str {
    match s.0 {
        0 => "Inactive",
        1 => "Active",
        2 => "Expired",
        _ => "?",
    }
}

/// PROPVARIANT -> String（只处理设备友好名会用到的 VT_LPWSTR / VT_BSTR）
fn prop_to_string(p: &PROPVARIANT) -> String {
    unsafe {
        let inner = &p.Anonymous.Anonymous;
        match inner.vt.0 as u32 {
            31 => {
                let pw = inner.Anonymous.pwszVal;
                if pw.is_null() {
                    String::new()
                } else {
                    pw.to_string().unwrap_or_default()
                }
            }
            8 => inner.Anonymous.bstrVal.to_string(),
            _ => String::new(),
        }
    }
}

fn cmd_sessions(flow: EDataFlow, args: &[String]) -> Result<()> {
    let names = spike0::process_names();
    let mut watch_ms: u64 = 0;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--watch" {
            watch_ms = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(2000);
            i += 2;
        } else {
            i += 1;
        }
    }
    let rows = collect_sessions(flow, &names)?;
    println!("== {} 会话（活动端点） ==", flow_str(flow));
    if rows.is_empty() {
        println!("  （没有任何会话）");
        return Ok(());
    }
    println!("  {:<7} {:<24} {:<9} {:<5} {:>8}  {:<28} {}", "PID", "Process", "State", "Mute", "Peak", "Endpoint", "InstanceId(后10)");
    for r in &rows {
        println!(
            "  {:<7} {:<24} {:<9} {:<5} {:>8.4}  {:<28} {}",
            r.pid,
            trunc(&r.process, 24),
            state_str(r.state),
            if r.muted { "MUTE" } else { "-" },
            r.peak,
            trunc(&r.endpoint, 34),
            tail(&r.instance_id, 10)
        );
    }
    let active = rows.iter().filter(|r| r.state.0 == 1).count();
    let inactive = rows.iter().filter(|r| r.state.0 == 0).count();
    let expired = rows.iter().filter(|r| r.state.0 == 2).count();
    let muted_sess = rows.iter().filter(|r| r.muted).count();
    println!("\n  Active={active} Inactive={inactive} Expired={expired} 静音会话={muted_sess}");
    println!("  注：只有 Active 且 Peak>0 才能说「正在发声」；Inactive/Expired 不是元凶");

    if watch_ms > 0 {
        println!("\n== 采样 {watch_ms} ms：每个 (PID,端点,会话) 的最大峰值 ==");
        let mut maxes: BTreeMap<(u32, String, String), (String, f32, bool)> = BTreeMap::new();
        let start = Instant::now();
        let mut samples = 0u32;
        while start.elapsed() < Duration::from_millis(watch_ms) {
            let cur = collect_sessions(flow, &names)?;
            for r in cur {
                let key = (r.pid, r.endpoint.clone(), r.instance_id.clone());
                let e = maxes.entry(key).or_insert((r.process.clone(), 0.0, r.muted));
                if r.peak > e.1 {
                    e.1 = r.peak;
                }
                e.2 = r.muted;
            }
            samples += 1;
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("  采样 {} 次", samples);
        println!("  {:<7} {:<24} {:<6} {:>8}  {:<28}", "PID", "Process", "Mute", "MaxPeak", "Endpoint");
        for ((pid, endpoint, _), (process, max_peak, muted)) in &maxes {
            println!(
                "  {:<7} {:<24} {:<6} {:>8.4}  {:<28}",
                pid,
                trunc(process, 24),
                if *muted { "MUTE" } else { "-" },
                max_peak,
                trunc(endpoint, 34)
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// mute
// ---------------------------------------------------------------------------

fn cmd_mute(args: &[String]) -> Result<()> {
    if args.len() < 2 {
        println!("用法：audioscan mute <pid> <on|off>");
        return Ok(());
    }
    let pid: u32 = args[0].parse().unwrap_or(0);
    let on = args[1] == "on";
    let names = spike0::process_names();
    let rows = collect_sessions(eRender, &names)?;
    let mut hit = 0;
    for (dev, name, _, _) in list_endpoints(eRender, DEVICE_STATE_ACTIVE)? {
        let _ = (&dev, &name);
        let mgr: IAudioSessionManager2 = unsafe { dev.Activate(CLSCTX_ALL, None) }?;
        let en = unsafe { mgr.GetSessionEnumerator() }?;
        let n = unsafe { en.GetCount() }?;
        for j in 0..n {
            let ctrl: IAudioSessionControl = unsafe { en.GetSession(j) }?;
            let ctrl2: IAudioSessionControl2 = ctrl.cast()?;
            let spid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
            if spid != pid {
                continue;
            }
            let vol: ISimpleAudioVolume = ctrl.cast()?;
            unsafe { vol.SetMute(on, std::ptr::null()) }?;
            let now_mute = unsafe { vol.GetMute() }?.as_bool();
            println!("  muted={now_mute}  pid={spid}  endpoint={name}");
            hit += 1;
        }
    }
    println!("命中会话 {} 个（pid={pid}, 目标 mute={on}）", hit);
    let _ = rows;
    Ok(())
}

fn tail(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        format!("…{}", chars[chars.len() - n..].iter().collect::<String>())
    }
}

fn trunc(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        format!("{}…", chars[..n.saturating_sub(1)].iter().collect::<String>())
    }
}
