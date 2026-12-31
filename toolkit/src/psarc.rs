//! tools/psarc_ls.py: lists a PSARC, or extracts the entries whose name holds a substring.
//! The archive is the player's own decrypted file; this opens no encrypted one.
use crate::{errln, outln, py};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

pub struct Psarc {
    f: File,
    path: String,
    pub header: ([u8; 4], u32, [u8; 4], u32, u32, u32),
    ents: Vec<(u32, u64, u64)>,
    blocks: Vec<u16>,
    pub names: Vec<String>,
}
fn bad(t: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, t)
}
impl Psarc {
    pub fn open(path: &str) -> io::Result<Psarc> {
        let mut f = File::open(path)?;
        let mut h = [0u8; 32];
        f.read_exact(&mut h)?;
        let w = |i: usize| u32::from_be_bytes(h[i..i + 4].try_into().unwrap());
        let (toc, esz, n, bsz, flags) = (w(12) as usize, w(16) as usize, w(20) as usize, w(24), w(28));
        let fixed =
            esz.checked_mul(n).and_then(|x| x.checked_add(32)).filter(|x| *x <= toc && esz >= 30 && toc <= 1 << 28);
        let fixed = fixed.ok_or_else(|| bad(format!("psarc_ls: {path} is not a PSARC")))?;
        let mut t = vec![0u8; fixed - 32 + (toc - fixed) / 2 * 2];
        f.read_exact(&mut t)?;
        let be = |b: &[u8]| b.iter().fold(0u64, |a, x| a << 8 | *x as u64);
        let ents =
            t[..esz * n].chunks_exact(esz).map(|e| (be(&e[16..20]) as u32, be(&e[20..25]), be(&e[25..30]))).collect();
        let blocks = t[esz * n..].as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
        let header = (h[..4].try_into().unwrap(), w(4), h[8..12].try_into().unwrap(), n as u32, bsz, flags);
        let mut p = Psarc { f, path: path.into(), header, ents, blocks, names: vec![] };
        let mut v = vec![];
        p.extract(0, &mut v)?;
        p.names = String::from_utf8(v).map_err(|e| bad(e.to_string()))?.split('\n').map(String::from).collect();
        Ok(p)
    }
    /// Entry i (0 is the list of names; names[k] is entry k + 1), one block at a time.
    pub fn extract(&mut self, i: usize, out: &mut dyn Write) -> io::Result<()> {
        let short = || bad(format!("psarc_ls: {} ends inside entry {i}", self.path));
        let (idx, mut left, off) = *self.ents.get(i).ok_or_else(short)?;
        let mut idx = idx as usize;
        self.f.seek(SeekFrom::Start(off))?;
        let (mut c, mut d) = (vec![], vec![]);
        while left > 0 {
            let b = *self.blocks.get(idx).ok_or_else(short)?;
            idx += 1;
            c.clear();
            (&mut self.f).take(if b == 0 { self.header.4 as u64 } else { b as u64 }).read_to_end(&mut c)?;
            if c.is_empty() {
                return Err(short());
            }
            d.clear();
            // a block that is not a whole zlib stream is stored as it is
            let mut z = flate2::read::ZlibDecoder::new(&c[..]);
            let data = if z.read_to_end(&mut d).is_ok() { &d } else { &c };
            let n = data.len().min(left as usize);
            out.write_all(&data[..n])?;
            left -= n as u64;
        }
        Ok(())
    }
}
/// The entries whose name holds one of `subs` (any case), written under outdir; `each` gets every path written.
/// The names come from the archive: one that would leave outdir is an error.
pub fn extract_matching(psarc: &str, outdir: &str, subs: &[&str], each: &mut dyn FnMut(&str)) -> io::Result<()> {
    let mut p = Psarc::open(psarc)?;
    let subs: Vec<String> = subs.iter().map(|s| s.to_lowercase()).collect();
    for k in 0..p.names.len() {
        let nm = p.names[k].clone();
        let low = nm.to_lowercase();
        if !subs.iter().any(|s| low.contains(s.as_str())) {
            continue;
        }
        let rel = nm.trim_start_matches('/');
        // on Windows a leading \ is the drive's root, and two are another PC
        if rel.split(['/', '\\']).any(|c| c == "..") || rel.contains(':') || rel.starts_with('\\') {
            return Err(bad(format!("psarc_ls: {psarc} names a file outside its folder: {}", py::repr(&nm))));
        }
        let dst = py::join2(outdir, rel);
        std::fs::create_dir_all(py::dirname(&dst))?;
        let mut o = BufWriter::with_capacity(1 << 20, File::create(&dst)?);
        p.extract(k + 1, &mut o)?;
        o.flush()?;
        each(&dst);
    }
    Ok(())
}
pub fn main(argv: &[String]) -> i32 {
    let run = || -> io::Result<()> {
        if argv.len() > 2 {
            let subs: Vec<&str> = argv[2..].iter().map(String::as_str).collect();
            return extract_matching(&argv[0], &argv[1], &subs, &mut |p| outln!("{p}"));
        }
        let p = Psarc::open(&argv[0])?;
        let tag = |b: &[u8; 4]| format!("b'{}'", String::from_utf8_lossy(b).replace('\0', "\\x00"));
        let h = &p.header;
        let mut s = format!("{} {} {} {} {} {}\n", tag(&h.0), h.1, tag(&h.2), h.3, h.4, h.5);
        for (nm, e) in p.names.iter().zip(&p.ents[1..]) {
            s += &format!("{} {nm}\n", e.1);
        }
        py::write_std(false, &s, false);
        Ok(())
    };
    if argv.is_empty() {
        errln!("usage: vekta psarc-ls PSARC [OUTDIR SUBSTRING...]");
        return 2;
    }
    match run() {
        Ok(()) => 0,
        Err(e) => {
            errln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An archive of these files, each a zlib stream (or stored, when it holds none), as the reader above reads it.
    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let names = files.iter().map(|f| f.0).collect::<Vec<_>>().join("\n");
        let all: Vec<&[u8]> = std::iter::once(names.as_bytes()).chain(files.iter().map(|f| f.1)).collect();
        let toc = 32 + 32 * all.len();
        let mut b = b"PSAR\0\x01\0\x04zlib".to_vec();
        [toc, 30, all.len(), 65536, 0].iter().for_each(|v| b.extend((*v as u32).to_be_bytes()));
        let mut at = toc;
        for (i, f) in all.iter().enumerate() {
            b.extend([0; 16]);
            b.extend((i as u32).to_be_bytes());
            b.extend(&(f.len() as u64).to_be_bytes()[3..]);
            b.extend(&(at as u64).to_be_bytes()[3..]);
            at += f.len();
        }
        all.iter().for_each(|f| b.extend((f.len() as u16).to_be_bytes()));
        [b, all.concat()].concat()
    }
    #[test]
    fn no_file_outside_the_folder() {
        let d = py::join2(&std::env::temp_dir().to_string_lossy(), &format!("vekta-psarc-{}", std::process::id()));
        let (p, out) = (py::join2(&d, "a.psarc"), py::join2(&d, "out"));
        std::fs::create_dir_all(&d).unwrap();
        let go = |name: &str| {
            std::fs::write(&p, archive(&[(name, b"a movie"), ("b.txt", b"text")])).unwrap();
            extract_matching(&p, &out, &[".AVI"], &mut |_| {})
        };
        go("/movies/a.avi").unwrap();
        assert_eq!(std::fs::read(crate::join!(&out, "movies", "a.avi")).unwrap(), b"a movie");
        // the last three are the drive's root and another PC's folder on Windows
        for bad in ["../a.avi", "x\\..\\..\\a.avi", "C:a.avi", "\\a.avi", "/\\a.avi", "\\\\srv\\share\\a.avi"] {
            assert!(go(bad).unwrap_err().to_string().contains("names a file outside its folder"), "{bad}");
        }
        py::rmtree(&d);
    }
}
