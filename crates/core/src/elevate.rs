//! 权限礼仪（plan C5）：一键提工 + 保留上下文。
//!
//! 做法：`ShellExecuteW(..., "runas", ...)` 拉起 **提权后的自己**：
//!   `whodunit.exe --elevated-worker scan  "<path>"   "<outfile>"`
//!   `whodunit.exe --elevated-worker power ""          "<outfile>"`
//! 提权进程把结果按行协议写入 outfile，父进程在后台线程里轮询 outfile 再解析。
//! 不静默提权：只在用户点「以管理员重扫 / 刷新电源」时弹 UAC；被拒绝时返回错误，不反复弹。

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation, LUID_AND_ATTRIBUTES,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// 启用 SeDebugPrivilege（+ SeBackupPrivilege / SeRestorePrivilege，若有）。
///
/// **这是 2026-12-27 查出来的关键差异**： 拉起的提权进程里
///  是 **已启用** 的，于是  能打开多得多的进程
/// （「打不开」从 ~6000 降到 ~2350）；而  直接拉起的提权进程里它是 **已禁用**
/// （同样 ELEVATED，但「打不开」只降到 ~5780）。→ 我们的提权 worker 必须自己启用它。
/// 只在已提权时调用；失败无害（返回 false）。
pub fn enable_debug_privilege() -> bool {
    if !is_elevated() {
        return false;
    }
    let mut ok_all = false;
    for name in ["SeDebugPrivilege", "SeBackupPrivilege", "SeRestorePrivilege"] {
        unsafe {
            let mut tok = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &mut tok).is_err() {
                continue;
            }
            let wname = wide(name);
            let mut luid = windows::Win32::Foundation::LUID::default();
            let looked = LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(wname.as_ptr()), &mut luid).is_ok();
            if looked {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
                };
                let r = AdjustTokenPrivileges(
                    tok,
                    false,
                    Some(&tp as *const TOKEN_PRIVILEGES),
                    std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                    None,
                    None,
                );
                if r.is_ok() && name == "SeDebugPrivilege" {
                    ok_all = true;
                }
            }
            let _ = CloseHandle(tok);
        }
    }
    ok_all
}

/// 当前进程是否已提权
pub fn is_elevated() -> bool {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(tok);
        ok.is_ok() && elev.TokenIsElevated != 0
    }
}

/// 用 UAC 拉起提权 worker（不等待）。成功 = ShellExecuteW 返回值 > 32。
/// `kind` = "scan" | "power"；`arg` = 扫描路径（power 传空）。
pub fn run_elevated_worker(kind: &str, arg: &str, outfile: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("拿不到自身 exe 路径：{e}"))?;
    let exe_w = wide(&exe.to_string_lossy());
    let params = format!("--elevated-worker {kind} \"{arg}\" \"{outfile}\"");
    let params_w = wide(&params);
    let verb_w = wide("runas");
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(exe_w.as_ptr()),
            PCWSTR(params_w.as_ptr()),
            PCWSTR::null(),
            SW_HIDE,
        )
    };
    let code = r.0 as isize;
    if code <= 32 {
        // 5 = SE_ERR_ACCESSDENIED（UAC 被点「否」）、2 = 找不到文件 等
        let hint = match code {
            5 => "UAC 被拒绝（SE_ERR_ACCESSDENIED）",
            31 => "没有关联的程序",
            0 => "系统资源不足",
            _ => "ShellExecuteW 失败",
        };
        return Err(format!("提权失败：{hint}（code={code}）"));
    }
    Ok(())
}

/// 父进程：等提权 worker 把结果写进 outfile（最多 `wait_ms`），返回文件内容。
pub fn wait_for_outfile(outfile: &str, wait_ms: u64) -> Result<String, String> {
    let start = std::time::Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(outfile) {
            if !text.trim().is_empty() {
                let _ = std::fs::remove_file(outfile);
                return Ok(text);
            }
        }
        if start.elapsed().as_millis() as u64 > wait_ms {
            let _ = std::fs::remove_file(outfile);
            return Err("等待提权结果超时（UAC 没点「是」，或提权进程出错）".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// 生成一个临时 outfile 路径（不进系统临时目录以外的位置）
pub fn temp_outfile(tag: &str) -> String {
    let mut p = std::env::temp_dir();
    let pid = std::process::id();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    p.push(format!("whodunit-elev-{tag}-{pid}-{t}.txt"));
    p.to_string_lossy().to_string()
}
