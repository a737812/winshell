//! winsh 扩展内建命令：补齐 cmd.exe 的常用命令面。
//! chcp color date time prompt path vol label tree find findstr sort more where
//! whoami xcopy robocopy attrib mklink fc comp choice start cmd doskey reg
//! tasklist taskkill help setx assoc ftype break net ...

use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_parts() -> (i64, u32, u32, u32, u32, u32) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
        + 8 * 3600;
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    (
        y,
        m,
        d,
        (sod / 3600) as u32,
        ((sod % 3600) / 60) as u32,
        (sod % 60) as u32,
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn has_flag(args: &[String], f: &str) -> bool {
    args.iter()
        .any(|a| a.len() > 1 && a.starts_with('/') && a[1..].eq_ignore_ascii_case(f))
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<u32> {
    let mut n = 0u32;
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            let p = e.path();
            let to = dst.join(e.file_name());
            if p.is_dir() {
                n += copy_tree(&p, &to)?;
            } else {
                fs::copy(&p, &to)?;
                n += 1;
            }
        }
    } else {
        if let Some(par) = dst.parent() {
            if !par.as_os_str().is_empty() {
                fs::create_dir_all(par)?;
            }
        }
        fs::copy(src, dst)?;
        n += 1;
    }
    Ok(n)
}

fn read_lines_from(files: &[String], stdin_data: Option<&str>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if files.is_empty() {
        if let Some(d) = stdin_data {
            for l in d.lines() {
                out.push((String::new(), l.trim_end_matches('\r').to_string()));
            }
        }
        return out;
    }
    for f in files {
        match fs::read(&win_path(f)) {
            Ok(b) => {
                for l in String::from_utf8_lossy(&b).lines() {
                    out.push((f.clone(), l.trim_end_matches('\r').to_string()));
                }
            }
            Err(_) => {
                out.push((f.clone(), format!("__ERR__找不到文件: {}", f)));
            }
        }
    }
    out
}

impl Interp {
    pub(crate) fn try_builtin_extra(
        &mut self,
        cmd: &str,
        args: &[String],
        stdin_data: Option<&str>,
    ) -> Option<(i32, String)> {
        if let Some(r) = crate::sysreal::try_real(cmd, args, stdin_data) {
            return Some(r);
        }
        match cmd {
            "chcp" => Some(self.x_chcp(args)),
            "color" => Some(self.x_color(args)),
            "date" => Some(self.x_date()),
            "time" => Some(self.x_time()),
            "prompt" => Some(self.x_prompt(args)),
            "path" => Some(self.x_path(args)),
            "vol" | "label" => Some((
                0,
                " 驱动器 C 中的卷是 WinShell\r\n 卷的序列号是 0D4A-2B1C\r\n".to_string(),
            )),
            "tree" => Some(self.x_tree(args)),
            "find" => Some(self.x_find(args, stdin_data)),
            "findstr" => Some(self.x_findstr(args, stdin_data)),
            "sort" => Some(self.x_sort(args, stdin_data)),
            "more" => Some(self.x_more(args, stdin_data)),
            "where" => Some(self.x_where(args)),
            "whoami" => Some((
                0,
                format!(
                    "winshell\\{}\r\n",
                    env::var("USERNAME").unwrap_or_else(|_| "administrator".to_string())
                ),
            )),
            "xcopy" | "robocopy" => Some(self.x_xcopy(args)),
            "attrib" => Some(self.x_attrib(args)),
            "mklink" => Some(self.x_mklink(args)),
            "fc" => Some(self.x_fc(args)),
            "comp" => Some(self.x_comp(args)),
            "choice" => Some(self.x_choice(args, stdin_data)),
            "start" => Some(self.x_start(args)),
            "cmd" => Some(self.x_cmd(args)),
            "break" | "compact" | "cacls" => Some((0, String::new())),
            "reg" => Some(crate::reg::reg_command(args)),
            "tasklist" => Some(self.x_tasklist(args)),
            "taskkill" => Some(self.x_taskkill(args)),
            "setx" => Some(self.x_setx(args)),
            "help" => Some(self.x_help()),
            "logo" => Some(x_logo()),
            "doskey" => Some(self.x_doskey(args)),
            "net" => Some((
                0,
                "此环境中 net 命令不可用（网络由 Android 提供）。\r\n".to_string(),
            )),
            _ => crate::syscmds::try_syscmd(cmd, args, stdin_data),
        }
    }

