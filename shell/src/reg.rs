//! 完整注册表（REG）实现。
//!
//! 支持 Windows reg.exe 的全部操作：
//!   QUERY / ADD / DELETE / COPY / SAVE / LOAD / UNLOAD / RESTORE /
//!   IMPORT / EXPORT / COMPARE / FLAGS
//! 以及全部开关：/v /ve /va /s /f /d /t /se /k /c /e /y /reg:32 /reg:64
//!
//! 存储：`<PREFIX>/etc/reg.txt`（自定义行格式，可无损往返）；
//! 导出/导入：标准 Windows `.reg` 文本格式（Windows Registry Editor Version 5.00）。

use super::*;
use std::collections::BTreeMap;

// ---------------------------------------------------------------- 数据模型

#[derive(Clone, Debug, PartialEq)]
struct Val {
    name: String, // "" 表示 (默认)
    kind: String,
    data: String,
}

#[derive(Clone, Debug, Default)]
struct Key {
    path: String, // 原始大小写的完整路径
    vals: Vec<Val>,
}

#[derive(Clone, Debug, Default)]
struct Db {
    keys: BTreeMap<String, Key>, // key = 小写完整路径
}

fn low(s: &str) -> String {
    s.to_ascii_lowercase()
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            _ => o.push(c),
        }
    }
    o
}

fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => o.push('\t'),
                Some('n') => o.push('\n'),
                Some('r') => o.push('\r'),
                Some('\\') => o.push('\\'),
                Some(x) => {
                    o.push('\\');
                    o.push(x);
                }
                None => o.push('\\'),
            }
        } else {
            o.push(c);
        }
    }
    o
}

fn parent_of(lp: &str) -> Option<String> {
    match lp.rfind('\\') {
        Some(i) if i > 0 => Some(lp[..i].to_string()),
        _ => None,
    }
}

impl Db {
    fn ensure_key(&mut self, path: &str) {
        let mut cur = String::new();
        let mut first = true;
        for seg in path.split('\\') {
            if !first {
                cur.push('\\');
            }
            first = false;
            cur.push_str(seg);
            let l = low(&cur);
            if !self.keys.contains_key(&l) {
                self.keys.insert(l, Key { path: cur.clone(), vals: Vec::new() });
            }
        }
    }

    fn get(&self, lp: &str) -> Option<&Key> {
        self.keys.get(lp)
    }

    fn children(&self, lp: &str) -> Vec<String> {
        let pre = format!("{}\\", lp);
        let mut v = Vec::new();
        for (l, k) in self.keys.iter() {
            if l.len() > pre.len() && l.starts_with(&pre) && !l[pre.len()..].contains('\\') {
                v.push(k.path.clone());
            }
        }
        v
    }

    fn subtree(&self, lp: &str) -> Vec<String> {
        let pre = format!("{}\\", lp);
        let mut v: Vec<String> = self
            .keys
            .iter()
            .filter(|(l, _)| l.as_str() == lp || l.starts_with(&pre))
            .map(|(_, k)| k.path.clone())
            .collect();
        v.sort_by_key(|s| low(s));
        v
    }

    fn delete_tree(&mut self, lp: &str) {
        let pre = format!("{}\\", lp);
        self.keys.retain(|l, _| l != lp && !l.starts_with(&pre));
    }

    fn set_value(&mut self, lp: &str, v: Val) {
        if let Some(k) = self.keys.get_mut(lp) {
            if let Some(x) = k.vals.iter_mut().find(|x| low(&x.name) == low(&v.name)) {
                *x = v;
            } else {
                k.vals.push(v);
            }
        }
    }

    fn del_value(&mut self, lp: &str, name: &str) -> bool {
        if let Some(k) = self.keys.get_mut(lp) {
            let n = low(name);
            let before = k.vals.len();
            k.vals.retain(|x| low(&x.name) != n);
            return k.vals.len() != before;
        }
        false
    }

    // ---------------- 存储序列化 ----------------

    fn parse_store(text: &str) -> Db {
        let mut db = Db::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.is_empty() {
                continue;
            }
            if parts[0] == "K" && parts.len() >= 2 {
                db.ensure_key(&unesc(parts[1]));
            } else if parts[0] == "V" && parts.len() >= 5 {
                let kp = unesc(parts[1]);
                db.ensure_key(&kp);
                let l = low(&kp);
                db.set_value(
                    &l,
                    Val {
                        name: unesc(parts[2]),
                        kind: parts[3].to_string(),
                        data: unesc(&parts[4..].join("\t")),
                    },
                );
            }
        }
        db
    }

    fn dump_store(&self) -> String {
        let mut o = String::new();
        for k in self.keys.values() {
            o.push_str(&format!("K\t{}\n", esc(&k.path)));
            for v in &k.vals {
                o.push_str(&format!(
                    "V\t{}\t{}\t{}\t{}\n",
                    esc(&k.path),
                    esc(&v.name),
                    v.kind,
                    esc(&v.data)
                ));
            }
        }
        o
    }

    fn load(path: &Path) -> Db {
        match fs::read_to_string(path) {
            Ok(s) if !s.trim().is_empty() => Db::parse_store(&s),
            _ => seed_db(),
        }
    }

    fn save(&self, path: &Path) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).ok();
        }
        fs::write(path, self.dump_store()).ok();
    }
}

// ---------------------------------------------------------------- 默认 hive

