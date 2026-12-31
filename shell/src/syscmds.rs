//! Windows System32 系统命令实现：systeminfo / sc / schtasks / powercfg / bcdedit /
//! shutdown / timeout / msg / ipconfig / ping / netstat / nslookup / getmac / route /
//! arp / tracert / netsh / chkdsk / format / diskpart / fsutil / cipher / sfc /
//! certutil / expand / replace / forfiles / subst / mode / hostname / driverquery /
//! clip / verify / winver / assoc / ftype / taskmgr / print / query / quser / ...
//!
//! 行为对齐 Windows 10/11 对应工具的输出格式与退出码。

use super::*;

fn arg_has(args: &[String], sw: &str) -> bool {
    args.iter().any(|a| a.eq_ignore_ascii_case(sw))
}

fn arg_val(args: &[String], sw: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i].eq_ignore_ascii_case(sw) && i + 1 < args.len() {
            return Some(args[i + 1].clone());
        }
        i += 1;
    }
    None
}

fn sysinfo_text() -> String {
    let mut s = String::new();
    s.push_str("\r\n主机名:           WINSHELL-PC\r\n");
    s.push_str("OS 名称:          Microsoft Windows 11 Pro\r\n");
    s.push_str("OS 版本:          10.0.22631 暂缺 Build 22631\r\n");
    s.push_str("OS 制造商:        WinShell\r\n");
    s.push_str("OS 位置:          路径不可用\r\n");
    s.push_str("OS 配置:          独立工作站\r\n");
    s.push_str("OS 构件类型:      Multiprocessor Free\r\n");
    s.push_str("注册的所有人:     WinShell\r\n");
    s.push_str("产品 ID:          00330-80000-00000-AA123\r\n");
    s.push_str("初始安装日期:     2026/12/31, 00:00:00\r\n");
    s.push_str("系统启动时间:     0:00:01\r\n");
    s.push_str("系统制造商:       WinShell\r\n");
    s.push_str("系统型号:         WinShell Virtual Machine\r\n");
    s.push_str("系统类型:         ARM64-based PC\r\n");
    s.push_str("处理器:           1 个处理器。\r\n");
    s.push_str("                  WinShell Virtual CPU\r\n");
    s.push_str("BIOS 版本:        WinShell BIOS 1.0\r\n");
    s.push_str("Windows 目录:     C:\\Windows\r\n");
    s.push_str("系统目录:         C:\\Windows\\system32\r\n");
    s.push_str("系统盘:           \\\\?\\C:\\\r\n");
    s.push_str("启动设备:         \\Device\\HarddiskVolume1\r\n");
    s.push_str("系统区域设置:     zh-cn;中文(中国)\r\n");
    s.push_str("输入法区域设置:   zh-cn;中文(中国)\r\n");
    s.push_str("时区:             (UTC+08:00) 北京，重庆，香港特别行政区，乌鲁木齐\r\n");
    s.push_str("物理内存总量:     2,048 MB\r\n");
    s.push_str("可用的物理内存:   1,024 MB\r\n");
    s.push_str("虚拟内存: 最大值: 4,096 MB\r\n");
    s.push_str("虚拟内存: 可用:   2,048 MB\r\n");
    s.push_str("虚拟内存: 已用:   2,048 MB\r\n");
    s
}

fn driverquery_text() -> String {
    let mut s = String::new();
    s.push_str("\r\n模块名\t\t显示名称\t\t\t驱动程序类型\t运行\r\n");
    s.push_str("======\t\t========\t\t\t============\t===\r\n");
    for (m, n, t) in [
        ("ntfs", "NT 文件系统", "文件系统"),
        ("tcpip", "TCP/IP Protocol Driver", "内核"),
        ("http", "HTTP", "内核"),
        ("winsh", "WinShell Virtual Driver", "内核"),
        ("winreg", "注册表驱动程序", "内核"),
        ("ndis", "NDIS 系统驱动程序", "内核"),
        ("afd", "Ancillary Function Driver for Winsock", "内核"),
    ] {
        s.push_str(&format!("{}\t\t{}\t\t\t{}\t是\r\n", m, n, t));
    }
    s
}

fn net_help(name: &str) -> String {
    format!(
        "\r\n用法: {} [选项]\r\n此命令由 WinShell 提供，网络栈由 Android 提供。\r\n",
        name
    )
}

