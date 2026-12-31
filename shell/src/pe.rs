//! 极简 PE/COFF 解析器（用于 winkrnl 用户态 .sys 宿主与 peinfo/pelist）。
//! 支持 PE32 / PE32+，解析机器类型、子系统、入口 RVA、映像基址、节表、
//! 导出表（名字列表）与导入表（DLL 名列表）。

use super::*;

#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub vsize: u32,
    pub va: u32,
    pub raw_size: u32,
    pub raw_ptr: u32,
    pub chars: u32,
}

#[derive(Clone, Debug, Default)]
pub struct PeInfo {
    pub machine: u16,
    pub is64: bool,
    pub subsystem: u16,
    pub entry_rva: u32,
    pub image_base: u64,
    pub size_of_image: u32,
    pub chars: u16,
    pub sections: Vec<Section>,
    pub exports: Vec<String>,
    pub imports: Vec<String>,
    pub timestamp: u32,
}

pub fn machine_name(m: u16) -> &'static str {
    match m {
        0x014c => "x86 (I386)",
        0x8664 => "x64 (AMD64)",
        0x01c0 => "ARM",
        0x01c4 => "ARMv7 (Thumb-2)",
        0xaa64 => "ARM64 (AArch64)",
        _ => "未知",
    }
}

pub fn subsystem_name(s: u16) -> &'static str {
    match s {
        1 => "Native (驱动/内核)",
        2 => "Windows GUI",
        3 => "Windows CUI (控制台)",
        9 => "Windows CE",
        10 => "EFI 应用程序",
        16 => "Windows Boot",
        _ => "未知",
    }
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    if o + 2 <= d.len() {
        Some(u16::from_le_bytes([d[o], d[o + 1]]))
    } else {
        None
    }
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    if o + 4 <= d.len() {
        Some(u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]))
    } else {
        None
    }
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    if o + 8 <= d.len() {
        let mut a = [0u8; 8];
        a.copy_from_slice(&d[o..o + 8]);
        Some(u64::from_le_bytes(a))
    } else {
        None
    }
}

fn cstr(d: &[u8], o: usize, max: usize) -> String {
    if o >= d.len() {
        return String::new();
    }
    let end = (o + max).min(d.len());
    let mut s = String::new();
    let mut i = o;
    while i < end && d[i] != 0 {
        s.push(d[i] as char);
        i += 1;
    }
    s
}

fn rva_to_off(sections: &[Section], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        if rva >= s.va && rva < s.va.saturating_add(span) {
            let delta = rva - s.va;
            if delta < s.raw_size {
                return Some((s.raw_ptr + delta) as usize);
            }
        }
    }
    None
}