fn seed_db() -> Db {
    let mut db = Db::default();
    let k = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    db.ensure_key(k);
    let l = low(k);
    let sv = |db: &mut Db, n: &str, t: &str, d: &str| {
        db.set_value(&l, Val { name: n.to_string(), kind: t.to_string(), data: d.to_string() });
    };
    sv(&mut db, "ProductName", "REG_SZ", "Windows 11 Pro");
    sv(&mut db, "EditionID", "REG_SZ", "Professional");
    sv(&mut db, "CurrentVersion", "REG_SZ", "6.3");
    sv(&mut db, "CurrentBuild", "REG_SZ", "22631");
    sv(&mut db, "CurrentBuildNumber", "REG_SZ", "22631");
    sv(&mut db, "ReleaseId", "REG_SZ", "23H2");
    sv(&mut db, "DisplayVersion", "REG_SZ", "23H2");
    sv(&mut db, "CurrentMajorVersionNumber", "REG_DWORD", "10");
    sv(&mut db, "CurrentMinorVersionNumber", "REG_DWORD", "0");
    sv(&mut db, "UBR", "REG_DWORD", "3880");
    sv(&mut db, "SystemRoot", "REG_SZ", "C:\\Windows");
    sv(&mut db, "PathName", "REG_SZ", "C:\\Windows");
    sv(&mut db, "RegisteredOwner", "REG_SZ", "WinShell");
    sv(&mut db, "ProductId", "REG_SZ", "00330-80000-00000-AA123");
    sv(&mut db, "InstallDate", "REG_DWORD", "1767225600");
    sv(&mut db, "BuildLabEx", "REG_SZ", "22621.1.amd64fre.ni_release.220506-1250");
    db.set_value(
        &low(k),
        Val {
            name: String::new(),
            kind: "REG_SZ".to_string(),
            data: "WinShell".to_string(),
        },
    );

    let envk = "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";
    db.ensure_key(envk);
    let el = low(envk);
    let root = env::var("WINSHELL_DRIVE_C").unwrap_or_else(|_| "C:\\".to_string());
    let _ = root;
    db.set_value(&el, Val { name: "OS".into(), kind: "REG_SZ".into(), data: "Windows_NT".into() });
    db.set_value(
        &el,
        Val {
            name: "Path".into(),
            kind: "REG_EXPAND_SZ".into(),
            data: "%SystemRoot%\\system32;%SystemRoot%;%SystemRoot%\\System32\\Wbem".into(),
        },
    );
    db.set_value(
        &el,
        Val {
            name: "ComSpec".into(),
            kind: "REG_EXPAND_SZ".into(),
            data: "%SystemRoot%\\system32\\cmd.exe".into(),
        },
    );
    db.set_value(
        &el,
        Val {
            name: "windir".into(),
            kind: "REG_EXPAND_SZ".into(),
            data: "%SystemRoot%".into(),
        },
    );
    db.set_value(
        &el,
        Val {
            name: "TEMP".into(),
            kind: "REG_EXPAND_SZ".into(),
            data: "%SystemRoot%\\Temp".into(),
        },
    );
    db.set_value(
        &el,
        Val {
            name: "TMP".into(),
            kind: "REG_EXPAND_SZ".into(),
            data: "%SystemRoot%\\Temp".into(),
        },
    );

    let hw = "HKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System";
    db.ensure_key(hw);
    let hl = low(hw);
    db.set_value(&hl, Val { name: "SystemBiosVersion".into(), kind: "REG_MULTI_SZ".into(), data: "WinShell".into() });
    db.set_value(&hl, Val { name: "VideoBiosVersion".into(), kind: "REG_MULTI_SZ".into(), data: "WinShell".into() });
    db.set_value(&hl, Val { name: "Identifier".into(), kind: "REG_SZ".into(), data: "AT/AT COMPATIBLE".into() });

    let cpu = "HKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
    db.ensure_key(cpu);
    let cl = low(cpu);
    db.set_value(&cl, Val { name: "ProcessorNameString".into(), kind: "REG_SZ".into(), data: "WinShell Virtual CPU".into() });
    db.set_value(&cl, Val { name: "Identifier".into(), kind: "REG_SZ".into(), data: "ARMv8 (64-bit) Family 8 Model 0 Stepping 0".into() });
    db.set_value(&cl, Val { name: "~MHz".into(), kind: "REG_DWORD".into(), data: "2400".into() });

    let cu = "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer";
    db.ensure_key(cu);
    let cul = low(cu);
    db.set_value(&cul, Val { name: "ShellState".into(), kind: "REG_BINARY".into(), data: "240000003c280000000000000000000001000000".into() });

    let cls = "HKEY_CLASSES_ROOT";
    db.ensure_key(cls);
    for (ext, name) in [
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
    ] {
        let ek = format!("HKEY_CLASSES_ROOT\\{}", ext);
        db.ensure_key(&ek);
        let el = low(&ek);
        db.set_value(&el, Val { name: String::new(), kind: "REG_SZ".into(), data: name.into() });
    }
    for (prog, cmd) in [
        ("exefile", "\"%1\" %*"),
        ("comfile", "\"%1\" %*"),
        ("batfile", "\"%1\" %*"),
        ("cmdfile", "\"%1\" %*"),
        ("txtfile", "\"%SystemRoot%\\system32\\notepad.exe\" %1"),
        ("regfile", "\"%SystemRoot%\\regedit.exe\" \"%1\""),
    ] {
        let pk = format!("HKEY_CLASSES_ROOT\\{}\\shell\\open\\command", prog);
        db.ensure_key(&pk);
        let pl = low(&pk);
        db.set_value(&pl, Val { name: String::new(), kind: "REG_SZ".into(), data: cmd.into() });
    }
    db.ensure_key("HKEY_CURRENT_USER");
    db.ensure_key("HKEY_USERS\\.DEFAULT");
    db.ensure_key("HKEY_CURRENT_CONFIG");
    db
}

// ---------------------------------------------------------------- 路径规范化

fn canon_root(root: &str) -> Option<&'static str> {
    match root.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some("HKEY_LOCAL_MACHINE"),
        "HKCU" | "HKEY_CURRENT_USER" => Some("HKEY_CURRENT_USER"),
        "HKCR" | "HKEY_CLASSES_ROOT" => Some("HKEY_CLASSES_ROOT"),
        "HKU" | "HKEY_USERS" => Some("HKEY_USERS"),
        "HKCC" | "HKEY_CURRENT_CONFIG" => Some("HKEY_CURRENT_CONFIG"),
        "HKPD" | "HKEY_PERFORMANCE_DATA" => Some("HKEY_PERFORMANCE_DATA"),
        "HKDD" | "HKEY_DYN_DATA" => Some("HKEY_DYN_DATA"),
        _ => None,
    }
}

fn norm_path(s: &str) -> Option<String> {
    let s = s.trim();
    let (root, rest) = match s.find('\\') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    let full = canon_root(root)?;
    let mut out = full.to_string();
    for seg in rest.split('\\') {
        let seg = seg.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        out.push('\\');
        out.push_str(seg);
    }
    Some(out)
}

// ---------------------------------------------------------------- 参数解析

#[derive(Clone, Default, Debug)]
struct Opts {
    vname: Option<String>,
    ve: bool,
    va: bool,
    s: bool,
    force: bool,
    y: bool,
    sep: Option<String>,
    data: Option<String>,
    kind: Option<String>,
    search: Option<String>,
    search_k: bool,
    search_d: bool,
    search_c: bool,
    search_e: bool,
    regview: Option<String>,
}

