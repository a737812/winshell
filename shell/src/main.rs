//! winsh —— WinShell 的 cmd 兼容 shell（M0 骨架）
//!
//! 目标：不依赖微软 cmd.exe，自研一套行为对齐 cmd 的 shell。
//! M0 已实现：tokenizer（引号 / ^ 转义）、%VAR% 展开、内建命令、外部 PE 调用。
//! M1 将补齐：管道 |、重定向 > >> <、&& ||、if/for/goto/call、.bat/.cmd 批处理。

use std::env;
use std::io::{self, BufRead, Write};
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "/?") {
        println!("WinShell winsh v{}", VERSION);
        return;
    }

    println!("WinShell winsh v{}  (cmd-compatible shell, M0 skeleton)", VERSION);

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("{}> ", current_dir_label());
        let _ = io::stdout().flush();
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let cmd = line.trim_end_matches(|c| c == '\r' || c == '\n');
        if cmd.trim().is_empty() {
            continue;
        }
        if !run_line(cmd) {
            break;
        }
    }
}

fn current_dir_label() -> String {
    env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "?".to_string())
}

/// 命令行分词：支持双引号与 ^ 转义（cmd 的核心词法）
fn tokenize(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut has = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quote {
            if c == '"' {
                in_quote = false;
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quote = true;
            has = true;
        } else if c == '^' {
            if let Some(n) = chars.next() {
                cur.push(n);
                has = true;
            }
        } else if c.is_whitespace() {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
        } else {
            cur.push(c);
            has = true;
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// %VAR% 展开；未定义变量原样保留（与 cmd 行为一致）
fn expand_vars(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(j) = (i + 1..chars.len()).find(|&k| chars[k] == '%') {
                let name: String = chars[i + 1..j].iter().collect();
                if name.is_empty() {
                    out.push('%');
                    i += 1;
                    continue;
                }
                match env::var(&name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(&name);
                        out.push('%');
                    }
                }
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn run_line(line: &str) -> bool {
    let expanded = expand_vars(line);
    let tokens = tokenize(&expanded);
    if tokens.is_empty() {
        return true;
    }
    let cmd = tokens[0].to_lowercase();
    match cmd.as_str() {
        "exit" => return false,
        "echo" => println!("{}", tokens[1..].join(" ")),
        "ver" => println!("WinShell [Version {}]", VERSION),
        "cls" => {
            print!("\u{001b}[2J\u{001b}[H");
            let _ = io::stdout().flush();
        }
        "cd" | "chdir" => cd_cmd(&tokens[1..]),
        "set" => set_cmd(&tokens[1..]),
        "dir" => dir_cmd(tokens.get(1).map(|s| s.as_str())),
        "title" => {}
        _ => {
            let mut c = Command::new(&tokens[0]);
            c.args(&tokens[1..]);
            match c.status() {
                Ok(st) => {
                    env::set_var("ERRORLEVEL", st.code().unwrap_or(1).to_string());
                }
                Err(e) => {
                    println!("'{}' 不是内部或外部命令，也不是可运行的程序 ({})", tokens[0], e);
                    env::set_var("ERRORLEVEL", "9009");
                }
            }
        }
    }
    true
}

fn cd_cmd(args: &[String]) {
    if args.is_empty() {
        println!("{}", current_dir_label());
        return;
    }
    if let Err(e) = env::set_current_dir(&args[0]) {
        println!("系统找不到指定的路径: {} ({})", args[0], e);
    }
}

fn set_cmd(args: &[String]) {
    if args.is_empty() {
        let mut vars: Vec<_> = env::vars().collect();
        vars.sort();
        for (k, v) in vars {
            println!("{}={}", k, v);
        }
        return;
    }
    let joined = args.join(" ");
    if let Some(eq) = joined.find('=') {
        let k = joined[..eq].to_string();
        let v = joined[eq + 1..].to_string();
        env::set_var(k, v);
    } else {
        match env::var(&joined) {
            Ok(v) => println!("{}={}", joined, v),
            Err(_) => println!("环境变量 {} 没有定义", joined),
        }
    }
}

fn dir_cmd(target: Option<&str>) {
    let path = target.unwrap_or(".");
    match std::fs::read_dir(path) {
        Ok(rd) => {
            for e in rd.flatten() {
                println!("{}", e.file_name().to_string_lossy());
            }
        }
        Err(e) => println!("找不到路径 {} ({})", path, e),
    }
}
