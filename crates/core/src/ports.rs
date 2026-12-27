//! M3 — 「谁占着这个端口」：`GetExtendedTcpTable` / `GetExtendedUdpTable`（IPv4 + IPv6）。
//!
//! 免管理员即可拿到 `OWNER_PID` 表（进程路径/命令行/服务归因才需要提权，本轮先不做）。
//! 与 docs/research/02-winapi-feasibility.md §F3 一致：v4 和 v6 两张表都要查。

use std::net::{Ipv4Addr, Ipv6Addr};

use windows::Win32::NetworkManagement::IpHelper::*;

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[derive(Clone, Debug)]
pub struct PortEntry {
    pub proto: &'static str,
    pub family: &'static str,
    pub local_ip: String,
    pub local_port: u16,
    pub state: &'static str,
    pub pid: u32,
    pub process: String,
}

fn state_name(s: u32) -> &'static str {
    match s {
        1 => "CLOSED",
        2 => "LISTEN",
        3 => "SYN_SENT",
        4 => "SYN_RCVD",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "?",
    }
}

fn v4_ports(dw_local_port: u32) -> u16 {
    u16::from_be((dw_local_port & 0xFFFF) as u16)
}

fn v4_addr(dw: u32) -> Ipv4Addr {
    Ipv4Addr::from(dw.to_ne_bytes())
}

/// 拉一次表（自适应缓冲扩张）
fn get_table(udp: bool, family: u32, table_class_num: i32, class_is_udp: bool) -> Option<Vec<u8>> {
    let mut size: u32 = 0;
    for _ in 0..6 {
        let rc = if udp {
            let cls = if class_is_udp { UDP_TABLE_OWNER_PID } else { UDP_TABLE_OWNER_PID };
            unsafe { GetExtendedUdpTable(None, &mut size, false, family, cls, 0) }
        } else {
            let cls = TCP_TABLE_CLASS(table_class_num);
            unsafe { GetExtendedTcpTable(None, &mut size, false, family, cls, 0) }
        };
        if rc == ERROR_INSUFFICIENT_BUFFER || (rc == 0 && size > 0) {
            let mut buf: Vec<u8> = vec![0u8; size.max(4) as usize];
            let rc2 = if udp {
                unsafe { GetExtendedUdpTable(Some(buf.as_mut_ptr() as *mut core::ffi::c_void), &mut size, false, family, UDP_TABLE_OWNER_PID, 0) }
            } else {
                unsafe { GetExtendedTcpTable(Some(buf.as_mut_ptr() as *mut core::ffi::c_void), &mut size, false, family, TCP_TABLE_CLASS(table_class_num), 0) }
            };
            if rc2 == 0 {
                buf.truncate(size as usize);
                return Some(buf);
            }
            if rc2 == ERROR_INSUFFICIENT_BUFFER {
                continue;
            }
            return None;
        }
        return None;
    }
    None
}

/// 所有 TCP/UDP 端口占用（v4 + v6）
pub fn all_ports() -> Vec<PortEntry> {
    let names = crate::process::names();
    let mut out: Vec<PortEntry> = Vec::new();

    // ---- TCP v4 ----
    if let Some(buf) = get_table(false, AF_INET, 5, false) {
        unsafe {
            let tbl = buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
            let n = (*tbl).dwNumEntries as usize;
            let rows = std::ptr::addr_of!((*tbl).table) as *const MIB_TCPROW_OWNER_PID;
            for i in 0..n {
                let r = std::ptr::read_unaligned(rows.add(i));
                out.push(PortEntry {
                    proto: "TCP",
                    family: "v4",
                    local_ip: v4_addr(r.dwLocalAddr).to_string(),
                    local_port: v4_ports(r.dwLocalPort),
                    state: state_name(r.dwState),
                    pid: r.dwOwningPid,
                    process: String::new(),
                });
            }
        }
    }
    // ---- TCP v6 ----
    if let Some(buf) = get_table(false, AF_INET6, 5, false) {
        unsafe {
            let tbl = buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
            let n = (*tbl).dwNumEntries as usize;
            let rows = std::ptr::addr_of!((*tbl).table) as *const MIB_TCP6ROW_OWNER_PID;
            for i in 0..n {
                let r = std::ptr::read_unaligned(rows.add(i));
                out.push(PortEntry {
                    proto: "TCP",
                    family: "v6",
                    local_ip: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                    local_port: v4_ports(r.dwLocalPort),
                    state: state_name(r.dwState),
                    pid: r.dwOwningPid,
                    process: String::new(),
                });
            }
        }
    }
    // ---- UDP v4 ----
    if let Some(buf) = get_table(true, AF_INET, 1, true) {
        unsafe {
            let tbl = buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID;
            let n = (*tbl).dwNumEntries as usize;
            let rows = std::ptr::addr_of!((*tbl).table) as *const MIB_UDPROW_OWNER_PID;
            for i in 0..n {
                let r = std::ptr::read_unaligned(rows.add(i));
                out.push(PortEntry {
                    proto: "UDP",
                    family: "v4",
                    local_ip: v4_addr(r.dwLocalAddr).to_string(),
                    local_port: v4_ports(r.dwLocalPort),
                    state: "-",
                    pid: r.dwOwningPid,
                    process: String::new(),
                });
            }
        }
    }
    // ---- UDP v6 ----
    if let Some(buf) = get_table(true, AF_INET6, 1, true) {
        unsafe {
            let tbl = buf.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID;
            let n = (*tbl).dwNumEntries as usize;
            let rows = std::ptr::addr_of!((*tbl).table) as *const MIB_UDP6ROW_OWNER_PID;
            for i in 0..n {
                let r = std::ptr::read_unaligned(rows.add(i));
                out.push(PortEntry {
                    proto: "UDP",
                    family: "v6",
                    local_ip: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                    local_port: v4_ports(r.dwLocalPort),
                    state: "-",
                    pid: r.dwOwningPid,
                    process: String::new(),
                });
            }
        }
    }

    for e in out.iter_mut() {
        e.process = if e.pid == 0 {
            "System Idle".into()
        } else if e.pid == 4 {
            "System（内核驱动或 HTTP.sys）".into()
        } else {
            names.get(&e.pid).cloned().unwrap_or_else(|| "?".into())
        };
    }
    out
}

