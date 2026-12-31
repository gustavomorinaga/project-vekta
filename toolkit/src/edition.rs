//! tools/edition_map.py, the part the player's package uses: the address map between the US and EU editions, each
//! edition's sizes and hashes, PARAM.SFO, and EBOOTs signed again for an older system software.
use crate::py;
use regex_lite::Regex;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const EBOOT_LO: u32 = 0x10000;
const EBOOT_HI: u32 = 0x137FE98;
const COLUMNS: [&str; 7] = ["kind", "us_start", "us_end", "eu_start", "eu_end", "source", "note"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Range,
    Changed,
    Site,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub kind: Kind,
    pub us: (u32, u32),
    pub eu: (u32, u32),
    pub source: String,
    pub line: usize,
}
impl Row {
    /// A changed function (its start maps), as against bytes between functions or data (nothing in it maps).
    pub fn is_function(&self) -> bool {
        self.kind == Kind::Changed && self.source != "walk"
    }
}
pub fn tsv(root: &str) -> String {
    crate::join!(root, "re", "eu", "address_map.tsv")
}
/// The rows of the address map; Err says what is wrong with the table.
pub fn load(path: &str) -> Result<Vec<Row>, String> {
    let text = py::read_text(path).map_err(|e| py::error_text(&e, Some(path)))?;
    let hex = Regex::new("^0x[0-9A-F]{8}$").unwrap();
    let mut rows: Vec<Row> = vec![];
    let mut header = false;
    for (n, line) in text.split('\n').enumerate().map(|(i, l)| (i + 1, l)) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if !header {
            if f != COLUMNS {
                return Err(format!("{path}:{n}: header {f:?}, expected {COLUMNS:?}"));
            }
            header = true;
            continue;
        }
        let kind = match f[0] {
            "range" => Kind::Range,
            "changed" => Kind::Changed,
            "site" => Kind::Site,
            _ => return Err(format!("{path}:{n}: bad row")),
        };
        if f.len() != COLUMNS.len() {
            return Err(format!("{path}:{n}: bad row"));
        }
        let mut a = [0u32; 4];
        for i in 0..4 {
            if !hex.is_match(f[i + 1]) {
                return Err(format!(
                    "{path}:{n}: {} {} is not 0x + 8 upper-case hex digits",
                    COLUMNS[i + 1],
                    py::repr(f[i + 1])
                ));
            }
            a[i] = u32::from_str_radix(&f[i + 1][2..], 16).unwrap();
        }
        let r = Row { kind, us: (a[0], a[1]), eu: (a[2], a[3]), source: f[5].into(), line: n };
        if r.us.1 <= r.us.0 || r.eu.1 < r.eu.0 {
            return Err(format!("{path}:{n}: empty or reversed span"));
        }
        if kind != Kind::Changed && r.us.1 - r.us.0 != r.eu.1 - r.eu.0 {
            return Err(format!("{path}:{n}: a {} row keeps its length", f[0]));
        }
        rows.push(r);
    }
    for (kind, name) in [(Kind::Range, "range"), (Kind::Changed, "changed"), (Kind::Site, "site")] {
        let k: Vec<&Row> = rows.iter().filter(|r| r.kind == kind).collect();
        for w in k.windows(2) {
            if w[1].us.0 < w[0].us.1 || w[1].eu.0 < w[0].eu.0 {
                return Err(format!("{path}:{}: {name} rows out of order or overlapping", w[1].line));
            }
        }
    }
    for s in rows.iter().filter(|r| r.kind == Kind::Site) {
        if !rows.iter().any(|c| c.kind == Kind::Changed && c.us.0 < s.us.0 && s.us.0 < c.us.1) {
            return Err(format!("{path}:{}: a site row must lie inside a changed row", s.line));
        }
    }
    for c in rows.iter().filter(|r| r.kind == Kind::Changed) {
        if !rows.iter().any(|g| g.kind == Kind::Range && g.us.0 <= c.us.0 && c.us.0 < g.us.1) {
            return Err(format!("{path}:{}: a changed row must start in a range row", c.line));
        }
    }
    Ok(rows)
}
/// The EU address of US address a, or None (eu in edition_map.py).
pub fn eu(a: u32, rows: &[Row]) -> Option<u32> {
    map(a, rows, |r| r.us, |r| r.eu.0)
}
/// The US address of EU address a (eu's inverse), or None.
pub fn us_of(a: u32, rows: &[Row]) -> Option<u32> {
    map(a, rows, |r| r.eu, |r| r.us.0)
}
fn map(a: u32, rows: &[Row], from: impl Fn(&Row) -> (u32, u32), to: impl Fn(&Row) -> u32) -> Option<u32> {
    let of = |k: Kind| rows.iter().filter(move |r| r.kind == k);
    if let Some(r) = of(Kind::Site).find(|r| from(r).0 == a) {
        return Some(to(r));
    }
    if let Some(r) = of(Kind::Changed).find(|r| from(r).0 <= a && a < from(r).1.max(from(r).0 + 1)) {
        return (r.is_function() && a == from(r).0).then(|| to(r));
    }
    if let Some(r) = of(Kind::Range).find(|r| from(r).0 <= a && a < from(r).1) {
        return Some(a - from(r).0 + to(r));
    }
    (!(EBOOT_LO..EBOOT_HI).contains(&a)).then_some(a)
}
/// --func-names for an EU lift: each EU function start whose name is not its own func_ADDR, with the name it gets.
pub fn func_names(eu_starts: &[u32], rows: &[Row]) -> Vec<(u32, String)> {
    eu_starts
        .iter()
        .filter_map(|&a| {
            let n = us_of(a, rows).map_or_else(|| format!("func_{a:08X}_eu"), |u| format!("func_{u:08X}"));
            (n != format!("func_{a:08X}")).then_some((a, n))
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------------- editions
#[derive(Debug)]
pub struct Edition {
    pub name: &'static str,
    /// The PlayStation Store title and the Killzone Trilogy disc it comes on.
    pub titles: [&'static str; 2],
    pub sfo: &'static str,
    pub eboot: (u64, &'static str),
    pub psarc: (u64, &'static str),
    #[allow(dead_code)] // what the archive is made from: for the record, as in edition_map.py
    pub edat: (u64, &'static str),
}
pub static US: Edition = Edition {
    name: "US",
    titles: ["NPUA80856", "BCUS98116"],
    sfo: "352712c456e94be80fca0cd46dda271b96e81d7bf39365cf13448415dca6f642",
    eboot: (19706080, "c81aa91e35a76ff7d856095c392cee98bcc4b01879d7f13e5a389c6ee2d903fc"),
    psarc: (3147174243, "341f3c61ee14836047659ebca863ab454fff14f712301ccf8e7f9029deb65d2d"),
    edat: (3153321376, "3c85c5321bccab33079896f5e74c06902e84648154b315af21e14878d93fe58b"),
};
pub static EU: Edition = Edition {
    name: "EU",
    titles: ["NPEA00418", "BCES01743"],
    sfo: "039e155c9de824d8b8f73eb8c4cac7d84ebac395be8e7d51e47dd9a338ac02ea",
    eboot: (19706080, "e4fc4f13b1bd940f52c5df16f4cc4bf0af88e17f4c1d2276b877a62490c57f52"),
    psarc: (3416897765, "a6ca5f9ad6d2d27d90d9c1d539f3f3d95e4b6ed70639d44bbcde4247ea65b79d"),
    edat: (3423571680, "1001a9f1ff55c23df1f626d2c1f2b0506638faa3b5ddb8400b05dbef6d203ae0"),
};
pub static EDITIONS: [&Edition; 2] = [&US, &EU];

/// The edition named "US" or "EU".
pub fn named(name: &str) -> Option<&'static Edition> {
    EDITIONS.into_iter().find(|e| e.name == name)
}
/// The edition of a title id; Err (ValueError's text) for one the port does not know.
pub fn edition_of(title: &str) -> Result<&'static Edition, String> {
    EDITIONS.into_iter().find(|e| e.titles.contains(&title)).ok_or_else(|| {
        let all: Vec<&str> = EDITIONS.iter().flat_map(|e| e.titles).collect();
        format!("title {title}: not an edition of Killzone HD the port knows ({})", all.join(", "))
    })
}

/// The text fields of a PARAM.SFO, or none when the file is missing or not an SFO.
pub fn sfo_fields(path: &str) -> BTreeMap<String, String> {
    py::head(path, 1 << 16).map(|b| sfo_fields_bytes(&b)).unwrap_or_default()
}
pub fn sfo_fields_bytes(b: &[u8]) -> BTreeMap<String, String> {
    fn read(b: &[u8]) -> Option<BTreeMap<String, String>> {
        let u32at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
        let u16at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
        let mut out = BTreeMap::new();
        if b.get(..4)? != b"\x00PSF" {
            return None;
        }
        let (keys, data, n) = (u32at(8)?, u32at(12)?, u32at(16)?);
        for i in 0..n {
            let e = 20 + 16 * i;
            let (ko, fmt, len, off) = (u16at(e)?, u16at(e + 2)?, u32at(e + 4)?, u32at(e + 12)?);
            if fmt == 0x0004 || fmt == 0x0204 {
                let k = b.get(keys + ko..)?;
                let k = &k[..k.iter().position(|c| *c == 0)?];
                let k: String = k.iter().map(|c| if *c < 128 { *c as char } else { '\u{fffd}' }).collect();
                let v = &b[(data + off).min(b.len())..(data + off + len).min(b.len())];
                let v = v.split(|c| *c == 0).next().unwrap_or(&[]);
                out.insert(k, String::from_utf8_lossy(v).into_owned());
            }
        }
        Some(out)
    }
    read(b).unwrap_or_default()
}
/// The TITLE_ID of a PARAM.SFO.
pub fn sfo_title(path: &str) -> Option<String> {
    sfo_fields(path).remove("TITLE_ID")
}
/// The PARAM.SFO of a known edition at version 01.00, judged by its fields: a copy of the disc may carry another
/// ATTRIBUTE than the disc, so its SHA-256 proves nothing.
pub fn sfo_tested(path: &str) -> bool {
    let f = sfo_fields(path);
    let is = |k: &str| f.get(k).is_some_and(|v| v == "01.00");
    f.get("TITLE_ID").is_some_and(|t| edition_of(t).is_ok()) && is("VERSION") && is("APP_VER")
}

// ------------------------------------------------------------------------------------------------ re-signed copies
const PROC_PARAM_TYPE: u32 = 0x60000001;
const PROC_PARAM_MAGIC: u32 = 0x13BCC5F6;
/// The SDK version of both tested EBOOTs (the measurements are in tools/edition_map.py).
pub const SDK_VERSION: u32 = 0x00410001;

/// An SDK version word as the SDK writes it: 0x00410001 is 4.10.
pub fn sdk_text(word: u32) -> String {
    format!("{:X}.{:02X}", word >> 20 & 0xFF, word >> 12 & 0xFF)
}
/// (file offset, value) of sys_process_param_t.sdk_version in an ELF64 big-endian file, or None.
pub fn sdk_version_at(path: &str) -> Option<(u64, u32)> {
    let mut f = File::open(path).ok()?;
    let be32 = |b: &[u8], i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
    let be64 = |b: &[u8], i: usize| u64::from_be_bytes(b[i..i + 8].try_into().unwrap());
    let mut head = [0u8; 0x40];
    f.read_exact(&mut head).ok()?;
    if head[..6] != *b"\x7fELF\x02\x02" {
        return None;
    }
    let size = u16::from_be_bytes([head[0x36], head[0x37]]) as usize;
    let num = u16::from_be_bytes([head[0x38], head[0x39]]) as usize;
    if size < 0x38 || num > 64 {
        return None;
    }
    f.seek(SeekFrom::Start(be64(&head, 0x20))).ok()?;
    let mut table = vec![];
    (&mut f).take((size * num) as u64).read_to_end(&mut table).ok()?;
    for p in table.chunks_exact(size) {
        if be32(p, 0) != PROC_PARAM_TYPE || be64(p, 0x20) < 0x10 {
            continue;
        }
        let off = be64(p, 8);
        let mut param = vec![];
        f.seek(SeekFrom::Start(off)).ok()?;
        (&mut f).take(0x10).read_to_end(&mut param).ok()?;
        if param.len() == 0x10 && be32(&param, 4) == PROC_PARAM_MAGIC {
            return Some((off + 0x0C, be32(&param, 0x0C)));
        }
    }
    None
}
/// The SDK version word of an EBOOT.elf that is the tested file (size, digest) in every byte but that word, else None.
/// With dst, the tested file is written there, its SHA-256 checked before it is kept. path is only read.
pub fn resigned_eboot(path: &str, tested: (u64, &str), dst: Option<&str>) -> std::io::Result<Option<u32>> {
    let Some((off, word)) = sdk_version_at(path) else { return Ok(None) };
    if word == SDK_VERSION || py::getsize(path).ok() != Some(tested.0) {
        return Ok(None);
    }
    let Ok(mut img) = std::fs::read(path) else { return Ok(None) };
    let off = off as usize;
    if off + 4 > img.len() {
        return Ok(None);
    }
    img[off..off + 4].copy_from_slice(&SDK_VERSION.to_be_bytes());
    if py::sha256_hex(&img) != tested.1 {
        return Ok(None);
    }
    if let Some(dst) = dst {
        std::fs::create_dir_all(py::dirname(&py::abspath(dst)))?;
        let tmp = format!("{dst}.tmp");
        std::fs::write(&tmp, &img)?;
        py::replace(&tmp, dst)?;
    }
    Ok(Some(word))
}
/// What to say about an EBOOT.elf that resigned_eboot took.
pub fn resigned_note(word: u32) -> String {
    format!(
        "the tested file but for one word, the SDK version in its process parameters ({} here, {} in the tested file): \
         the EBOOT.BIN it comes from was signed again for an older system software",
        sdk_text(word),
        sdk_text(SDK_VERSION)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_map() {
        let rows = load(&tsv(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))).unwrap();
        // both ways over the whole program, folded into the number edition_map.py's eu and us_of give
        let mut h = 0u128;
        for a in (0x10000u32..0x137FE98 + 0x1000).step_by(0x3334) {
            for f in [eu, us_of] {
                h = (h * 31 + f(a, &rows).map_or(7, u128::from)) % (1 << 61);
            }
        }
        assert_eq!(h, 645652229543399584);
        assert_eq!(eu(0x100, &rows), Some(0x100));
        assert_eq!(sdk_text(SDK_VERSION), "4.10");
        assert!(edition_of("X").unwrap_err().starts_with("title X: not an edition"));
    }
}
