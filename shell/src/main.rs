//! winsh —— WinShell 自研的 cmd 兼容 shell
//!
//! 不依赖微软 cmd.exe。支持：
//!  - 词法：引号 / ^ 转义 / 重定向 token 识别
//!  - 连接符：& && || | （管道：前段输出作为后段 stdin）
//!  - 重定向：> >> < 2> 2>&1（nul 特殊处理）
//!  - 变量：%VAR% %1..%9 %* %~dp0 等修饰符、!VAR! 延迟展开（setlocal enabledelayedexpansion）
//!  - 内建：echo(on/off) cls ver exit[/b] set[/a] cd dir type md rd del copy ren move
//!          setlocal/endlocal pushd/popd shift goto call title pause rem
//!  - 控制：if (exist/defined/errorlevel/==/equ/neq/lss/leq/gtr/geq/not//i)
//!          for (默认 /l /f /r /d)、goto :label、call :sub、exit /b
//!  - 批处理：.bat/.cmd、@ 静音、rem 与 :: 注释、%0..%9

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod extra;
mod pe;
mod reg;
mod syscmds;
mod sysreal;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sep {
    None,
    Seq,
    And,
    Or,
    Pipe,
}

struct Redir {
    out: Option<(String, bool)>,
    input: Option<String>,
}

struct Interp {
    errorlevel: i32,
    args: Vec<String>,
    delayed: bool,
    echo_on: bool,
    env_stack: Vec<HashMap<String, String>>,
    labels: HashMap<String, usize>,
    lines: Vec<String>,
    in_batch: bool,
    dir_stack: Vec<PathBuf>,
    pending_goto: Option<String>,
    exit_batch: Option<i32>,
    quit: Option<i32>,
    macros: HashMap<String, String>,
    macro_depth: u8,
}

impl Interp {
    fn new() -> Self {
        Interp {
            errorlevel: 0,
            args: Vec::new(),
            delayed: false,
            echo_on: false,
            env_stack: Vec::new(),
            labels: HashMap::new(),
            lines: Vec::new(),
            in_batch: false,
            dir_stack: Vec::new(),
            pending_goto: None,
            exit_batch: None,
            quit: None,
            macros: HashMap::new(),
            macro_depth: 0,
        }
    }

    // ---------- 变量展开 ----------

