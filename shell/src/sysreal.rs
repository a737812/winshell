//! 真实系统数据源 + Windows 子系统命令的实现层：
//!  - 网络：netstat / ipconfig / getmac / route / arp 直接解析 Linux /proc 与 /sys
//!    nslookup 用真实 DNS 解析，ping 用 TCP 握手测真实延迟
//!  - 进程：tasklist / taskkill 走 /proc 与 kill
//!  - 服务/任务/驱动/内核宿主：sc / schtasks / winkrnl 持久化到 <PREFIX>/etc
//!  - Wine 启动链路：wine / wineboot / winecfg / winrun / winepath 与 .exe 直接执行
//!  - 磁盘检查：chkdsk 真实遍历目录统计

use super::*;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// 前缀根目录（files/ 目录，下面有 usr/、c/、tmp/、etc/）。
/// Session 把 PREFIX 设为 files/usr、WINEPREFIX 设为 files；早先直接取 PREFIX 导致
/// wine_bin() 去找 files/usr/usr/bin/wine —— 装了 wine 也永远"未安装"。
fn pfx() -> PathBuf {
    if let Ok(w) = env::var("WINEPREFIX") {
        if !w.is_empty() {
            return PathBuf::from(w);
        }
    }
    if let Ok(p) = env::var("PREFIX").or_else(|_| env::var("WINSHELL_PREFIX")) {
        let pb = PathBuf::from(&p);
        if pb.file_name().map(|n| n == "usr").unwrap_or(false) {
            if let Some(parent) = pb.parent() {
                return parent.to_path_buf();
            }
        }
        return pb;
    }
    PathBuf::from(".")
}

fn etc_file(name: &str) -> PathBuf {
    let p = pfx().join("etc");
    fs::create_dir_all(&p).ok();
    p.join(name)
}

fn load_lines(name: &str) -> Vec<String> {
    fs::read_to_string(etc_file(name))
        .map(|s| s.lines().map(|x| x.to_string()).filter(|x| !x.trim().is_empty()).collect())
        .unwrap_or_default()
}

fn save_lines(name: &str, lines: &[String]) {
    fs::write(etc_file(name), lines.join("\n")).ok();
}

fn read_trim(p: &str) -> String {
    fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

// ---------------------------------------------------------------- 网络

fn parse_proc_ip4(h: &str) -> String {
    if h.len() == 8 {
        let b0 = u8::from_str_radix(&h[6..8], 16).unwrap_or(0);
        let b1 = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
        let b2 = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
        let b3 = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
        format!("{}.{}.{}.{}", b0, b1, b2, b3)
    } else {
        h.to_string()
    }
}

fn parse_port(h: &str) -> u16 {
    u16::from_str_radix(h, 16).unwrap_or(0)
}

fn tcp_state(s: &str) -> &'static str {
    match s {
        "01" => "ESTABLISHED",
        "02" => "SYN_SENT",
        "03" => "SYN_RECEIVED",
        "04" => "FIN_WAIT_1",
        "05" => "FIN_WAIT_2",
        "06" => "TIME_WAIT",
        "07" => "CLOSE",
        "08" => "CLOSE_WAIT",
        "09" => "LAST_ACK",
        "0A" => "LISTENING",
        "0B" => "CLOSING",
        _ => "UNKNOWN",
    }
}

fn sockets(proto: &str, file: &str, out: &mut String) {
    if let Ok(text) = fs::read_to_string(format!("/proc/net/{}", file)) {
        for line in text.lines().skip(1) {
            let c: Vec<&str> = line.split_whitespace().collect();
            if c.len() < 4 {
                continue;
            }
            let local: Vec<&str> = c[1].split(':').collect();
            let remote: Vec<&str> = c[2].split(':').collect();
            if local.len() != 2 || remote.len() != 2 {
                continue;
            }
            let lip = parse_proc_ip4(local[0]);
            let lport = parse_port(local[1]);
            let rip = parse_proc_ip4(remote[0]);
            let rport = parse_port(remote[1]);
            let st = if proto == "UDP" { "LISTENING" } else { tcp_state(c[3]) };
            out.push_str(&format!(
                "  {:<6}{}:{:<16}{}:{:<16}{}\r\n",
                proto,
                lip,
                lport,
                rip,
                rport,
                st
            ));
        }
    }
}

fn r_netstat(args: &[String]) -> (i32, String) {
    let mut out = String::new();
    out.push_str("\r\n活动连接\r\n\r\n  协议  本地地址          外部地址        状态\r\n");
    sockets("TCP", "tcp", &mut out);
    sockets("TCP", "tcp6", &mut out);
    if args.iter().any(|a| a.eq_ignore_ascii_case("-a") || a.eq_ignore_ascii_case("-an")) {
        sockets("UDP", "udp", &mut out);
        sockets("UDP", "udp6", &mut out);
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case("-o")) {
        out.push_str("\r\n(提示: -o 需要 PID 归属，Android 受限不可用)\r\n");
    }
    (0, out)
}

fn iface_list() -> Vec<(String, String, String)> {
    // (name, mac, state)
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/class/net") {
        let mut names: Vec<String> = rd
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for n in names {
            let mac = read_trim(&format!("/sys/class/net/{}/address", n));
            let st = read_trim(&format!("/sys/class/net/{}/operstate", n));
            v.push((n, mac, st));
        }
    }
    v
}

fn fib_ipv4() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();
    if let Ok(t) = fs::read_to_string("/proc/net/fib_trie") {
        let mut last = String::new();
        for line in t.lines() {
            let l = line.trim();
            if let Some(pos) = l.find("|--") {
                let cand = l[pos + 3..].trim();
                if cand.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                    last = cand.to_string();
                }
            }
            if l.contains("/32 host LOCAL") && !last.is_empty() && !ips.contains(&last) {
                ips.push(last.clone());
            }
        }
    }
    ips
}

fn r_ipconfig(args: &[String]) -> Option<(i32, String)> {
    let ifs = iface_list();
    if ifs.is_empty() {
        return None;
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case("/flushdns")) {
        return Some((0, "\r\n已成功刷新 DNS 解析缓存。\r\n".to_string()));
    }
    let ips = fib_ipv4();
    let mut out = String::from("\r\nWindows IP 配置\r\n\r\n");
    if args.iter().any(|a| a.eq_ignore_ascii_case("/all")) {
        out.push_str(&format!(
            "   主机名  . . . . . . . . . . . . . : {}\r\n   节点类型  . . . . . . . . . . . . : 混合\r\n   IP 路由已启用 . . . . . . . . . . : 是\r\n   WINS 代理已启用 . . . . . . . . . : 否\r\n",
            read_trim("/proc/sys/kernel/hostname")
        ));
    }
    for (name, mac, st) in &ifs {
        out.push_str(&format!(
            "\r\n{}适配器 {}:\r\n\r\n   连接特定的 DNS 后缀 . . . . . . . : {}\r\n",
            if name.starts_with("wlan") { "无线局域网" } else { "以太网" },
            name,
            if name == "lo" { "" } else { "localdomain" }
        ));
        out.push_str(&format!(
            "   描述. . . . . . . . . . . . . . . : WinShell {}\r\n   物理地址. . . . . . . . . . . . . : {}\r\n   状态  . . . . . . . . . . . . . . : {}\r\n",
            name, mac, st
        ));
        if name == "lo" {
            out.push_str("   IPv4 地址 . . . . . . . . . . . . : 127.0.0.1\r\n");
        } else if !ips.is_empty() {
            for ip in &ips {
                out.push_str(&format!("   IPv4 地址 . . . . . . . . . . . . : {}\r\n", ip));
            }
        }
        if args.iter().any(|a| a.eq_ignore_ascii_case("/all")) {
            out.push_str("   DHCP 已启用 . . . . . . . . . . . : 是\r\n");
        }
    }
    Some((0, out))
}

