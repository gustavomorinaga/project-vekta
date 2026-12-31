//! tools/release/symbols.py: names for the frames of a crash or hang report, from the player's own build. support.rs
//! puts a copy of each report with them into the support package.
//!
//! A frame of the game's own program is written `<module>+0x<offset>` (KZ1HD.exe+0x37deb0, KZ1HD+0x37deb0; the offset
//! is from the module's load address: the RVA on Windows). The name is the symbol of the local executable at or before
//! that offset, read from its own symbol table: on Windows the COFF symbol table the MinGW (lld) link keeps in the PE
//! (the file header's PointerToSymbolTable and NumberOfSymbols, the string table right after it), on Linux the ELF
//! .symtab and .strtab. Nothing else is read and nothing runs. A lifted function's C++ name
//! (_Z13func_0037DE70P11ppu_context) is shown as the function it was lifted from (func_0037DE70); any other name is
//! shown as it is. Frames in other modules, and frames past the end of a section, are left as they are. A build without
//! a symbol table (stripped) gives no names: the report is then copied unchanged.
use crate::errln;
use crate::py::*;
use regex_lite::Regex;

/// What a report calls the game's own program.
const MODULES: [&str; 2] = ["kz1hd.exe", "kz1hd"];

/// Symbols by offset from the module's load address, and the ranges they may cover. The numbers are as wide as sums of
/// a damaged file's fields need.
pub struct Table {
    /// (offset, size, name), in order; size 0: not known (a PE).
    syms: Vec<(i128, i128, String)>,
    /// (start, end) of the executable sections, in order.
    ranges: Vec<(i128, i128)>,
    pub kind: &'static str,
}
impl Table {
    fn new(mut syms: Vec<(i128, i128, String)>, mut ranges: Vec<(i128, i128)>, kind: &'static str) -> Table {
        syms.sort();
        ranges.sort();
        Table { syms, ranges, kind }
    }
    pub fn len(&self) -> usize {
        self.syms.len()
    }
    /// (name, distance) of the symbol at or before off within its section, or None.
    pub fn lookup(&self, off: u64) -> Option<(String, u64)> {
        let off = i128::from(off);
        let i = self.syms.partition_point(|s| s.0 <= off).checked_sub(1)?;
        let (addr, size, name) = &self.syms[i];
        let r = self.ranges.iter().find(|r| r.0 <= off && off < r.1)?;
        if !(r.0 <= *addr && *addr < r.1) || (*size != 0 && off >= addr + size) {
            return None;
        }
        Some((demangle(name), u64::try_from(off - addr).ok()?))
    }
}
/// func_0037DE70 for _Z13func_0037DE70P11ppu_context (and _Z<n><name>v); any other name as it is.
pub fn demangle(name: &str) -> String {
    let short = || {
        let rest = name.strip_prefix("_Z")?;
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (n, rest) = (rest[..digits].parse::<usize>().ok()?, &rest[digits..]);
        let (ident, args) = (rest.get(..n)?, &rest[n..]);
        let good = ident.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        // a lifted function takes one ppu_context* argument (or none)
        (good && ["P11ppu_context", "v"].contains(&args)).then_some(ident)
    };
    short().unwrap_or(name).to_string()
}