    fn expand(&self, s: &str) -> String {
        let chars: Vec<char> = s.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '%' {
                if i + 1 < chars.len() && chars[i + 1] == '%' {
                    out.push('%');
                    i += 2;
                    continue;
                }
                if i + 1 < chars.len() {
                    let n = chars[i + 1];
                    if n.is_ascii_digit() {
                        out.push_str(&self.expand_var(&n.to_string()).unwrap_or_default());
                        i += 2;
                        continue;
                    }
                    if n == '*' {
                        out.push_str(&self.expand_var("*").unwrap_or_default());
                        i += 2;
                        continue;
                    }
                    if n == '~' {
                        let mut j = i + 2;
                        while j < chars.len() && chars[j].is_ascii_alphabetic() {
                            j += 1;
                        }
                        if j < chars.len() && chars[j].is_ascii_digit() {
                            j += 1;
                        }
                        let spec: String = chars[i + 2..j].iter().collect();
                        out.push_str(&self.expand_modifier(&spec));
                        i = j;
                        continue;
                    }
                }
                if let Some(j) = (i + 1..chars.len()).find(|&k| chars[k] == '%') {
                    let name: String = chars[i + 1..j].iter().collect();
                    if name.is_empty() {
                        out.push('%');
                        i += 1;
                        continue;
                    }
                    match self.expand_var(&name) {
                        Some(v) => out.push_str(&v),
                        None => {
                            out.push('%');
                            out.push_str(&name);
                            out.push('%');
                        }
                    }
                    i = j + 1;
                    continue;
                }
            } else if c == '!' && self.delayed {
                if let Some(j) = (i + 1..chars.len()).find(|&k| chars[k] == '!') {
                    let name: String = chars[i + 1..j].iter().collect();
                    if !name.is_empty() {
                        if let Some(v) = self.expand_var(&name) {
                            out.push_str(&v);
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
            out.push(c);
            i += 1;
        }
        out
    }

    fn expand_var(&self, name: &str) -> Option<String> {
        if name.len() == 1 {
            let c = name.chars().next().unwrap();
            if c.is_ascii_digit() {
                let n = c as usize - '0' as usize;
                return Some(self.args.get(n).cloned().unwrap_or_default());
            }
            if c == '*' {
                return Some(self.args.iter().skip(1).cloned().collect::<Vec<_>>().join(" "));
            }
        }
        if let Some(spec) = name.strip_prefix('~') {
            return Some(self.expand_modifier(spec));
        }
        if name.eq_ignore_ascii_case("errorlevel") {
            return Some(self.errorlevel.to_string());
        }
        env::var(name).ok()
    }

    fn expand_modifier(&self, spec: &str) -> String {
        let last = match spec.chars().last() {
            Some(c) if c.is_ascii_digit() => c,
            _ => return String::new(),
        };
        let idx = last as usize - '0' as usize;
        let raw = match self.args.get(idx) {
            Some(v) => v.clone(),
            None => return String::new(),
        };
        let p = PathBuf::from(&raw);
        let full = fs::canonicalize(&p).unwrap_or(p);
        let mut out = String::new();
        for m in spec[..spec.len() - last.len_utf8()].chars() {
            match m.to_ascii_lowercase() {
                'f' => {
                    out = full.display().to_string();
                }
                'p' => {
                    if let Some(parent) = full.parent() {
                        out.push_str(&parent.display().to_string());
                        if !out.ends_with('/') {
                            out.push('/');
                        }
                    }
                }
                'n' => {
                    if let Some(stem) = full.file_stem() {
                        out.push_str(&stem.to_string_lossy());
                    }
                }
                'x' => {
                    if let Some(ext) = full.extension() {
                        out.push('.');
                        out.push_str(&ext.to_string_lossy());
                    }
                }
                _ => {}
            }
        }
        out
    }

    // ---------- 行执行 ----------

    fn run_line(&mut self, line: &str) -> (i32, String) {
        let mut l = line.trim();
        if l.is_empty() || l.starts_with("::") {
            return (self.errorlevel, String::new());
        }
        if let Some(rest) = l.strip_prefix('@') {
            l = rest.trim_start();
        }
        let low = l.to_ascii_lowercase();
        if low == "rem" || low.starts_with("rem ") {
            return (self.errorlevel, String::new());
        }

        let tl = l.trim();
        if tl.starts_with('(') {
            let exp = self.expand(tl);
            let toks = tokenize(&exp);
            let (inner, after) = take_paren_block(&toks, 0);
            let cmd = join_tokens(&inner);
            let (code, out) = self.run_line(&cmd);
            if after < toks.len() {
                let rest = join_tokens(&toks[after..]);
                let (c2, o2) = self.run_line(&rest);
                return (c2, format!("{}{}", out, o2));
            }
            return (code, out);
        }
        let segs = split_commands(l);
        let mut out = String::new();
        let mut last = self.errorlevel;
        let mut i = 0;
        while i < segs.len() {
            if i > 0 {
                let prev = segs[i - 1].1;
                if prev == Sep::And && last != 0 {
                    i += 1;
                    continue;
                }
                if prev == Sep::Or && last == 0 {
                    i += 1;
                    continue;
                }
            }
            let mut group: Vec<String> = vec![segs[i].0.clone()];
            let mut j = i;
            while j < segs.len() && segs[j].1 == Sep::Pipe && j + 1 < segs.len() {
                group.push(segs[j + 1].0.clone());
                j += 1;
            }
            let (code, o) = self.exec_pipeline(&group);
            out.push_str(&o);
            last = code;
            self.errorlevel = code;
            if self.quit.is_some() {
                break;
            }
            i = j + 1;
        }
        (last, out)
    }

    fn exec_pipeline(&mut self, segs: &[String]) -> (i32, String) {
        let mut stdin_data: Option<String> = None;
        let mut code = 0;
        let mut out = String::new();
        for (k, seg) in segs.iter().enumerate() {
            let is_last = k + 1 == segs.len();
            let (c, o) = self.exec_segment(seg, stdin_data.take());
            code = c;
            if is_last {
                out = o;
            } else {
                stdin_data = Some(o);
            }
            if self.quit.is_some() {
                break;
            }
        }
        (code, out)
    }

    fn exec_segment(&mut self, seg: &str, stdin_data: Option<String>) -> (i32, String) {
        let expanded = self.expand(seg);
        let mut tokens = tokenize(&expanded);
        if let Some(first) = tokens.first() {
            let key = first.to_ascii_lowercase();
            if self.macro_depth < 4 {
                if let Some(m) = self.macros.get(&key).cloned() {
                    let line = if tokens.len() > 1 {
                        format!("{} {}", m, join_tokens(&tokens[1..]))
                    } else {
                        m
                    };
                    self.macro_depth += 1;
                    let r = self.exec_segment(&line, stdin_data);
                    self.macro_depth -= 1;
                    return r;
                }
            }
        }
        if tokens.is_empty() {
            return (self.errorlevel, String::new());
        }
        let head = tokens[0].to_ascii_lowercase();
        if head == "if" {
            return self.cmd_if(&tokens, stdin_data);
        }
        if head == "for" {
            return self.cmd_for(&tokens, stdin_data);
        }
        if head == "rem" {
            return (self.errorlevel, String::new());
        }

        let redir = parse_redir(&mut tokens);
        if tokens.is_empty() {
            return (self.errorlevel, String::new());
        }
        let stdin_data = match redir.input {
            Some(p) => fs::read_to_string(&p).ok(),
            None => stdin_data,
        };

        let cmd = tokens[0].to_ascii_lowercase();
        let (code, out) = match self.try_builtin(&cmd, &tokens[1..], stdin_data.as_deref()) {
            Some(r) => r,
            None => self.run_external(&tokens[0], &tokens[1..], stdin_data.as_deref()),
        };
        self.errorlevel = code;

        if let Some((path, append)) = redir.out {
            if path.eq_ignore_ascii_case("nul") {
                return (code, String::new());
            }
            let res = if append {
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .and_then(|mut f| f.write_all(out.as_bytes()))
            } else {
                fs::write(&path, out.as_bytes())
            };
            match res {
                Ok(_) => (code, String::new()),
                Err(e) => (1, format!("无法写入 {}: {}\r\n", path, e)),
            }
        } else {
            (code, out)
        }
    }

    // ---------- 内建 ----------

    fn try_builtin(
        &mut self,
        cmd: &str,
        args: &[String],
        stdin_data: Option<&str>,
    ) -> Option<(i32, String)> {
        match cmd {
            "echo" => Some(self.b_echo(args)),
            "echo." => Some((0, "\r\n".to_string())),
            "ver" => Some((0, format!("WinShell [Version {}]\r\n", VERSION))),
            "cls" => Some((0, "\u{1b}[2J\u{1b}[H".to_string())),
            "exit" => Some(self.b_exit(args)),
            "set" => Some(self.b_set(args)),
            "cd" | "chdir" => Some(self.b_cd(args)),
            "dir" => Some(self.x_dir(args)),
            "type" => Some(self.b_type(args)),
            "md" | "mkdir" => Some(self.b_mkdir(args)),
            "rd" | "rmdir" => Some(self.b_rmdir(args)),
            "del" | "erase" => Some(self.b_del(args)),
            "copy" => Some(self.b_copy(args)),
            "ren" | "rename" => Some(self.b_ren(args)),
            "move" => Some(self.b_move(args)),
            "setlocal" => Some(self.b_setlocal(args)),
            "endlocal" => Some(self.b_endlocal()),
            "pushd" => Some(self.b_pushd(args)),
            "popd" => Some(self.b_popd()),
            "shift" => Some(self.b_shift()),
            "goto" => {
                if let Some(l) = args.first() {
                    self.pending_goto = Some(l.trim_start_matches(':').to_string());
                    Some((0, String::new()))
                } else {
                    Some((1, "goto 需要标签名\r\n".to_string()))
                }
            }
            "call" => Some(self.b_call(args)),
            "title" => {
                // 真正的 title 命令：用 OSC 2 设置终端标题栏
                let t = if args.is_empty() { "WinShell".to_string() } else { args.join(" ") };
                Some((0, format!("\u{1b}]2;{}\u{7}", t)))
            }
            "pause" => Some((0, "请按任意键继续. . .\r\n".to_string())),
            _ => {
                if let Some(r) = self.try_drive_switch(cmd) {
                    return Some(r);
                }
                self.try_builtin_extra(cmd, args, stdin_data)
            }
        }
    }

    /// cmd 语义：`D:` 或 `D:\path` 直接切换当前驱动器和目录
    fn try_drive_switch(&mut self, cmd: &str) -> Option<(i32, String)> {
        let b = cmd.as_bytes();
        if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
            return None;
        }
        let drive = (b[0] as char).to_ascii_uppercase();
        let rest = &cmd[2..];
        if rest.starts_with('-') {
            return None;
        }
        let full = format!("{}:{}", drive, rest);
        let mapped = win_path(&full);
        match env::set_current_dir(&mapped) {
            Ok(_) => Some((0, String::new())),
            Err(_) => Some((1, "系统找不到指定的路径。\r\n".to_string())),
        }
    }

    fn b_echo(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, "\r\n".to_string());
        }
        let f = args[0].to_ascii_lowercase();
        if f == "on" && args.len() == 1 {
            self.echo_on = true;
            return (0, String::new());
        }
        if f == "off" && args.len() == 1 {
            self.echo_on = false;
            return (0, String::new());
        }
        (0, format!("{}\r\n", args.join(" ")))
    }

    fn b_exit(&mut self, args: &[String]) -> (i32, String) {
        let mut code = self.errorlevel;
        let mut back = false;
        for a in args {
            if a.eq_ignore_ascii_case("/b") {
                back = true;
            } else if let Ok(n) = a.parse::<i32>() {
                code = n;
            }
        }
        if back {
            self.exit_batch = Some(code);
        } else {
            self.quit = Some(code);
        }
        (code, String::new())
    }