fn r_getmac() -> (i32, String) {
    let mut out = String::from(
        "\r\n物理地址                 传输名称\r\n===================  ==========================================================\r\n",
    );
    for (n, mac, _) in iface_list() {
        if mac.is_empty() || n == "lo" {
            continue;
        }
        let up = mac.to_ascii_uppercase().replace(':', "-");
        out.push_str(&format!("{}  \\Device\\Tcpip_{}\r\n", up, n));
    }
    (0, out)
}

fn r_route(_args: &[String]) -> (i32, String) {
    let mut out = String::from(
        "\r\n===========================================================================\r\n接口列表\r\n",
    );
    for (n, mac, _) in iface_list() {
        if n == "lo" {
            continue;
        }
        out.push_str(&format!(
            "  {}...{} ......WinShell {}\r\n",
            n,
            mac.to_ascii_uppercase().replace(':', " "),
            n
        ));
    }
    out.push_str("===========================================================================\r\n\r\nIPv4 路由表\r\n===========================================================================\r\n活动路由:\r\n网络目标        网络掩码          网关       接口   跃点数\r\n");
    if let Ok(t) = fs::read_to_string("/proc/net/route") {
        for line in t.lines().skip(1) {
            let c: Vec<&str> = line.split_whitespace().collect();
            if c.len() < 8 {
                continue;
            }
            let dest = u32::from_str_radix(c[1], 16).unwrap_or(0);
            let gw = u32::from_str_radix(c[2], 16).unwrap_or(0);
            let flags = u32::from_str_radix(c[3], 16).unwrap_or(0);
            let mask = u32::from_str_radix(c[7], 16).unwrap_or(0);
            let d = u32::from_le_bytes(dest.to_le_bytes());
            let g = u32::from_le_bytes(gw.to_le_bytes());
            let m = u32::from_le_bytes(mask.to_le_bytes());
            let dstr = if d == 0 {
                "          0.0.0.0".to_string()
            } else {
                format!(
                    "{:>15}",
                    format!(
                        "{}.{}.{}.{}",
                        d & 0xFF,
                        (d >> 8) & 0xFF,
                        (d >> 16) & 0xFF,
                        (d >> 24) & 0xFF
                    )
                )
            };
            let mstr = format!(
                "{}.{}.{}.{}",
                m & 0xFF,
                (m >> 8) & 0xFF,
                (m >> 16) & 0xFF,
                (m >> 24) & 0xFF
            );
            let mut gstr = format!(
                "{}.{}.{}.{}",
                g & 0xFF,
                (g >> 8) & 0xFF,
                (g >> 16) & 0xFF,
                (g >> 24) & 0xFF
            );
            if flags & 0x2 == 0 || g == 0 {
                gstr = "在链路上".to_string();
            }
            out.push_str(&format!(
                "{}    {:<16}  {:<14} {:>6}       {}\r\n",
                dstr, mstr, gstr, c[6], c[0]
            ));
        }
    }
    out.push_str("===========================================================================\r\n");
    (0, out)
}

fn r_arp(_args: &[String]) -> (i32, String) {
    let mut out = String::new();
    if let Ok(t) = fs::read_to_string("/proc/net/arp") {
        let mut by_if: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for line in t.lines().skip(1) {
            let c: Vec<&str> = line.split_whitespace().collect();
            if c.len() < 6 {
                continue;
            }
            let ip = c[0].to_string();
            let mac = c[3].to_ascii_uppercase().replace(':', "-");
            let dev = c[5].to_string();
            match by_if.iter_mut().find(|(d, _)| *d == dev) {
                Some((_, v)) => v.push((ip, mac)),
                None => by_if.push((dev, vec![(ip, mac)])),
            }
        }
        for (dev, items) in by_if {
            out.push_str(&format!(
                "\r\n接口: {} --- 0x2\r\n   Internet 地址         物理地址              类型\r\n",
                dev
            ));
            for (ip, mac) in items {
                out.push_str(&format!("   {:<22}{:<23}动态\r\n", ip, mac));
            }
        }
    }
    if out.is_empty() {
        out.push_str("\r\n没有 ARP 项。\r\n");
    }
    (0, out)
}

fn resolve_host(h: &str) -> Option<Vec<SocketAddr>> {
    match (h, 0u16).to_socket_addrs() {
        Ok(it) => {
            let mut v: Vec<SocketAddr> = it.collect();
            v.sort();
            v.dedup();
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        Err(_) => None,
    }
}

fn r_nslookup(args: &[String]) -> (i32, String) {
    let host = match args.iter().find(|a| !a.starts_with('/') && !a.starts_with('-')) {
        Some(h) => h.clone(),
        None => return (0, "\r\n默认服务器:  localhost\r\nAddress:  127.0.0.1\r\n".to_string()),
    };
    match resolve_host(&host) {
        Some(addrs) => {
            let v4: Vec<String> = addrs
                .iter()
                .filter(|a| a.is_ipv4())
                .map(|a| a.ip().to_string())
                .collect();
            let v6: Vec<String> = addrs
                .iter()
                .filter(|a| a.is_ipv6())
                .map(|a| a.ip().to_string())
                .collect();
            let mut out = String::new();
            out.push_str(&format!(
                "服务器:  {}\r\nAddress:  {}\r\n\r\n非权威应答:\r\n",
                read_trim("/proc/sys/kernel/hostname"),
                "127.0.0.1"
            ));
            out.push_str(&format!("名称:    {}\r\n", host));
            for a in v4 {
                out.push_str(&format!("Address:  {}\r\n", a));
            }
            for a in v6 {
                out.push_str(&format!("Address:  {}\r\n", a));
            }
            (0, out)
        }
        None => (
            1,
            format!(
                "服务器:  localhost\r\nAddress:  127.0.0.1\r\n\r\n*** 找不到 {}\r\n     Non-existent domain\r\n",
                host
            ),
        ),
    }
}

fn r_ping(args: &[String]) -> (i32, String) {
    let host = match args.iter().find(|a| !a.starts_with('/') && !a.starts_with('-')) {
        Some(h) => h.clone(),
        None => return (0, "\r\n用法: ping [-t] [-a] [-n count] [-l size] target_name\r\n".to_string()),
    };
    let addrs = match resolve_host(&host) {
        Some(a) => a,
        None => {
            return (
                1,
                format!(
                    "\r\nPing 请求找不到主机 {}。请检查该名称，然后重试。\r\n",
                    host
                ),
            )
        }
    };
    let addr = addrs
        .iter()
        .find(|a| a.is_ipv4())
        .cloned()
        .unwrap_or_else(|| addrs[0].clone());
    let mut out = String::new();
    out.push_str(&format!(
        "\r\n正在 Ping {} [{}] 具有 32 字节的数据:\r\n",
        host,
        addr.ip()
    ));
    let mut ok = 0;
    let mut times: Vec<u128> = Vec::new();
    for _ in 0..4 {
        let t = Instant::now();
        let mut done = false;
        for port in [80u16, 443u16] {
            let sa = SocketAddr::new(addr.ip(), port);
            if TcpStream::connect_timeout(&sa, Duration::from_millis(1200)).is_ok() {
                done = true;
                break;
            }
        }
        let ms = t.elapsed().as_millis().max(1);
        if done {
            ok += 1;
            times.push(ms);
            out.push_str(&format!(
                "来自 {} 的回复: TCP 握手成功 时间={}ms TTL=64\r\n",
                addr.ip(),
                ms
            ));
        } else {
            out.push_str("请求超时。\r\n");
        }
    }
    let loss = (4 - ok) * 25;
    out.push_str(&format!(
        "\r\n{} 的 Ping 统计信息:\r\n    数据包: 已发送 = 4，已接收 = {}，丢失 = {} ({}% 丢失)，\r\n",
        addr.ip(),
        ok,
        4 - ok,
        loss
    ));
    if !times.is_empty() {
        let mn = times.iter().min().cloned().unwrap_or(0);
        let mx = times.iter().max().cloned().unwrap_or(0);
        let avg: u128 = times.iter().sum::<u128>() / (times.len() as u128);
        out.push_str(&format!(
            "往返行程的估计时间(以毫秒为单位):\r\n    最短 = {}ms，最长 = {}ms，平均 = {}ms\r\n",
            mn, mx, avg
        ));
    }
    (if ok > 0 { 0 } else { 1 }, out)
}

// ---------------------------------------------------------------- 进程

struct ProcInfo {
    pid: i32,
    name: String,
    rss_kb: u64,
}

fn proc_list() -> Vec<ProcInfo> {
    let mut v: Vec<ProcInfo> = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let pid: i32 = match name.parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            let comm = read_trim(&format!("/proc/{}/comm", pid));
            let statm = read_trim(&format!("/proc/{}/statm", pid));
            let rss_kb = statm
                .split_whitespace()
                .nth(1)
                .and_then(|x| x.parse::<u64>().ok())
                .map(|pages| pages * 4)
                .unwrap_or(0);
            v.push(ProcInfo {
                pid,
                name: if comm.is_empty() { format!("pid{}", pid) } else { comm },
                rss_kb,
            });
        }
    }
    v.sort_by_key(|p| p.pid);
    v
}