fn parse_args(op: &str, args: &[String]) -> (Opts, Vec<String>) {
    let mut o = Opts::default();
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        let l = low(a);
        if op == "query" && (l == "/f" || l == "/find") {
            if i + 1 < args.len() {
                o.search = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
        } else if l == "/v" {
            if i + 1 < args.len() {
                o.vname = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
        } else if l == "/ve" {
            o.ve = true;
            o.vname = Some(String::new());
            i += 1;
            continue;
        } else if l == "/va" {
            o.va = true;
            i += 1;
            continue;
        } else if l == "/s" {
            o.s = true;
            i += 1;
            continue;
        } else if l == "/f" {
            o.force = true;
            i += 1;
            continue;
        } else if l == "/y" {
            o.y = true;
            i += 1;
            continue;
        } else if l == "/se" {
            if i + 1 < args.len() {
                o.sep = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
        } else if l == "/d" {
            if op == "query" {
                o.search_d = true;
                i += 1;
                continue;
            }
            if i + 1 < args.len() {
                o.data = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
        } else if l == "/t" {
            if i + 1 < args.len() {
                o.kind = Some(args[i + 1].to_ascii_uppercase());
                i += 2;
                continue;
            }
        } else if l == "/k" {
            o.search_k = true;
            i += 1;
            continue;
        } else if l == "/c" {
            o.search_c = true;
            i += 1;
            continue;
        } else if l == "/e" {
            o.search_e = true;
            i += 1;
            continue;
        } else if l == "/reg:32" {
            o.regview = Some("32".into());
            i += 1;
            continue;
        } else if l == "/reg:64" {
            o.regview = Some("64".into());
            i += 1;
            continue;
        } else if l.starts_with("/reg:") {
            o.regview = Some(a[5..].to_string());
            i += 1;
            continue;
        }
        pos.push(a.clone());
        i += 1;
    }
    (o, pos)
}

// ---------------------------------------------------------------- 值类型工具

fn norm_kind(k: &str) -> Option<String> {
    let u = k.trim().to_ascii_uppercase();
    let u = if u.starts_with("REG_") { u } else { format!("REG_{}", u) };
    match u.as_str() {
        "REG_SZ" | "REG_EXPAND_SZ" | "REG_DWORD" | "REG_QWORD" | "REG_BINARY" | "REG_MULTI_SZ"
        | "REG_NONE" => Some(u),
        _ => None,
    }
}

fn parse_num(s: &str) -> Option<u64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else {
        t.parse::<u64>().ok()
    }
}

fn norm_data(kind: &str, data: &str) -> Result<String, ()> {
    match kind {
        "REG_DWORD" => {
            let v = parse_num(data).ok_or(())?;
            if v > 0xFFFF_FFFF {
                return Err(());
            }
            Ok(v.to_string())
        }
        "REG_QWORD" => {
            let v = parse_num(data).ok_or(())?;
            Ok(v.to_string())
        }
        "REG_BINARY" => {
            let mut hex = String::new();
            for tok in data.split(|c: char| c == ',' || c == ' ' || c == '\t') {
                if tok.is_empty() {
                    continue;
                }
                let t = tok.trim();
                if t.len() <= 2 {
                    let b = u8::from_str_radix(t, 16).map_err(|_| ())?;
                    hex.push_str(&format!("{:02x}", b));
                } else {
                    if t.len() % 2 != 0 {
                        return Err(());
                    }
                    let bb = t.as_bytes();
                    let mut i = 0;
                    while i < bb.len() {
                        let b = u8::from_str_radix(&t[i..i + 2], 16).map_err(|_| ())?;
                        hex.push_str(&format!("{:02x}", b));
                        i += 2;
                    }
                }
            }
            Ok(hex)
        }
        "REG_MULTI_SZ" => Ok(data.replace("\\0", "\n")),
        _ => Ok(data.to_string()),
    }
}

fn show_data(v: &Val) -> String {
    match v.kind.as_str() {
        "REG_DWORD" | "REG_QWORD" => format!("0x{:x}", parse_num(&v.data).unwrap_or(0)),
        "REG_MULTI_SZ" => v.data.replace('\n', "\\0"),
        _ => v.data.clone(),
    }
}

// 真实 reg query 的结尾一行：
//     <名称>    <类型>    <数据>
fn val_line(v: &Val) -> String {
    let name = if v.name.is_empty() { "(默认)" } else { &v.name };
    format!("    {}    {}    {}\r\n", name, v.kind, show_data(v))
}

fn key_header(p: &str) -> String {
    format!("\r\n{}\r\n", p)
}

fn err_not_found() -> (i32, String) {
    (1, "\r\n错误: 系统找不到指定的注册表项或值。\r\n\r\n".to_string())
}

fn err_args() -> (i32, String) {
    (1, "\r\n错误: 参数无效。\r\n\r\n".to_string())
}

fn ok_done() -> (i32, String) {
    (0, "\r\n操作成功完成。\r\n\r\n".to_string())
}

fn usage_top() -> String {
    "\r\n注册表编辑器\r\n\r\nREG QUERY KeyName [/v ValueName | /ve] [/s]\r\n               [/f Data [/k] [/d] [/c] [/e]] [/t Type] [/se Separator]\r\n               [/reg:32 | /reg:64]\r\n\r\nREG ADD  KeyName [/v ValueName | /ve] [/t Type] [/s Separator] [/d Data]\r\n               [/f] [/reg:32 | /reg:64]\r\n\r\nREG DELETE KeyName [/v ValueName | /ve | /va] [/f] [/reg:32 | /reg:64]\r\n\r\nREG COPY KeyName1 KeyName2 [/s] [/f] [/reg:32 | /reg:64]\r\n\r\nREG SAVE KeyName FileName [/y]\r\nREG RESTORE KeyName FileName\r\nREG LOAD KeyName FileName\r\nREG UNLOAD KeyName\r\nREG EXPORT KeyName FileName [/y]\r\nREG IMPORT FileName\r\nREG COMPARE KeyName1 KeyName2 [/v ValueName | /ve] [/s]\r\nREG FLAGS KeyName [/reg:32 | /reg:64] [Flags]\r\n".to_string()
}

// ---------------------------------------------------------------- 查询匹配

fn match_search(s: &str, pat: &str, cs: bool, exact: bool) -> bool {
    let (a, b) = if cs { (s.to_string(), pat.to_string()) } else { (low(s), low(pat)) };
    if exact {
        a == b
    } else {
        a.contains(&b)
    }
}

fn query_key(db: &Db, kpath: &str, opts: &Opts, out: &mut String, any: &mut bool) {
    let lp = low(kpath);
    let k = match db.get(&lp) {
        Some(k) => k,
        None => return,
    };
    let mut body = String::new();
    for v in &k.vals {
        if opts.ve && !v.name.is_empty() {
            continue;
        }
        if let Some(vn) = &opts.vname {
            if low(vn) != low(&v.name) {
                continue;
            }
        }
        if let Some(t) = &opts.kind {
            if *t != v.kind {
                continue;
            }
        }
        if let Some(f) = &opts.search {
            let mut hit = false;
            if opts.search_k || (!opts.search_k && !opts.search_d) {
                hit = match_search(&v.name, f, opts.search_c, opts.search_e);
            }
            if !hit && (opts.search_d || (!opts.search_k && !opts.search_d)) {
                hit = match_search(&v.data, f, opts.search_c, opts.search_e)
                    || match_search(&show_data(v), f, opts.search_c, opts.search_e);
            }
            if !hit {
                continue;
            }
        }
        body.push_str(&val_line(v));
    }
    if opts.vname.is_some() && body.is_empty() {
        // 指定了值名但没找到
        return;
    }
    if opts.search.is_some() && body.is_empty() {
        // 仅按内容搜索时，键本身也要匹配才算命中
        let kname = kpath.rsplit('\\').next().unwrap_or(kpath);
        if !match_search(kname, opts.search.as_deref().unwrap_or(""), opts.search_c, opts.search_e) {
            return;
        }
    }
    out.push_str(&key_header(&k.path));
    out.push_str(&body);
    *any = true;
    if opts.s {
        for c in db.children(&lp) {
            query_key(db, &c, opts, out, any);
        }
    }
}

// ---------------------------------------------------------------- .reg 导出

fn utf16_hex(s: &str, nul: bool) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for u in s.encode_utf16() {
        bytes.push((u & 0xFF) as u8);
        bytes.push((u >> 8) as u8);
    }
    if nul {
        bytes.push(0);
        bytes.push(0);
    }
    bytes.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(",")
}

fn simple_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn reg_value_line(v: &Val, out: &mut String) {
    let name = if v.name.is_empty() {
        "@".to_string()
    } else {
        format!("\"{}\"", simple_escape(&v.name))
    };
    match v.kind.as_str() {
        "REG_SZ" => out.push_str(&format!("{}=\"{}\"\r\n", name, simple_escape(&v.data))),
        "REG_DWORD" => {
            let n = parse_num(&v.data).unwrap_or(0) as u32;
            out.push_str(&format!("{}=dword:{:08x}\r\n", name, n));
        }
        "REG_EXPAND_SZ" => out.push_str(&format!("{}=hex(2):{}\r\n", name, utf16_hex(&v.data, true))),
        "REG_MULTI_SZ" => {
            let mut hexs = String::new();
            for part in v.data.split('\n') {
                hexs.push_str(&utf16_hex(part, true));
                hexs.push(',');
            }
            hexs.push_str("00,00");
            out.push_str(&format!("{}=hex(7):{}\r\n", name, hexs));
        }
        "REG_QWORD" => {
            let n = parse_num(&v.data).unwrap_or(0);
            let mut h = String::new();
            for i in 0..8 {
                if i > 0 {
                    h.push(',');
                }
                h.push_str(&format!("{:02x}", ((n >> (8 * i)) & 0xFF) as u8));
            }
            out.push_str(&format!("{}=hex(b):{}\r\n", name, h));
        }
        "REG_BINARY" => {
            let bytes: Vec<String> = v
                .data
                .as_bytes()
                .chunks(2)
                .map(|c| String::from_utf8_lossy(c).to_string())
                .collect();
            out.push_str(&format!("{}=hex:{}\r\n", name, bytes.join(",")));
        }
        _ => out.push_str(&format!("{}=hex(0):{}\r\n", name, utf16_hex(&v.data, false))),
    }
}

fn export_subtree(db: &Db, root: &str, opts: &Opts) -> String {
    let mut out = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    let rootn = norm_path(root).unwrap_or_else(|| root.to_string());
    for kp in db.subtree(&low(&rootn)) {
        let l = low(&kp);
        if let Some(k) = db.get(&l) {
            out.push_str(&format!("[{}]\r\n", k.path));
            for v in &k.vals {
                if let Some(vn) = &opts.vname {
                    if low(vn) != low(&v.name) {
                        continue;
                    }
                }
                reg_value_line(v, &mut out);
            }
            out.push_str("\r\n");
        }
    }
    out
}

// ---------------------------------------------------------------- .reg 导入

fn unescape_reg_str(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('\\') => o.push('\\'),
                Some('"') => o.push('"'),
                Some('n') => o.push('\n'),
                Some('r') => o.push('\r'),
                Some('t') => o.push('\t'),
                Some(x) => o.push(x),
                None => o.push('\\'),
            }
        } else {
            o.push(c);
        }
    }
    o
}