    fn b_set(&mut self, args: &[String]) -> (i32, String) {
        if !args.is_empty() && args[0].eq_ignore_ascii_case("/p") {
            let spec = args[1..].join(" ");
            let (name, prompt) = match spec.find('=') {
                Some(eq) => (spec[..eq].trim().to_string(), spec[eq + 1..].to_string()),
                None => (spec.trim().to_string(), String::new()),
            };
            if name.is_empty() {
                return (1, "缺少变量名。\r\n".to_string());
            }
            let got = prompt_line(&prompt);
            let v = got.unwrap_or_default();
            if v.is_empty() {
                env::remove_var(&name);
            } else {
                env::set_var(&name, v);
            }
            return (0, String::new());
        }
        if args.is_empty() {
            let mut vars: Vec<(String, String)> = env::vars().collect();
            vars.sort();
            let mut out = String::new();
            for (k, v) in vars {
                out.push_str(&format!("{}={}\r\n", k, v));
            }
            return (0, out);
        }
        if args[0].eq_ignore_ascii_case("/a") {
            let expr = args[1..].join(" ");
            if let Some(eq) = expr.find('=') {
                let name = expr[..eq].trim().to_string();
                let rhs = &expr[eq + 1..];
                return match eval_arith(rhs) {
                    Ok(v) => {
                        env::set_var(&name, v.to_string());
                        self.errorlevel = 0;
                        (0, String::new())
                    }
                    Err(e) => (1, format!("无效数字: {}\r\n", e)),
                };
            }
            return (1, "无效语法\r\n".to_string());
        }
        let joined = args.join(" ");
        if let Some(eq) = joined.find('=') {
            let k = joined[..eq].trim().to_string();
            let v = joined[eq + 1..].to_string();
            if k.is_empty() {
                return (0, String::new());
            }
            if v.is_empty() {
                env::remove_var(&k);
            } else {
                env::set_var(&k, v);
            }
            return (0, String::new());
        }
        match env::var(&joined) {
            Ok(v) => (0, format!("{}={}\r\n", joined, v)),
            Err(_) => (1, format!("环境变量 {} 没有定义\r\n", joined)),
        }
    }