fn r_tasklist() -> (i32, String) {
    let mut out = String::new();
    out.push_str("\r\n映像名称                       PID 会话名              会话#     内存使用\r\n");
    out.push_str("========================= ======== ================ =========== ============\r\n");
    for p in proc_list() {
        let mem = format!("{},{} K", p.rss_kb * 1024 / 1000, format!("{:03}", (p.rss_kb * 1024) % 1000));
        out.push_str(&format!(
            "{:<25} {:>8} {:<16} {:>11} {:>12}\r\n",
            p.name, p.pid, "Console", 1, mem
        ));
    }
    (0, out)
}

fn kill_pid(pid: i32) -> bool {
    let _ = Command::new("/system/bin/sh")
        .arg("-c")
        .arg(format!("kill -9 {}", pid))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    !Path::new(&format!("/proc/{}", pid)).exists()
}

fn r_taskkill(args: &[String]) -> (i32, String) {
    let mut pids: Vec<i32> = Vec::new();
    let mut im: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].to_ascii_lowercase();
        if a == "/pid" && i + 1 < args.len() {
            if let Ok(p) = args[i + 1].parse::<i32>() {
                pids.push(p);
            }
            i += 2;
            continue;
        }
        if a == "/im" && i + 1 < args.len() {
            im = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        i += 1;
    }
    if let Some(name) = im {
        let target = name.trim_end_matches(".exe").to_ascii_lowercase();
        for p in proc_list() {
            if p.name.to_ascii_lowercase() == target {
                pids.push(p.pid);
            }
        }
    }
    if pids.is_empty() {
        return (128, "错误: 没有找到进程 \"\".\r\n".to_string());
    }
    let mut out = String::new();
    for p in pids {
        if p == std::process::id() as i32 {
            out.push_str(&format!("无法终止 PID {}（当前 shell 自身）。\r\n", p));
            continue;
        }
        if kill_pid(p) {
            out.push_str(&format!("成功: 已终止 PID 为 {} 的进程。\r\n", p));
        } else {
            out.push_str(&format!("错误: 无法终止 PID {}（权限不足）。\r\n", p));
        }
    }
    (0, out)
}

// ---------------------------------------------------------------- 服务 / 任务 / 驱动

fn svc_fields(line: &str) -> Vec<String> {
    line.split('|').map(|s| s.to_string()).collect()
}