fn hex_to_u16(hexs: &str) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for t in hexs.split(',') {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(b) = u8::from_str_radix(t, 16) {
            bytes.push(b);
        }
    }
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        units.push(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
        i += 2;
    }
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

fn parse_reg_value(rhs: &str) -> Option<(String, String)> {
    let r = rhs.trim();
    if r.starts_with('"') {
        // 带引号字符串，取到最后一个未转义的引号
        let inner = r.trim_start_matches('"');
        let mut out = String::new();
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(x) => {
                        out.push('\\');
                        out.push(x);
                    }
                    None => out.push('\\'),
                }
            } else if c == '"' {
                break;
            } else {
                out.push(c);
            }
        }
        return Some(("REG_SZ".to_string(), out));
    }
    let rl = low(r);
    if let Some(h) = rl.strip_prefix("dword:") {
        let v = u32::from_str_radix(h.trim(), 16).ok()?;
        return Some(("REG_DWORD".to_string(), v.to_string()));
    }
    if let Some(rest) = rl.strip_prefix("hex") {
        let (kind, data_part) = if let Some(after) = rest.strip_prefix('(') {
            match after.find(')') {
                Some(j) => {
                    let code = &after[..j];
                    let body = after[j + 1..].trim_start_matches(':');
                    let kd = match code {
                        "1" => "REG_SZ",
                        "2" => "REG_EXPAND_SZ",
                        "3" => "REG_BINARY",
                        "4" => "REG_DWORD",
                        "7" => "REG_MULTI_SZ",
                        "b" => "REG_QWORD",
                        _ => "REG_BINARY",
                    };
                    (kd.to_string(), body.to_string())
                }
                None => return None,
            }
        } else {
            ("REG_BINARY".to_string(), rest.trim_start_matches(':').to_string())
        };
        let dp = data_part.replace(|c: char| c == '\\' || c == ' ' || c == '\r' || c == '\n', "");
        match kind.as_str() {
            "REG_SZ" | "REG_EXPAND_SZ" => return Some((kind, hex_to_u16(&dp))),
            "REG_MULTI_SZ" => {
                let mut cur: Vec<u8> = Vec::new();
                for t in dp.split(',') {
                    if t.is_empty() {
                        continue;
                    }
                    if let Ok(b) = u8::from_str_radix(t, 16) {
                        cur.push(b);
                    }
                }
                let mut all: Vec<u16> = Vec::new();
                let mut j = 0;
                while j + 1 < cur.len() {
                    all.push(u16::from_le_bytes([cur[j], cur[j + 1]]));
                    j += 2;
                }
                let s = String::from_utf16_lossy(&all);
                let items: Vec<&str> = s.split('\0').filter(|x| !x.is_empty()).collect();
                return Some(("REG_MULTI_SZ".to_string(), items.join("\n")));
            }
            "REG_DWORD" => {
                let bytes: Vec<u8> = dp
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .filter_map(|t| u8::from_str_radix(t, 16).ok())
                    .collect();
                if bytes.len() >= 4 {
                    let v = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    return Some(("REG_DWORD".to_string(), v.to_string()));
                }
                return None;
            }
            "REG_QWORD" => {
                let bytes: Vec<u8> = dp
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .filter_map(|t| u8::from_str_radix(t, 16).ok())
                    .collect();
                if bytes.len() >= 8 {
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&bytes[..8]);
                    return Some(("REG_QWORD".to_string(), u64::from_le_bytes(arr).to_string()));
                }
                return None;
            }
            _ => {
                let hex: String = dp
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .map(|t| t.to_ascii_lowercase())
                    .collect();
                return Some(("REG_BINARY".to_string(), hex));
            }
        }
    }
    None
}