    fn b_cd(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, format!("{}\r\n", prompt_cwd()));
        }
        let mut target: Option<&String> = None;
        for a in args {
            if a.starts_with('/') && (a.eq_ignore_ascii_case("/d") || a.eq_ignore_ascii_case("/D")) {
                continue;
            }
            target = Some(a);
        }
        let t = match target {
            Some(v) => v,
            None => return (0, format!("{}\r\n", prompt_cwd())),
        };
        let mapped = win_path(t);
        match env::set_current_dir(&mapped) {
            Ok(_) => (0, String::new()),
            Err(_) => (1, format!("系统找不到指定的路径: {}\r\n", t)),
        }
    }

    fn b_dir(&mut self, args: &[String]) -> (i32, String) {
        let mut target: Option<&String> = None;
        for a in args {
            if a.starts_with('/') {
                continue;
            }
            target = Some(a);
        }
        let path = win_path(target.map(|s| s.as_str()).unwrap_or("."));
        let mut out = String::new();
        out.push_str(" 驱动器 C 中的卷是 WinShell\r\n");
        out.push_str(&format!(" 目录: {}\r\n\r\n", prompt_cwd()));
        match fs::read_dir(&path) {
            Ok(rd) => {
                let mut entries: Vec<_> = rd.flatten().collect();
                entries.sort_by_key(|e| e.file_name());
                let mut files = 0u32;
                let mut dirs = 0u32;
                for e in &entries {
                    let name = e.file_name().to_string_lossy().to_string();
                    let meta = e.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    if is_dir {
                        dirs += 1;
                        out.push_str(&format!("2026/01/01  00:00    <DIR>          {}\r\n", name));
                    } else {
                        files += 1;
                        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                        out.push_str(&format!(
                            "2026/01/01  00:00 {:>14} {}\r\n",
                            size, name
                        ));
                    }
                }
                out.push_str(&format!("{:>14} 个文件\r\n", files));
                out.push_str(&format!("{:>14} 个目录\r\n", dirs));
                (0, out)
            }
            Err(_) => (1, format!("找不到路径: {}\r\n", path)),
        }
    }

    fn b_type(&mut self, args: &[String]) -> (i32, String) {
        let mut out = String::new();
        let mut code = 0;
        if args.is_empty() {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        for f in args {
            let fpath = win_path(f);
            match fs::read(&fpath) {
                Ok(b) => out.push_str(&String::from_utf8_lossy(&b)),
                Err(_) => {
                    code = 1;
                    out.push_str(&format!("找不到文件: {}\r\n", f));
                }
            }
        }
        (code, out)
    }

    fn b_mkdir(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        let mut code = 0;
        let mut out = String::new();
        for a in args {
            if let Err(e) = fs::create_dir_all(a) {
                code = 1;
                out.push_str(&format!("无法创建目录 {}: {}\r\n", a, e));
            }
        }
        (code, out)
    }

    fn b_rmdir(&mut self, args: &[String]) -> (i32, String) {
        let mut code = 0;
        let mut out = String::new();
        for a in args {
            if a.starts_with('/') {
                continue;
            }
            if let Err(e) = fs::remove_dir_all(a) {
                code = 1;
                out.push_str(&format!("无法删除目录 {}: {}\r\n", a, e));
            }
        }
        (code, out)
    }

    fn b_del(&mut self, args: &[String]) -> (i32, String) {
        let mut code = 0;
        let mut out = String::new();
        for a in args {
            if a.starts_with('/') {
                continue;
            }
            if a.contains('*') || a.contains('?') {
                if let Some(parent) = Path::new(a).parent() {
                    let pat = Path::new(a)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    let dir = if parent.as_os_str().is_empty() {
                        PathBuf::from(".")
                    } else {
                        parent.to_path_buf()
                    };
                    if let Ok(rd) = fs::read_dir(&dir) {
                        for e in rd.flatten() {
                            let n = e.file_name().to_string_lossy().to_string();
                            if wildcard(pat, &n) {
                                if fs::remove_file(e.path()).is_err() {
                                    code = 1;
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if let Err(e) = fs::remove_file(a) {
                code = 1;
                out.push_str(&format!("找不到 {}: {}\r\n", a, e));
            }
        }
        (code, out)
    }

    fn b_copy(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if files.len() < 2 {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        let src = files[0];
        let mut dst = PathBuf::from(files[1]);
        if dst.is_dir() {
            if let Some(name) = Path::new(src).file_name() {
                dst = dst.join(name);
            }
        }
        match fs::copy(src, &dst) {
            Ok(_) => (0, "        已复制         1 个文件。\r\n".to_string()),
            Err(e) => (1, format!("复制失败: {}\r\n", e)),
        }
    }

    fn b_ren(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if files.len() < 2 {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        match fs::rename(files[0], files[1]) {
            Ok(_) => (0, String::new()),
            Err(e) => (1, format!("重命名失败: {}\r\n", e)),
        }
    }

    fn b_move(&mut self, args: &[String]) -> (i32, String) {
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('/')).collect();
        if files.len() < 2 {
            return (1, "命令语法不正确。\r\n".to_string());
        }
        match fs::rename(files[0], files[1]) {
            Ok(_) => (0, String::new()),
            Err(e) => (1, format!("移动失败: {}\r\n", e)),
        }
    }

    fn b_setlocal(&mut self, args: &[String]) -> (i32, String) {
        let snap: HashMap<String, String> = env::vars().collect();
        self.env_stack.push(snap);
        for a in args {
            if a.eq_ignore_ascii_case("enabledelayedexpansion") {
                self.delayed = true;
            }
            if a.eq_ignore_ascii_case("disabledelayedexpansion") {
                self.delayed = false;
            }
        }
        (0, String::new())
    }

    fn b_endlocal(&mut self) -> (i32, String) {
        if let Some(snap) = self.env_stack.pop() {
            let cur: Vec<String> = env::vars().map(|(k, _)| k).collect();
            for k in cur {
                if !snap.contains_key(&k) {
                    env::remove_var(&k);
                }
            }
            for (k, v) in snap {
                env::set_var(k, v);
            }
        }
        (0, String::new())
    }

    fn b_pushd(&mut self, args: &[String]) -> (i32, String) {
        if let Ok(cur) = env::current_dir() {
            self.dir_stack.push(cur);
        }
        if args.is_empty() {
            let h = env::var("HOME").unwrap_or_else(|_| ".".to_string());
            return self.b_cd(&[h]);
        }
        self.b_cd(args)
    }

    fn b_popd(&mut self) -> (i32, String) {
        if let Some(p) = self.dir_stack.pop() {
            match env::set_current_dir(&p) {
                Ok(_) => (0, String::new()),
                Err(e) => (1, format!("popd 失败: {}\r\n", e)),
            }
        } else {
            (1, "目录栈为空。\r\n".to_string())
        }
    }

    fn b_shift(&mut self) -> (i32, String) {
        if self.args.len() > 1 {
            self.args.remove(1);
        }
        (0, String::new())
    }

    fn b_call(&mut self, args: &[String]) -> (i32, String) {
        if args.is_empty() {
            return (0, String::new());
        }
        let first = &args[0];
        if let Some(label) = first.strip_prefix(':') {
            if let Some(&idx) = self.labels.get(&label.to_ascii_lowercase()) {
                let saved_args = std::mem::replace(&mut self.args, args.to_vec());
                let (code, out) = self.run_lines(idx + 1);
                self.args = saved_args;
                self.errorlevel = code;
                return (code, out);
            }
            return (1, format!("找不到标签 {}\r\n", label));
        }
        // 支持三种写法：相对路径、Windows 路径（C:\x.bat）、Android 绝对路径（/storage/emulated/0/x.bat）
        let mut resolved: Option<std::path::PathBuf> = None;
        let p0 = Path::new(first);
        if p0.exists() {
            resolved = Some(p0.to_path_buf());
        } else {
            let wp = win_path(first);
            let pw = Path::new(&wp);
            if pw.exists() {
                resolved = Some(pw.to_path_buf());
            } else if !first.contains('.') {
                for ext in [".bat", ".cmd"] {
                    let cand = format!("{}{}", wp, ext);
                    if Path::new(&cand).exists() {
                        resolved = Some(PathBuf::from(cand));
                        break;
                    }
                }
            }
        }
        if let Some(p) = resolved {
            let saved_args = std::mem::replace(&mut self.args, args.to_vec());
            let saved_lines = std::mem::replace(&mut self.lines, Vec::new());
            let saved_labels = std::mem::replace(&mut self.labels, HashMap::new());
            let saved_batch = self.in_batch;
            let (code, out) = self.run_batch_file(&p);
            self.args = saved_args;
            self.lines = saved_lines;
            self.labels = saved_labels;
            self.in_batch = saved_batch;
            self.errorlevel = code;
            return (code, out);
        }
        (1, format!("找不到批处理 {}\r\n", first))
    }

    // ---------- if / for ----------

    fn cmd_if(&mut self, t: &[String], stdin_data: Option<String>) -> (i32, String) {
        let mut i = 1;
        let mut negate = false;
        if let Some(tok) = t.get(i) {
            if tok.eq_ignore_ascii_case("not") {
                negate = true;
                i += 1;
            }
        }
        if i >= t.len() {
            return (1, "if 语法错误\r\n".to_string());
        }
        let low = t[i].to_ascii_lowercase();
        let cond: bool;
        if low == "exist" {
            if i + 1 >= t.len() {
                return (1, "if exist 语法错误\r\n".to_string());
            }
            cond = Path::new(&t[i + 1]).exists();
            i += 2;
        } else if low == "defined" {
            if i + 1 >= t.len() {
                return (1, "if defined 语法错误\r\n".to_string());
            }
            cond = env::var(&t[i + 1]).is_ok();
            i += 2;
        } else if low == "errorlevel" {
            if i + 1 >= t.len() {
                return (1, "if errorlevel 语法错误\r\n".to_string());
            }
            let n: i32 = t[i + 1].parse().unwrap_or(0);
            cond = self.errorlevel >= n;
            i += 2;
        } else {
            let mut ci = false;
            if low == "/i" {
                ci = true;
                i += 1;
            }
            if i >= t.len() {
                return (1, "if 语法错误\r\n".to_string());
            }
            let mut left = t[i].clone();
            i += 1;
            let mut op: Option<String> = None;
            let mut right: Option<String> = None;
            if let Some(p) = left.find("==") {
                op = Some("==".to_string());
                right = Some(left[p + 2..].to_string());
                left = left[..p].to_string();
            } else if i < t.len() && is_cmp_op(&t[i]) {
                op = Some(t[i].to_ascii_lowercase());
                i += 1;
                if i < t.len() {
                    right = Some(t[i].clone());
                    i += 1;
                }
            } else if i < t.len() {
                right = Some(t[i].clone());
                i += 1;
            }
            let r = right.unwrap_or_default();
            let o = op.unwrap_or_else(|| "==".to_string());
            cond = match o.as_str() {
                "==" | "equ" => {
                    if ci {
                        left.eq_ignore_ascii_case(&r)
                    } else {
                        left == r
                    }
                }
                "neq" => {
                    if ci {
                        !left.eq_ignore_ascii_case(&r)
                    } else {
                        left != r
                    }
                }
                _ => {
                    let a: i64 = left.trim().parse().unwrap_or(0);
                    let b: i64 = r.trim().parse().unwrap_or(0);
                    match o.as_str() {
                        "lss" => a < b,
                        "leq" => a <= b,
                        "gtr" => a > b,
                        "geq" => a >= b,
                        _ => false,
                    }
                }
            };
        }
        let cond = if negate { !cond } else { cond };
        if i >= t.len() {
            return (self.errorlevel, String::new());
        }
        let (then_toks, after) = if t[i].starts_with('(') {
            take_paren_block(t, i)
        } else {
            (t[i..].to_vec(), t.len())
        };
        let mut else_toks: Option<Vec<String>> = None;
        if after < t.len() && t[after].eq_ignore_ascii_case("else") {
            let j = after + 1;
            if j < t.len() {
                if t[j].starts_with('(') {
                    let (b, _) = take_paren_block(t, j);
                    else_toks = Some(b);
                } else {
                    else_toks = Some(t[j..].to_vec());
                }
            }
        }
        let chosen: Option<&Vec<String>> = if cond { Some(&then_toks) } else { else_toks.as_ref() };
        match chosen {
            Some(toks) => {
                if toks.is_empty() {
                    return (self.errorlevel, String::new());
                }
                let cmdline = join_tokens(toks);
                self.run_line(&cmdline)
            }
            None => (self.errorlevel, String::new()),
        }
    }

    fn cmd_for(&mut self, t: &[String], stdin_data: Option<String>) -> (i32, String) {
        let mut i = 1;
        let mut mode = String::new();
        if let Some(tok) = t.get(i) {
            if let Some(f) = tok.strip_prefix('/') {
                if let Some(c) = f.chars().next() {
                    match c.to_ascii_lowercase() {
                        'l' => mode = "l".to_string(),
                        'f' => mode = "f".to_string(),
                        'r' => mode = "r".to_string(),
                        'd' => mode = "d".to_string(),
                        _ => {}
                    }
                }
                i += 1;
            }
        }
        if i >= t.len() {
            return (1, "for 语法错误\r\n".to_string());
        }
        let mut f_delims: Option<String> = None;
        let mut f_token: usize = 1;
        let mut f_skip: usize = 0;
        if mode == "f" {
            if let Some(tok) = t.get(i) {
                if tok.contains('=') && !tok.starts_with('%') {
                    let mut cur_key = String::new();
                    let mut cur_val = String::new();
                    let mut parts: Vec<String> = Vec::new();
                    for piece in tok.split_whitespace() {
                        if piece.contains('=') {
                            if !cur_key.is_empty() { parts.push(format!("{}={}", cur_key, cur_val)); }
                            let mut it = piece.splitn(2, '=');
                            cur_key = it.next().unwrap_or("").to_ascii_lowercase();
                            cur_val = it.next().unwrap_or("").to_string();
                        } else if !cur_key.is_empty() {
                            // 上一个选项的值继续（如 delims=, tokens= 场景不会到这）
                            cur_val.push_str(piece);
                        }
                    }
                    if !cur_key.is_empty() { parts.push(format!("{}={}", cur_key, cur_val)); }
                    for part in parts {
                        let (k, v) = part.splitn(2, '=').collect::<Vec<_>>().split_first().map(|(a, b)| (a.to_string(), b.join("="))).unwrap_or((String::new(), String::new()));
                        match k.as_str() {
                            "delims" => f_delims = Some(v.clone()),
                            "tokens" => f_token = v.split(',').next().unwrap_or("1").split('-').next().unwrap_or("1").parse().unwrap_or(1),
                            "skip" => f_skip = v.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                    let _ = &cur_val;
                    i += 1;
                }
            }
        }
        if i >= t.len() {
            return (1, "for 语法错误\r\n".to_string());
        }
        let var = t[i]
            .trim_start_matches('%')
            .chars()
            .next()
            .unwrap_or('i');
        i += 1;
        if i < t.len() && t[i].eq_ignore_ascii_case("in") {
            i += 1;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut open = false;
        while i < t.len() {
            let tok = t[i].clone();
            i += 1;
            if !open {
                if let Some(p) = tok.find('(') {
                    open = true;
                    let rest = &tok[p + 1..];
                    if let Some(q) = rest.find(')') {
                        parts.push(rest[..q].to_string());
                        break;
                    }
                    parts.push(rest.to_string());
                }
                continue;
            }
            if let Some(q) = tok.find(')') {
                parts.push(tok[..q].to_string());
                break;
            }
            parts.push(tok);
        }
        let collector = parts.join(" ").trim().to_string();
        if i < t.len() && t[i].eq_ignore_ascii_case("do") {
            i += 1;
        }
        let body: Vec<String> = t[i..].to_vec();
        if body.is_empty() {
            return (1, "for 缺少 do\r\n".to_string());
        }

        let items: Vec<String> = match mode.as_str() {
            "l" => {
                let p: Vec<i64> = collector
                    .split(',')
                    .map(|s| s.trim().parse::<i64>().unwrap_or(0))
                    .collect();
                let start = p.first().copied().unwrap_or(1);
                let step = p.get(1).copied().unwrap_or(1);
                let end = p.get(2).copied().unwrap_or(start);
                let mut v = Vec::new();
                if step > 0 {
                    let mut x = start;
                    while x <= end {
                        v.push(x.to_string());
                        x += step;
                    }
                } else if step < 0 {
                    let mut x = start;
                    while x >= end {
                        v.push(x.to_string());
                        x += step;
                    }
                }
                v
            }
            "f" => {
                let c = collector.trim();
                let mut raw_lines: Vec<String> = Vec::new();
                if c.starts_with('\'') {
                    let cmdline = c.trim_matches(|ch: char| ch == '\'');
                    let (_, out) = self.exec_segment(cmdline, None);
                    raw_lines = out.trim_end_matches('\n').lines().map(|l| l.trim_end_matches('\r').to_string()).collect();
                } else if c.starts_with('"') {
                    let f = c.trim_matches('"');
                    if let Ok(txt) = fs::read_to_string(win_path(f)) {
                        raw_lines = txt.lines().map(|l| l.to_string()).collect();
                    }
                }
                if f_skip > 0 {
                    let n = f_skip.min(raw_lines.len());
                    raw_lines.drain(0..n);
                }
                raw_lines
                    .into_iter()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| {
                        let toks: Vec<&str> = match &f_delims {
                            Some(d) => l.split(|ch: char| d.contains(ch)).filter(|s| !s.is_empty()).collect(),
                            None => l.split_whitespace().collect(),
                        };
                        toks.get(f_token.saturating_sub(1)).copied().unwrap_or("").trim().to_string()
                    })
                    .collect()
            }
            "r" | "d" => {
                let mut v = Vec::new();
                collect_files(Path::new("."), &collector, &mut v, mode == "r");
                v
            }
            _ => collector
                .split_whitespace()
                .map(|s| s.to_string())
                .collect(),
        };

        let vt = format!("%{}", var);
        let mut last = self.errorlevel;
        let mut out = String::new();
        for it in items {
            let replaced: Vec<String> = body.iter().map(|b| b.replace(&vt, &it)).collect();
            let cmdline = join_tokens(&replaced);
            let (code, o) = self.exec_segment(&cmdline, stdin_data.clone());
            last = code;
            out.push_str(&o);
            if self.quit.is_some() {
                break;
            }
        }
        self.errorlevel = last;
        (last, out)
    }

    // ---------- 外部命令 ----------

    fn run_external(
        &mut self,
        name: &str,
        args: &[String],
        stdin_data: Option<&str>,
    ) -> (i32, String) {
        // .exe / .msi / .com → 交给 Wine 启动链路
        if let Some(r) = crate::sysreal::run_file(name, args) {
            self.errorlevel = r.0;
            return r;
        }
        // Windows 语义：无扩展名的命令在当前目录与 PATH 中查找 name.exe/.com/.bat/.cmd
        if !name.contains('/') && !name.contains('\\') && !name.contains('.') {
            let mut dirs: Vec<PathBuf> = vec![env::current_dir().unwrap_or_else(|_| PathBuf::from("."))];
            if let Ok(p) = env::var("PATH") {
                for d in p.split(':') {
                    if !d.is_empty() {
                        dirs.push(PathBuf::from(d));
                    }
                }
            }
            for d in dirs {
                for e in [".exe", ".com", ".bat", ".cmd"] {
                    let cand = d.join(format!("{}{}", name, e));
                    if cand.is_file() {
                        if e == ".bat" || e == ".cmd" {
                            return self.run_batch_file(&cand);
                        }
                        if let Some(r) = crate::sysreal::run_file(&cand.display().to_string(), args) {
                            self.errorlevel = r.0;
                            return r;
                        }
                    }
                }
            }
        }
        // Android: 私有目录里的可执行文件不能直接 execve → 走 /system/bin/linker64
        let mut program = name.to_string();
        let mut pre: Vec<String> = Vec::new();
        if let Ok(linker) = env::var("WINSHELL_LINKER64") {
            if let Ok(pbin) = env::var("WINSHELL_PREFIX_BIN") {
                let found = if name.contains('/') {
                    Some(PathBuf::from(name))
                } else {
                    env::split_paths(&env::var("PATH").unwrap_or_default())
                        .map(|d| d.join(name))
                        .find(|p| p.is_file())
                };
                if let Some(p) = found {
                    let ps = p.display().to_string();
                    if ps.starts_with(&pbin) {
                        pre.push(ps);
                        program = linker;
                    }
                }
            }
        }
        let mut c = Command::new(&program);
        c.args(&pre);
        c.args(args);
        c.stdin(if stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        c.stdout(Stdio::piped());
        c.stderr(Stdio::piped());
        match c.spawn() {
            Ok(mut ch) => {
                if let Some(data) = stdin_data {
                    if let Some(mut si) = ch.stdin.take() {
                        let _ = si.write_all(data.as_bytes());
                    }
                }
                match ch.wait_with_output() {
                    Ok(o) => {
                        let mut out = String::from_utf8_lossy(&o.stdout).into_owned();
                        out.push_str(&String::from_utf8_lossy(&o.stderr));
                        let code = o.status.code().unwrap_or(1);
                        self.errorlevel = code;
                        (code, out)
                    }
                    Err(_) => (1, String::new()),
                }
            }
            Err(e) => {
                self.errorlevel = 9009;
                (
                    9009,
                    format!(
                        "'{}' 不是内部或外部命令，也不是可运行的程序 ({})\r\n",
                        name, e
                    ),
                )
            }
        }
    }

    // ---------- 批处理 ----------

    fn run_batch_file(&mut self, path: &Path) -> (i32, String) {
        let content = fs::read(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let raw_lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
        self.lines = join_paren_blocks(&raw_lines);
        self.labels.clear();
        for (i, l) in self.lines.iter().enumerate() {
            let t = l.trim_start();
            if t.starts_with(':') && !t.starts_with("::") {
                let name = t[1..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                if !name.is_empty() {
                    self.labels.insert(name.to_ascii_lowercase(), i);
                }
            }
        }
        self.in_batch = true;
        self.run_lines(0)
    }

    fn run_lines(&mut self, start: usize) -> (i32, String) {
        let mut out = String::new();
        let mut pc = start;
        let saved_exit_batch = self.exit_batch.take();
        while pc < self.lines.len() {
            let raw = self.lines[pc].clone();
            pc += 1;
            let t = raw.trim();
            if t.is_empty() || t.starts_with("::") || t.starts_with(':') {
                continue;
            }
            let low = t.to_ascii_lowercase();
            if low == "rem" || low.starts_with("rem ") {
                continue;
            }
            let mut line = t.to_string();
            let mut silent = false;
            if let Some(rest) = line.strip_prefix('@') {
                silent = true;
                line = rest.trim_start().to_string();
            }
            if self.echo_on && !silent {
                out.push_str(&format!("{}{}\r\n", prompt_cwd(), line));
            }
            let (code, o) = self.run_line(&line);
            out.push_str(&o);
            self.errorlevel = code;
            if let Some(label) = self.pending_goto.take() {
                match self.labels.get(&label.to_ascii_lowercase()) {
                    Some(&idx) => {
                        pc = idx + 1;
                        continue;
                    }
                    None => break,
                }
            }
            if let Some(c) = self.exit_batch.take() {
                self.exit_batch = saved_exit_batch;
                return (c, out);
            }
            if let Some(q) = self.quit {
                self.exit_batch = saved_exit_batch;
                return (q, out);
            }
        }
        let c = self.errorlevel;
        self.exit_batch = saved_exit_batch;
        (c, out)
    }

    fn run_batch(&mut self, path: &Path) -> i32 {
        self.run_batch_file(path).0
    }
}

// ---------- 工具函数 ----------

fn prompt_string() -> String {
    if let Ok(t) = env::var("WINSHELL_PROMPT") {
        if !t.is_empty() {
            let cwd = prompt_cwd();
            let drive = cwd
                .chars()
                .next()
                .map(|c| format!("{}:", c))
                .unwrap_or_default();
            let cs: Vec<char> = t.chars().collect();
            let mut out = String::new();
            let mut i = 0;
            while i < cs.len() {
                if cs[i] == '$' && i + 1 < cs.len() {
                    match cs[i + 1] {
                        'P' => out.push_str(&cwd),
                        'N' => out.push_str(&drive),
                        'G' => out.push('>'),
                        'L' => out.push('<'),
                        'Q' => out.push('='),
                        'S' => out.push(' '),
                        'A' => out.push('&'),
                        'V' => out.push_str(VERSION),
                        '_' => out.push_str("\r\n"),
                        '$' => out.push('$'),
                        other => {
                            out.push('$');
                            out.push(other);
                        }
                    }
                    i += 2;
                    continue;
                }
                out.push(cs[i]);
                i += 1;
            }
            return out;
        }
    }
    format!("{}> ", prompt_cwd())
}

fn prompt_cwd() -> String {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let s = cwd.display().to_string();
    if s.contains(':') {
        return s;
    }
    for d in ["C", "D", "E"] {
        if let Ok(root) = env::var(format!("WINSHELL_DRIVE_{}", d)) {
            let root = root.trim_end_matches('/');
            if s == root {
                return format!("{}:\\", d);
            }
            if let Some(rest) = s.strip_prefix(&format!("{}/", root)) {
                return format!("{}:\\{}", d, rest.replace('/', "\\"));
            }
        }
    }
    s
}

/// 把 Windows 风格路径（C:\Windows 等）映射到私有目录的真实路径
fn win_path(p: &str) -> String {
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        let drive = (b[0] as char).to_ascii_uppercase();
        let rest = p[2..].trim_start_matches(|c| c == '\\' || c == '/');
        if let Ok(root) = env::var(format!("WINSHELL_DRIVE_{}", drive)) {
            let mut pb = PathBuf::from(&root);
            for part in rest.split(|c| c == '\\' || c == '/') {
                if !part.is_empty() && part != "." {
                    pb.push(part);
                }
            }
            return pb.display().to_string();
        }
    }
    p.replace('\\', "/")
}

fn is_cmp_op(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l == "==" || l == "equ" || l == "neq" || l == "lss" || l == "leq" || l == "gtr" || l == "geq"
}

fn join_tokens(ts: &[String]) -> String {
    ts.iter()
        .map(|t| {
            if t.contains(' ') || t.contains('\t') || t.contains('"') {
                format!("\"{}\"", t.replace('"', ""))
            } else {
                t.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn wildcard(pat: &str, name: &str) -> bool {
    // 简单通配符匹配：* 任意串，? 单字符
    let p: Vec<char> = pat.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let mut dp = vec![vec![false; n.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=p.len() {
        for j in 1..=n.len() {
            if p[i - 1] == '*' {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if p[i - 1] == '?' || p[i - 1] == n[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[p.len()][n.len()]
}

fn collect_files(dir: &Path, pat: &str, out: &mut Vec<String>, recursive: bool) {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if recursive {
                collect_files(&p, pat, out, true);
            }
        } else if pat.is_empty() || wildcard(pat, &name) {
            out.push(p.display().to_string());
        }
    }
}

/// 按 & && || | 切段（引号/^ 内不切，"2>&1" 的 & 不切）
fn split_commands(line: &str) -> Vec<(String, Sep)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<(String, Sep)> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut pdepth = 0i32;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_quote {
            cur.push(c);
            if c == '"' {
                in_quote = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_quote = true;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '^' && i + 1 < chars.len() {
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '(' {
            pdepth += 1;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == ')' {
            if pdepth > 0 {
                pdepth -= 1;
            }
            cur.push(c);
            i += 1;
            continue;
        }
        if pdepth > 0 {
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '&' && cur.ends_with('>') {
            // 2>&1 之类的重定向
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '&' && i + 1 < chars.len() && chars[i + 1] == '&' {
            out.push((cur.trim().to_string(), Sep::And));
            cur.clear();
            i += 2;
            continue;
        }
        if c == '|' && i + 1 < chars.len() && chars[i + 1] == '|' {
            out.push((cur.trim().to_string(), Sep::Or));
            cur.clear();
            i += 2;
            continue;
        }
        if c == '|' {
            out.push((cur.trim().to_string(), Sep::Pipe));
            cur.clear();
            i += 1;
            continue;
        }
        if c == '&' {
            out.push((cur.trim().to_string(), Sep::Seq));
            cur.clear();
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    out.push((cur.trim().to_string(), Sep::None));
    out
}

/// 从 tokens[start]（以 '(' 开头）取出一对平衡括号内的 token 与之后的索引
fn take_paren_block(t: &[String], start: usize) -> (Vec<String>, usize) {
    let mut depth = 0i32;
    let mut inner: Vec<String> = Vec::new();
    let mut i = start;
    while i < t.len() {
        let cs: Vec<char> = t[i].chars().collect();
        let mut cur = String::new();
        let mut k = 0;
        while k < cs.len() {
            let c = cs[k];
            if c == '(' {
                depth += 1;
                if depth > 1 {
                    cur.push(c);
                }
                k += 1;
                continue;
            }
            if c == ')' {
                depth -= 1;
                if depth == 0 {
                    if !cur.is_empty() {
                        inner.push(cur);
                    }
                    return (inner, i + 1);
                }
                cur.push(c);
                k += 1;
                continue;
            }
            if depth >= 1 {
                cur.push(c);
            }
            k += 1;
        }
        if !cur.is_empty() {
            inner.push(cur);
        }
        i += 1;
    }
    (inner, i)
}

/// 批处理预处理：把跨行的 ( ... ) 块合并成一行（用 & 连接）
fn join_paren_blocks(src: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for raw in src {
        let line = raw.trim();
        let lower = line.to_ascii_lowercase();
        if depth == 0 && (lower == "rem" || lower.starts_with("rem ") || line.starts_with("::")) {
            out.push(line.to_string());
            continue;
        }
        let mut inq = false;
        let mut d = 0i32;
        for ch in line.chars() {
            if ch == '"' {
                inq = !inq;
                continue;
            }
            if inq {
                continue;
            }
            if ch == '(' {
                d += 1;
            }
            if ch == ')' {
                d -= 1;
            }
        }
        if cur.is_empty() {
            cur = line.to_string();
        } else {
            cur.push_str(" & ");
            cur.push_str(line);
        }
        depth += d;
        if depth <= 0 {
            out.push(cur.clone());
            cur.clear();
            depth = 0;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 分词：引号、^ 转义、重定向符号独立成 token
fn tokenize(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut has = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_quote {
            if c == '"' {
                in_quote = false;
            } else {
                cur.push(c);
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_quote = true;
            has = true;
            i += 1;
            continue;
        }
        if c == '^' && i + 1 < chars.len() {
            cur.push(chars[i + 1]);
            has = true;
            i += 2;
            continue;
        }
        if c == '>' {
            if cur == "2" {
                cur.clear();
                if i + 1 < chars.len() && chars[i + 1] == '>' {
                    out.push("2>>".to_string());
                    i += 2;
                } else {
                    out.push("2>".to_string());
                    i += 1;
                }
                has = false;
                continue;
            }
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
            if i + 1 < chars.len() && chars[i + 1] == '>' {
                out.push(">>".to_string());
                i += 2;
            } else {
                out.push(">".to_string());
                i += 1;
            }
            continue;
        }
        if c == '<' {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
            out.push("<".to_string());
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
            i += 1;
            continue;
        }
        cur.push(c);
        has = true;
        i += 1;
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_redir(tokens: &mut Vec<String>) -> Redir {
    let mut out: Option<(String, bool)> = None;
    let mut input: Option<String> = None;
    let mut clean: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        match t {
            ">" | ">>" | "2>" | "2>>" => {
                let append = t.ends_with(">>");
                if i + 1 < tokens.len() {
                    let next = tokens[i + 1].clone();
                    if next == "&1" || next == "&2" {
                        // 2>&1 / >&1：输出合并，忽略
                        i += 2;
                        continue;
                    }
                    out = Some((next, append));
                    i += 2;
                    continue;
                }
                i += 1;
            }
            "<" => {
                if i + 1 < tokens.len() {
                    input = Some(tokens[i + 1].clone());
                    i += 2;
                    continue;
                }
                i += 1;
            }
            _ => {
                clean.push(tokens[i].clone());
                i += 1;
            }
        }
    }
    *tokens = clean;
    Redir { out, input }
}

// ---------- set /a 算术 ----------

#[derive(Debug, Clone, PartialEq)]
enum ATok {
    Num(i64),
    Ident(String),
    Op(char),
}

fn arith_tokens(s: &str) -> Vec<ATok> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < cs.len() && cs[j].is_ascii_digit() {
                j += 1;
            }
            let n: String = cs[i..j].iter().collect();
            out.push(ATok::Num(n.parse().unwrap_or(0)));
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let mut j = i;
            while j < cs.len() && (cs[j].is_alphanumeric() || cs[j] == '_') {
                j += 1;
            }
            out.push(ATok::Ident(cs[i..j].iter().collect()));
            i = j;
            continue;
        }
        if "+-*/%()".contains(c) {
            out.push(ATok::Op(c));
            i += 1;
            continue;
        }
        i += 1;
    }
    out
}

struct AParser<'a> {
    t: &'a [ATok],
    p: usize,
}

impl<'a> AParser<'a> {
    fn peek(&self) -> Option<&'a ATok> {
        self.t.get(self.p)
    }
    fn next(&mut self) -> Option<ATok> {
        let v = self.t.get(self.p).cloned();
        if v.is_some() {
            self.p += 1;
        }
        v
    }
    fn expr(&mut self) -> Result<i64, String> {
        let mut v = self.term()?;
        loop {
            let op = match self.peek() {
                Some(ATok::Op(c)) if *c == '+' || *c == '-' => *c,
                _ => break,
            };
            self.p += 1;
            let r = self.term()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Ok(v)
    }
    fn term(&mut self) -> Result<i64, String> {
        let mut v = self.factor()?;
        loop {
            let op = match self.peek() {
                Some(ATok::Op(c)) if *c == '*' || *c == '/' || *c == '%' => *c,
                _ => break,
            };
            self.p += 1;
            let r = self.factor()?;
            if (op == '/' || op == '%') && r == 0 {
                return Err("除数为零".to_string());
            }
            v = match op {
                '*' => v * r,
                '/' => v / r,
                _ => v % r,
            };
        }
        Ok(v)
    }
    fn factor(&mut self) -> Result<i64, String> {
        match self.next() {
            Some(ATok::Num(n)) => Ok(n),
            Some(ATok::Ident(n)) => Ok(env::var(&n)
                .ok()
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0)),
            Some(ATok::Op('(')) => {
                let v = self.expr()?;
                self.next();
                Ok(v)
            }
            Some(ATok::Op('-')) => Ok(-self.factor()?),
            _ => Err("语法错误".to_string()),
        }
    }
}

fn eval_arith(s: &str) -> Result<i64, String> {
    let toks = arith_tokens(s);
    if toks.is_empty() {
        return Err("空表达式".to_string());
    }
    let mut p = AParser { t: &toks, p: 0 };
    p.expr()
}

// ---------- 入口 ----------

fn repl(it: &mut Interp) {
    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("{}", prompt_string());
        let _ = io::stdout().flush();
        line.clear();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let s = line.trim_end_matches(|c| c == '\r' || c == '\n');
        if s.trim().is_empty() {
            continue;
        }
        let (code, out) = it.run_line(s);
        if !out.is_empty() {
            print!("{}", out);
            let _ = io::stdout().flush();
        }
        it.errorlevel = code;
        if let Some(q) = it.quit {
            std::process::exit(q);
        }
    }
}

/// 交互式确认：打印提示并从 stdin 读一行（非 tty/无输入时返回 None）
pub(crate) fn prompt_line(prompt: &str) -> Option<String> {
    use std::io::BufRead;
    print!("{}", prompt);
    let _ = io::stdout().flush();
    let mut s = String::new();
    let stdin = io::stdin();
    match stdin.lock().read_line(&mut s) {
        Ok(n) if n > 0 => Some(s.trim().to_string()),
        _ => None,
    }
}

fn load_subst() {
    if let Ok(p) = env::var("PREFIX") {
        let f = PathBuf::from(p).join("etc").join("subst.txt");
        if let Ok(text) = fs::read_to_string(f) {
            for line in text.lines() {
                let parts: Vec<&str> = line.splitn(2, '|').collect();
                if parts.len() == 2 && parts[0].len() == 1 {
                    env::set_var(format!("WINSHELL_DRIVE_{}", parts[0].to_ascii_uppercase()), parts[1]);
                }
            }
        }
    }
}

fn main() {
    load_subst();
    let args: Vec<String> = env::args().collect();
    for a in &args[1..] {
        if a == "--version" || a == "-v" || a == "/?" || a == "-h" || a == "--help" {
            println!("WinShell winsh v{}", VERSION);
            return;
        }
    }
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("winsh panic: {}\r\n", info);
        eprint!("{}", msg);
        if let Ok(p) = env::var("WINSHELL_CRASH_LOG") {
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = f.write_all(msg.as_bytes());
            }
        }
    }));
    let mut it = Interp::new();
    if let Some(pos) = args.iter().position(|a| a == "-c") {
        if let Some(cmd) = args.get(pos + 1) {
            let (code, out) = it.run_line(cmd);
            if !out.is_empty() {
                print!("{}", out);
            }
            let _ = io::stdout().flush();
            std::process::exit(code);
        }
    }
    if let Some(script) = args.get(1) {
        if !script.starts_with('-') {
            it.args = args[1..].to_vec();
            let (code, out) = it.run_batch_file(Path::new(script));
            if !out.is_empty() {
                print!("{}", out);
            }
            let _ = io::stdout().flush();
            std::process::exit(code);
        }
    }
    repl(&mut it);
}

// ---------- 单元测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        env::temp_dir().join(format!("winsh_test_{}_{}", std::process::id(), name))
    }

    #[test]
    fn t_split_commands() {
        let v = split_commands("echo a && echo b | findstr a || echo c");
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].1, Sep::And);
        assert_eq!(v[1].1, Sep::Pipe);
        assert_eq!(v[2].1, Sep::Or);
        assert_eq!(v[3].1, Sep::None);
    }

    #[test]
    fn t_split_keeps_redir_and() {
        let v = split_commands("foo 2>&1");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "foo 2>&1");
    }

    #[test]
    fn t_tokenize() {
        assert_eq!(
            tokenize("echo \"hello world\""),
            vec!["echo".to_string(), "hello world".to_string()]
        );
        assert_eq!(
            tokenize("echo a^ b"),
            vec!["echo".to_string(), "a b".to_string()]
        );
        assert_eq!(
            tokenize("echo hi>out.txt"),
            vec!["echo".to_string(), "hi".to_string(), ">".to_string(), "out.txt".to_string()]
        );
    }

    #[test]
    fn t_expand() {
        env::set_var("WINSH_T1", "xyz");
        let it = Interp::new();
        assert_eq!(it.expand("a %WINSH_T1% b"), "a xyz b");
        assert_eq!(it.expand("%WINSH_NOPE%"), "%WINSH_NOPE%");
    }

    #[test]
    fn t_expand_args() {
        let mut it = Interp::new();
        it.args = vec!["s.bat".to_string(), "hello".to_string()];
        assert_eq!(it.expand("%0 %1"), "s.bat hello");
        assert_eq!(it.expand("%*"), "hello");
        assert_eq!(it.expand("100%%"), "100%");
    }

    #[test]
    fn t_echo() {
        let mut it = Interp::new();
        let (c, o) = it.run_line("echo hello");
        assert_eq!(c, 0);
        assert_eq!(o, "hello\r\n");
    }

    #[test]
    fn t_if() {
        let mut it = Interp::new();
        let (_, o) = it.run_line("if 1==1 echo yes");
        assert!(o.contains("yes"));
        let (_, o2) = it.run_line("if 1==2 echo no");
        assert!(o2.is_empty());
        let (_, o3) = it.run_line("if not 1==2 echo ok");
        assert!(o3.contains("ok"));
        let (_, o4) = it.run_line("if 3 gtr 2 echo gt");
        assert!(o4.contains("gt"));
    }

    #[test]
    fn t_if_exist_defined() {
        let mut it = Interp::new();
        let f = tmp("exist.txt");
        fs::write(&f, "x").unwrap();
        let (_, o) = it.run_line(&format!("if exist {} echo found", f.display()));
        assert!(o.contains("found"));
        let _ = fs::remove_file(&f);
        env::set_var("WINSH_D1", "1");
        let (_, o2) = it.run_line("if defined WINSH_D1 echo def");
        assert!(o2.contains("def"));
    }

    #[test]
    fn t_errorlevel() {
        let mut it = Interp::new();
        it.errorlevel = 5;
        let (_, o) = it.run_line("if errorlevel 3 echo ge");
        assert!(o.contains("ge"));
        let (_, o2) = it.run_line("if errorlevel 10 echo ge10");
        assert!(o2.is_empty());
    }

    #[test]
    fn t_for_list() {
        let mut it = Interp::new();
        let (_, o) = it.run_line("for %%i in (a b c) do echo %%i");
        assert!(o.contains("a\r\n"));
        assert!(o.contains("b\r\n"));
        assert!(o.contains("c\r\n"));
    }

    #[test]
    fn t_for_l() {
        let mut it = Interp::new();
        let (_, o) = it.run_line("for /l %%i in (1,1,3) do echo %%i");
        assert_eq!(o, "1\r\n2\r\n3\r\n");
    }

    #[test]
    fn t_redirect_out() {
        let f = tmp("redir.txt");
        let mut it = Interp::new();
        let (_, o) = it.run_line(&format!("echo hi > \"{}\"", f.display()));
        assert!(o.is_empty());
        assert_eq!(fs::read_to_string(&f).unwrap().trim(), "hi");
        let _ = fs::remove_file(&f);
    }

    #[test]
    fn t_pipe_and_chain() {
        let mut it = Interp::new();
        let (c, o) = it.run_line("echo a | echo b");
        assert_eq!(c, 0);
        assert_eq!(o, "b\r\n");

        let (_, o2) = it.run_line("echo a && echo b");
        assert_eq!(o2, "a\r\nb\r\n");

        // 失败后 || 分支
        let (_, o3) = it.run_line("copy nonexistent_xyz_file_12345 aaa || echo fallback");
        assert!(o3.contains("fallback"));
    }

    #[test]
    fn t_set_arith() {
        let mut it = Interp::new();
        let (c, o) = it.run_line("set /a WINSH_A=2+3*4");
        assert_eq!(c, 0, "{}", o);
        assert_eq!(env::var("WINSH_A").unwrap(), "14");
    }

    #[test]
    fn t_batch_goto_call() {
        let f = tmp("b1.bat");
        fs::write(
            &f,
            "@echo off\r\n\
             set WINSH_B=42\r\n\
             goto skip\r\n\
             echo bad\r\n\
             :skip\r\n\
             call :sub hello\r\n\
             echo end\r\n\
             exit /b 7\r\n\
             :sub\r\n\
             echo sub %1\r\n\
             exit /b 0\r\n",
        )
        .unwrap();
        let mut it = Interp::new();
        it.args = vec![f.display().to_string()];
        let (code, out) = it.run_batch_file(&f);
        assert!(out.contains("sub hello"), "out={:?}", out);
        assert!(out.contains("end"), "out={:?}", out);
        assert!(!out.contains("bad"), "out={:?}", out);
        assert_eq!(code, 7);
        let _ = fs::remove_file(&f);
    }

    #[test]
    fn t_delayed_expansion() {
        let mut it = Interp::new();
        it.delayed = true;
        env::set_var("WINSH_E", "v1");
        assert_eq!(it.expand("!WINSH_E!"), "v1");
    }

    #[test]
    fn t_wildcard() {
        assert!(wildcard("*.txt", "a.txt"));
        assert!(wildcard("a?c", "abc"));
        assert!(!wildcard("*.txt", "a.bin"));
    }
}