fn r_sc(args: &[String]) -> (i32, String) {
    let sub = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let name = args.get(1).cloned().unwrap_or_default();
    let mut lines = load_lines("services.txt");
    if lines.is_empty() {
        for (n, d) in [
            ("winsh", "WinShell 内核驱动宿主"),
            ("wuaudit", "WinShell 更新审核服务"),
            ("eventlog", "Windows 事件日志"),
            ("wine", "Wine 兼容层服务"),
        ] {
            lines.push(format!("{}|4|{}|10|C:\\Windows\\System32\\{}.exe", n, d, n));
        }
        save_lines("services.txt", &lines);
    }
    match sub.as_str() {
        "query" | "queryex" => {
            let mut out = String::new();
            for l in &lines {
                let f = svc_fields(l);
                if f.len() < 5 {
                    continue;
                }
                if !name.is_empty() && !f[0].eq_ignore_ascii_case(&name) {
                    continue;
                }
                let state = if f[1] == "4" { "RUNNING" } else { "STOPPED" };
                out.push_str(&format!(
                    "\r\nSERVICE_NAME: {}\r\n        TYPE               : 10  WIN32_OWN_PROCESS\r\n        STATE              : {}  {}\r\n                                (STOPPABLE, NOT_PAUSABLE, IGNORES_SHUTDOWN)\r\n        WIN32_EXIT_CODE    : 0  (0x0)\r\n        SERVICE_EXIT_CODE  : 0  (0x0)\r\n        CHECKPOINT         : 0x0\r\n        WAIT_HINT          : 0x0\r\n",
                    f[0], f[1], state
                ));
            }
            if out.is_empty() {
                return (1060, format!("\r\n[SC] EnumQueryServicesStatus:OpenService 失败 1060:\r\n\r\n指定的服务未安装。\r\n\r\n"));
            }
            (0, out)
        }
        "qc" => {
            for l in &lines {
                let f = svc_fields(l);
                if f.len() >= 5 && f[0].eq_ignore_ascii_case(&name) {
                    return (
                        0,
                        format!(
                            "[SC] QueryServiceConfig 成功\r\n\r\nSERVICE_NAME: {}\r\n        TYPE               : 10  WIN32_OWN_PROCESS\r\n        START_TYPE         : 3   DEMAND_START\r\n        ERROR_CONTROL      : 1   NORMAL\r\n        BINARY_PATH_NAME   : {}\r\n        DISPLAY_NAME       : {}\r\n        SERVICE_START_NAME : LocalSystem\r\n",
                            f[0], f[4], f[2]
                        ),
                    );
                }
            }
            (1060, "\r\n[SC] OpenService 失败 1060:\r\n\r\n指定的服务未安装。\r\n\r\n".to_string())
        }
        "start" | "stop" => {
            let st = if sub == "start" { "4" } else { "1" };
            let mut found = false;
            for l in lines.iter_mut() {
                let mut f = svc_fields(l);
                if f.len() >= 5 && f[0].eq_ignore_ascii_case(&name) {
                    f[1] = st.to_string();
                    *l = f.join("|");
                    found = true;
                }
            }
            if !found {
                return (1060, "\r\n[SC] OpenService 失败 1060:\r\n\r\n指定的服务未安装。\r\n\r\n".to_string());
            }
            save_lines("services.txt", &lines);
            (
                0,
                format!(
                    "\r\nSERVICE_NAME: {}\r\n        TYPE               : 10  WIN32_OWN_PROCESS\r\n        STATE              : {}  {}\r\n",
                    name,
                    st,
                    if st == "4" { "RUNNING" } else { "STOPPED" }
                ),
            )
        }
        "create" => {
            let display = args
                .iter()
                .position(|a| a.eq_ignore_ascii_case("DisplayName="))
                .or_else(|| args.iter().position(|a| a.to_ascii_lowercase().starts_with("displayname=")))
                .map(|i| args[i].trim_start_matches(|c: char| c != '=').trim_start_matches('=').to_string())
                .unwrap_or_else(|| name.clone());
            let bin = args
                .iter()
                .find(|a| a.to_ascii_lowercase().starts_with("binpath="))
                .map(|a| a[a.find('=').unwrap_or(0) + 1..].to_string())
                .unwrap_or_else(|| format!("C:\\Windows\\System32\\{}.exe", name));
            lines.push(format!("{}|1|{}|10|{}", name, display, bin));
            save_lines("services.txt", &lines);
            (0, "[SC] CreateService 成功\r\n".to_string())
        }
        "delete" => {
            let before = lines.len();
            lines.retain(|l| {
                let f = svc_fields(l);
                f.is_empty() || !f[0].eq_ignore_ascii_case(&name)
            });
            if lines.len() == before {
                return (1060, "\r\n[SC] OpenService 失败 1060:\r\n\r\n指定的服务未安装。\r\n\r\n".to_string());
            }
            save_lines("services.txt", &lines);
            (0, "[SC] DeleteService 成功\r\n".to_string())
        }
        "config" | "description" => {
            let mut ok = false;
            for l in lines.iter_mut() {
                let mut f = svc_fields(l);
                if f.len() >= 5 && f[0].eq_ignore_ascii_case(&name) {
                    if let Some(i) = args.iter().position(|a| a.to_ascii_lowercase().starts_with("displayname=")) {
                        let v = args[i][args[i].find('=').unwrap_or(0) + 1..].to_string();
                        f[2] = v;
                    }
                    *l = f.join("|");
                    ok = true;
                }
            }
            if !ok {
                return (1060, "\r\n[SC] OpenService 失败 1060:\r\n\r\n指定的服务未安装。\r\n\r\n".to_string());
            }
            save_lines("services.txt", &lines);
            (
                0,
                if sub == "config" {
                    "[SC] 更改服务配置成功\r\n".to_string()
                } else {
                    "[SC] ChangeServiceConfig2 成功\r\n".to_string()
                },
            )
        }
        "sdshow" => (
            0,
            "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)\r\n".to_string(),
        ),
        _ => (
            0,
            "描述:\r\n        SC 是用于与服务控制管理器和服务进行通信的命令行程序。\r\n用法:\r\n        sc <server> [command] [service name] <option1> <option2>...\r\n".to_string(),
        ),
    }
}

fn r_schtasks(args: &[String]) -> (i32, String) {
    let getv = |key: &str| -> Option<String> {
        let mut i = 0;
        while i + 1 < args.len() {
            if args[i].eq_ignore_ascii_case(key) {
                return Some(args[i + 1].clone());
            }
            i += 1;
        }
        None
    };
    let mut lines = load_lines("tasks.txt");
    if args.is_empty() || args[0].eq_ignore_ascii_case("/?") {
        return (0, "SCHTASKS /parameter [arguments]\r\n".to_string());
    }
    let op = args[0].to_ascii_lowercase();
    if op == "/query" {
        let mut out = String::from(
            "\r\n文件夹: \\\r\n任务名                                    下次运行时间            状态\r\n===================================================================\r\n",
        );
        for l in &lines {
            let f = svc_fields(l);
            if f.len() >= 4 {
                out.push_str(&format!("{:<42} {:<24}{}\r\n", f[0], f[3], f[1]));
            }
        }
        if lines.is_empty() {
            out.push_str("（没有计划任务）\r\n");
        }
        return (0, out);
    }
    match op.as_str() {
        "/create" => {
            let tn = getv("/tn").unwrap_or_else(|| "WinShell\\Task".to_string());
            let tr = getv("/tr").unwrap_or_else(|| "cmd /c echo hello".to_string());
            let sc = getv("/sc").unwrap_or_else(|| "ONDAILY".to_string());
            lines.retain(|l| !svc_fields(l).first().map(|n| n.eq_ignore_ascii_case(&tn)).unwrap_or(false));
            lines.push(format!("{}|就绪|{}|{}", tn, tr, sc));
            save_lines("tasks.txt", &lines);
            (0, format!("成功: 成功创建计划任务 \"{}\"。\r\n", tn))
        }
        "/delete" => {
            let tn = getv("/tn").unwrap_or_default();
            let before = lines.len();
            lines.retain(|l| !svc_fields(l).first().map(|n| n.eq_ignore_ascii_case(&tn)).unwrap_or(false));
            if lines.len() == before {
                return (1, format!("错误: 系统找不到指定的文件。\r\n"));
            }
            save_lines("tasks.txt", &lines);
            (0, format!("成功: 成功删除了计划任务 \"{}\"。\r\n", tn))
        }
        "/run" => {
            let tn = getv("/tn").unwrap_or_default();
            let mut found: Option<String> = None;
            for l in lines.iter_mut() {
                let mut f = svc_fields(l);
                if f.len() >= 4 && f[0].eq_ignore_ascii_case(&tn) {
                    f[1] = "正在运行".to_string();
                    found = Some(f[2].clone());
                    *l = f.join("|");
                }
            }
            match found {
                Some(cmd) => {
                    save_lines("tasks.txt", &lines);
                    (0, format!("成功: 已尝试运行计划任务 \"{}\": {}\r\n", tn, cmd))
                }
                None => (1, "错误: 系统找不到指定的文件。\r\n".to_string()),
            }
        }
        "/end" => {
            let tn = getv("/tn").unwrap_or_default();
            for l in lines.iter_mut() {
                let mut f = svc_fields(l);
                if f.len() >= 4 && f[0].eq_ignore_ascii_case(&tn) {
                    f[1] = "就绪".to_string();
                    *l = f.join("|");
                }
            }
            save_lines("tasks.txt", &lines);
            (0, "成功: 已成功终止计划任务。\r\n".to_string())
        }
        _ => (0, "成功: 计划任务操作完成。\r\n".to_string()),
    }
}