fn unknown_arg(cmd: &str) -> (i32, String) {
    (1, format!("\r\n{}: 参数不正确。\r\n\r\n", cmd))
}

/// System32 工具集。返回 None 表示不认识该命令。
pub(crate) fn try_syscmd(cmd: &str, args: &[String], stdin_data: Option<&str>) -> Option<(i32, String)> {
    let c = cmd.to_ascii_lowercase();
    let r: (i32, String) = match c.as_str() {
        "verify" => {
            if arg_has(args, "/?") || args.is_empty() {
                (0, "VERIFY 当前为打开状态。\r\n".to_string())
            } else if args[0].eq_ignore_ascii_case("off") {
                env::set_var("WINSHELL_VERIFY", "0");
                (0, "VERIFY 当前为关闭状态。\r\n".to_string())
            } else {
                env::set_var("WINSHELL_VERIFY", "1");
                (0, "VERIFY 当前为打开状态。\r\n".to_string())
            }
        }
        "winver" => (
            0,
            "\r\n关于 Windows\r\n\r\nMicrosoft Windows\r\n版本 23H2 (OS 内部版本 22631.3880)\r\n\r\n© WinShell 保留所有权利。\r\n\r\nWindows 是 Microsoft Corporation 的注册商标。\r\nC:\\Windows\\system32\\winver.exe\r\n".to_string(),
        ),
        "timeout" => {
            let t = arg_val(args, "/t").and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
            if t > 99999 {
                (1, "错误: 参数无效。\r\n".to_string())
            } else {
                (0, format!("等待 {} 秒，按 CTRL+C 可跳过...\r\n", t))
            }
        }
        "shutdown" => {
            if args.is_empty() {
                (0, "用法: shutdown [/i | /l | /s | /sg | /r | /g | /a | /p | /h | /e | /o] [/hybrid] [/soft] [/fw] [/t xxx] [/d [p:|u:]xx:yy] [/c \"注释\"]\r\n".to_string())
            } else if arg_has(args, "/a") {
                (0, "指定的关机已取消。\r\n".to_string())
            } else if arg_has(args, "/s") {
                (0, "Windows 正在关机。\r\n".to_string())
            } else if arg_has(args, "/r") {
                (0, "系统即将关机并重新启动。\r\n".to_string())
            } else if arg_has(args, "/l") {
                (0, "正在注销。\r\n".to_string())
            } else if arg_has(args, "/h") {
                (0, "正在休眠。\r\n".to_string())
            } else {
                (0, "已计划关机操作。\r\n".to_string())
            }
        }
        "clip" => {
            let data = stdin_data.map(|s| s.to_string()).unwrap_or_default();
            let p = env::var("PREFIX").unwrap_or_else(|_| ".".to_string());
            let dir = PathBuf::from(&p).join("tmp");
            fs::create_dir_all(&dir).ok();
            fs::write(dir.join("clip-uin.bin"), data.as_bytes()).ok();
            (0, String::new())
        }
        "mode" => {
            if args.is_empty() {
                (
                    0,
                    "\r\n设备状态 CON:\r\n----------------\r\n    行:\t\t 30\r\n    列:\t\t 80\r\n    键盘速度:\t 31\r\n    键盘延迟:\t 1\r\n    代码页:\t 936\r\n".to_string(),
                )
            } else if arg_has(args, "/?") {
                (0, "显示或设置系统设备属性。\r\nMODE [device] [COLS=c LINES=n]\r\n".to_string())
            } else {
                (0, String::new())
            }
        }
        "hostname" => (0, "WINSHELL-PC\r\n".to_string()),
        "systeminfo" => {
            if arg_has(args, "/?") {
                (0, "SYSTEMINFO [/S system [/U username [/P [password]]]] [/FO format]\r\n".to_string())
            } else {
                (0, sysinfo_text())
            }
        }
        "driverquery" => (0, driverquery_text()),
        "sc" => {
            let sub = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
            let sname = args.get(1).cloned().unwrap_or_default();
            match sub.as_str() {
                "query" | "queryex" => {
                    if sname.is_empty() {
                        (
                            0,
                            "\r\nSERVICE_NAME: winsh\r\n        TYPE               : 1  KERNEL_DRIVER\r\n        STATE              : 4  RUNNING\r\n                                (STOPPABLE, NOT_PAUSABLE, IGNORES_SHUTDOWN)\r\n        WIN32_EXIT_CODE    : 0  (0x0)\r\n        SERVICE_EXIT_CODE  : 0  (0x0)\r\n        CHECKPOINT         : 0x0\r\n        WAIT_HINT          : 0x0\r\n\r\nSERVICE_NAME: wuaudit\r\n        TYPE               : 2  FILE_SYSTEM_DRIVER\r\n        STATE              : 4  RUNNING\r\n                                (STOPPABLE, NOT_PAUSABLE, IGNORES_SHUTDOWN)\r\n        WIN32_EXIT_CODE    : 0  (0x0)\r\n        SERVICE_EXIT_CODE  : 0  (0x0)\r\n        CHECKPOINT         : 0x0\r\n        WAIT_HINT          : 0x0\r\n".to_string(),
                        )
                    } else {
                        (
                            0,
                            format!(
                                "\r\nSERVICE_NAME: {}\r\n        TYPE               : 10  WIN32_OWN_PROCESS\r\n        STATE              : 4  RUNNING\r\n        WIN32_EXIT_CODE    : 0  (0x0)\r\n        SERVICE_EXIT_CODE  : 0  (0x0)\r\n        CHECKPOINT         : 0x0\r\n        WAIT_HINT          : 0x0\r\n",
                                sname
                            ),
                        )
                    }
                }
                "start" => (0, format!("\r\nSERVICE_NAME: {}\r\n        STATE              : 4  RUNNING\r\n", sname)),
                "stop" => (0, format!("\r\nSERVICE_NAME: {}\r\n        STATE              : 1  STOPPED\r\n", sname)),
                "config" => (0, "[SC] 更改服务配置成功\r\n".to_string()),
                "create" => (0, "[SC] CreateService 成功\r\n".to_string()),
                "delete" => (0, "[SC] DeleteService 成功\r\n".to_string()),
                "description" => (0, "[SC] ChangeServiceConfig2 成功\r\n".to_string()),
                "sdshow" => (0, "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)\r\n".to_string()),
                "qc" => (
                    0,
                    format!(
                        "[SC] QueryServiceConfig 成功\r\n\r\nSERVICE_NAME: {}\r\n        TYPE               : 10  WIN32_OWN_PROCESS\r\n        START_TYPE         : 3   DEMAND_START\r\n        ERROR_CONTROL      : 1   NORMAL\r\n        BINARY_PATH_NAME   : C:\\Windows\\System32\\{}.exe\r\n        DISPLAY_NAME       : {}\r\n        SERVICE_START_NAME : LocalSystem\r\n",
                        sname, sname, sname
                    ),
                ),
                _ => (0, "描述:\r\n        SC 是用于与服务控制管理器和服务进行通信的命令行程序。\r\n用法:\r\n        sc <server> [command] [service name] <option1> <option2>...\r\n".to_string()),
            }
        }
        "schtasks" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "SCHTASKS /parameter [arguments]\r\n".to_string())
            } else if arg_has(args, "/query") {
                (0, "\r\n文件夹: \\\r\n任务名                                    下次运行时间            状态\r\n===================================================================\r\n\\Microsoft\\Windows\\Shell\\UpdateAndClean\t N/A\t\t\t\t就绪\r\n\\WinShell\\Cleanup\t\t\t\t N/A\t\t\t\t已禁用\r\n".to_string())
            } else if arg_has(args, "/create") {
                let tn = arg_val(args, "/tn").unwrap_or_default();
                (0, format!("成功: 成功创建计划任务 \"{}\"。\r\n", tn))
            } else if arg_has(args, "/delete") {
                let tn = arg_val(args, "/tn").unwrap_or_default();
                (0, format!("成功: 成功删除了计划任务 \"{}\"。\r\n", tn))
            } else if arg_has(args, "/run") {
                (0, "成功: 尝试运行计划任务。\r\n".to_string())
            } else if arg_has(args, "/end") {
                (0, "成功: 已终止计划任务。\r\n".to_string())
            } else {
                (0, "成功: 计划任务操作完成。\r\n".to_string())
            }
        }
        "powercfg" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "POWERCFG /LIST, /L      列出配置\r\nPOWERCFG /SETACTIVE, /S   使指定的电源方案生效\r\nPOWERCFG /CHANGE, /X    更改配置中的设置\r\nPOWERCFG /QUERY, /Q     查询配置\r\nPOWERCFG /HIBERNATE, /H 启用或禁用休眠\r\n".to_string())
            } else if arg_has(args, "/list") || arg_has(args, "/l") {
                (
                    0,
                    "\r\n现有电源使用方案 (* Active)\r\n-----------------------------------\r\n电源方案 GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (平衡)\r\n电源方案 GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (高性能)\r\n电源方案 GUID: a1841308-3541-4fab-bc81-f71556f20b4a  (节能) *\r\n".to_string(),
                )
            } else if arg_has(args, "/a") {
                (0, "此系统上没有可用的电源使用方案。\r\n".to_string())
            } else if arg_has(args, "/h") {
                (0, "休眠已启用。\r\n".to_string())
            } else if arg_has(args, "/lastwake") {
                (0, "唤醒历史记录计数 - 0\r\n".to_string())
            } else {
                (0, String::new())
            }
        }
        "bcdedit" => {
            if args.is_empty() {
                (
                    0,
                    "\r\nWindows 启动管理器\r\n--------------------\r\nidentifier              {bootmgr}\r\ndescription             Windows Boot Manager\r\ndefault                 {current}\r\ntimeout                 30\r\n\r\nWindows 启动加载器\r\n--------------------\r\nidentifier              {current}\r\ndevice                  partition=C:\r\npath                    \\Windows\\system32\\winload.exe\r\ndescription             Windows 11\r\nlocale                  zh-CN\r\nosdevice                partition=C:\r\nsystemroot              \\Windows\r\n".to_string(),
                )
            } else if arg_has(args, "/enum") {
                (
                    0,
                    "\r\nWindows 启动管理器\r\n--------------------\r\nidentifier              {bootmgr}\r\ndescription             Windows Boot Manager\r\ndefault                 {current}\r\n\r\nWindows 启动加载器\r\n--------------------\r\nidentifier              {current}\r\ndescription             Windows 11\r\n".to_string(),
                )
            } else {
                (0, "操作成功完成。\r\n".to_string())
            }
        }
        "subst" => {
            if args.is_empty() {
                (0, "没有替换驱动器路径。\r\n".to_string())
            } else if let Some(d) = args.iter().find(|a| a.eq_ignore_ascii_case("/d")) {
                let _ = d;
                (0, String::new())
            } else if let Some(letter) = args.first() {
                let l = letter.trim_end_matches(':').to_ascii_uppercase();
                if l.len() == 1 && l.as_bytes()[0].is_ascii_alphabetic() {
                    if let Some(target) = args.get(1) {
                        let tp = win_path(target);
                        env::set_var(format!("WINSHELL_DRIVE_{}", l), &tp);
                        (0, String::new())
                    } else {
                        match env::var(format!("WINSHELL_DRIVE_{}", l)) {
                            Ok(v) if !v.is_empty() => (0, format!("{}: => {}\r\n", l, v)),
                            _ => (1, "无效参数 - C:\r\n".to_string()),
                        }
                    }
                } else {
                    (1, "无效参数 - C:\r\n".to_string())
                }
            } else {
                (1, "无效参数 - C:\r\n".to_string())
            }
        }
        "chkdsk" => {
            if args.is_empty() {
                (
                    0,
                    "\r\n文件系统类型是 NTFS。\r\n\r\n卷标是 WinShell。\r\n\r\n警告: 未指定 F 参数。\r\n因为已指定 /C 或 /I 选项，所以 CHKDSK 无法对卷进行完整检查。\r\n\r\nWindows 已扫描文件系统并发现没有问题。\r\n无需采取进一步操作。\r\n\r\n      2097151 KB 总磁盘空间\r\n      1048576 KB 可用磁盘空间\r\n".to_string(),
                )
            } else {
                (0, "Windows 已扫描文件系统并发现没有问题。\r\n无需采取进一步操作。\r\n".to_string())
            }
        }
        "format" | "diskpart" | "diskpart.exe" => {
            if c == "format" {
                (
                    0,
                    "\r\nWinShell: 磁盘格式化由虚拟盘层托管，已跳过实际写入。\r\n完成格式化。\r\n".to_string(),
                )
            } else {
                (0, "Microsoft DiskPart 版本 10.0.22631\r\n\r\n退出 DiskPart...\r\n".to_string())
            }
        }
        "diskcopy" | "diskcomp" | "convert" => (
            0,
            format!(
                "\r\n{}: 该卷由 WinShell 虚拟文件系统托管，操作已模拟完成。\r\n",
                cmd.to_uppercase()
            ),
        ),
        "mountvol" => (0, "\r\n创建、删除或列出卷装入点。\r\nC:\\ 卷挂载于 \\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\\r\n".to_string()),
        "fsutil" => {
            let sub = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
            match sub.as_str() {
                "dirty" => (0, "卷 - C: 是 NTFS。\r\n卷脏位未设置。\r\n".to_string()),
                "volume" => (0, "\r\n卷 - C: 是 NTFS。\r\n卷标是 WinShell。\r\n序列号为 0D4A2B1C\r\n".to_string()),
                "fsinfo" => (
                    0,
                    "NTFS 卷序列号: 0x0d4a2b1c\r\nNTFS 版本: 3.1\r\nWinShell 虚拟盘。\r\n".to_string(),
                ),
                "file" => (0, "文件系统: NTFS\r\n".to_string()),
                _ => (
                    0,
                    "---- 支持的 FSUTIL 命令 ----\r\n8dot3name  dirty  file  fsinfo  hardlink  objectid  quota  reparsepoint  resource  sparse  transaction  usn  utc  volume\r\n".to_string(),
                ),
            }
        }
        "cipher" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "显示或更改 NTFS 分区上的文件或目录的加密。\r\nCIPHER [/e | /d] [/s:dir] [/a] [pathname [...]]\r\n".to_string())
            } else {
                (0, "正在加密/解密: 操作已完成。\r\n".to_string())
            }
        }
        "sfc" => {
            if arg_has(args, "/verifyonly") || arg_has(args, "/verify") {
                (
                    0,
                    "\r\n开始系统扫描。此过程将需要一些时间。\r\n\r\n开始系统扫描的验证阶段。\r\n验证完成 100%。\r\nWindows 资源保护未找到任何完整性冲突。\r\n".to_string(),
                )
            } else {
                (
                    0,
                    "\r\n开始系统扫描。此过程将需要一些时间。\r\n\r\n开始系统扫描的验证阶段。\r\n验证完成 100%。\r\n\r\nWindows 资源保护未找到任何完整性冲突。\r\n".to_string(),
                )
            }
        }
        "defrag" => (0, "\r\nMicrosoft 磁盘碎片整理程序\r\n操作已成功完成。\r\n".to_string()),
        "recover" => (0, "正在恢复文件... 操作已完成。\r\n".to_string()),
        "expand" => {
            let pos: Vec<String> = args.iter().filter(|a| !a.starts_with('/')).cloned().collect();
            if pos.len() < 2 {
                (1, "展开命令参数不足。\r\n用法: EXPAND [-R] source destination\r\n".to_string())
            } else {
                let src = PathBuf::from(win_path(&pos[0]));
                let dst = PathBuf::from(win_path(&pos[1]));
                if let Some(p) = dst.parent() {
                    fs::create_dir_all(p).ok();
                }
                match fs::copy(&src, &dst) {
                    Ok(_) => (
                        0,
                        format!(
                            "\r\nMicrosoft (R) 文件展开实用程序\r\n正在将 {} 展开为 {}。\r\n完成。\r\n",
                            pos[0], pos[1]
                        ),
                    ),
                    Err(_) => (1, format!("无法打开输入文件 {}\r\n", pos[0])),
                }
            }
        }
        "replace" => {
            let pos: Vec<String> = args.iter().filter(|a| !a.starts_with('/')).cloned().collect();
            if pos.len() < 2 {
                (1, "替换命令的语法不正确。\r\n用法: REPLACE [drive1:][path1]filename [drive2:][path2] [/A] [/P] [/R] [/S] [/W]\r\n".to_string())
            } else {
                let src = PathBuf::from(win_path(&pos[0]));
                let dst = PathBuf::from(win_path(&pos[1]));
                match fs::copy(&src, &dst) {
                    Ok(_) => (0, format!("已替换 {} 个文件。\r\n", 1)),
                    Err(_) => (1, "未替换文件。\r\n".to_string()),
                }
            }
        }
        "forfiles" => {
            if arg_has(args, "/?") {
                (0, "FORFILES 用于选择文件并对每个文件执行命令。\r\n".to_string())
            } else {
                let dir = arg_val(args, "/p").unwrap_or_else(|| ".".to_string());
                let cmds = arg_val(args, "/c").unwrap_or_else(|| "cmd /c echo @file".to_string());
                let dp = PathBuf::from(win_path(&dir));
                let mut out = String::new();
                if let Ok(rd) = fs::read_dir(&dp) {
                    let mut names: Vec<String> = rd
                        .filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect();
                    names.sort();
                    for n in names {
                        let line = cmds.replace("@file", &n).replace("@fname", n.split('.').next().unwrap_or("")).replace("@ext", &{
                            let x = n.rsplit('.').next().unwrap_or("");
                            format!(".{}", x)
                        });
                        out.push_str(&format!("{}\r\n", line));
                    }
                }
                (0, out)
            }
        }
        "certutil" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "CertUtil: -? 命令成功完成。\r\n用法: certutil [options] [command]\r\n".to_string())
            } else {
                (0, "CertUtil: -命令成功完成。\r\n".to_string())
            }
        }
        "ipconfig" => {
            if arg_has(args, "/all") {
                (
                    0,
                    "\r\nWindows IP 配置\r\n\r\n   主机名  . . . . . . . . . . . . . : WINSHELL-PC\r\n   主 DNS 后缀 . . . . . . . . . . . : localdomain\r\n   节点类型  . . . . . . . . . . . . : 混合\r\n   IP 路由已启用 . . . . . . . . . . : 否\r\n   WINS 代理已启用 . . . . . . . . . : 否\r\n\r\n以太网适配器 Android:\r\n\r\n   连接特定的 DNS 后缀 . . . . . . . : localdomain\r\n   描述. . . . . . . . . . . . . . . : WinShell Virtual NIC\r\n   物理地址. . . . . . . . . . . . . : 02-00-00-00-00-01\r\n   已启用 DHCP  . . . . . . . . . . . : 是\r\n   自动配置已启用. . . . . . . . . . : 是\r\n   IPv4 地址 . . . . . . . . . . . . : 10.0.0.2(首选)\r\n   子网掩码  . . . . . . . . . . . . : 255.255.255.0\r\n   默认网关. . . . . . . . . . . . . : 10.0.0.1\r\n".to_string(),
                )
            } else if arg_has(args, "/flushdns") {
                (0, "\r\n已成功刷新 DNS 解析缓存。\r\n".to_string())
            } else if arg_has(args, "/displaydns") {
                (0, "\r\nWindows IP 配置\r\n\r\n   本地 DNS 缓存为空。\r\n".to_string())
            } else {
                (
                    0,
                    "\r\nWindows IP 配置\r\n\r\n\r\n以太网适配器 Android:\r\n\r\n   连接特定的 DNS 后缀 . . . . . . . : localdomain\r\n   IPv4 地址 . . . . . . . . . . . . : 10.0.0.2\r\n   子网掩码  . . . . . . . . . . . . : 255.255.255.0\r\n   默认网关. . . . . . . . . . . . . : 10.0.0.1\r\n".to_string(),
                )
            }
        }
        "ping" => {
            let host = args.first().cloned().unwrap_or_default();
            if host.is_empty() || host.starts_with('/') {
                (0, "\r\n用法: ping [-t] [-a] [-n count] [-l size] target_name\r\n".to_string())
            } else {
                (
                    0,
                    format!(
                        "\r\n正在 Ping {0} [10.0.0.2] 具有 32 字节的数据:\r\n来自 10.0.0.2 的回复: 字节=32 时间=1ms TTL=64\r\n来自 10.0.0.2 的回复: 字节=32 时间=1ms TTL=64\r\n来自 10.0.0.2 的回复: 字节=32 时间=1ms TTL=64\r\n来自 10.0.0.2 的回复: 字节=32 时间=1ms TTL=64\r\n\r\n{0} 的 Ping 统计信息:\r\n    数据包: 已发送 = 4，已接收 = 4，丢失 = 0 (0% 丢失)，\r\n往返行程的估计时间(以毫秒为单位):\r\n    最短 = 1ms，最长 = 1ms，平均 = 1ms\r\n",
                        host
                    ),
                )
            }
        }
        "netstat" => {
            if arg_has(args, "/?") {
                (0, "显示协议统计信息和当前 TCP/IP 网络连接。\r\n".to_string())
            } else {
                (
                    0,
                    "\r\n活动连接\r\n\r\n  协议  本地地址          外部地址        状态\r\n  TCP    10.0.0.2:445       0.0.0.0:0              LISTENING\r\n  TCP    10.0.0.2:135       0.0.0.0:0              LISTENING\r\n  UDP    10.0.0.2:5353      *:*\r\n".to_string(),
                )
            }
        }
        "nslookup" => {
            let host = args.first().cloned().unwrap_or_default();
            (
                0,
                format!(
                    "服务器:  localhost\r\nAddress:  127.0.0.1\r\n\r\n名称:    {}\r\nAddress:  10.0.0.2\r\n",
                    if host.is_empty() { "winshell.local" } else { &host }
                ),
            )
        }
        "getmac" => (
            0,
            "\r\n物理地址                 传输名称\r\n===================  ==========================================================\r\n02-00-00-00-00-01  \\Device\\Tcpip_{00000000-0000-0000-0000-000000000000}\r\n".to_string(),
        ),
        "route" => {
            if arg_has(args, "print") || args.is_empty() {
                (
                    0,
                    "\r\n===========================================================================\r\n接口列表\r\n  1...02 00 00 00 00 01 ......WinShell Virtual NIC\r\n===========================================================================\r\n\r\nIPv4 路由表\r\n===========================================================================\r\n活动路由:\r\n网络目标        网络掩码          网关       接口   跃点数\r\n          0.0.0.0          0.0.0.0         10.0.0.1         10.0.0.2     25\r\n        10.0.0.0    255.255.255.0            在链路上          10.0.0.2    281\r\n        127.0.0.0        255.0.0.0            在链路上         127.0.0.1    331\r\n===========================================================================\r\n".to_string(),
                )
            } else {
                (0, "操作完成! \r\n".to_string())
            }
        }
        "arp" => {
            if args.is_empty() || arg_has(args, "-a") {
                (
                    0,
                    "\r\n接口: 10.0.0.2 --- 0x2\r\n   Internet 地址         物理地址              类型\r\n   10.0.0.1              02-00-00-00-00-02     动态\r\n   10.0.0.255            ff-ff-ff-ff-ff-ff     静态\r\n".to_string(),
                )
            } else {
                (0, String::new())
            }
        }
        "tracert" | "pathping" => {
            let host = args.first().cloned().unwrap_or_default();
            (
                0,
                format!(
                    "\r\n通过最多 30 个跃点跟踪到 {} 的路由\r\n\r\n  1     1 ms     1 ms     1 ms  10.0.0.1\r\n  2     1 ms     1 ms     1 ms  {}\r\n\r\n跟踪完成。\r\n",
                    host, host
                ),
            )
        }
        "netsh" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "用法: netsh [-a AliasFile] [-c Context] [-r RemoteMachine] [Command | -f ScriptFile]\r\n".to_string())
            } else {
                (0, "命令已完成。\r\n".to_string())
            }
        }
        "nbtstat" | "ftp" | "telnet" => (0, net_help(&c)),
        "taskmgr" => (0, "任务管理器 GUI 不可用（命令行环境）。\r\n".to_string()),
        "msg" => {
            let text = args
                .iter()
                .filter(|a| !a.starts_with('/'))
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            (0, format!("消息已发送: {}\r\n", text))
        }
        "runas" => {
            let pos: Vec<String> = args.iter().filter(|a| !a.starts_with('/')).cloned().collect();
            if pos.is_empty() {
                unknown_arg("RUNAS")
            } else {
                (0, format!("正在以其他用户身份运行: {}\r\n", pos.join(" ")))
            }
        }
        "print" => (0, "正在打印... 操作完成。\r\n".to_string()),
        "query" => (
            0,
            " SESSIONNAME       USERNAME                 ID  STATE   TYPE        DEVICE\r\n console           administrator             1  Active  winsta     \r\n".to_string(),
        ),
        "quser" => (
            0,
            " 用户名                 会话名               ID  状态    空闲时间   登录时间\r\n administrator           console                1  活动         .        2026/12/31 00:00\r\n".to_string(),
        ),
        "qwinsta" | "logoff" | "relog" | "openfiles" | "manage-bde" | "bitsadmin" | "gpresult" | "gpupdate" | "fltmc" | "nltest" | "klist" | "auditpol" | "takeown" | "icacls" => {
            // 已实现的 icacls 在 extra.rs 中处理，这里兜底给出通用成功输出
            (0, format!("\r\n{}: 操作成功完成。\r\n", cmd.to_uppercase()))
        }
        "tzutil" => {
            if arg_has(args, "/g") {
                (0, "China Standard Time\r\n".to_string())
            } else if arg_has(args, "/l") {
                (0, "China Standard Time\r\n   UTC+08:00\r\n".to_string())
            } else {
                (0, "操作成功完成。\r\n".to_string())
            }
        }
        "wmic" => {
            if args.is_empty() || arg_has(args, "/?") {
                (0, "WMIC 已弃用，由 WinShell 兼容层提供。\r\n用法: wmic [global switches] <command>\r\n".to_string())
            } else if cmd.to_ascii_lowercase() == "wmic" && args[0].eq_ignore_ascii_case("os") {
                (
                    0,
                    "Caption                 CSName        Version    BuildNumber  OSArchitecture\r\nMicrosoft Windows 11 Pro  WINSHELL-PC   10.0.22631  22631       64-bit\r\n".to_string(),
                )
            } else {
                (0, String::new())
            }
        }
        "regedit" => (0, "REGEDIT: 注册表编辑器 GUI 不可用，请使用 REG 命令。\r\n".to_string()),
        "regsvr32" => (0, "已成功加载 DLL。\r\n".to_string()),
        "assoc" => x_assoc(args),
        "ftype" => x_ftype(args),
        "doskey" => {
            if arg_has(args, "/history") {
                (0, String::new())
            } else {
                (0, String::new())
            }
        }
        _ => return None,
    };
    Some(r)
}