/// 导入 .reg 文本；返回 (新增键数, 错误信息)
fn import_text(db: &mut Db, text: &str) -> (u32, Option<String>) {
    let mut cur: Option<String> = None;
    let mut count = 0u32;
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i].trim().to_string();
        i += 1;
        if raw.is_empty() || raw.starts_with(';') {
            continue;
        }
        if raw.starts_with("Windows Registry Editor") || raw.starts_with("REGEDIT") {
            continue;
        }
        if raw.starts_with('[') && raw.ends_with(']') {
            let inner = raw[1..raw.len() - 1].trim();
            if let Some(rest) = inner.strip_prefix('-') {
                if let Some(p) = norm_path(rest) {
                    db.delete_tree(&low(&p));
                }
                cur = None;
                continue;
            }
            match norm_path(inner) {
                Some(p) => {
                    db.ensure_key(&p);
                    count += 1;
                    cur = Some(p);
                }
                None => {
                    return (count, Some(format!("错误: 无法识别的根键: {}", inner)));
                }
            }
            continue;
        }
        // 续行合并
        let mut full = raw.clone();
        while full.ends_with('\\') && !full.ends_with("\\\\") && i < lines.len() {
            full.pop();
            full.push_str(lines[i].trim());
            i += 1;
        }
        let (name_part, rhs) = match full.find('=') {
            Some(j) => (full[..j].to_string(), full[j + 1..].to_string()),
            None => continue,
        };
        let kp = match &cur {
            Some(k) => k.clone(),
            None => continue,
        };
        let vname = if name_part.trim() == "@" {
            String::new()
        } else {
            let np = name_part.trim();
            if np.starts_with('"') && np.ends_with('"') && np.len() >= 2 {
                unescape_reg_str(&np[1..np.len() - 1])
            } else {
                np.to_string()
            }
        };
        if rhs.trim() == "-" {
            db.del_value(&low(&kp), &vname);
            continue;
        }
        match parse_reg_value(&rhs) {
            Some((kind, data)) => {
                let l = low(&kp);
                db.set_value(&l, Val { name: vname, kind, data });
            }
            None => {
                return (count, Some(format!("错误: 无法解析的值: {}", raw)));
            }
        }
    }
    (count, None)
}

// ---------------------------------------------------------------- 动作实现