pub fn parse(data: &[u8]) -> Result<PeInfo, String> {
    if data.len() < 0x40 {
        return Err("文件过小，不是有效 PE".to_string());
    }
    if &data[0..2] != b"MZ" {
        return Err("缺少 MZ 头".to_string());
    }
    let e_lfanew = u32_at(data, 0x3C).ok_or("读取 e_lfanew 越界")? as usize;
    if e_lfanew + 24 > data.len() {
        return Err("e_lfanew 越界".to_string());
    }
    if &data[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return Err("缺少 PE 签名".to_string());
    }
    let coff = e_lfanew + 4;
    let machine = u16_at(data, coff).ok_or("COFF 越界")?;
    let nsec = u16_at(data, coff + 2).ok_or("COFF 越界")? as usize;
    let timestamp = u32_at(data, coff + 4).unwrap_or(0);
    let opt_size = u16_at(data, coff + 16).ok_or("COFF 越界")? as usize;
    let chars = u16_at(data, coff + 18).unwrap_or(0);
    let opt = coff + 20;
    if opt + opt_size > data.len() {
        return Err("可选头越界".to_string());
    }
    let magic = u16_at(data, opt).ok_or("可选头越界")?;
    let is64 = match magic {
        0x20b => true,
        0x10b => false,
        _ => return Err(format!("未知可选头魔数 0x{:x}", magic)),
    };
    let entry_rva = u32_at(data, opt + 16).unwrap_or(0);
    let image_base = if is64 {
        u64_at(data, opt + 24).unwrap_or(0)
    } else {
        u32_at(data, opt + 28).unwrap_or(0) as u64
    };
    let size_of_image = u32_at(data, opt + 56).unwrap_or(0);
    let subsystem = u16_at(data, opt + 68).unwrap_or(0);
    let num_dirs = u32_at(data, if is64 { opt + 108 } else { opt + 92 }).unwrap_or(0) as usize;
    let dir_off = opt + if is64 { 112 } else { 96 };

    let sec_off = opt + opt_size;
    let mut sections: Vec<Section> = Vec::new();
    for i in 0..nsec.min(96) {
        let o = sec_off + i * 40;
        if o + 40 > data.len() {
            break;
        }
        sections.push(Section {
            name: cstr(data, o, 8),
            vsize: u32_at(data, o + 8).unwrap_or(0),
            va: u32_at(data, o + 12).unwrap_or(0),
            raw_size: u32_at(data, o + 16).unwrap_or(0),
            raw_ptr: u32_at(data, o + 20).unwrap_or(0),
            chars: u32_at(data, o + 36).unwrap_or(0),
        });
    }

    let mut exports: Vec<String> = Vec::new();
    let mut imports: Vec<String> = Vec::new();

    if num_dirs > 0 && dir_off + 8 <= data.len() {
        let exp_rva = u32_at(data, dir_off).unwrap_or(0);
        let exp_size = u32_at(data, dir_off + 4).unwrap_or(0);
        if exp_rva != 0 && exp_size != 0 {
            if let Some(eo) = rva_to_off(&sections, exp_rva) {
                let nnames = u32_at(data, eo + 24).unwrap_or(0) as usize;
                let names_rva = u32_at(data, eo + 32).unwrap_or(0);
                if let Some(no) = rva_to_off(&sections, names_rva) {
                    for i in 0..nnames.min(2048) {
                        if let Some(nrva) = u32_at(data, no + i * 4) {
                            if let Some(so) = rva_to_off(&sections, nrva) {
                                let n = cstr(data, so, 128);
                                if !n.is_empty() {
                                    exports.push(n);
                                }
                            }
                        }
                    }
                }
            }
        }
        if num_dirs > 1 && dir_off + 16 <= data.len() {
            let imp_rva = u32_at(data, dir_off + 8).unwrap_or(0);
            if imp_rva != 0 {
                if let Some(mut io) = rva_to_off(&sections, imp_rva) {
                    for _ in 0..256 {
                        if io + 20 > data.len() {
                            break;
                        }
                        let name_rva = u32_at(data, io + 12).unwrap_or(0);
                        let oft = u32_at(data, io).unwrap_or(0);
                        let ft = u32_at(data, io + 16).unwrap_or(0);
                        if name_rva == 0 && oft == 0 && ft == 0 {
                            break;
                        }
                        if let Some(no) = rva_to_off(&sections, name_rva) {
                            let n = cstr(data, no, 128);
                            if !n.is_empty() && !imports.contains(&n) {
                                imports.push(n);
                            }
                        }
                        io += 20;
                    }
                }
            }
        }
    }

    Ok(PeInfo {
        machine,
        is64,
        subsystem,
        entry_rva,
        image_base,
        size_of_image,
        chars,
        sections,
        exports,
        imports,
        timestamp,
    })
}

pub fn describe(p: &PeInfo) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "  PE 类型     : {}{}\r\n",
        if p.is64 { "PE32+ (64 位)" } else { "PE32 (32 位)" },
        if p.chars & 0x2000 != 0 { " · DLL" } else { "" }
    ));
    s.push_str(&format!("  机器类型    : {} (0x{:04x})\r\n", machine_name(p.machine), p.machine));
    s.push_str(&format!("  子系统      : {} ({})\r\n", subsystem_name(p.subsystem), p.subsystem));
    s.push_str(&format!("  入口 RVA    : 0x{:08x}\r\n", p.entry_rva));
    s.push_str(&format!("  映像基址    : 0x{:x}\r\n", p.image_base));
    s.push_str(&format!("  映像大小    : {} 字节\r\n", p.size_of_image));
    s.push_str(&format!("  节数量      : {}\r\n", p.sections.len()));
    for sec in &p.sections {
        s.push_str(&format!(
            "    {:<8} VA=0x{:08x} VSize=0x{:08x} Raw=0x{:08x}@{:08x} Chars=0x{:08x}\r\n",
            sec.name, sec.va, sec.vsize, sec.raw_size, sec.raw_ptr, sec.chars
        ));
    }
    if !p.imports.is_empty() {
        s.push_str(&format!("  导入 DLL ({}): {}\r\n", p.imports.len(), p.imports.join(", ")));
    } else {
        s.push_str("  导入 DLL    : (无)\r\n");
    }
    if !p.exports.is_empty() {
        let head: Vec<String> = p.exports.iter().take(24).cloned().collect();
        s.push_str(&format!(
            "  导出 ({}): {}{}\r\n",
            p.exports.len(),
            head.join(", "),
            if p.exports.len() > 24 { " …" } else { "" }
        ));
    } else {
        s.push_str("  导出        : (无)\r\n");
    }
    s
}