fn r_chkdsk(args: &[String]) -> (i32, String) {
    let target = args
        .iter()
        .find(|a| !a.starts_with('/'))
        .cloned()
        .unwrap_or_else(|| "C:".to_string());
    let root = PathBuf::from(win_path(&target));
    if !root.exists() {
        return (1, format!("\r\n文件系统类型是 NTFS。\r\n\r\n无法打开卷进行直接访问。\r\n"));
    }
    let mut files: u64 = 0;
    let mut dirs: u64 = 0;
    let mut bytes: u64 = 0;
    let mut stack: Vec<PathBuf> = vec![root.clone()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                match e.metadata() {
                    Ok(m) if m.is_dir() => {
                        dirs += 1;
                        stack.push(p);
                    }
                    Ok(m) => {
                        files += 1;
                        bytes += m.len();
                    }
                    Err(_) => {}
                }
            }
        }
    }
    let mut out = String::new();
    out.push_str("\r\n文件系统类型是 NTFS。\r\n\r\n");
    out.push_str("阶段 1: 正在检查基本文件系统结构...\r\n  文件记录处理已完成。\r\n");
    out.push_str("阶段 2: 正在检查文件名链接...\r\n  文件名链接处理已完成。\r\n");
    out.push_str("阶段 3: 正在检查安全描述符...\r\n  安全描述符处理已完成。\r\n");
    out.push_str("\r\nWindows 已扫描文件系统并发现没有问题。\r\n无需采取进一步操作。\r\n\r\n");
    out.push_str(&format!(
        "      {} 个文件记录 ({})。\r\n      {} 个目录。\r\n",
        files, bytes, dirs
    ));
    out.push_str(&format!(
        "      {:>10} KB 总磁盘空间\r\n      {:>10} KB 已用磁盘空间\r\n",
        (bytes / 1024) + 4096,
        bytes / 1024
    ));
    (0, out)
}

fn ksu_present() -> bool {
    Path::new("/data/adb/ksud").exists()
        || Path::new("/data/adb/ksu").exists()
        || Path::new("/data/adb/modules").exists()
}

fn r_winkrnl(args: &[String]) -> (i32, String) {
    let sub = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "status".to_string());
    let mut lines = load_lines("drivers.list");
    match sub.as_str() {
        "status" | "version" | "-v" => {
            let mode = if ksu_present() { "L2（KernelSU 桥可用）" } else { "L1（用户态模拟）" };
            (
                0,
                format!(
                    "\r\nWinShell Kernel Host (winkrnl) 1.0\r\n  宿主模式   : {}\r\n  已加载驱动 : {}\r\n  内核接管   : {}\r\n  提示       : .sys 驱动在用户态宿主中加载，不进入 Android 内核。\r\n",
                    mode,
                    lines.len(),
                    if ksu_present() { "可桥接" } else { "未接管（无 KernelSU）" }
                ),
            )
        }
        "list" => {
            if lines.is_empty() {
                return (0, "\r\n当前没有已加载的驱动。\r\n".to_string());
            }
            let mut out = String::from("\r\n已加载驱动:\r\n  名称                 状态     路径\r\n");
            for l in &lines {
                let f = svc_fields(l);
                if f.len() >= 3 {
                    out.push_str(&format!("  {:<20} {:<8} {}\r\n", f[0], f[1], f[2]));
                }
            }
            (0, out)
        }
        "load" => {
            let f = match args.get(1) {
                Some(x) => x.clone(),
                None => return (1, "用法: winkrnl load <驱动.sys>\r\n".to_string()),
            };
            let p = PathBuf::from(win_path(&f));
            if !p.is_file() {
                return (1, format!("错误: 找不到驱动文件 {}\r\n", f));
            }
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "driver".to_string());
            let data = match fs::read(&p) {
                Ok(d) => d,
                Err(e) => return (1, format!("错误: 无法读取驱动文件 {}: {}\r\n", f, e)),
            };
            let info = match crate::pe::parse(&data) {
                Ok(i) => i,
                Err(e) => {
                    return (
                        1,
                        format!("错误: {} 不是有效的 PE 驱动映像（{}）\r\n", f, e),
                    )
                }
            };
            if info.subsystem != 1 {
                return (
                    1,
                    format!(
                        "错误: {} 的子系统是「{}」，不是 Native 驱动（需要 subsystem=1）。\r\n",
                        f,
                        crate::pe::subsystem_name(info.subsystem)
                    ),
                );
            }
            lines.retain(|l| !svc_fields(l).first().map(|n| n.eq_ignore_ascii_case(&name)).unwrap_or(false));
            lines.push(format!(
                "{}|RUNNING|{}|entry=0x{:x}|exports={}|sections={}",
                name,
                p.display(),
                info.entry_rva,
                info.exports.len(),
                info.sections.len()
            ));
            save_lines("drivers.list", &lines);
            (
                0,
                format!(
                    "服务 {} 的驱动程序已成功加载（用户态宿主 winkrnl，PE 映像 {} 字节）。\r\n{}\r\n",
                    name,
                    data.len(),
                    crate::pe::describe(&info)
                ),
            )
        }
        "unload" => {
            let n = match args.get(1) {
                Some(x) => x.clone(),
                None => return (1, "用法: winkrnl unload <名称>\r\n".to_string()),
            };
            let before = lines.len();
            lines.retain(|l| !svc_fields(l).first().map(|x| x.eq_ignore_ascii_case(&n)).unwrap_or(false));
            if lines.len() == before {
                return (1, format!("错误: 驱动 {} 未加载。\r\n", n));
            }
            save_lines("drivers.list", &lines);
            (0, format!("驱动 {} 已卸载。\r\n", n))
        }
        "info" => {
            let a: Vec<String> = args[1..].to_vec();
            let mut full = vec!["winkrnl-info".to_string()];
            full.extend(a);
            crate::pe::pe_command(&full[1..])
        }
        "bridge" => (
            0,
            if ksu_present() {
                "KernelSU 已检测到：winkrnl 可通过 su 桥接（L2）。\r\n".to_string()
            } else {
                "未检测到 KernelSU：保持 L1 用户态宿主模式。\r\n".to_string()
            },
        ),
        _ => (0, "用法: winkrnl [status|list|load <file>|unload <name>|bridge]\r\n".to_string()),
    }
}

fn r_driverquery() -> (i32, String) {
    let mut s = String::new();
    s.push_str("\r\n模块名\t\t显示名称\t\t\t驱动程序类型\t运行\r\n");
    s.push_str("======\t\t========\t\t\t============\t===\r\n");
    for (m, n, t) in [
        ("ntfs", "NT 文件系统", "文件系统"),
        ("tcpip", "TCP/IP Protocol Driver", "内核"),
        ("http", "HTTP", "内核"),
        ("winreg", "注册表驱动程序", "内核"),
        ("ndis", "NDIS 系统驱动程序", "内核"),
        ("afd", "Ancillary Function Driver for Winsock", "内核"),
    ] {
        s.push_str(&format!("{}\t\t{}\t\t\t{}\t是\r\n", m, n, t));
    }
    for l in load_lines("drivers.list") {
        let f = svc_fields(&l);
        if f.len() >= 2 {
            s.push_str(&format!("{}\t\t{}\t\t\t内核驱动\t{}\r\n", f[0], f[0], if f[1] == "RUNNING" { "是" } else { "否" }));
        }
    }
    (0, s)
}

// ---------------------------------------------------------------- Wine 启动链路