    fn x_chcp(&mut self, args: &[String]) -> (i32, String) {
        let cur = env::var("WINSHELL_CODEPAGE").unwrap_or_else(|_| "936".to_string());
        if args.is_empty() {
            return (0, format!("活动代码页: {}\r\n", cur));
        }
        if let Ok(_n) = args[0].parse::<u32>() {
            env::set_var("WINSHELL_CODEPAGE", &args[0]);
            return (0, format!("活动代码页: {}\r\n", args[0]));
        }
        (1, "无效代码页。\r\n".to_string())
    }

    fn x_color(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, "\u{1b}[0m".to_string());
        }
        let s = &args[0];
        let b = s.as_bytes();
        if b.len() != 2 {
            return (1, "无效的 color 参数。\r\n".to_string());
        }
        let dig = |c: u8| -> Option<u8> {
            match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                b'A'..=b'F' => Some(c - b'A' + 10),
                _ => None,
            }
        };
        let (d1, d2) = match (dig(b[0]), dig(b[1])) {
            (Some(a), Some(b)) => (a, b),
            _ => return (1, "无效的 color 参数。\r\n".to_string()),
        };
        let fg = [30, 34, 32, 36, 31, 35, 33, 37, 90, 94, 92, 96, 91, 95, 93, 97][d1 as usize % 16];
        let bg = [40, 44, 42, 46, 41, 45, 43, 47, 100, 104, 102, 106, 101, 105, 103, 107]
            [d2 as usize % 16];
        (0, format!("\u{1b}[0;{};{}m\u{1b}[2J\u{1b}[H", fg, bg))
    }

    fn x_date(&mut self) -> (i32, String) {
        let (y, m, d, ..) = now_parts();
        (0, format!("当前日期: {}/{:02}/{:02}\r\n", y, m, d))
    }

    fn x_time(&mut self) -> (i32, String) {
        let (_, _, _, h, mi, s) = now_parts();
        (0, format!("当前时间: {:02}:{:02}:{:02}\r\n", h, mi, s))
    }

    fn x_prompt(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            env::remove_var("WINSHELL_PROMPT");
            return (0, String::new());
        }
        env::set_var("WINSHELL_PROMPT", args.join(" "));
        (0, String::new())
    }

    fn x_path(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, format!("PATH={}\r\n", env::var("PATH").unwrap_or_default()));
        }
        let mut parts: Vec<String> = Vec::new();
        for a in args {
            for p in a.split(';') {
                let p = p.trim();
                if !p.is_empty() {
                    parts.push(win_path(p));
                }
            }
        }
        env::set_var("PATH", parts.join(":"));
        (0, String::new())
    }

    fn x_tree(&mut self, args: &[String]) -> (i32, String) {
        let mut target = ".".to_string();
        let mut dirs_only = false;
        for a in args {
            if a.starts_with('/') {
                if a.eq_ignore_ascii_case("/a") {
                    dirs_only = true;
                }
                continue;
            }
            target = a.clone();
        }
        let root = win_path(&target);
        let mut out = String::new();
        out.push_str("卷的序列号是 0D4A-2B1C\r\n");
        out.push_str(&format!("{}. \r\n", target));
        tree_walk(Path::new(&root), "", &mut out, dirs_only, 0);
        (0, out)
    }

    fn x_find(&mut self, args: &[String], stdin_data: Option<&str>) -> (i32, String) {
        let mut inv = false;
        let mut num = false;
        let mut ci = false;
        let mut rest: Vec<String> = Vec::new();
        for a in args {
            if a.starts_with('/') && rest.is_empty() && a.len() == 2 {
                match a.chars().nth(1).unwrap().to_ascii_lowercase() {
                    'v' => inv = true,
                    'n' => num = true,
                    'i' => ci = true,
                    _ => {}
                }
                continue;
            }
            rest.push(a.clone());
        }
        if rest.is_empty() {
            return (1, "FIND: 参数格式不正确\r\n".to_string());
        }
        let needle = rest[0].clone();
        let files: Vec<String> = rest[1..].to_vec();
        let lines = read_lines_from(&files, stdin_data);
        let nl = needle.to_lowercase();
        let mut out = String::new();
        let mut n = 0u32;
        let mut found = false;
        let show_file = !files.is_empty() && files.len() > 1;
        for (f, l) in lines {
            n += 1;
            if l.starts_with("__ERR__") {
                out.push_str(&l[7..]);
                out.push_str("\r\n");
                continue;
            }
            let hit = if ci {
                l.to_lowercase().contains(&nl)
            } else {
                l.contains(&needle)
            };
            if hit != inv {
                found = true;
                if show_file {
                    out.push_str(&format!("{}: ", f));
                }
                if num {
                    out.push_str(&format!("[{}]", n));
                }
                out.push_str(&l);
                out.push_str("\r\n");
            }
        }
        if found {
            (0, out)
        } else {
            (1, out)
        }
    }

    fn x_findstr(&mut self, args: &[String], stdin_data: Option<&str>) -> (i32, String) {
        let mut inv = false;
        let mut num = false;
        let mut ci = false;
        let mut rest: Vec<String> = Vec::new();
        for a in args {
            if a.starts_with('/') && rest.is_empty() && a.len() >= 2 {
                let fl = a[1..].to_ascii_lowercase();
                if fl.chars().all(|c| "invnsbe".contains(c)) {
                    for ch in fl.chars() {
                        match ch {
                            'i' => ci = true,
                            'n' => num = true,
                            'v' => inv = true,
                            _ => {}
                        }
                    }
                    continue;
                }
            }
            rest.push(a.clone());
        }
        if rest.is_empty() {
            return (1, "FINDSTR: 参数不正确\r\n".to_string());
        }
        let pat = rest[0].clone();
        let files: Vec<String> = rest[1..].to_vec();
        let lines = read_lines_from(&files, stdin_data);
        let pl = pat.to_lowercase();
        let mut out = String::new();
        let mut n = 0u32;
        let mut found = false;
        let show_file = !files.is_empty() && files.len() > 1;
        for (f, l) in lines {
            n += 1;
            if l.starts_with("__ERR__") {
                out.push_str(&l[7..]);
                out.push_str("\r\n");
                continue;
            }
            let hit = if ci {
                l.to_lowercase().contains(&pl)
            } else {
                l.contains(&pat)
            };
            if hit != inv {
                found = true;
                if show_file {
                    out.push_str(&format!("{}:", f));
                }
                if num {
                    out.push_str(&format!("{}:", n));
                }
                out.push_str(&l);
                out.push_str("\r\n");
            }
        }
        if found {
            (0, out)
        } else {
            (1, out)
        }
    }

    fn x_sort(&mut self, args: &[String], stdin_data: Option<&str>) -> (i32, String) {
        let mut files: Vec<String> = Vec::new();
        let mut rev = false;
        for a in args {
            if a.eq_ignore_ascii_case("/r") {
                rev = true;
            } else {
                files.push(a.clone());
            }
        }
        let mut lines: Vec<String> = read_lines_from(&files, stdin_data)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        lines.sort_by_key(|l| l.to_lowercase());
        if rev {
            lines.reverse();
        }
        let mut out = String::new();
        for l in lines {
            out.push_str(&l);
            out.push_str("\r\n");
        }
        (0, out)
    }

    fn x_more(&mut self, args: &[String], stdin_data: Option<&str>) -> (i32, String) {
        let files: Vec<String> = args
            .iter()
            .filter(|a| !a.starts_with('/'))
            .cloned()
            .collect();
        let lines = read_lines_from(&files, stdin_data);
        let mut out = String::new();
        for (f, l) in lines {
            if l.starts_with("__ERR__") {
                out.push_str(&l[7..]);
                out.push_str("\r\n");
            } else {
                let _ = f;
                out.push_str(&l);
                out.push_str("\r\n");
            }
        }
        (0, out)
    }

    fn x_where(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (1, "缺少命令名。\r\n".to_string());
        }
        let name = &args[0];
        let mut out = String::new();
        for d in env::split_paths(&env::var("PATH").unwrap_or_default()) {
            let p = d.join(name);
            if p.is_file() {
                out.push_str(&p.display().to_string());
                out.push_str("\r\n");
            }
        }
        if out.is_empty() {
            (1, format!("信息: 用提供的模式无法找到文件。 ({} )\r\n", name))
        } else {
            (0, out)
        }
    }

    fn x_xcopy(&mut self, args: &[String]) -> (i32, String) {
        let mut rest: Vec<String> = Vec::new();
        let mut quiet = false;
        for a in args {
            if a.starts_with('/') {
                if a.eq_ignore_ascii_case("/q") {
                    quiet = true;
                }
                continue;
            }
            rest.push(a.clone());
        }
        if rest.len() < 2 {
            return (1, "参数格式不正确。\r\n".to_string());
        }
        let src = win_path(&rest[0]);
        let mut dst = win_path(&rest[1]);
        let dpath = PathBuf::from(&dst);
        if dpath.is_dir() {
            if let Some(n) = Path::new(&src).file_name() {
                dst = dpath.join(n).display().to_string();
            }
        }
        match copy_tree(Path::new(&src), Path::new(&dst)) {
            Ok(n) => {
                if quiet {
                    (0, String::new())
                } else {
                    (0, format!("已复制 {:>4} 个文件。\r\n", n))
                }
            }
            Err(e) => (1, format!("复制失败: {}\r\n", e)),
        }
    }

    fn x_attrib(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        let mut out = String::new();
        if files.is_empty() {
            if let Ok(rd) = fs::read_dir(".") {
                for e in rd.flatten() {
                    let meta = e.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let attr = if is_dir { "D------" } else { "-A-----" };
                    out.push_str(&format!(
                        "{}   {:>12} {}\r\n",
                        attr,
                        size,
                        e.file_name().to_string_lossy()
                    ));
                }
            }
        } else {
            for f in files {
                let p = PathBuf::from(win_path(f));
                if p.exists() {
                    let is_dir = p.is_dir();
                    out.push_str(&format!(
                        "{}   {}\r\n",
                        if is_dir { "D------" } else { "-A-----" },
                        f
                    ));
                } else {
                    out.push_str(&format!("找不到文件 - {}\r\n", f));
                }
            }
        }
        (0, out)
    }

    fn x_mklink(&mut self, args: &[String]) -> (i32, String) {
        let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if rest.len() < 2 {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        let link = win_path(rest[0]);
        let target = rest[1].clone();
        let _ = fs::remove_file(&link);
        #[cfg(unix)]
        {
            if std::os::unix::fs::symlink(&target, &link).is_ok() {
                return (0, format!("已为 {} <<===>> {} 创建的符号链接\r\n", link, target));
            }
        }
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_file(&target, &link).is_ok() {
                return (0, format!("已为 {} <<===>> {} 创建的符号链接\r\n", link, target));
            }
        }
        (1, "创建符号链接失败。\r\n".to_string())
    }

    fn x_fc(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if files.len() < 2 {
            return (1, "FC: 参数不足\r\n".to_string());
        }
        let a = read_lines_from(&[files[0].clone()], None);
        let b = read_lines_from(&[files[1].clone()], None);
        let mut out = String::new();
        out.push_str(&format!("正在比较文件 {} 和 {}\r\n", files[0], files[1]));
        let n = a.len().max(b.len());
        let mut diff = false;
        for i in 0..n {
            let la = a.get(i).map(|x| x.1.clone()).unwrap_or_default();
            let lb = b.get(i).map(|x| x.1.clone()).unwrap_or_default();
            if la != lb {
                diff = true;
                out.push_str(&format!("***** {} 第 {} 行\r\n{}\r\n***** {} 第 {} 行\r\n{}\r\n", files[0], i + 1, la, files[1], i + 1, lb));
            }
        }
        if diff {
            (1, out)
        } else {
            out.push_str("FC: 找不到差异\r\n");
            (0, out)
        }
    }

    fn x_comp(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if files.len() < 2 {
            return (1, "COMP: 参数不足\r\n".to_string());
        }
        let a = fs::read(win_path(files[0]));
        let b = fs::read(win_path(files[1]));
        match (a, b) {
            (Ok(x), Ok(y)) => {
                if x == y {
                    (0, "文件比较无误\r\n".to_string())
                } else {
                    let mut i = 0;
                    while i < x.len().min(y.len()) && x[i] == y[i] {
                        i += 1;
                    }
                    (
                        1,
                        format!(
                            "比较 {} 和 {}\r\n比较错误: 在偏移 0x{:X} 处不匹配\r\n",
                            files[0], files[1], i
                        ),
                    )
                }
            }
            _ => (1, "找不到文件。\r\n".to_string()),
        }
    }

    fn x_choice(&mut self, args: &[String], stdin_data: Option<&str>) -> (i32, String) {
        let mut choices = "YN".to_string();
        let mut i = 0;
        while i < args.len() {
            if args[i].eq_ignore_ascii_case("/c") && i + 1 < args.len() {
                choices = args[i + 1].clone();
                i += 2;
                continue;
            }
            i += 1;
        }
        let pick = stdin_data
            .and_then(|s| s.chars().find(|c| !c.is_whitespace()))
            .unwrap_or_else(|| choices.chars().next().unwrap_or('Y'));
        let idx = choices
            .char_indices()
            .position(|(_, c)| c.eq_ignore_ascii_case(&pick))
            .map(|p| p + 1)
            .unwrap_or(1);
        (idx as i32, format!("[{}]? {}\r\n", choices, pick))
    }

    fn x_start(&mut self, args: &[String]) -> (i32, String) {
        let mut rest: Vec<String> = Vec::new();
        for a in args {
            if a.starts_with('/') && rest.is_empty() && a.len() == 1 {
                continue;
            }
            if a.starts_with('/') && rest.is_empty() {
                continue;
            }
            rest.push(a.clone());
        }
        if rest.is_empty() {
            return (0, String::new());
        }
        if let Some(r) = crate::sysreal::run_file(&rest[0], &rest[1..]) {
            return r;
        }
        let mut c = Command::new(&rest[0]);
        c.args(&rest[1..]);
        c.stdin(Stdio::null());
        c.stdout(Stdio::null());
        c.stderr(Stdio::null());
        match c.spawn() {
            Ok(_) => (0, String::new()),
            Err(e) => (1, format!("系统找不到指定的文件: {} ({})\r\n", rest[0], e)),
        }
    }

    fn x_cmd(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, String::new());
        }
        let sw = args[0].to_ascii_lowercase();
        if sw == "/c" || sw == "/k" {
            if args.len() < 2 {
                return (0, String::new());
            }
            let rest = join_tokens(&args[1..]);
            return self.run_line(&rest);
        }
        (0, String::new())
    }

    fn x_tasklist(&mut self, _args: &[String]) -> (i32, String) {
        let mut out = String::new();
        out.push_str("映像名称                       PID\r\n");
        out.push_str("========================= ========\r\n");
        if let Ok(rd) = fs::read_dir("/proc") {
            let mut rows: Vec<(u32, String)> = Vec::new();
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if let Ok(pid) = name.parse::<u32>() {
                    let comm = fs::read_to_string(format!("/proc/{}/comm", pid))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|_| "?".to_string());
                    rows.push((pid, comm));
                }
            }
            rows.sort();
            for (pid, comm) in rows {
                out.push_str(&format!("{:<30}{}\r\n", comm, pid));
            }
        }
        (0, out)
    }

    fn x_taskkill(&mut self, args: &[String]) -> (i32, String) {
        let mut pid: Option<String> = None;
        let mut i = 0;
        while i < args.len() {
            if args[i].eq_ignore_ascii_case("/pid") && i + 1 < args.len() {
                pid = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
            i += 1;
        }
        let pid = match pid {
            Some(p) => p,
            None => return (1, "错误: 参数不正确。\r\n".to_string()),
        };
        let st = Command::new("/system/bin/kill")
            .args(["-9", &pid])
            .status();
        match st {
            Ok(_) => (0, format!("成功: 已终止 PID {} 的进程。\r\n", pid)),
            Err(_) => (1, "错误: 无法终止进程。\r\n".to_string()),
        }
    }

    fn x_setx(&mut self, args: &[String]) -> (i32, String) {
        let mut rest: Vec<String> = Vec::new();
        for a in args {
            if a.starts_with('/') {
                continue;
            }
            rest.push(a.clone());
        }
        if rest.len() < 2 {
            return (1, "SETX: 参数不正确。\r\n".to_string());
        }
        if rest.len() == 1 {
            if let Some(eq) = rest[0].find('=') {
                env::set_var(&rest[0][..eq], &rest[0][eq + 1..]);
                return (0, "成功: 指定的值已保存。\r\n".to_string());
            }
            return (1, "SETX: 参数不正确。\r\n".to_string());
        }
        env::set_var(&rest[0], &rest[1]);
        (0, "成功: 指定的值已保存。\r\n".to_string())
    }

    fn x_doskey(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, String::new());
        }
        let raw = args.join(" ");
        if raw.eq_ignore_ascii_case("/macros") || raw.eq_ignore_ascii_case("/m") {
            let mut out = String::new();
            for (k, v) in self.macros.iter() {
                out.push_str(&format!("{}={}\r\n", k, v));
            }
            return (0, out);
        }
        if raw.eq_ignore_ascii_case("/history") {
            return (0, String::new());
        }
        let eqs = raw.find('=');
        if let Some(eq) = eqs {
            let k = raw[..eq].trim().to_ascii_lowercase();
            let v = raw[eq + 1..].trim().to_string();
            if v.is_empty() {
                self.macros.remove(&k);
            } else {
                self.macros.insert(k, v);
            }
            return (0, String::new());
        }
        (0, String::new())
    }

    fn x_help(&mut self) -> (i32, String) {
        let internal = "ASSOC ATTRIB BREAK CALL CD/CHDIR CHCP CLS CMD COLOR COMP COPY DATE DEL/ERASE DIR\r\n\
             DOSKEY ECHO ENDLOCAL EXIT FC FIND FINDSTR FOR FTYPE GOTO HELP IF LABEL MD/MKDIR\r\n\
             MKLINK MORE MOVE PATH PAUSE POPD PROMPT PUSHD RD/RMDIR REG REM REN/RENAME\r\n\
             ROBOCOPY SET SETLOCAL SETX SHIFT SORT START TASKKILL TASKLIST TIME TITLE TREE TYPE\r\n\
             VER VERIFY VOL WHERE WHOAMI XCOPY";
        let system = "ARP ASSOC ATTRIB BCDEDIT BITSADMIN CACLS CERTUTIL CHCP CHKDSK CIPHER CLIP\r\n\
             CMD COMP COMPACT CONVERT DEFRAG DISKCOMP DISKCOPY DISKPART DOSKEY DRIVERQUERY EXPAND\r\n\
             FC FIND FINDSTR FLTMC FORFILES FSUTIL FTP GETMAC GPRESULT GPUPDATE HOSTNAME ICACLS\r\n\
             IPCONFIG KLIST LOGOFF MODE MORE MOUNTVOL MSG NBTSTAT NET NETSH NETSTAT NLTest NSLOOKUP\r\n\
             OPENFILES PATH PING POWERCFG PRINT QPROCESS QUERY QUSER QWINSTA RECOVER REG REGEDIT\r\n\
             REGSVR32 RELOG REPLACE ROUTE RUNAS SCHTASKS SC SFC SHUTDOWN SORT SUBST SYSTEMINFO\r\n\
             TASKKILL TASKLIST TASKMGR TIMEOUT TRACERT TREE TZUTIL VERIFY VOL WbemTest WHERE WHOAMI\r\n\
             WINVER WMIC XCOPY\r\n\r\nWinShell 扩展命令：\r\n             NET GPU VKPROBE DESKTOP ZOOM PERM SHIZUKU COMPONENT WIZARD LOGO\r\n             PEINFO DUMPBIN WINKRNL WINE WINEBOOT WINECFG WINESERVER WINEPATH WINRUN";
        (
            0,
            format!(
                "WinShell winsh —— 兼容 Windows cmd 的命令解释器\r\n\r\n内建命令：\r\n{}\r\n\r\n系统命令（System32 兼容）：\r\n{}\r\n\r\n输入 HELP <命令> 或在命令后加 /? 查看用法。\r\n",
                internal, system
            ),
        )
    }
}