/// `peinfo <file>` 命令：输出 PE 结构信息
pub(crate) fn pe_command(args: &[String]) -> (i32, String) {
    let f = match args.iter().find(|a| !a.starts_with('/') && !a.starts_with('-')) {
        Some(x) => x.clone(),
        None => return (1, "用法: peinfo <文件.exe|.dll|.sys>\r\n".to_string()),
    };
    let p = PathBuf::from(win_path(&f));
    let data = match fs::read(&p) {
        Ok(d) => d,
        Err(_) => return (1, format!("系统找不到指定的文件: {}\r\n", f)),
    };
    match parse(&data) {
        Ok(info) => (
            0,
            format!("\r\n文件: {}  ({} 字节)\r\n{}", f, data.len(), describe(&info)),
        ),
        Err(e) => (1, format!("错误: {} 不是有效的 PE 文件（{}）\r\n", f, e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini_pe(machine: u16, magic: u16) -> Vec<u8> {
        let mut d = vec![0u8; 0x400];
        d[0] = b'M';
        d[1] = b'Z';
        d[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        d[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        d[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        d[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        d[coff + 16..coff + 18].copy_from_slice(&0xE0u16.to_le_bytes()); // opt size
        let opt = coff + 20;
        d[opt..opt + 2].copy_from_slice(&magic.to_le_bytes());
        d[opt + 16..opt + 20].copy_from_slice(&0x1234u32.to_le_bytes()); // entry
        if magic == 0x20b {
            d[opt + 24..opt + 32].copy_from_slice(&0x140000000u64.to_le_bytes());
            d[opt + 56..opt + 60].copy_from_slice(&0x4000u32.to_le_bytes());
            d[opt + 68..opt + 70].copy_from_slice(&1u16.to_le_bytes());
        } else {
            d[opt + 28..opt + 32].copy_from_slice(&0x10000000u32.to_le_bytes());
            d[opt + 56..opt + 60].copy_from_slice(&0x4000u32.to_le_bytes());
            d[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes());
        }
        let sec = opt + 0xE0;
        d[sec..sec + 6].copy_from_slice(b".text\0");
        d[sec + 8..sec + 12].copy_from_slice(&0x200u32.to_le_bytes());
        d[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        d[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        d[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        d
    }

    #[test]
    fn t_parse_x64() {
        let d = mini_pe(0x8664, 0x20b);
        let p = parse(&d).unwrap();
        assert!(p.is64);
        assert_eq!(p.machine, 0x8664);
        assert_eq!(p.entry_rva, 0x1234);
        assert_eq!(p.image_base, 0x140000000);
        assert_eq!(p.subsystem, 1);
        assert_eq!(p.sections.len(), 1);
        assert_eq!(p.sections[0].name, ".text");
        assert_eq!(p.sections[0].va, 0x1000);
        assert_eq!(machine_name(p.machine), "x64 (AMD64)");
        assert_eq!(subsystem_name(p.subsystem), "Native (驱动/内核)");
    }

    #[test]
    fn t_parse_x86() {
        let d = mini_pe(0x14c, 0x10b);
        let p = parse(&d).unwrap();
        assert!(!p.is64);
        assert_eq!(p.machine, 0x14c);
        assert_eq!(p.image_base, 0x10000000);
        assert_eq!(p.subsystem, 3);
    }

    #[test]
    fn t_bad_files() {
        assert!(parse(b"MZ").is_err());
        assert!(parse(&[0u8; 0x80]).is_err());
        let mut d = vec![0u8; 0x80];
        d[0] = b'M';
        d[1] = b'Z';
        d[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        assert!(parse(&d).is_err()); // 没有 PE 签名
    }
}