/// 查某个本地端口的所有占用行（TCP/UDP、v4/v6）。`state_filter` 可选只看 LISTEN / ESTABLISHED 等。
pub fn port_holders(port: u16, state_filter: Option<&str>) -> Vec<PortEntry> {
    all_ports()
        .into_iter()
        .filter(|e| e.local_port == port)
        .filter(|e| state_filter.map(|s| e.state == s).unwrap_or(true))
        .collect()
}

/// 正在监听的 TCP 端口清单（去重按 (proto, family, ip, port)，带 pid）
pub fn listening() -> Vec<PortEntry> {
    let mut v: Vec<PortEntry> = all_ports()
        .into_iter()
        .filter(|e| (e.proto == "TCP" && e.state == "LISTEN") || e.proto == "UDP")
        .collect();
    v.sort_by_key(|e| e.local_port);
    v
}

// ---------------------------------------------------------------------------
// 保留段诊断（F3 的差异化钩子）：端口没人占但起不来 → 查「系统保留端口段」
// 数据源：netsh int ipv4|ipv6 show excludedportrange protocol=tcp|udp（免管理员可跑；解析数字，不依赖本地化文案）
// 实测样例：5199 落在 5141–5240（Hyper-V/WinNAT），netsh 行尾带 * 的是系统管理段
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ReservedRange {
    pub proto: &'static str,
    pub family: &'static str,
    pub start: u16,
    pub end: u16,
    /// netsh 行尾的 （系统 / Hyper-V / WinNAT 管理的段）
    pub system_managed: bool,
}

fn parse_excluded(text: &str, proto: &'static str, family: &'static str, out: &mut Vec<ReservedRange>) {
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        let (Ok(a), Ok(b)) = (toks[0].parse::<u16>(), toks[1].parse::<u16>()) else { continue };
        // 过滤掉只含单个数字的表头/统计行：必须第二列也是数字
        if a == 0 && b == 0 {
            continue;
        }
        let system_managed = toks.iter().any(|t| *t == "*");
        out.push(ReservedRange { proto, family, start: a.min(b), end: a.max(b), system_managed });
    }
}

/// 所有系统保留端口段（IPv4/IPv6 × TCP/UDP）
pub fn excluded_ranges() -> Vec<ReservedRange> {
    let mut out = Vec::new();
    for (family, fam_arg) in [("v4", "ipv4"), ("v6", "ipv6")] {
        for (proto, proto_arg) in [("tcp", "tcp"), ("udp", "udp")] {
            // 注意：netsh 要的是单个 token "protocol=tcp"（分成两个参数会报「参数错误」）
            let proto_opt = format!("protocol={proto_arg}");
            let ok = std::process::Command::new("netsh")
                .args(["int", fam_arg, "show", "excludedportrange", &proto_opt])
                .output();
            if let Ok(o) = ok {
                let text = String::from_utf8_lossy(&o.stdout);
                parse_excluded(&text, proto, family, &mut out);
            }
        }
    }
    out
}

/// 某端口是否落在保留段里（返回命中的段，空 = 不在保留段）
pub fn reserved_for_port(port: u16) -> Vec<ReservedRange> {
    excluded_ranges()
        .into_iter()
        .filter(|r| port >= r.start && port <= r.end)
        .collect()
}