fn tree_walk(dir: &Path, prefix: &str, out: &mut String, dirs_only: bool, depth: u32) {
    if depth > 8 {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let total = entries.len();
    for (i, e) in entries.iter().enumerate() {
        let last = i + 1 == total;
        let name = e.file_name().to_string_lossy().to_string();
        let is_dir = e.path().is_dir();
        if dirs_only && !is_dir {
            continue;
        }
        out.push_str(prefix);
        out.push_str(if last { "└── " } else { "├── " });
        out.push_str(&name);
        out.push_str("\r\n");
        if is_dir {
            let next = format!("{}{}", prefix, if last { "    " } else { "│   " });
            tree_walk(&e.path(), &next, out, dirs_only, depth + 1);
        }
    }
}

impl Interp {
    pub(crate) fn x_dir(&mut self, args: &[String]) -> (i32, String) {
        let mut bare = false;
        let mut recursive = false;
        let mut target: Option<String> = None;
        for a in args {
            if a.starts_with('/') {
                let fl = a[1..].to_ascii_lowercase();
                if fl.contains('b') {
                    bare = true;
                }
                if fl.contains('s') {
                    recursive = true;
                }
                continue;
            }
            target = Some(a.clone());
        }
        let path = win_path(target.as_deref().unwrap_or("."));
        let mut out = String::new();
        if !bare {
            let mut shown = target.clone().unwrap_or_else(prompt_cwd);
            if shown.starts_with('.') || !shown.contains(':') {
                let cwd = prompt_cwd();
                if shown.starts_with('.') || shown.starts_with('\\') {
                    shown = cwd;
                } else {
                    shown = format!("{}{}{}", cwd.trim_end_matches('\\'), if cwd.ends_with('\\') { "" } else { "\\" }, shown);
                }
            }
            let drive = if shown.len() >= 2 && shown.as_bytes()[1] == b':' {
                shown.chars().next().unwrap_or('C').to_ascii_uppercase()
            } else {
                'C'
            };
            out.push_str(&format!(
                " 驱动器 {} 中的卷是 WinShell\r\n 卷的序列号是 0D4A-2B1C\r\n\r\n 目录: {}\r\n\r\n",
                drive, shown
            ));
        }
        dir_list(Path::new(&path), bare, recursive, &mut out, 0);
        if !bare {
            out.push_str("\r\n");
        }
        (0, out)
    }
}

fn dir_list(dir: &Path, bare: bool, recursive: bool, out: &mut String, depth: u32) {
    if depth > 10 {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => {
            if !bare {
                out.push_str(&format!("找不到路径: {}\r\n", dir.display()));
            }
            return;
        }
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let mut files = 0u32;
    let mut dirs = 0u32;
    if bare && recursive {
        out.push_str(&format!(" 目录: {}\r\n", dir.display()));
    }
    for e in &entries {
        let name = e.file_name().to_string_lossy().to_string();
        let is_dir = e.path().is_dir();
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        if bare {
            out.push_str(&name);
            out.push_str("\r\n");
        } else if is_dir {
            dirs += 1;
            out.push_str(&format!("2026/01/01  00:00    <DIR>          {}\r\n", name));
        } else {
            files += 1;
            out.push_str(&format!("2026/01/01  00:00 {:>14} {}\r\n", size, name));
        }
        if is_dir && recursive {
            dir_list(&e.path(), bare, recursive, out, depth + 1);
        }
    }
    if !bare {
        out.push_str(&format!("{:>14} 个文件\r\n", files));
        out.push_str(&format!("{:>14} 个目录\r\n", dirs));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_doskey_macro() {
        let mut it = Interp::new();
        let (_, _) = it.run_line("doskey hi=echo hello");
        let (c, o) = it.run_line("hi");
        assert_eq!(c, 0);
        assert!(o.contains("hello"), "{}", o);
        let (_, o2) = it.run_line("doskey /macros");
        assert!(o2.contains("hi=echo hello"), "{}", o2);
        let (_, _) = it.run_line("doskey hi=");
        let (_, o3) = it.run_line("doskey /macros");
        assert!(!o3.contains("hi="), "{}", o3);
    }

    #[test]
    fn t_if_else_block() {
        let mut it = Interp::new();
        let (_, o) = it.run_line("if 1==1 (echo a & echo b) else (echo c)");
        assert!(o.contains("a") && o.contains("b") && !o.contains("c"), "{}", o);
        let (_, o2) = it.run_line("if 1==2 (echo a) else (echo c)");
        assert!(o2.contains("c") && !o2.contains("a"), "{}", o2);
    }

    #[test]
    fn t_multiline_block() {
        let lines: Vec<String> = vec![
            "if exist nope_dir_xyz (".to_string(),
            "echo yes".to_string(),
            ") else (".to_string(),
            "echo no".to_string(),
            ")".to_string(),
        ];
        let j = join_paren_blocks(&lines);
        assert_eq!(j.len(), 1, "{:?}", j);
        let mut it = Interp::new();
        let (_, o) = it.run_line(&j[0]);
        assert!(o.contains("no"), "{}", o);
    }

    #[test]
    fn t_for_f_tokens_delims() {
        let mut it = Interp::new();
        let (_, o) = it.run_line("for /f \"tokens=2 delims=,\" %i in ('echo a,b,c') do echo %i");
        assert_eq!(o.trim(), "b", "{}", o);
    }

    #[test]
    fn t_set_p() {
        let mut it = Interp::new();
        let (c, _) = it.run_line("set /p WINSH_SP=请输入: ");
        assert_eq!(c, 0);
    }
}

/// 彩色 LOGO（ANSI 24 位真彩渐变），由 `logo` 命令主动输出
fn x_logo() -> (i32, String) {
    // 克制版 LOGO：单一青绿色边框 + 白色字标，不再使用彩虹渐变色
    let teal = "\u{1b}[38;2;64;224;200m";
    let white = "\u{1b}[38;2;230;241;247m";
    let dim = "\u{1b}[38;2;143;169;188m";
    let reset = "\u{1b}[0m";
    let mut s = String::from("\r\n");
    s.push_str(&format!("{teal}  +---------------------------------------------+{reset}\r\n"));
    s.push_str(&format!("{teal}  |{reset}  {white}__        __ _       ____  _          _ _{reset}  {teal}|{reset}\r\n"));
    s.push_str(&format!("{teal}  |{reset}  {white}\\ \\      / /(_)_ __ / ___|| |__   ___| | |{reset} {teal}|{reset}\r\n"));
    s.push_str(&format!("{teal}  |{reset}  {white} \\ \\ /\\ / / | | '_ \\\\___ \\| '_ \\ / _ \\ | |{reset} {teal}|{reset}\r\n"));
    s.push_str(&format!("{teal}  |{reset}  {white}  \\ V  V /  | | | | |___) | | | |  __/ | |{reset} {teal}|{reset}\r\n"));
    s.push_str(&format!("{teal}  |{reset}  {white}   \\_/\\_/   |_|_| |_|____/|_| |_|\\___|_|_|{reset} {teal}|{reset}\r\n"));
    s.push_str(&format!("{teal}  +---------------------------------------------+{reset}\r\n"));
    s.push_str(&format!("{dim}          Windows on Android  ·  v{}  ·  io.win{reset}\r\n\r\n", VERSION));
    (0, s)
}