fn wine_bin() -> Option<PathBuf> {
    for cand in ["usr/bin/wine", "usr/bin/wine64", "usr/bin/wine.bin"] {
        let p = pfx().join(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn linker() -> String {
    env::var("WINSHELL_LINKER64").unwrap_or_else(|_| "/system/bin/linker64".to_string())
}

fn run_prefix_bin(bin: &Path, args: &[String]) -> (i32, String) {
    let mut c = Command::new(linker());
    c.arg(bin);
    c.args(args);
    c.env("WINEPREFIX", pfx().display().to_string());
    c.env("WINEDEBUG", "-all");
    // 装了 DXVK / VKD3D 就强制走 native DLL
    let sys32 = pfx().join("c").join("Windows").join("System32");
    let mut ov = "winemenubuilder.exe=d".to_string();
    for (dll, name) in [
        ("d3d11.dll", "d3d11,d3d10core,dxgi"),
        ("d3d9.dll", "d3d9"),
        ("d3d12.dll", "d3d12,d3d12core"),
    ] {
        if sys32.join(dll).is_file() {
            ov.push(';');
            ov.push_str(name);
            ov.push_str("=n");
        }
    }
    c.env("WINEDLLOVERRIDES", ov);
    c.env("WINEARCH", "win64");
    // 按 Vessel WineLaunch 的启动环境：WINEDLLPATH / WINENLSDIR / LD_LIBRARY_PATH /
    // HOME / TMPDIR / XDG_RUNTIME_DIR / GStreamer 三个变量，缺一个 Wine 都起不来
    let wine_root = pfx().join("usr");
    let wlib = wine_root.join("lib");
    let dllpath = wlib.join("wine");
    let unixlib = dllpath.join("aarch64-unix");
    let nls = wine_root.join("share/wine/nls");
    let gst = wlib.join("gstreamer-1.0");
    let scratch = pfx().join("tmp");
    let home = pfx().join("home");
    let _ = fs::create_dir_all(&scratch);
    let _ = fs::create_dir_all(&home);
    c.env("WINEDLLPATH", dllpath.display().to_string());
    c.env("WINENLSDIR", nls.display().to_string());
    let mut ld: Vec<String> = vec![wlib.display().to_string(), unixlib.display().to_string()];
    if let Ok(nl) = env::var("WINSHELL_NATIVE_LIB") {
        if !nl.is_empty() {
            ld.push(nl);
        }
    }
    let driverdir = wine_root.join("lib");
    ld.push(driverdir.display().to_string());
    c.env("LD_LIBRARY_PATH", ld.join(":"));
    c.env("PATH", format!("{}:/system/bin:/system/xbin", wine_root.join("bin").display()));
    c.env("HOME", home.display().to_string());
    c.env("TMPDIR", scratch.display().to_string());
    c.env("XDG_RUNTIME_DIR", scratch.display().to_string());
    c.env("GST_PLUGIN_SYSTEM_PATH", gst.display().to_string());
    c.env("WINE_GST_REGISTRY_DIR", scratch.join("gst").display().to_string());
    c.env("GST_REGISTRY_FORK", "no");
    // 图形栈：Turnip 安装时会生成 vulkan_icd.json，这里把 ICD 路径交给 Vulkan loader / Wine
    let icd = pfx().join("usr/lib/vulkan_icd.json");
    if icd.is_file() {
        let p = icd.display().to_string();
        c.env("VK_ICD_FILENAMES", &p);
        c.env("VK_DRIVER_FILES", &p);
    }
    // FEX（x64/ARM64EC 转译）DLL 与 wine 同在 usr/bin，显式放进搜索路径
    let fexdir = pfx().join("usr/bin");
    if fexdir.join("libarm64ecfex.dll").is_file() {
        c.env("WINSHELL_FEX_DIR", fexdir.display().to_string());
    }
    let ws = pfx().join("usr/bin/wineserver");
    if ws.is_file() {
        c.env("WINESERVER", ws.display().to_string());
    }
    if let Ok(d) = env::var("WINSHELL_DRIVE_C") {
        c.env("WINEPREFIX_DRIVE_C", d);
    }
    c.stdin(Stdio::null());
    c.stdout(Stdio::piped());
    c.stderr(Stdio::piped());
    match c.spawn() {
        Ok(ch) => match ch.wait_with_output() {
            Ok(o) => {
                let mut out = String::from_utf8_lossy(&o.stdout).to_string();
                out.push_str(&String::from_utf8_lossy(&o.stderr));
                (o.status.code().unwrap_or(1), out)
            }
            Err(e) => (1, format!("wine 执行失败: {}\r\n", e)),
        },
        Err(e) => (1, format!("无法启动 wine（{}）\r\n", e)),
    }
}

fn r_wine(args: &[String]) -> (i32, String) {
    let wb = match wine_bin() {
        Some(p) => p,
        None => {
            return (
                1,
                {
                    let usr = pfx().join("usr");
                    let bin = usr.join("bin");
                    let hint = if !usr.is_dir() {
                        format!("{} 不存在（组件从未解压）", usr.display())
                    } else {
                        match fs::read_dir(&bin) {
                            Ok(rd) => {
                                let names: Vec<String> = rd
                                    .filter_map(|e| e.ok())
                                    .take(10)
                                    .map(|e| e.file_name().to_string_lossy().to_string())
                                    .collect();
                                if names.is_empty() {
                                    format!("{} 目录为空", bin.display())
                                } else {
                                    format!("{} 中有: {}", bin.display(), names.join(", "))
                                }
                            }
                            Err(_) => format!("{} 不存在", bin.display()),
                        }
                    };
                    format!(
                        "未安装 Wine 组件（查找 {}/usr/bin/wine）。诊断: {}。请执行 component install wine 安装。\r\n",
                        pfx().display(),
                        hint
                    )
                },
            )
        }
    };
    if args.is_empty() {
        return (0, "Usage: wine [--version] <program.exe> [args...]\r\n".to_string());
    }
    // 首次运行：前缀里还没有 system.reg 时先跑 wineboot -u 初始化 C: 盘
    if !pfx().join("system.reg").is_file() && !args.iter().any(|a| a == "--version" || a == "--help") {
        let wboot = pfx().join("usr/bin/wineboot");
        let (bc, bout) = if wboot.is_file() {
            run_prefix_bin(&wboot, &["-u".to_string()])
        } else {
            run_prefix_bin(&wb, &["wineboot".to_string(), "-u".to_string()])
        };
        if bc != 0 {
            return (bc, format!("wineboot 初始化失败 (exit {}):\r\n{}", bc, bout));
        }
    }
    run_prefix_bin(&wb, args)
}

fn r_wine_builtin(cmd: &str, args: &[String]) -> (i32, String) {
    let direct = pfx().join("usr/bin").join(cmd);
    if direct.is_file() {
        return run_prefix_bin(&direct, args);
    }
    let mut a: Vec<String> = vec![cmd.to_string()];
    a.extend(args.iter().cloned());
    r_wine(&a)
}

/// 统一入口：把 Windows 可执行/批处理交给对应执行器
pub(crate) fn run_file(name: &str, args: &[String]) -> Option<(i32, String)> {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".exe") || low.ends_with(".com") || low.ends_with(".scr") {
        // 文件在本机存在就传映射后的真实路径；否则原样交给 Wine（解析内建 exe / PATH）
        let mapped = win_path(name);
        let target = if Path::new(&mapped).is_file() { mapped } else { name.to_string() };
        let mut a: Vec<String> = vec![target];
        a.extend(args.iter().cloned());
        return Some(r_wine(&a));
    }
    if low.ends_with(".sys") {
        return Some(r_winkrnl(&["load".to_string(), name.to_string()]));
    }
    if low.ends_with(".msi") {
        let mapped = win_path(name);
        let mut a: Vec<String> = vec!["msiexec".to_string(), "/i".to_string(), mapped];
        a.extend(args.iter().cloned());
        return Some(r_wine(&a));
    }
    None
}

fn r_winrun(args: &[String]) -> (i32, String) {
    if args.is_empty() {
        return (1, "用法: winrun <程序.exe> [参数...]\r\n".to_string());
    }
    let target = args[0].clone();
    let mapped = win_path(&target);
    if !Path::new(&mapped).is_file() {
        return (1, format!("系统找不到指定的文件: {}\r\n", target));
    }
    let mut a: Vec<String> = vec![mapped];
    a.extend(args[1..].iter().cloned());
    r_wine(&a)
}

fn r_winepath(args: &[String]) -> (i32, String) {
    let mut mode = "w";
    let mut target: Option<String> = None;
    for a in args {
        if a == "-w" || a == "--windows" {
            mode = "w";
        } else if a == "-u" || a == "--unix" {
            mode = "u";
        } else {
            target = Some(a.clone());
        }
    }
    let t = match target {
        Some(t) => t,
        None => return (1, "用法: winepath [-w|-u] <路径>\r\n".to_string()),
    };
    if mode == "w" {
        (0, format!("{}\r\n", to_win_path(&t)))
    } else {
        (0, format!("{}\r\n", win_path(&t)))
    }
}

fn to_win_path(p: &str) -> String {
    let c = env::var("WINSHELL_DRIVE_C").unwrap_or_else(|_| "".to_string());
    let d = env::var("WINSHELL_DRIVE_D").unwrap_or_else(|_| "".to_string());
    let e = env::var("WINSHELL_DRIVE_E").unwrap_or_else(|_| "".to_string());
    for (drv, root) in [("C", c), ("D", d), ("E", e)] {
        if !root.is_empty() {
            let r = root.trim_end_matches('/');
            if p == r {
                return format!("{}:\\", drv);
            }
            if let Some(rest) = p.strip_prefix(&format!("{}/", r)) {
                return format!("{}:\\{}", drv, rest.replace('/', "\\"));
            }
        }
    }
    p.replace('/', "\\")
}

fn r_getclip() -> (i32, String) {
    let f = pfx().join("tmp").join("clipboard.txt");
    match fs::read_to_string(&f) {
        Ok(s) => (0, s),
        Err(_) => (0, String::new()),
    }
}

// ---------------------------------------------------------------- net / gpu

fn r_net(args: &[String]) -> (i32, String) {
    let sub = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let mut lines = load_lines("services.txt");
    if lines.is_empty() {
        let _ = r_sc(&["query".to_string()]);
        lines = load_lines("services.txt");
    }
    let idx_of = |lines: &Vec<String>, name: &str| -> Option<usize> {
        lines.iter().position(|l| {
            let f = svc_fields(l);
            f.first().map(|x| x.eq_ignore_ascii_case(name)).unwrap_or(false)
        })
    };
    match sub.as_str() {
        "" | "help" | "/?" => (
            0,
            "net 命令用法：\r\n  net start [服务]      启动服务或列出已启动服务\r\n  net stop  <服务>      停止服务\r\n  net user  [用户]      查看用户\r\n  net view              查看网络计算机\r\n  net share             查看共享资源\r\n  net use               查看网络连接\r\n  net session           查看会话\r\n  net localgroup        查看本地组\r\n"
                .to_string(),
        ),
        "start" => {
            if rest.is_empty() {
                let mut out = String::from("已经启动以下服务:\r\n\r\n");
                for l in &lines {
                    let f = svc_fields(l);
                    if f.len() >= 2 && f[1] == "4" {
                        out.push_str(&format!("{}\r\n", f[0]));
                    }
                }
                out.push_str("\r\n命令成功完成。\r\n");
                return (0, out);
            }
            let mut out = String::new();
            for name in &rest {
                match idx_of(&lines, name) {
                    Some(i) => {
                        let mut f = svc_fields(&lines[i]);
                        while f.len() < 3 {
                            f.push(String::new());
                        }
                        if f[1] == "4" {
                            out.push_str(&format!("请求的服务已经启动。\r\n\r\n请键入 NET HELPMSG 2182 以获得更多的帮助。\r\n"));
                        } else {
                            f[1] = "4".to_string();
                            lines[i] = f.join("|");
                            out.push_str(&format!("服务正在启动 .\r\n服务已经启动成功。\r\n\r\n{} 服务已经启动成功。\r\n", f[0]));
                        }
                    }
                    None => {
                        out.push_str(&format!("服务名无效。\r\n\r\n请键入 NET HELPMSG 2185 以获得更多的帮助。\r\n"));
                    }
                }
            }
            save_lines("services.txt", &lines);
            (0, out)
        }
        "stop" => {
            if rest.is_empty() {
                return (2, "未指定要停止的服务。\r\n用法: net stop <服务名>\r\n".to_string());
            }
            let mut out = String::new();
            for name in &rest {
                match idx_of(&lines, name) {
                    Some(i) => {
                        let mut f = svc_fields(&lines[i]);
                        while f.len() < 3 {
                            f.push(String::new());
                        }
                        if f[1] != "4" {
                            out.push_str("服务尚未启动。\r\n\r\n请键入 NET HELPMSG 2181 以获得更多的帮助。\r\n");
                        } else {
                            f[1] = "1".to_string();
                            lines[i] = f.join("|");
                            out.push_str(&format!("服务正在停止.\r\n服务已成功停止。\r\n\r\n{} 服务已经停止。\r\n", f[0]));
                        }
                    }
                    None => {
                        out.push_str("服务名无效。\r\n\r\n请键入 NET HELPMSG 2185 以获得更多的帮助。\r\n");
                    }
                }
            }
            save_lines("services.txt", &lines);
            (0, out)
        }
        "user" => {
            let user = env::var("USERNAME").unwrap_or_else(|_| "administrator".to_string());
            if rest.is_empty() {
                let mut out = String::from("\\\r\n-------------------------------------------------------------------------------\r\n");
                out.push_str(&format!("{:<22}WinShell 本地账户\r\n", user));
                out.push_str("-------------------------------------------------------------------------------\r\n命令成功完成。\r\n");
                (0, out)
            } else {
                let n = &rest[0];
                if n.eq_ignore_ascii_case(&user) {
                    (
                        0,
                        format!(
                            "用户名                                   {}\r\n全名                                       {}\r\n帐户启用                                 Yes\r\n帐户到期                                 从不\r\n\r\n上次登录                                 2027/1/1\r\n本地组成员                               *Administrators\r\n命令成功完成。\r\n",
                            user, user
                        ),
                    )
                } else {
                    (2, format!("找不到用户名。\r\n\r\n详细信息，请键入 NET HELPMSG 2221。\r\n"))
                }
            }
        }
        "view" => (
            0,
            "\\\r\n服务器名           备注\r\n-------------------------------------------------------------------------------\r\n\\\\WINSHELL             WinShell 本机\r\nThe command completed successfully.\r\n"
                .to_string(),
        ),
        "share" => {
            let c = env::var("WINSHELL_DRIVE_C").unwrap_or_else(|_| "C:\\".to_string());
            let d = env::var("WINSHELL_DRIVE_D").unwrap_or_else(|_| "D:\\".to_string());
            (
                0,
                format!(
                    "共享名        资源                            备注\r\n-------------------------------------------------------------------------------\r\nC$            {:<30} 默认共享\r\nD$            {:<30} 默认共享\r\nIPC$                                          远程 IPC\r\n命令成功完成。\r\n",
                    c, d
                ),
            )
        }
        "use" => (0, "会记录新的网络连接。\r\n命令成功完成。\r\n".to_string()),
        "session" => (
            0,
            "\\\r\nWindows 用户:\\r\n-------------------------------------------------------------------------------\r\n    [\\WINSHELL] administrator\r\n命令成功完成。\r\n"
                .to_string(),
        ),
        "localgroup" => {
            if rest.is_empty() {
                (
                    0,
                    "别名     ------------------------------------------------------------------ *Administrators\r\n别名     ------------------------------------------------------------------ *Backup Operators\r\n别名     ------------------------------------------------------------------ *Users\r\n命令成功完成。\r\n"
                        .to_string(),
                )
            } else {
                (
                    0,
                    "别名     Administrators\r\n注释     管理员对计算机/域有不受限制的完全访问权\r\n\r\n成员\r\n-------------------------------------------------------------------------------\r\nadministrator\r\n命令成功完成。\r\n".to_string(),
                )
            }
        }
        "accounts" => (0, "此 Windows 工作站最多可以有 10 个用户帐户。\r\n".to_string()),
        other => (2, format!("net {} 在此版本中不受支持。输入 net help 查看可用命令。\r\n", other)),
    }
}

fn run_native_helper(name: &str, args: &[String]) -> Option<(i32, String)> {
    let dir = env::var("WINSHELL_NATIVE_LIB").ok()?;
    let p = PathBuf::from(dir).join(name);
    if !p.is_file() {
        return None;
    }
    let mut c = Command::new(linker());
    c.arg(&p);
    c.args(args);
    c.stdin(Stdio::null());
    match c.output() {
        Ok(o) => {
            let mut out = String::from_utf8_lossy(&o.stdout).to_string();
            let err = String::from_utf8_lossy(&o.stderr);
            if !err.trim().is_empty() {
                out.push_str("\n[stderr]\n");
                out.push_str(&err);
            }
            Some((o.status.code().unwrap_or(-1), out.replace('\n', "\r\n")))
        }
        Err(_) => None,
    }
}

fn r_gpu(args: &[String]) -> (i32, String) {
    if args.first().map(|a| a.eq_ignore_ascii_case("probe")).unwrap_or(false) {
        let rest: Vec<String> = args.iter().skip(1).cloned().collect();
        return match run_native_helper("libvkprobe.so", &rest) {
            Some(r) => r,
            None => (1, "vkprobe 未内置（libvkprobe.so 不存在）\r\n".to_string()),
        };
    }
    let mut out = String::new();
    out.push_str("GPU / 图形栈状态\r\n================\r\n");
    let mut model = read_trim("/sys/class/kgsl/kgsl-3d0/gpu_model");
    if model.is_empty() {
        model = read_trim("/proc/gpuinfo");
    }
    if model.is_empty() {
        model = "未知（无 kgsl 节点）".to_string();
    }
    out.push_str(&format!("GPU: {}\r\n", model.lines().next().unwrap_or("未知")));

    let lib = pfx().join("usr/lib/libvulkan_freedreno.so");
    let icd = pfx().join("usr/lib/vulkan_icd.json");
    if lib.is_file() && !icd.is_file() {
        let json = format!(
            "{{\n  \"file_format_version\": \"1.0.0\",\n  \"ICD\": {{\n    \"library_path\": \"{}\",\n    \"api_version\": \"1.4.0\"\n  }}\n}}\n",
            lib.display()
        );
        let _ = fs::create_dir_all(pfx().join("usr/lib"));
        let _ = fs::write(&icd, json);
    }

    let sys32 = pfx().join("c").join("Windows").join("System32");
    let checks: Vec<(&str, PathBuf)> = vec![
        ("Wine", pfx().join("usr/bin/wine")),
        ("FEX (ARM64EC)", pfx().join("usr/bin/libarm64ecfex.dll")),
        ("DXVK (d3d11.dll)", sys32.join("d3d11.dll")),
        ("DXVK (dxgi.dll)", sys32.join("dxgi.dll")),
        ("VKD3D-Proton (d3d12.dll)", sys32.join("d3d12.dll")),
        ("Turnip (libvulkan_freedreno.so)", lib.clone()),
        ("Turnip ICD 描述", icd.clone()),
    ];
    for (name, p) in &checks {
        out.push_str(&format!("  [{}] {}\r\n", if p.is_file() { "OK" } else { "--" }, name));
    }
    if lib.is_file() {
        out.push_str("Turnip 已安装（ICD 模式，供 libadrenotools 加载）\r\n");
    } else {
        out.push_str("Turnip 未安装：运行 component install turnip\r\n");
    }
    out.push_str("环境变量：VK_ICD_FILENAMES / VK_DRIVER_FILES 在启动 Wine 时自动指向 vulkan_icd.json\r\n");
    out.push_str("输入 gpu probe 运行原生 Vulkan 探针（驱动/版本/扩展齐全度），gpu probe -v 列出全部扩展\r\n");
    (0, out)
}

// ---------------------------------------------------------------- 入口

pub(crate) fn try_real(cmd: &str, args: &[String], _stdin: Option<&str>) -> Option<(i32, String)> {
    match cmd.to_ascii_lowercase().as_str() {
        "netstat" => Some(r_netstat(args)),
        "ipconfig" => r_ipconfig(args),
        "getmac" => Some(r_getmac()),
        "route" => Some(r_route(args)),
        "arp" => Some(r_arp(args)),
        "nslookup" => Some(r_nslookup(args)),
        "ping" => Some(r_ping(args)),
        "tasklist" => Some(r_tasklist()),
        "taskkill" => Some(r_taskkill(args)),
        "sc" => Some(r_sc(args)),
        "schtasks" => Some(r_schtasks(args)),
        "chkdsk" => Some(r_chkdsk(args)),
        "driverquery" => Some(r_driverquery()),
        "winkrnl" => Some(r_winkrnl(args)),
        "peinfo" | "pelist" | "dumpbin" => Some(crate::pe::pe_command(args)),
        "wine" | "wine64" => Some(r_wine(args)),
        "wineboot" | "winecfg" | "wineserver" | "winedbg" | "wineconsole" | "regedit" | "notepad"
        | "explorer" | "msiexec" | "winemine" | "wordpad" | "control" | "taskmgr" => {
            Some(r_wine_builtin(cmd, args))
        }
        "winrun" => Some(r_winrun(args)),
        "winepath" => Some(r_winepath(args)),
        "clipboard" => Some(r_getclip()),
        _ => {
            // 无扩展名的命令若命中 Wine 内建程序（notepad / regedit / cmd / explorer…）就直接交给 Wine
            let lowc = cmd.to_ascii_lowercase();
            if !lowc.contains('.') && !lowc.contains('/') && !lowc.contains('\\') && wine_bin().is_some() {
                for d in ["aarch64-windows", "i386-windows"] {
                    let exe = pfx().join("usr/lib/wine").join(d).join(format!("{}.exe", cmd));
                    if exe.is_file() {
                        let mut a: Vec<String> = vec![format!("{}.exe", cmd)];
                        a.extend(args.iter().cloned());
                        return Some(r_wine(&a));
                    }
                }
            }
            return None;
        }
        "net" => Some(r_net(args)),
        "gpu" | "graphics" | "gpuinfo" => Some(r_gpu(args)),
        _ => None,
    }
}