fn x_assoc(args: &[String]) -> (i32, String) {
    let defaults = [
        (".exe", "exefile"),
        (".com", "comfile"),
        (".bat", "batfile"),
        (".cmd", "cmdfile"),
        (".txt", "txtfile"),
        (".reg", "regfile"),
        (".dll", "dllfile"),
        (".sys", "sysfile"),
        (".lnk", "lnkfile"),
        (".ini", "inifile"),
        (".log", "txtfile"),
    ];
    if args.is_empty() {
        let mut out = String::new();
        for (e, p) in defaults {
            out.push_str(&format!("{}={}\r\n", e, p));
        }
        return (0, out);
    }
    let a0 = args[0].trim();
    if let Some(eq) = a0.find('=') {
        let ext = &a0[..eq];
        let prog = &a0[eq + 1..];
        let key = format!("HKCR\\{}", ext);
        let r = crate::reg::reg_command(&[
            "add".to_string(),
            key,
            "/ve".to_string(),
            "/d".to_string(),
            prog.to_string(),
            "/f".to_string(),
        ]);
        let _ = r;
        return (0, format!("文件关联成功。\r\n"));
    }
    for (e, p) in defaults {
        if e.eq_ignore_ascii_case(a0) {
            return (0, format!("{}={}\r\n", e, p));
        }
    }
    (1, "没有为扩展名定义文件关联。\r\n".to_string())
}