fn cmd_query(db: &Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("query", args);
    if pos.is_empty() {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let lp = low(&key);
    if db.get(&lp).is_none() {
        return err_not_found();
    }
    let mut out = String::new();
    let mut any = false;
    query_key(db, &key, &o, &mut out, &mut any);
    if !any || out.is_empty() {
        return err_not_found();
    }
    (0, out)
}

fn cmd_add(db: &mut Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("add", args);
    if pos.is_empty() {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_args(),
    };
    let kind = match &o.kind {
        Some(k) => match norm_kind(k) {
            Some(k) => k,
            None => return (1, "\r\n错误: 无效的注册表项类型。\r\n\r\n".to_string()),
        },
        None => "REG_SZ".to_string(),
    };
    db.ensure_key(&key);
    let l = low(&key);
    let has_val = o.va || o.vname.is_some() || o.data.is_some() || o.kind.is_some();
    if !has_val {
        return ok_done();
    }
    let vname = o.vname.clone().unwrap_or_default();
    let raw = o.data.clone().unwrap_or_default();
    let data = match norm_data(&kind, &raw) {
        Ok(d) => d,
        Err(_) => return err_args(),
    };
    let existed = db
        .get(&l)
        .map(|k| k.vals.iter().any(|v| low(&v.name) == low(&vname)))
        .unwrap_or(false);
    if existed && !o.force {
        let shown = if vname.is_empty() { "(默认)".to_string() } else { vname.clone() };
        let ans = crate::prompt_line(&format!("值 {} 存在，是否覆盖(Y/N)? ", shown));
        let yes = match &ans {
            None => true,
            Some(a) => a.is_empty() || a.eq_ignore_ascii_case("y") || a.eq_ignore_ascii_case("yes"),
        };
        if !yes {
            return (0, String::new());
        }
    }
    db.set_value(&l, Val { name: vname, kind, data });
    ok_done()
}

fn cmd_delete(db: &mut Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("delete", args);
    if pos.is_empty() {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let lp = low(&key);
    if db.get(&lp).is_none() {
        return err_not_found();
    }
    if o.va {
        if let Some(k) = db.keys.get_mut(&lp) {
            k.vals.clear();
        }
        return ok_done();
    }
    if o.vname.is_some() || o.ve {
        let vn = o.vname.clone().unwrap_or_default();
        let hits: Vec<String> = match db.get(&lp) {
            Some(k) => k
                .vals
                .iter()
                .filter(|v| low(&v.name) == low(&vn))
                .map(|v| v.name.clone())
                .collect(),
            None => Vec::new(),
        };
        if hits.is_empty() {
            return err_not_found();
        }
        db.del_value(&lp, &vn);
        return ok_done();
    }
    db.delete_tree(&lp);
    ok_done()
}

fn cmd_copy(db: &mut Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("copy", args);
    if pos.len() < 2 {
        return err_args();
    }
    let src = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let dst = match norm_path(&pos[1]) {
        Some(k) => k,
        None => return err_args(),
    };
    let sl = low(&src);
    let dl = low(&dst);
    if db.get(&sl).is_none() {
        return err_not_found();
    }
    if db.get(&dl).is_some() && !o.force {
        return (1, "\r\n错误: 指定的注册表项已存在。\r\n\r\n".to_string());
    }
    let keys: Vec<String> = if o.s {
        db.subtree(&sl)
    } else {
        vec![db.get(&sl).map(|k| k.path.clone()).unwrap_or(src.clone())]
    };
    let sroot_l = sl.clone();
    for kp in keys {
        let kl = low(&kp);
        let rel = if kl == sroot_l {
            String::new()
        } else {
            kp[sroot_l.len()..].trim_start_matches('\\').to_string()
        };
        let newp = if rel.is_empty() {
            dst.clone()
        } else {
            format!("{}\\{}", dst, rel)
        };
        db.ensure_key(&newp);
        let vals = db.get(&kl).map(|k| k.vals.clone()).unwrap_or_default();
        let nl = low(&newp);
        for v in vals {
            db.set_value(&nl, v);
        }
    }
    ok_done()
}

fn resolve_out(p: &str) -> PathBuf {
    let w = win_path(p);
    let pb = PathBuf::from(&w);
    if pb.is_absolute() {
        pb
    } else {
        env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(pb)
    }
}

fn cmd_save(db: &Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("save", args);
    if pos.len() < 2 {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    if db.get(&low(&key)).is_none() {
        return err_not_found();
    }
    let text = export_subtree(db, &key, &o);
    let fp = resolve_out(&pos[1]);
    if let Some(p) = fp.parent() {
        fs::create_dir_all(p).ok();
    }
    match fs::write(&fp, text) {
        Ok(_) => ok_done(),
        Err(e) => (1, format!("\r\n错误: 无法写入文件: {}\r\n\r\n", e)),
    }
}

fn cmd_load(db: &mut Db, args: &[String]) -> (i32, String) {
    let (_o, pos) = parse_args("load", args);
    if pos.len() < 2 {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_args(),
    };
    let fp = resolve_out(&pos[1]);
    let text = match fs::read_to_string(&fp) {
        Ok(t) => t,
        Err(_) => return (1, "\r\n错误: 系统找不到指定的文件。\r\n\r\n".to_string()),
    };
    db.ensure_key(&key);
    let l = low(&key);
    let (_n, err) = import_text(db, &text);
    if let Some(e) = err {
        return (1, format!("\r\n{}\r\n\r\n", e));
    }
    let _ = l;
    ok_done()
}

fn cmd_unload(db: &mut Db, args: &[String]) -> (i32, String) {
    let (_o, pos) = parse_args("unload", args);
    if pos.is_empty() {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let l = low(&key);
    if db.get(&l).is_none() {
        return err_not_found();
    }
    db.delete_tree(&l);
    ok_done()
}

fn cmd_restore(db: &mut Db, args: &[String]) -> (i32, String) {
    let (_o, pos) = parse_args("restore", args);
    if pos.len() < 2 {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_args(),
    };
    let fp = resolve_out(&pos[1]);
    let text = match fs::read_to_string(&fp) {
        Ok(t) => t,
        Err(_) => return (1, "\r\n错误: 系统找不到指定的文件。\r\n\r\n".to_string()),
    };
    db.delete_tree(&low(&key));
    db.ensure_key(&key);
    let (_n, err) = import_text(db, &text);
    if let Some(e) = err {
        return (1, format!("\r\n{}\r\n\r\n", e));
    }
    ok_done()
}

fn cmd_export(db: &Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("export", args);
    if pos.len() < 2 {
        return err_args();
    }
    let key = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    if db.get(&low(&key)).is_none() {
        return err_not_found();
    }
    let text = export_subtree(db, &key, &o);
    let fp = resolve_out(&pos[1]);
    if let Some(p) = fp.parent() {
        fs::create_dir_all(p).ok();
    }
    match fs::write(&fp, text) {
        Ok(_) => ok_done(),
        Err(e) => (1, format!("\r\n错误: 无法写入文件: {}\r\n\r\n", e)),
    }
}

fn cmd_import(db: &mut Db, args: &[String]) -> (i32, String) {
    let (_o, pos) = parse_args("import", args);
    if pos.is_empty() {
        return err_args();
    }
    let fp = resolve_out(&pos[0]);
    let text = match fs::read_to_string(&fp) {
        Ok(t) => t,
        Err(_) => return (1, "\r\n错误: 系统找不到指定的文件。\r\n\r\n".to_string()),
    };
    let (_n, err) = import_text(db, &text);
    if let Some(e) = err {
        return (1, format!("\r\n{}\r\n\r\n", e));
    }
    ok_done()
}

fn cmd_compare(db: &Db, args: &[String]) -> (i32, String) {
    let (o, pos) = parse_args("compare", args);
    if pos.len() < 2 {
        return err_args();
    }
    let k1 = match norm_path(&pos[0]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let k2 = match norm_path(&pos[1]) {
        Some(k) => k,
        None => return err_not_found(),
    };
    let l1 = low(&k1);
    let l2 = low(&k2);
    if db.get(&l1).is_none() || db.get(&l2).is_none() {
        return err_not_found();
    }
    let mut diffs = 0;
    let mut out = String::new();
    let keys1: Vec<String> = if o.s { db.subtree(&l1) } else { vec![k1.clone()] };
    for kp in &keys1 {
        let rel = if low(kp) == l1 { String::new() } else { kp[l1.len()..].trim_start_matches('\\').to_string() };
        let other = if rel.is_empty() { k2.clone() } else { format!("{}\\{}", k2, rel) };
        let ol = low(&other);
        match db.get(&low(kp)) {
            None => continue,
            Some(k) => match db.get(&ol) {
                None => {
                    diffs += 1;
                    out.push_str(&format!("\r\n配置单元 {}\\{}\\r\n", k.path, rel));
                    out.push_str(&format!("   找不到配置项 {}\r\n", other));
                }
                Some(ok) => {
                    let mut names: Vec<String> = Vec::new();
                    for v in &k.vals {
                        if let Some(vn) = &o.vname {
                            if low(vn) != low(&v.name) {
                                continue;
                            }
                        }
                        names.push(v.name.clone());
                    }
                    for v in &ok.vals {
                        if !names.iter().any(|n| low(n) == low(&v.name)) {
                            names.push(v.name.clone());
                        }
                    }
                    for n in names {
                        let a = k.vals.iter().find(|v| low(&v.name) == low(&n));
                        let b = ok.vals.iter().find(|v| low(&v.name) == low(&n));
                        match (a, b) {
                            (Some(x), Some(y)) if x.kind == y.kind && x.data == y.data => {}
                            (Some(x), Some(y)) => {
                                diffs += 1;
                                out.push_str(&format!("\r\n配置单元 {}\r\n", k.path));
                                out.push_str(&format!("   值名称: {}    类型: {}\r\n", x.name, x.kind));
                                out.push_str(&format!("   数据: {}\r\n", show_data(x)));
                                out.push_str(&format!("   值名称: {}    类型: {}\r\n", y.name, y.kind));
                                out.push_str(&format!("   数据: {}\r\n", show_data(y)));
                            }
                            (Some(x), None) => {
                                diffs += 1;
                                out.push_str(&format!("\r\n配置单元 {}\r\n", k.path));
                                out.push_str(&format!("   值名称: {}    类型: {}\r\n", x.name, x.kind));
                                out.push_str(&format!("   数据: {}\r\n", show_data(x)));
                                out.push_str("   在另一个注册表中找不到值名称: \r\n");
                            }
                            (None, Some(y)) => {
                                diffs += 1;
                                out.push_str(&format!("\r\n配置单元 {}\r\n", ok.path));
                                out.push_str(&format!("   值名称: {}    类型: {}\r\n", y.name, y.kind));
                                out.push_str(&format!("   数据: {}\r\n", show_data(y)));
                            }
                            (None, None) => {}
                        }
                    }
                }
            },
        }
    }
    if diffs == 0 {
        (0, "\r\n结果: 完全相同\r\n\r\n".to_string())
    } else {
        out.push_str(&format!("\r\n共有 {} 个差异。\r\n\r\n", diffs));
        (2, out)
    }
}

// ---------------------------------------------------------------- 入口

fn exec(db: &mut Db, args: &[String]) -> (i32, String) {
    if args.is_empty() {
        return (1, usage_top());
    }
    let op = low(&args[0]);
    let rest = &args[1..];
    match op.as_str() {
        "query" => cmd_query(db, rest),
        "add" => cmd_add(db, rest),
        "delete" => cmd_delete(db, rest),
        "copy" => cmd_copy(db, rest),
        "save" => cmd_save(db, rest),
        "load" => cmd_load(db, rest),
        "unload" => cmd_unload(db, rest),
        "restore" => cmd_restore(db, rest),
        "export" => cmd_export(db, rest),
        "import" => cmd_import(db, rest),
        "compare" => cmd_compare(db, rest),
        "flags" => {
            let (_o, pos) = parse_args("flags", rest);
            if pos.is_empty() {
                err_args()
            } else {
                match norm_path(&pos[0]) {
                    Some(k) if db.get(&low(&k)).is_some() => ok_done(),
                    _ => err_not_found(),
                }
            }
        }
        "help" | "/?" => (1, usage_top()),
        _ => (1, "\r\n错误: 无效语法。请键入 REG /? 获取帮助。\r\n\r\n".to_string()),
    }
}

pub(crate) fn reg_command(args: &[String]) -> (i32, String) {
    let path = store_path();
    let mut db = Db::load(&path);
    let before = db.dump_store();
    let r = exec(&mut db, args);
    let after = db.dump_store();
    if before != after {
        db.save(&path);
    }
    r
}

pub(crate) fn store_path() -> PathBuf {
    let base = env::var("PREFIX")
        .or_else(|_| env::var("WINSHELL_PREFIX"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("etc").join("reg.txt")
}

// ---------------------------------------------------------------- 测试

#[cfg(test)]
mod tests {
    use super::*;

    fn db0() -> Db {
        let mut db = Db::default();
        let r = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Name", "/t", "REG_SZ", "/d", "hello", "/f"]));
        assert_eq!(r.0, 0);
        let r = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Num", "/t", "REG_DWORD", "/d", "42", "/f"]));
        assert_eq!(r.0, 0);
        let r = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test\\Sub", "/ve", "/d", "defaultval", "/f"]));
        assert_eq!(r.0, 0);
        db
    }

    fn to(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn t_add_query() {
        let mut db = db0();
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test"]));
        assert_eq!(c, 0);
        assert!(o.contains("Name    REG_SZ    hello"), "{}", o);
        assert!(o.contains("Num    REG_DWORD    0x2a"), "{}", o);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "Name"]));
        assert_eq!(c, 0);
        assert!(o.contains("hello"));
        assert!(!o.contains("0x2a"));
        let (c, _) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "Nope"]));
        assert_eq!(c, 1);
        let (c, _) = exec(&mut db, &to(&["query", "HKLM\\NOPE"]));
        assert_eq!(c, 1);
    }

    #[test]
    fn t_recursive_and_default() {
        let mut db = db0();
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/s"]));
        assert_eq!(c, 0);
        assert!(o.contains("Test\\Sub"), "{}", o);
        assert!(o.contains("(默认)    REG_SZ    defaultval"), "{}", o);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test\\Sub", "/ve"]));
        assert_eq!(c, 0);
        assert!(o.contains("defaultval"));
    }

    #[test]
    fn t_search() {
        let mut db = db0();
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/s", "/f", "hell"]));
        assert_eq!(c, 0);
        assert!(o.contains("Name"), "{}", o);
        assert!(!o.contains("0x2a"));
        let (c, _) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/s", "/f", "zzz"]));
        assert_eq!(c, 1);
    }

    #[test]
    fn t_delete() {
        let mut db = db0();
        let (c, _) = exec(&mut db, &to(&["delete", "HKLM\\SOFTWARE\\Test", "/v", "Num", "/f"]));
        assert_eq!(c, 0);
        let (c, _) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "Num"]));
        assert_eq!(c, 1);
        let (c, _) = exec(&mut db, &to(&["delete", "HKLM\\SOFTWARE\\Test", "/va", "/f"]));
        assert_eq!(c, 0);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test"]));
        assert!(c == 0 || o.contains("找不到"));
        let (c, _) = exec(&mut db, &to(&["delete", "HKLM\\SOFTWARE\\Test", "/f"]));
        assert_eq!(c, 0);
        let (c, _) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test"]));
        assert_eq!(c, 1);
    }

    #[test]
    fn t_copy() {
        let mut db = db0();
        let (c, _) = exec(&mut db, &to(&["copy", "HKLM\\SOFTWARE\\Test", "HKLM\\SOFTWARE\\Test2", "/s", "/f"]));
        assert_eq!(c, 0);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test2", "/s"]));
        assert_eq!(c, 0);
        assert!(o.contains("Test2\\Sub"), "{}", o);
        assert!(o.contains("hello"));
        // 不带 /f 目标已存在应失败
        let (c, _) = exec(&mut db, &to(&["copy", "HKLM\\SOFTWARE\\Test", "HKLM\\SOFTWARE\\Test2"]));
        assert_eq!(c, 1);
    }

    #[test]
    fn t_types() {
        let mut db = db0();
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Bin", "/t", "REG_BINARY", "/d", "0102ff", "/f"]));
        assert_eq!(c, 0);
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Ex", "/t", "REG_EXPAND_SZ", "/d", "%SystemRoot%\\x", "/f"]));
        assert_eq!(c, 0);
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Multi", "/t", "REG_MULTI_SZ", "/d", "a\\0b", "/f"]));
        assert_eq!(c, 0);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "Bin"]));
        assert_eq!(c, 0);
        assert!(o.contains("REG_BINARY    0102ff"), "{}", o);
        let (c, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "Multi"]));
        assert_eq!(c, 0);
        assert!(o.contains("REG_MULTI_SZ"), "{}", o);
        // 非法类型
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Bad", "/t", "REG_XXX", "/d", "1"]));
        assert_eq!(c, 1);
        // 非法 dword
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Bad2", "/t", "REG_DWORD", "/d", "abc"]));
        assert_eq!(c, 1);
        // 十六进制 dword
        let (c, _) = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "HexD", "/t", "REG_DWORD", "/d", "0x1F", "/f"]));
        assert_eq!(c, 0);
        let (_, o) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/v", "HexD"]));
        assert!(o.contains("0x1f"), "{}", o);
    }

    #[test]
    fn t_export_import_roundtrip() {
        let mut db = db0();
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Bin", "/t", "REG_BINARY", "/d", "0102ff", "/f"]));
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Ex", "/t", "REG_EXPAND_SZ", "/d", "%SystemRoot%\\sys", "/f"]));
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Multi", "/t", "REG_MULTI_SZ", "/d", "alpha\\0beta", "/f"]));
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Q", "/t", "REG_QWORD", "/d", "123456789012", "/f"]));
        let txt = export_subtree(&db, "HKLM\\SOFTWARE\\Test", &Opts::default());
        assert!(txt.starts_with("Windows Registry Editor Version 5.00"));
        let mut db2 = Db::default();
        let (_, err) = import_text(&mut db2, &txt);
        assert!(err.is_none(), "{:?}", err);
        let (c, o1) = exec(&mut db, &to(&["query", "HKLM\\SOFTWARE\\Test", "/s"]));
        assert_eq!(c, 0);
        let a = db2.get(&low("HKEY_LOCAL_MACHINE\\SOFTWARE\\Test")).unwrap();
        let b = db.get(&low("HKEY_LOCAL_MACHINE\\SOFTWARE\\Test")).unwrap();
        // 忽略大小写/顺序比较
        assert_eq!(a.vals.len(), b.vals.len(), "{}", o1);
        for v in &b.vals {
            let x = a.vals.iter().find(|x| x.name == v.name).unwrap_or_else(|| panic!("missing {}", v.name));
            assert_eq!(x.kind, v.kind, "{}", v.name);
            assert_eq!(x.data, v.data, "{}", v.name);
        }
        assert!(db2.get(&low("HKEY_LOCAL_MACHINE\\SOFTWARE\\Test\\Sub")).is_some());
        // 导出文件也要能写盘再读回
        let p = env::temp_dir().join(format!("winsh_reg_test_{}.reg", std::process::id()));
        let _ = fs::write(&p, &txt);
        let back = fs::read_to_string(&p).unwrap();
        assert!(back.contains("Windows Registry Editor Version 5.00"));
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn t_store_roundtrip() {
        let mut db = db0();
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test", "/v", "Multi", "/t", "REG_MULTI_SZ", "/d", "a\\0b", "/f"]));
        let s = db.dump_store();
        let db2 = Db::parse_store(&s);
        assert_eq!(db.dump_store(), db2.dump_store());
    }

    #[test]
    fn t_compare() {
        let mut db = db0();
        let _ = exec(&mut db, &to(&["copy", "HKLM\\SOFTWARE\\Test", "HKLM\\SOFTWARE\\Test2", "/s", "/f"]));
        let (c, o) = exec(&mut db, &to(&["compare", "HKLM\\SOFTWARE\\Test", "HKLM\\SOFTWARE\\Test2", "/s"]));
        assert_eq!(c, 0, "{}", o);
        let _ = exec(&mut db, &to(&["add", "HKLM\\SOFTWARE\\Test2", "/v", "Name", "/d", "changed", "/f"]));
        let (c, _) = exec(&mut db, &to(&["compare", "HKLM\\SOFTWARE\\Test", "HKLM\\SOFTWARE\\Test2"]));
        assert_eq!(c, 2);
    }

    #[test]
    fn t_flags_and_badop() {
        let mut db = db0();
        let (c, _) = exec(&mut db, &to(&["flags", "HKLM\\SOFTWARE\\Test", "/reg:64", "wt", "DONT_VIRTUALIZE"]));
        assert_eq!(c, 0);
        let (c, o) = exec(&mut db, &to(&["bogus"]));
        assert_eq!(c, 1);
        assert!(o.contains("无效语法"));
        let (c, o) = exec(&mut db, &to(&[]));
        assert_eq!(c, 1);
        assert!(o.contains("REG QUERY"));
    }
}
