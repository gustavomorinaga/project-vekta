//! third_party/ps3recomp/tools/gen_hle_nids.py (and nid_database.py's compute_nid): the table that ties each firmware
//! import (a NID, a hash of its name) to the handler of the runtime that answers it, made from the definitions in
//! ps3recomp's libs/. The file is the Python's, byte for byte.
//!
//! Usage: vekta gen-hle-nids [--ps3recomp DIR] --out FILE (--all | NAME...)
//! DIR: the ps3recomp tree (default PS3RECOMP_DIR as tools/kzbuild.py resolves it: work/ps3recomp-patched); the
//! Python script takes the tree it lies in.
use crate::py::*;
use crate::{errln, join, kzbuild, outln, proc};
use regex_lite::Regex;
use std::collections::BTreeSet;

/// What Sony appends to a name before hashing (nid_database.py's NID_SUFFIX; RPCS3's ppu_generate_id has the same).
const NID_SUFFIX: [u8; 16] =
    [0x67, 0x59, 0x65, 0x99, 0x04, 0x25, 0x04, 0x90, 0x56, 0x64, 0x27, 0x49, 0x94, 0x89, 0x74, 0x1A];

/// SHA-1 (FIPS 180-4): only for the NIDs, which are defined by it; nothing is secured with it.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut m = data.to_vec();
    m.push(0x80);
    m.resize((data.len() + 9).next_multiple_of(64) - 8, 0);
    m.extend((data.len() as u64 * 8).to_be_bytes());
    for block in m.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, b) in block.as_chunks().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*b);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A827999),
                1 => (b ^ c ^ d, 0x6ED9EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (a, b, c, d, e) = (t, a, b.rotate_left(30), c, d);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0; 20];
    out.as_chunks_mut().0.iter_mut().zip(h).for_each(|(o, x)| *o = x.to_be_bytes());
    out
}
/// The NID of a function's name: the first four bytes of the hash, little-endian, as in real import tables.
fn compute_nid(name: &str) -> u32 {
    let h = sha1(&[name.as_bytes(), &NID_SUFFIX].concat());
    u32::from_le_bytes([h[0], h[1], h[2], h[3]])
}

/// The non-static, top-level definitions of exported-looking functions in a C source, in order. The NID is computed
/// from the name, not read from a comment.
fn scan(text: &str) -> Vec<String> {
    // the Python's DEF_RE at one line's start; its (?!static) is the starts_with below
    let def = Regex::new(r"^[A-Za-z_][\w \t\*]*?\b(_?(?:cell|sys|sce|_sys)\w+)\s*\([^;]*?\)\s*\{").unwrap();
    let mut out = vec![];
    let mut at = 0;
    while at < text.len() {
        let line = &text[at..];
        if !line.starts_with("static")
            && let Some(m) = def.captures(line)
        {
            out.push(m[1].to_string());
            at += m.get(0).unwrap().end();
        }
        at = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
    }
    out
}
/// Every .c file under libs/, by its path from there ("video/cellGcmSys.c").
fn sources(libs: &str) -> Vec<String> {
    let mut v = vec![];
    for (d, _, files) in walk(libs) {
        let rel = relpath(&d, libs).unwrap_or_default().replace(SEP, "/");
        if rel.split('/').any(|p| p.len() > 1 && p.starts_with('.')) {
            continue;
        }
        let pre = if rel == "." { String::new() } else { rel + "/" };
        v.extend(files.iter().filter(|f| f.ends_with(".c") && !f.starts_with('.')).map(|f| format!("{pre}{f}")));
    }
    v
}
/// Every PRX-style module compiled into the runtime library: the folders ps3recomp's CMakeLists.txt takes, the files
/// named cell*, sce* and sys*. An import that is not registered silently answers CELL_OK, so --all is the way to run
/// this; a list written by hand can drop a library.
fn discover_all(all: &[String]) -> Vec<String> {
    const DIRS: [&str; 12] = [
        "system",
        "filesystem",
        "input",
        "audio",
        "video",
        "network",
        "spurs",
        "sync",
        "codec",
        "font",
        "misc",
        "hardware",
    ];
    let names: BTreeSet<&str> = all
        .iter()
        .filter_map(|p| p.split_once('/'))
        .filter(|(d, f)| {
            DIRS.contains(d) && ["cell", "sce", "sys"].iter().any(|s| f.starts_with(s)) && !f.contains('/')
        })
        .map(|(_, f)| &f[..f.len() - 2])
        .collect();
    names.into_iter().map(String::from).collect()
}

fn table(regs: &[(u32, String)]) -> String {
    // every handler is declared here (they are all C) instead of through the modules' headers: some are defined in the
    // .c and not declared in the .h, and only the address is needed
    let mut s = String::from(
        "/* Auto-generated by gen_hle_nids.py -- do not edit. */\n\
         extern \"C\" void ps3_hle_register(unsigned int nid, const char* name, void* handler);\nextern \"C\" {\n",
    );
    regs.iter().for_each(|(_, n)| s += &format!("    void {n}(void);\n"));
    s += "}\n";
    let auto_load = regs.iter().any(|r| r.1 == "cellSaveDataListAutoLoad");
    if auto_load {
        s += "struct ppu_context;\n\
              extern \"C\" void ps3_savedata_list_auto_load(ppu_context*);\n\
              extern \"C\" void ps3_hle_register_ctx(unsigned, const char*, void (*)(ppu_context*));\n";
    }
    s += "extern \"C\" void ppu_hle_register_all(void) {\n";
    regs.iter().for_each(|(nid, n)| s += &format!("    ps3_hle_register(0x{nid:08X}u, \"{n}\", (void*){n});\n"));
    if auto_load {
        s += "    ps3_hle_register_ctx(0x21425307u, \"cellSaveDataListAutoLoad\", ps3_savedata_list_auto_load);\n";
    }
    s + "}\n"
}

