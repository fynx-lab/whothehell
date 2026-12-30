//! M5「谁在发声」——WASAPI 会话枚举（免管理员）。
//!
//! 实现要点 / 实测结论见 docs/spikes/audio.md：
//! - 枚举**所有活动 render 端点**（不只默认设备）；
//! - `GetPeakValue` 是音量/静音**之前**的流电平 → **静音后不会归零**，所以“已静音”只能看 `GetMute`；
//! - `PID 0` 的「系统声音」会话也会 Active 且带峰值，归因不到进程；
//! - 会话稳定去重键用 `GetSessionInstanceIdentifier`。

use std::collections::HashMap;

pub use windows::Win32::Media::Audio::{eCapture, eRender, EDataFlow};
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;

/// 每个线程第一次用 COM 前调一次（幂等；失败一般只是已初始化）
pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub name: String,
    pub active: bool,
    pub is_default: bool,
    pub state: &'static str,
}

#[derive(Clone, Debug)]
pub struct Session {
    /// 所在端点（友好名）
    pub endpoint: String,
    pub pid: u32,
    pub process: String,
    /// `AudioSessionStateActive`
    pub active: bool,
    pub state: &'static str,
    pub muted: bool,
    pub peak: f32,
    pub instance_id: String,
    /// PID 0 的系统声音会话：会出声，但**归因不到进程**
    pub system_sounds: bool,
}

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

fn state_str(s: AudioSessionState) -> &'static str {
    match s.0 {
        1 => "Active",
        2 => "Expired",
        _ => "Inactive",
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

/// 端点列表（`all_states=false` 只列 ACTIVE 的可用端点）
pub fn endpoints(flow: EDataFlow, all_states: bool) -> Vec<Endpoint> {
    let mut out = Vec::new();
    let Ok(en) = enumerator() else { return out };
    let mask = if all_states { DEVICE_STATE(0x0F) } else { DEVICE_STATE_ACTIVE };
    let Ok(coll) = (unsafe { en.EnumAudioEndpoints(flow, mask) }) else { return out };
    let default_name = unsafe { en.GetDefaultAudioEndpoint(flow, eConsole) }
        .ok()
        .map(|d| device_name(&d));
    let Ok(n) = (unsafe { coll.GetCount() }) else { return out };
    for i in 0..n {
        let Ok(dev) = (unsafe { coll.Item(i) }) else { continue };
        let state = unsafe { dev.GetState() }.unwrap_or(DEVICE_STATE(0));
        let name = device_name(&dev);
        out.push(Endpoint {
            is_default: default_name.as_deref() == Some(name.as_str()),
            active: state.0 == DEVICE_STATE_ACTIVE.0,
            state: device_state_str(state),
            name,
        });
    }
    out
}

/// 当前所有活动 render 会话（按端点 × 会话展平）
pub fn sessions(flow: EDataFlow) -> Vec<Session> {
    // 音频会话通常只有几个 PID；按需查询，避免每次刷新都扫描整机进程表。
    // 如果个别 PID 无法直接查询（受保护进程），再惰性回退到一次整机 Toolhelp 快照。
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut fallback_names: Option<HashMap<u32, String>> = None;
    let mut rows = Vec::new();
    let Ok(en) = enumerator() else { return rows };
    let Ok(coll) = (unsafe { en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }) else { return rows };
    let Ok(ep_count) = (unsafe { coll.GetCount() }) else { return rows };
    for i in 0..ep_count {
        let Ok(dev) = (unsafe { coll.Item(i) }) else { continue };
        let ep_name = device_name(&dev);
        let Ok(mgr): Result<IAudioSessionManager2> = (unsafe { dev.Activate(CLSCTX_ALL, None) }) else {
            continue;
        };
        let Ok(en) = (unsafe { mgr.GetSessionEnumerator() }) else { continue };
        let Ok(n) = (unsafe { en.GetCount() }) else { continue };
        for j in 0..n {
            let Ok(ctrl) = (unsafe { en.GetSession(j) }) else { continue };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
            let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
            let st = unsafe { ctrl.GetState() }.unwrap_or(AudioSessionState(0));
            let muted = ctrl
                .cast::<ISimpleAudioVolume>()
                .ok()
                .and_then(|v| unsafe { v.GetMute() }.ok())
                .map(|b| b.as_bool())
                .unwrap_or(false);
            let peak = ctrl
                .cast::<IAudioMeterInformation>()
                .ok()
                .and_then(|m| unsafe { m.GetPeakValue() }.ok())
                .unwrap_or(0.0);
            let instance_id = unsafe { ctrl2.GetSessionInstanceIdentifier() }.map(pwstr_owned).unwrap_or_default();
            let process = if pid == 0 {
                "系统声音".to_string()
            } else {
                names
                    .entry(pid)
                    .or_insert_with(|| {
                        crate::process::name_for_pid(pid).unwrap_or_else(|| {
                            fallback_names
                                .get_or_insert_with(crate::process::names)
                                .get(&pid)
                                .cloned()
                                .unwrap_or_else(|| "?".into())
                        })
                    })
                    .clone()
            };
            rows.push(Session {
                endpoint: ep_name.clone(),
                pid,
                process,
                active: st.0 == 1,
                state: state_str(st),
                muted,
                peak,
                instance_id,
                system_sounds: pid == 0,
            });
        }
    }
    rows
}

/// 对某个 PID 的所有 render 会话静音 / 取消静音（不动系统音量）。返回命中的会话数。
pub fn set_mute_for_pid(pid: u32, mute: bool) -> usize {
    let mut hit = 0usize;
    let Ok(en) = enumerator() else { return 0 };
    let Ok(coll) = (unsafe { en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else { return 0 };
    let Ok(ep_count) = (unsafe { coll.GetCount() }) else { return 0 };
    for i in 0..ep_count {
        let Ok(dev) = (unsafe { coll.Item(i) }) else { continue };
        let Ok(mgr): Result<IAudioSessionManager2> = (unsafe { dev.Activate(CLSCTX_ALL, None) }) else {
            continue;
        };
        let Ok(sessions) = (unsafe { mgr.GetSessionEnumerator() }) else { continue };
        let Ok(n) = (unsafe { sessions.GetCount() }) else { continue };
        for j in 0..n {
            let Ok(ctrl) = (unsafe { sessions.GetSession(j) }) else { continue };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else { continue };
            let spid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
            if spid != pid {
                continue;
            }
            if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                if unsafe { vol.SetMute(mute, std::ptr::null()) }.is_ok()
                    && unsafe { vol.GetMute() }.map(|b| b.as_bool()).unwrap_or(false) == mute
                {
                    hit += 1;
                }
            }
        }
    }
    hit
}
