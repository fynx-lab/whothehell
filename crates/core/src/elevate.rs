//! 权限礼仪（plan C5）：一键提工 + 保留上下文。
//!
//! 做法：`ShellExecuteW(..., "runas", ...)` 拉起 **提权后的自己**：
//!   `whothehell.exe --elevated-worker scan  "<path>"   "<outfile>"`
//!   `whothehell.exe --elevated-worker power ""          "<outfile>"`
//! 提权进程把结果按行协议写入 outfile，父进程在后台线程里轮询 outfile 再解析。
//! 不静默提权：只在用户点「以管理员重扫 / 刷新电源」时弹 UAC；被拒绝时返回错误，不反复弹。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation, LUID_AND_ATTRIBUTES,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// 按 Windows 命令行解析规则引用一个参数（支持空参数、空格和尾部反斜杠）。
fn quote_arg(arg: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                quoted.push('"');
                slashes = 0;
            }
            _ => {
                quoted.extend(std::iter::repeat_n('\\', slashes));
                slashes = 0;
                quoted.push(ch);
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', slashes * 2));
    quoted.push('"');
    quoted
}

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
    if !matches!(kind, "scan" | "power" | "whoami") {
        return Err("未知的提权任务".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("拿不到自身 exe 路径：{e}"))?;
    let exe_w = wide(&exe.to_string_lossy());
    let params = format!("--elevated-worker {kind} {} {}", quote_arg(arg), quote_arg(outfile));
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

/// 原子写入提权结果：先写同目录的随机临时文件，再重命名为约定路径。
/// 父进程只会看到完整结果，不会读到写了一半的报告。
pub fn write_result_file(outfile: &str, text: &str) -> std::io::Result<()> {
    let path = Path::new(outfile);
    let temporary = path.with_extension(format!("{}.part", unique_id()));
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn unique_id() -> String {
    // CoCreateGuid provides a UUID for temp names; other processes of the same user
    // may still observe the command line, so the marker is not authentication.
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }
        .expect("Windows GUID generator unavailable");
    format!("{guid:?}")
}

/// 校验提权 worker 自报的权限标记和报告结束记录（防止误收截断/非提权结果）。
/// 标记不是跨进程身份认证；本机同用户进程仍可能读到命令行里的输出路径。
pub fn verify_elevated_result(text: &str) -> Result<(), String> {
    if text.lines().next() != Some("ELEVATED\t1") {
        return Err("提权进程未确认管理员权限，忽略其结果".into());
    }
    if !text.lines().any(|line| line.starts_with("STATS\t") || line.starts_with("ELAPSED\t")) {
        return Err("提权进程只返回了部分报告，忽略其结果".into());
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

/// 生成随机 GUID 的临时 outfile 路径。
pub fn temp_outfile(tag: &str) -> String {
    let mut p = std::env::temp_dir();
    p.push(format!("whothehell-elev-{tag}-{}.txt", unique_id()));
    p.to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::UI::Shell::CommandLineToArgvW;

    #[test]
    fn windows_parses_quoted_elevation_arguments() {
        for arg in ["", "C:\\some directory\\", "C:\\中文\\文件.txt", "one\"two", "ends with slash\\"] {
            let line = wide(&format!("whothehell.exe --elevated-worker scan {} {}", quote_arg(arg), quote_arg("C:\\temp\\report.txt")));
            let mut count = 0;
            let argv = unsafe { CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut count) };
            assert!(!argv.is_null());
            let args: Vec<String> = unsafe { std::slice::from_raw_parts(argv, count as usize) }
                .iter().map(|ptr| unsafe { ptr.to_string().unwrap() }).collect();
            unsafe { LocalFree(Some(HLOCAL(argv.cast()))); }
            assert_eq!(args, ["whothehell.exe", "--elevated-worker", "scan", arg, "C:\\temp\\report.txt"]);
        }
    }

    #[test]
    fn result_is_published_only_when_complete() {
        let path = temp_outfile("atomic-test");
        write_result_file(&path, "ELEVATED\t1\nSTATS\t0\n").unwrap();
        let text = wait_for_outfile(&path, 100).unwrap();
        verify_elevated_result(&text).unwrap();
        assert!(!Path::new(&path).exists());
        assert!(verify_elevated_result("ELEVATED\t0\nSTATS\t0\n").is_err());
        assert!(verify_elevated_result("ELEVATED\t1\n").is_err());
    }
}