const USAGE: &str = "usage: vekta gen-hle-nids [-h] [--all] [--out OUT] [--ps3recomp DIR] [libs ...]";
fn wrong(t: &str) -> i32 {
    errln!("{USAGE}\nvekta gen-hle-nids: error: {t}");
    2
}
pub fn main(argv: &[String]) -> i32 {
    let (mut libs, mut all, mut out, mut tree) = (vec![], false, "ppu_hle_nids.cpp".to_string(), None);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        let (name, inline) = a.split_once('=').map_or((a.as_str(), None), |(n, v)| (n, Some(v.to_string())));
        match name {
            "-h" | "--help" => {
                outln!("{USAGE}\n\nGenerate the HLE NID -> handler table from ps3recomp's libs/.");
                return 0;
            }
            "--all" => all = true,
            "--out" | "--ps3recomp" => {
                let Some(v) = inline.or_else(|| it.next().cloned()) else {
                    return wrong(&format!("argument {name}: expected one argument"));
                };
                if name == "--out" { out = v } else { tree = Some(v) }
            }
            _ if a.starts_with('-') => return wrong(&format!("unrecognized arguments: {a}")),
            _ => libs.push(a.clone()),
        }
    }
    let tree = tree.unwrap_or_else(|| kzbuild::resolve(&proc::Env::os(), &root()).text("PS3RECOMP_DIR").to_string());
    let folder = join2(&tree, "libs");
    let files = sources(&folder);
    if all {
        libs.splice(0..0, discover_all(&files));
    }
    if libs.is_empty() {
        return wrong("no modules given; pass module names or --all");
    }
    let (mut regs, mut seen, mut modules, mut missing) = (vec![], BTreeSet::new(), 0, vec![]);
    for lib in &libs {
        let f = format!("{lib}.c");
        let Some(p) = files.iter().find(|p| **p == f || p.ends_with(&format!("/{f}"))) else {
            missing.push(lib);
            continue;
        };
        modules += 1;
        let path = join!(&folder, p);
        let b = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                errln!("gen_hle_nids: {}", error_text(&e, Some(&path)));
                return 1;
            }
        };
        // latin1, so that no byte of a comment is an error
        let text = newlines(&b.iter().map(|c| *c as char).collect::<String>());
        for name in scan(&text) {
            let nid = compute_nid(&name);
            if seen.insert(nid) {
                regs.push((nid, name));
            }
        }
    }
    // A name without a file is an error, not a warning: every NID of that module would go unregistered, and the game
    // would run on answers nobody gave.
    if !missing.is_empty() {
        let mut have: Vec<&str> = files
            .iter()
            .map(|p| {
                let f = p.rsplit('/').next().unwrap_or(p);
                &f[..f.len() - 2]
            })
            .collect();
        have.sort();
        errln!(
            "error: these module names match no libs/**/<name>.c, so every NID they export would go unregistered and \
             silently fake CELL_OK:"
        );
        for lib in missing {
            let l = lib.to_lowercase();
            let near: Vec<&str> = have
                .iter()
                .filter(|h| h.to_lowercase().contains(&l) || l.contains(&h.to_lowercase()))
                .copied()
                .collect();
            let hint = if near.is_empty() {
                "  no similar file -- implement it or drop it from the list".to_string()
            } else {
                format!("  did you mean: {}", near.join(", "))
            };
            errln!("  {lib}.c NOT FOUND\n{hint}");
        }
        return 1;
    }
    let d = dirname(&abspath(&out));
    if let Err(e) = std::fs::create_dir_all(&d).at(&d).and_then(|_| write_text(&out, &table(&regs)).at(&out)) {
        errln!("gen_hle_nids: {e}");
        return 1;
    }
    outln!("wrote {out}: {} NID handlers from {modules} module(s)", regs.len());
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha1(long)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        for (n, want) in
            [(55, "c1c8bbdc22796e28c0e15163d20899b65621d65a"), (64, "0098ba824b5c16427bd7a1122a5a442a25ec644d")]
        {
            assert_eq!(hex(&sha1(&vec![b'a'; n])), want, "{n}");
        }
        // the import table's own numbers (ps3recomp's nid.h)
        assert_eq!(compute_nid("cellSaveDataListAutoLoad"), 0x21425307);
    }
    #[test]
    fn definitions() {
        let c = "static int cellHidden(void)\n{\n}\nint cellA(int a,\n          int b)\n{\n  if (cellNo(a)) {\n}\n\
                 s32 cellDeclared(void);\nCellError *_sys_b ( void ) {\n}\n  int cellIndented(void) {\n}\n\
                 staticky int sceC(void) {}\nvoid notOurs(void) {\n}\nvoid sys_d(int x) { int e; }\n";
        assert_eq!(scan(c), ["cellA", "_sys_b", "sys_d"]);
    }
}