/// The fields of a file that may be damaged: None past its end.
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn get(&self, at: u128, n: usize) -> Option<&'a [u8]> {
        let at = usize::try_from(at).ok()?;
        self.0.get(at..at.checked_add(n)?)
    }
    fn u16(&self, at: u128) -> Option<u16> {
        Some(u16::from_le_bytes(self.get(at, 2)?.try_into().ok()?))
    }
    fn u32(&self, at: u128) -> Option<u32> {
        Some(u32::from_le_bytes(self.get(at, 4)?.try_into().ok()?))
    }
    fn u64(&self, at: u128) -> Option<u64> {
        Some(u64::from_le_bytes(self.get(at, 8)?.try_into().ok()?))
    }
    /// The text at `at` up to its zero byte, or up to `open` bytes before the end of the file when there is none.
    fn name(&self, at: u128, open: usize) -> String {
        let b = usize::try_from(at).ok().and_then(|a| self.0.get(a..)).unwrap_or(&[]);
        let n = b.iter().position(|c| *c == 0).unwrap_or(b.len().saturating_sub(open));
        String::from_utf8_lossy(&b[..n]).into_owned()
    }
}
fn pe(data: &[u8]) -> Option<Table> {
    let b = Bytes(data);
    let head = u128::from(b.u32(0x3C)?);
    if b.get(head, 4)? != b"PE\0\0" {
        return None;
    }
    let sections = b.u16(head + 6)?;
    let (symbols, count) = (u128::from(b.u32(head + 12)?), u128::from(b.u32(head + 16)?));
    let table = head + 24 + u128::from(b.u16(head + 20)?);
    b.u16(head + 22)?;
    let (mut starts, mut ranges) = (vec![], vec![]);
    for i in 0..u128::from(sections) {
        let s = table + 40 * i;
        let flags = b.u32(s + 36)?;
        let (vsize, va, raw) = (b.u32(s + 8)?, i128::from(b.u32(s + 12)?), b.u32(s + 16)?);
        starts.push(va);
        if flags & 0x2000_0020 != 0 {
            // IMAGE_SCN_MEM_EXECUTE, IMAGE_SCN_CNT_CODE
            ranges.push((va, va + i128::from(vsize.max(raw))));
        }
    }
    let strings = symbols + 18 * count;
    if symbols == 0 || count == 0 || strings > data.len() as u128 {
        return Some(Table::new(vec![], ranges, "pe (no symbol table)"));
    }
    let mut syms = vec![];
    let mut i = 0;
    while i < count {
        let e = b.get(symbols + 18 * i, 18)?;
        i += 1 + u128::from(e[17]);
        let value = u32::from_le_bytes([e[8], e[9], e[10], e[11]]);
        let section = i16::from_le_bytes([e[12], e[13]]);
        let (kind, class) = (u16::from_le_bytes([e[14], e[15]]), e[16]);
        // EXTERNAL, STATIC, LABEL, in a section of the file
        let Some(start) = usize::try_from(section).ok().and_then(|n| starts.get(n.checked_sub(1)?)) else { continue };
        if ![2, 3, 6].contains(&class) {
            continue;
        }
        let name = if e[..4] == [0; 4] {
            b.name(strings + u128::from(u32::from_le_bytes([e[4], e[5], e[6], e[7]])), 0)
        } else {
            let n = e[..8].iter().rposition(|c| *c != 0).map_or(0, |n| n + 1);
            String::from_utf8_lossy(&e[..n]).into_owned()
        };
        // section symbols (.text and its aux record); a static symbol counts only as a function
        if name.is_empty() || name.starts_with('.') || (class != 2 && kind >> 4 != 2) {
            continue;
        }
        syms.push((start + i128::from(value), 0, name));
    }
    Some(Table::new(syms, ranges, "pe"))
}
fn elf(data: &[u8]) -> Option<Table> {
    let b = Bytes(data);
    if data.get(4..6)? != [2, 1] {
        return None; // 64-bit, little-endian (x86-64) only
    }
    let (segments, sections) = (u128::from(b.u64(0x20)?), u128::from(b.u64(0x28)?));
    let size = |at: u128| b.u16(at).map(u128::from);
    let (phsize, phnum, shsize, shnum) = (size(0x36)?, size(0x38)?, size(0x3A)?, size(0x3C)?);
    let mut low: Option<u64> = None;
    for i in 0..phnum {
        let p = segments + phsize * i;
        let vaddr = b.u64(p + 16)?;
        if b.u32(p)? == 1 {
            // PT_LOAD
            low = Some(low.map_or(vaddr, |l| l.min(vaddr)));
        }
    }
    let base = i128::from(low.unwrap_or(0) & !0xFFF);
    struct Section {
        kind: u32,
        flags: u64,
        addr: i128,
        offset: u128,
        size: u64,
        link: u32,
    }
    let mut all = vec![];
    for i in 0..shnum {
        let s = sections + shsize * i;
        b.get(s, 64)?;
        all.push(Section {
            kind: b.u32(s + 4)?,
            flags: b.u64(s + 8)?,
            addr: i128::from(b.u64(s + 16)?),
            offset: u128::from(b.u64(s + 24)?),
            size: b.u64(s + 32)?,
            link: b.u32(s + 40)?,
        });
    }
    let ranges = all
        .iter()
        .filter(|s| s.flags & 0x4 != 0 && s.addr != 0) // SHF_EXECINSTR
        .map(|s| (s.addr - base, s.addr - base + i128::from(s.size)))
        .collect();
    let mut syms = vec![];
    for s in all.iter().filter(|s| s.kind == 2) {
        // SHT_SYMTAB
        let strings = all.get(s.link as usize)?.offset;
        for j in 0..u128::from(s.size / 24) {
            let e = s.offset + 24 * j;
            let (value, size) = (b.u64(e + 8)?, b.u64(e + 16)?);
            if b.get(e + 4, 1)?[0] & 0xF != 2 || b.u16(e + 6)? == 0 || value == 0 {
                continue; // STT_FUNC, defined
            }
            syms.push((i128::from(value) - base, i128::from(size), b.name(strings + u128::from(b.u32(e)?), 1)));
        }
    }
    let kind = if syms.is_empty() { "elf (no symbol table)" } else { "elf" };
    Some(Table::new(syms, ranges, kind))
}
/// The executable's Table; an error when it is not a PE or an ELF file (or cannot be read).
pub fn load(path: &str) -> Res<Table> {
    let data = std::fs::read(path).at(path)?;
    let table = if data.starts_with(b"MZ") {
        pe(&data)
    } else if data.starts_with(b"\x7fELF") {
        elf(&data)
    } else {
        None
    };
    table.ok_or_else(|| Error::new("ValueError", format!("{path} is not a PE or ELF file")))
}
/// symbolize(text, table): the text with a name after each frame of the game's own module, and how many frames got one.
pub fn symbolize(text: &str, table: &Table) -> (String, usize) {
    let frame = Regex::new(r"([A-Za-z0-9_.-]+)\+0x([0-9A-Fa-f]+)").unwrap();
    let mut named = 0;
    let mut out = vec![];
    for line in splitlines(text) {
        let hit = frame.captures(line).and_then(|m| {
            if !MODULES.contains(&m[1].to_ascii_lowercase().as_str()) {
                return None;
            }
            table.lookup(u64::from_str_radix(&m[2], 16).ok()?)
        });
        out.push(match hit {
            Some((name, past)) => {
                named += 1;
                format!("{line}  {name}+0x{past:x}")
            }
            None => line.to_string(),
        });
    }
    (out.join("\n") + if text.ends_with('\n') { "\n" } else { "" }, named)
}
pub fn main(argv: &[String]) -> i32 {
    if argv.len() < 2 {
        errln!("vekta symbols EXE REPORT...      (prints each report with the names added)");
        return 2;
    }
    let Ok(table) = load(&argv[0]) else {
        errln!("symbols: {} is not a PE or ELF file", argv[0]);
        return 1;
    };
    for p in &argv[1..] {
        match read_text(p).at(p) {
            Ok(t) => write_std(false, &symbolize(&t, &table).0, false),
            Err(e) => {
                errln!("symbols: {e}");
                return 1;
            }
        }
    }
    0
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A PE with a COFF symbol table, as test_sessions.py makes it.
    pub fn small_pe() -> Vec<u8> {
        let long = b"_Z13func_0037DE70P11ppu_context\0";
        let sym = |name: &[u8], value: u32, section: i16, kind: u16, class: u8, aux: u8| {
            let mut e = name.to_vec();
            e.resize(8, 0);
            e.extend(value.to_le_bytes());
            e.extend(section.to_le_bytes());
            e.extend(kind.to_le_bytes());
            e.extend([class, aux]);
            e
        };
        let mut b = vec![0u8; 0x400];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, b"MZ");
        put(0x3C, &0x40u32.to_le_bytes());
        put(0x40, b"PE\0\0\x64\x86\x01\0");
        put(0x4C, &0x400u32.to_le_bytes());
        put(0x50, &5u32.to_le_bytes());
        put(0x58, b".text");
        for (i, v) in [0x200u32, 0x1000, 0x200, 0x200].iter().enumerate() {
            put(0x60 + 4 * i, &v.to_le_bytes());
        }
        put(0x58 + 36, &0x6000_0020u32.to_le_bytes());
        b.extend(sym(b".text", 0, 1, 0, 3, 1));
        b.extend([0; 18]);
        b.extend(sym(b"\0\0\0\0\x04", 0x40, 1, 0x20, 2, 0));
        b.extend(sym(b"helper", 0x100, 1, 0x20, 3, 0));
        b.extend(sym(b"absval", 0x10, -1, 0, 2, 0));
        b.extend((4 + long.len() as u32).to_le_bytes());
        b.extend(long);
        b
    }
    #[test]
    fn a_pe() {
        let t = pe(&small_pe()).unwrap();
        assert_eq!((t.kind, t.len()), ("pe", 2));
        let (out, n) = symbolize(
            "[kz-crash] #0 KZ1HD.exe+0x1050\n#1 KZ1HD+0x1104\r\n#2 KZ1HD.exe+0x5000\n#3 ntdll.dll+0x1050\n\
             module: kz1hd.exe+0x1040\n#4 KZ1HD+0xffffffffffffffffffff",
            &t,
        );
        assert_eq!(n, 3);
        assert_eq!(
            out,
            "[kz-crash] #0 KZ1HD.exe+0x1050  func_0037DE70+0x10\n#1 KZ1HD+0x1104  helper+0x4\n#2 KZ1HD.exe+0x5000\n\
             #3 ntdll.dll+0x1050\nmodule: kz1hd.exe+0x1040  func_0037DE70+0x0\n#4 KZ1HD+0xffffffffffffffffffff"
        );
    }
    /// A damaged executable gives no names, never a panic.
    #[test]
    fn damaged_files() {
        let mut elf_file = vec![0u8; 0x200];
        elf_file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        for (at, v) in [(0x20, 0x40u8), (0x28, 0x80), (0x36, 56), (0x38, 1), (0x3A, 64), (0x3C, 3)] {
            elf_file[at] = v;
        }
        elf_file[0x84] = 2;
        for (f, read) in [(small_pe(), pe as fn(&[u8]) -> Option<Table>), (elf_file, elf)] {
            for n in 0..f.len() {
                let _ = read(&f[..n]);
            }
            for i in 0..f.len() {
                for v in [0xFF, 0x7F, 1] {
                    let mut g = f.clone();
                    g[i] = v;
                    if let Some(t) = read(&g) {
                        let _ = (t.lookup(0), t.lookup(0x1050), t.lookup(u64::MAX));
                    }
                }
            }
        }
    }
    #[test]
    fn names() {
        for (name, want) in [
            ("_Z13func_0037DE70P11ppu_context", "func_0037DE70"),
            ("_Z4mainv", "main"),
            ("_ZN3foo3barEv", "_ZN3foo3barEv"),
            ("_Z99999999999999999999xv", "_Z99999999999999999999xv"),
            ("_Z2\u{e9}v", "_Z2\u{e9}v"),
            ("_Z9short", "_Z9short"),
            ("main", "main"),
        ] {
            assert_eq!(demangle(name), want);
        }
    }
}