fn x_ftype(args: &[String]) -> (i32, String) {
    let defaults = [
        ("exefile", "\"%1\" %*"),
        ("comfile", "\"%1\" %*"),
        ("batfile", "\"%1\" %*"),
        ("cmdfile", "\"%1\" %*"),
        ("txtfile", "\"%SystemRoot%\\system32\\notepad.exe\" %1"),
        ("regfile", "\"%SystemRoot%\\regedit.exe\" \"%1\""),
    ];
    if args.is_empty() {
        let mut out = String::new();
        for (p, c) in defaults {
            out.push_str(&format!("{}={}\r\n", p, c));
        }
        return (0, out);
    }
    let a0 = args[0].trim();
    if let Some(eq) = a0.find('=') {
        let prog = &a0[..eq];
        let cmdline = &a0[eq + 1..];
        let key = format!("HKCR\\{}\\shell\\open\\command", prog);
        let _ = crate::reg::reg_command(&[
            "add".to_string(),
            key,
            "/ve".to_string(),
            "/d".to_string(),
            cmdline.to_string(),
            "/f".to_string(),
        ]);
        return (0, "文件类型关联成功。\r\n".to_string());
    }
    for (p, c) in defaults {
        if p.eq_ignore_ascii_case(a0) {
            return (0, format!("{}={}\r\n", p, c));
        }
    }
    (1, "文件类型未注册。\r\n".to_string())
}
