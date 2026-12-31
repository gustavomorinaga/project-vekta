//! tools/release/intake.py: the one door for the player's copy of the game. Whatever the player points at (a folder, a
//! .pkg, an .iso), say what it is, which edition, and what the port does with it; then do it. Every entry door asks
//! this module, so they all accept the same copies and answer with the same sentence.
//!
//!     vekta intake identify PATH [--rap FILE] [--work DIR]
//!     vekta intake find [--hint DIR]
//!     vekta intake prepare PATH --work DIR [--rap FILE]
//!
//! identify and find print `key=value` lines (KEYS, each left out when it does not apply), the last one
//! `result=ok|problem`; prepare prints rpcs3_disc's result lines. `need_bytes` is what the route needs in work/,
//! `code` a stable problem id, `firstrun` the options this copy maps to, quoted for the shell.
//!
//! Rules: no keys and no decryption here (RPCS3 installs and decrypts); the player's files are only read, and every
//! size, offset and name in them is taken for a hostile one; a .rap is only ever linked or copied for the official
//! RPCS3, never looked into; find() looks only at RPCS3's usual places and the top folder of each drive.
use crate::py::*;
use crate::rpcs3_disc::{self as rd, ascii0, interrupted};
use crate::rpcs3_import::{self as imp};
use crate::rpcs3_locate::{self as loc, redact};
use crate::{args, edition, errln, join, outln, proc, stop};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::time::Instant;

const KEYS: [&str; 12] = [
    "kind",
    "edition",
    "title",
    "content_id",
    "path",
    "need_rpcs3",
    "need_rap",
    "copy_first",
    "need_bytes",
    "code",
    "message",
    "firstrun",
];
const US_CID: &str = rd::CONTENT_ID;
const EU_CID: &str = rd::EU_CONTENT_ID;
/// The Killzone Trilogy disc (US): Killzone HD is the package in its PS3_EXTRA.
const TRILOGY_DISC: &str = "BCUS98116";
/// The folder the official RPCS3 is unpacked into on Windows (ASSUMPTION: about 160 MB, not measured).
const RPCS3_UNPACKED_WIN: u64 = 160 << 20;
const ARCHIVES: [&str; 8] = [".zip", ".7z", ".rar", ".tar", ".gz", ".xz", ".bz2", ".zst"];
const RAP_NOTE: &str = "(the port never reads it: it only links or copies it for the official RPCS3)";
const WHAT_TO_POINT: &str = "Point at the installed game's folder (with PARAM.SFO and USRDIR in it), your disc copy's \
                             folder (with PS3_GAME or PS3_EXTRA in it), its DATA000.PKG, a PlayStation Store .pkg with \
                             its .rap, or a disc image (.iso)";

/// The title a Store package's content ID stands for.
fn store_title(cid: &str) -> Option<&'static str> {
    match cid {
        US_CID => Some(imp::TITLE),
        EU_CID => Some(imp::EU_TITLE),
        _ => None,
    }
}
fn edition_key(title: &str) -> &'static str {
    if title == imp::TITLE { "us" } else { "eu" }
}
fn edition_name(edition: &str) -> &'static str {
    match edition {
        "us" => "the US edition",
        "eu" => "the European edition",
        _ => "the US Killzone Trilogy disc's package",
    }
}

// ------------------------------------------------------------------------------------------------- small helpers
fn norm(path: &str) -> String {
    abspath(&expanduser(path))
}
/// What the player typed or dropped: quotes around it are not part of the path.
fn unquoted(path: &str) -> &str {
    path.trim().trim_matches(['\'', '"'])
}
fn is_rap(path: &str) -> bool {
    path.to_lowercase().ends_with(".rap")
}
/// The first n bytes of a file the player pointed at (never a .rap), or nothing when it cannot be read.
fn start_of(path: &str, n: usize) -> Vec<u8> {
    if is_rap(path) { vec![] } else { head(path, n).unwrap_or_default() }
}
fn names_in(path: &str) -> Vec<String> {
    listdir(path).unwrap_or_default()
}
/// firstrun's options as one line: Windows' quoting (the setup's Pascal and the launcher pass it to CreateProcess),
/// else the POSIX shell's.
fn quote_args(args: &[String]) -> String {
    proc::command_line(args)
}
fn argv<const N: usize>(a: [&str; N]) -> Vec<String> {
    a.map(String::from).to_vec()
}
/// The bytes the official RPCS3 takes in work/ (its download, and on Windows what it unpacks to), 0 when work/ already
/// has the pinned one.
fn rpcs3_bytes(work: Option<&str>) -> u64 {
    if work.is_some_and(|w| rd::installed_exe(w).is_some()) {
        return 0;
    }
    rd::pin_size() + if WINDOWS { RPCS3_UNPACKED_WIN } else { 0 }
}
fn decrypted_bytes(edition: &str) -> u64 {
    let ed = if edition == "eu" { &edition::EU } else { &edition::US };
    ed.eboot.0 + ed.psarc.0
}
fn tree_bytes(path: &str) -> u64 {
    if isdir(path) { rd::tree_stats(path).1 } else { size_or0(path) }
}
/// The sum of sizes a file names, which may be any number: never more than u64 holds.
fn total(sizes: &[u64]) -> u64 {
    sizes.iter().fold(0, |a, n| a.saturating_add(*n))
}
/// A size in an answer (need_bytes).
fn bytes_of(d: &Dict, k: &str) -> u64 {
    d.get(k).and_then(Value::as_u64).unwrap_or(0)
}
fn some<'a>(d: &'a Dict, k: &str) -> Option<&'a str> {
    Some(d.text(k)).filter(|v| !v.is_empty())
}

// -------------------------------------------------------------------------------- removable drives, mounted images
/// (device, mount point, file system type) of each mount, from /proc/self/mounts (a space in a name is \040 there).
pub fn mounts(table: &str) -> Vec<(String, String, String)> {
    let Ok(t) = read_text(table) else { return vec![] };
    t.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.into(), w.next()?.replace("\\040", " "), w.next()?.into()))
        })
        .collect()
}
/// The mount path lies on: the longest mount point above it.
fn linux_mount(path: &str, table: &str) -> Option<(String, String, String)> {
    let p = realpath(path);
    let mut best: Option<(String, String, String)> = None;
    for m in mounts(table) {
        let above = p == m.1 || p.starts_with(&format!("{}/", m.1.trim_end_matches('/')));
        if above && best.as_ref().is_none_or(|b| m.1.len() > b.1.len()) {
            best = Some(m);
        }
    }
    best
}
/// True when path is on a removable drive, an optical drive or a mounted disc image, whose copy is to be brought into
/// work/ before the route starts (a stick can be pulled out, an image unmounted, during a 20-minute build). Windows:
/// the drive's type (removable, or CD-ROM, which is also what a mounted .iso is). Linux: an iso9660 or udf file system,
/// a loop device (a mounted image), a block device the kernel marks removable, or a mount under /media or /run/media
/// (where the desktop mounts what is plugged in). A heuristic: a wrong answer only copies or does not copy.
fn on_removable(path: &str) -> bool {
    #[cfg(test)]
    if let Some(v) = tests::REMOVABLE.get() {
        return v;
    }
    let p = norm(path);
    #[cfg(windows)]
    {
        let drive = splitdrive(&p).0;
        !drive.is_empty() && !drive.starts_with("\\\\") && matches!(crate::win::drive_type(&drive), 2 | 5)
    }
    #[cfg(not(windows))]
    {
        let Some((dev, mp, fs_type)) = linux_mount(&p, "/proc/self/mounts") else { return false };
        if ["iso9660", "udf"].contains(&fs_type.as_str()) || dev.starts_with("/dev/loop") || dev.starts_with("/dev/sr")
        {
            return true;
        }
        if mp.starts_with("/media/") || mp.starts_with("/run/media/") {
            return true;
        }
        if dev.starts_with("/dev/") {
            let name = basename(&realpath(&dev));
            // a partition's disk: sda1 is on sda, mmcblk0p1 on mmcblk0
            let disk = if name.starts_with("mmcblk") || name.starts_with("nvme") {
                name.split('p').next().unwrap_or("")
            } else {
                &name
            };
            for base in [&name, name.trim_end_matches(|c: char| c.is_ascii_digit()), disk] {
                if let Ok(t) = read_text(&format!("/sys/block/{base}/removable")) {
                    return t.trim() == "1";
                }
            }
        }
        false
    }
}
/// An id of the drive path is on, or its nearest folder that exists (a work folder not made yet); None if unknown.
fn device(path: &str) -> Option<u64> {
    let mut p = norm(path);
    loop {
        #[cfg(unix)]
        let id = fs::metadata(&p).ok().map(|m| std::os::unix::fs::MetadataExt::dev(&m));
        #[cfg(windows)]
        let id = crate::win::volume_serial(&p).map(u64::from);
        if id.is_some() {
            return id;
        }
        let up = dirname(&p);
        if up == p || up.is_empty() {
            return None;
        }
        p = up;
    }
}
/// True when the copy at path is to be brought into work/ first (on_removable), but not when work/ is on the same
/// drive (an SD card with both the port and the game: a copy there would only take the space twice).
fn copy_first(path: &str, work: Option<&str>) -> bool {
    if !on_removable(path) {
        return false;
    }
    let here = device(path);
    !work.is_some_and(|w| here.is_some() && here == device(w))
}

// ------------------------------------------------------------------------------------------------- ISO 9660 reader
fn iso_error(text: impl Into<String>) -> Error {
    Error::new("IsoError", text)
}
#[derive(Clone, Debug)]
struct Entry {
    name: String,
    dir: bool,
    /// (first sector, bytes): more than one for a file larger than 4 GB.
    extents: Vec<(u32, u32)>,
    size: u64,
    more: bool,
}
/// A read-only ISO 9660 image: its directory tree and the bytes of a file. Written for this port from ECMA-119
/// (sectors of 2048 bytes, the volume descriptors from sector 16, directory records with little-endian extent and
/// size); a file larger than 4 GB has several records with the "more extents" flag, read one after another. The Joliet
/// tree (names as the disc has them, lower case included) is read when there is one, else the primary one (upper-case
/// names: canon puts back the ones the port reads by name).
///
/// An image is the player's file, not ours: a directory larger than MAX_DIR_BYTES, deeper than MAX_DEPTH, a walk over
/// MAX_ENTRIES entries or MAX_TREE_BYTES of directories, or a directory that leads back to itself is refused
/// (IsoError), and a name that is not a plain file name is left out (plain_name).
struct Iso {
    f: File,
    joliet: bool,
    root: Entry,
}
const SECTOR: usize = 2048;
/// A PS3 disc's biggest folder holds a few hundred names: a few sectors.
const MAX_DIR_BYTES: u64 = 1 << 20;
const MAX_DEPTH: usize = 16;
const MAX_ENTRIES: usize = 200000;
/// All the directories of one walk: folders that overlap could else make a small image read for hours.
const MAX_TREE_BYTES: u64 = 64 << 20;

/// A name that stays in the folder it is extracted to, on both systems: no separator, drive or stream (":"), no
/// control character, no "..", not a name Windows ends or opens otherwise ("a ", NUL, COM1).
fn plain_name(n: &str) -> bool {
    let stem = n.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let port =
        |p: &str| stem.strip_prefix(p).is_some_and(|d| d.chars().count() == 1 && !d.starts_with(char::is_alphabetic));
    let device =
        ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || port("COM") || port("LPT");
    !(n.is_empty() || device || n.ends_with(['.', ' ']) || n.contains(['/', '\\', ':']) || n.contains(char::is_control))
}
#[derive(Default)]
struct Walk {
    seen: HashSet<u32>,
    count: usize,
    bytes: u64,
    out: Vec<(String, Entry)>,
}
impl Iso {
    fn open(path: &str) -> Res<Iso> {
        let f = File::open(path).at(path)?;
        let none = Entry { name: String::new(), dir: true, extents: vec![(0, 0)], size: 0, more: false };
        let mut iso = Iso { f, joliet: false, root: none };
        iso.find_root()?;
        Ok(iso)
    }
    /// n bytes from offset, fewer at the end of the image.
    fn read(&mut self, offset: u64, n: usize) -> Res<Vec<u8>> {
        let mut v = vec![];
        self.f.seek(SeekFrom::Start(offset))?;
        (&mut self.f).take(n as u64).read_to_end(&mut v)?;
        Ok(v)
    }
    fn find_root(&mut self) -> Res<()> {
        let (mut primary, mut joliet) = (None, None);
        for i in 16..32 {
            let d = self.read(i * SECTOR as u64, SECTOR)?;
            if d.len() < SECTOR || d[1..6] != *b"CD001" {
                if primary.is_some() || joliet.is_some() {
                    break;
                }
                return Err(iso_error("not an ISO 9660 image"));
            }
            if (d[0] == 1 || d[0] == 2)
                && let Some((extent, size, _, _)) = record(&d, 156)
            {
                let extents = vec![(extent, size)];
                let root = Entry { name: String::new(), dir: true, extents, size: size.into(), more: false };
                if d[0] == 1 && primary.is_none() {
                    primary = Some(root);
                } else if d[0] == 2 && joliet.is_none() && [*b"%/@", *b"%/C", *b"%/E"].iter().any(|e| d[88..91] == *e) {
                    joliet = Some(root);
                }
            }
            if d[0] == 255 {
                break;
            }
        }
        self.joliet = joliet.is_some();
        self.root = joliet.or(primary).ok_or_else(|| iso_error("no primary volume descriptor"))?;
        Ok(())
    }
    /// The name of a record, without its ";1" version.
    fn name(&self, raw: &[u8]) -> String {
        let all = if self.joliet {
            let units = raw.chunks(2).map(|c| if c.len() == 2 { u16::from_be_bytes([c[0], c[1]]) } else { 0xD800 });
            char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect()
        } else {
            raw.iter().map(|c| if c.is_ascii() { *c as char } else { '\u{fffd}' }).collect::<String>()
        };
        all.split(';').next().unwrap_or("").trim_end_matches('.').to_string()
    }
    /// The entries of a directory, in its order; the key is the name in upper case.
    fn listdir(&mut self, dir: &Entry) -> Res<Vec<(String, Entry)>> {
        if dir.extents.iter().map(|e| u64::from(e.1)).sum::<u64>() > MAX_DIR_BYTES {
            return Err(iso_error(format!("a directory of {} bytes: not a disc image this port reads", dir.size)));
        }
        let mut out: Vec<(String, Entry)> = vec![];
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut last: Option<usize> = None;
        for (extent, size) in &dir.extents {
            let data = self.read(u64::from(*extent) * SECTOR as u64, *size as usize)?;
            let mut at = 0;
            while at < data.len() {
                if data[at] == 0 {
                    at = (at / SECTOR + 1) * SECTOR; // records never cross a sector: the rest of this one is padding
                    continue;
                }
                let Some((ext, sz, flags, raw)) = record(&data, at) else { break };
                at += data[at] as usize;
                if raw == b"\0" || raw == b"\x01" {
                    continue; // the folder itself and the one above it
                }
                let name = self.name(raw);
                if !plain_name(&name) {
                    continue;
                }
                let (key, more) = (name.to_uppercase(), flags & 0x80 != 0);
                if let Some((k, e)) = last.map(|i| &mut out[i])
                    && *k == key
                    && e.more
                {
                    e.extents.push((ext, sz)); // the next extent of a file larger than 4 GB
                    e.size += u64::from(sz);
                    e.more = more;
                    continue;
                }
                let e = Entry { name, dir: flags & 2 != 0, extents: vec![(ext, sz)], size: sz.into(), more };
                let i = *index.entry(key.clone()).or_insert(out.len());
                if i == out.len() {
                    out.push((key, e));
                } else {
                    out[i].1 = e;
                }
                last = Some(i);
            }
        }
        Ok(out)
    }
    /// The entry at rel ("PS3_GAME/PARAM.SFO", any case), or None.
    fn lookup(&mut self, rel: &str) -> Res<Option<Entry>> {
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        if parts.len() > MAX_DEPTH {
            return Ok(None);
        }
        let mut e = self.root.clone();
        for part in parts {
            if !e.dir {
                return Ok(None);
            }
            let key = part.to_uppercase();
            match self.listdir(&e)?.into_iter().find(|x| x.0 == key) {
                Some(x) => e = x.1,
                None => return Ok(None),
            }
        }
        Ok(Some(e))
    }
    fn head(&mut self, e: &Entry, n: usize) -> Res<Vec<u8>> {
        let (ext, size) = e.extents[0];
        self.read(u64::from(ext) * SECTOR as u64, n.min(size as usize))
    }
    /// (relative path, entry) of every file under a directory entry (bounded: see the struct).
    fn walk(&mut self, dir: &Entry, rel: &str) -> Res<Vec<(String, Entry)>> {
        let mut w = Walk::default();
        self.walk_into(dir, rel, &mut w)?;
        Ok(w.out)
    }
    fn walk_into(&mut self, dir: &Entry, rel: &str, w: &mut Walk) -> Res<()> {
        if !w.seen.insert(dir.extents[0].0) {
            return Err(iso_error("a directory of the image leads back to itself"));
        }
        if rel.matches('/').count() >= MAX_DEPTH {
            return Err(iso_error(format!("folders more than {MAX_DEPTH} deep")));
        }
        let entries = self.listdir(dir)?;
        w.bytes = w.bytes.saturating_add(dir.size);
        if w.bytes > MAX_TREE_BYTES {
            return Err(iso_error(format!("more than {} MB of folders", MAX_TREE_BYTES >> 20)));
        }
        for (_, e) in entries {
            w.count += 1;
            if w.count > MAX_ENTRIES {
                return Err(iso_error(format!("more than {MAX_ENTRIES} files")));
            }
            let r = if rel.is_empty() { e.name.clone() } else { format!("{rel}/{}", e.name) };
            if e.dir {
                self.walk_into(&e, &r, w)?;
            } else {
                w.out.push((r, e));
            }
        }
        Ok(())
    }
    /// The file's bytes into dest (a partial file is left as dest.part and replaced when complete).
    fn extract(&mut self, e: &Entry, dest: &str) -> Res<()> {
        let up = dirname(dest);
        fs::create_dir_all(&up).at(&up)?;
        let tmp = format!("{dest}.part");
        let mut out = File::create(&tmp).at(&tmp)?;
        let mut buf = vec![0u8; 4 << 20];
        for (ext, size) in &e.extents {
            self.f.seek(SeekFrom::Start(u64::from(*ext) * SECTOR as u64))?;
            let mut left = *size as usize;
            while left > 0 {
                interrupted()?;
                let want = left.min(buf.len());
                let n = self.f.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(iso_error(format!("{}: the image ends inside the file", e.name)));
                }
                out.write_all(&buf[..n]).at(&tmp)?;
                left -= n;
            }
        }
        drop(out);
        replace(&tmp, dest).at(dest)
    }
    /// The packages in the image's PS3_EXTRA: (relative path, entry, content ID).
    fn pkgs(&mut self) -> Res<Vec<(String, Entry, Option<String>)>> {
        let Some(extra) = self.lookup("PS3_EXTRA")?.filter(|e| e.dir) else { return Ok(vec![]) };
        let mut out = vec![];
        for (rel, e) in self.walk(&extra, "PS3_EXTRA")? {
            if rel.to_uppercase().ends_with(".PKG") {
                let h = self.head(&e, 0x80)?;
                let cid = h.starts_with(rd::PKG_MAGIC).then(|| ascii0(h.get(0x30..0x54.min(h.len())).unwrap_or(&[])));
                out.push((rel, e, cid));
            }
        }
        Ok(out)
    }
}
/// (extent, size, flags, name) of the directory record at buf[at..], or None for padding or a record cut short.
fn record(buf: &[u8], at: usize) -> Option<(u32, u32, u8, &[u8])> {
    let n = *buf.get(at)? as usize;
    let r = buf.get(at..at + n).filter(|_| n >= 34)?;
    let le = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
    let name = &buf[at + 33..(at + 33 + r[32] as usize).min(buf.len())];
    Some((le(2), le(10), r[25], name))
}
/// Where an image's file is extracted to under dest. An image's ISO 9660 names (without a Joliet tree) are upper case;
/// the one the port reads by name gets the name a copy of the disc's folder has. ASSUMPTION: the other names' case does
/// not matter to the port (it reads only PARAM.SFO, TROPDIR, EBOOT.BIN and the data archive from the disc's game).
fn out_path(dest: &str, rel: &str) -> String {
    let canon =
        |c: &str| if c.eq_ignore_ascii_case("DATA_PS3.PSARC") { "data_ps3.psarc".into() } else { c.to_string() };
    let (dir, last) = rel.rsplit_once('/').map_or((None, rel), |(d, l)| (Some(d), l));
    let up = dir.iter().flat_map(|d| d.split('/')).fold(dest.to_string(), |p, c| join2(&p, c));
    join2(&up, &canon(last))
}

// --------------------------------------------------------------------------------------------- the answer
/// An answer; the values that are null are left out.
fn answer(kind: &str, path: &str, result: &str, more: &[(&str, Value)]) -> Dict {
    let mut a = Dict::new();
    a.set("kind", kind);
    a.set("path", path);
    a.set("result", result);
    for (k, v) in more.iter().filter(|x| !x.1.is_null()) {
        a.set(k, v.clone());
    }
    a
}
fn problem(kind: &str, path: &str, code: &str, message: impl Into<String>, more: &[(&str, Value)]) -> Dict {
    let mut a = answer(kind, path, "problem", &[("code", json!(code)), ("message", json!(message.into()))]);
    a.extend(answer(kind, path, "problem", more));
    a
}
/// A copy the port can use: the route prepare() takes, firstrun's options for it and the space it needs.
struct Good<'a> {
    kind: &'a str,
    path: &'a str,
    edition: &'a str,
    message: String,
    firstrun: Vec<String>,
    route: &'a str,
    need_rpcs3: bool,
    need_bytes: u64,
    copy_first: bool,
}
impl Good<'_> {
    fn with(self, more: &[(&str, Value)]) -> Dict {
        let mut a = answer(
            self.kind,
            self.path,
            "ok",
            &[
                ("edition", json!(self.edition)),
                ("message", json!(self.message)),
                ("firstrun", json!(quote_args(&self.firstrun))),
                ("route", json!(self.route)),
                ("need_rpcs3", json!(self.need_rpcs3 as u8)),
                ("need_bytes", json!(self.need_bytes)),
                ("copy_first", json!(self.copy_first as u8)),
                ("args", json!(self.firstrun)),
            ],
        );
        a.extend(answer(self.kind, self.path, "ok", more));
        a
    }
}
/// The key=value lines of an answer (KEYS in order, then result).
fn lines(ans: &Dict) -> Vec<String> {
    let mut out = vec![];
    for k in KEYS {
        let v = ans.get(k).filter(|v| !v.is_null()).map(py_str).unwrap_or_default();
        if !v.is_empty() {
            out.push(format!("{k}={}", splitlines(&v).join(" ")));
        }
    }
    out.push(format!("result={}", some(ans, "result").unwrap_or("problem")));
    out
}

// ------------------------------------------------------------------------------------------------ identify
/// What the player pointed at: KEYS and "result" ok|problem, plus what prepare() needs ("route", "src", "args", ...).
/// Never fails for anything the player gives: a problem answer instead. Reads only names, sizes and the first bytes of
/// the files it looks at (a package's header, a PARAM.SFO, the directory of an image), never a .rap. work: the port's
/// work folder, to leave out the RPCS3 download when it is already there.
pub fn identify(path: &str, rap: Option<&str>, work: Option<&str>) -> Dict {
    identify_at(path, rap, work, 0)
}
fn identify_at(path: &str, rap: Option<&str>, work: Option<&str>, depth: usize) -> Dict {
    try_identify(path, rap, work, depth).unwrap_or_else(|e| {
        let p = if path.is_empty() { String::new() } else { norm(path) };
        problem("unknown", &p, "unreadable", format!("That could not be read ({}: {e}).", e.name), &[])
    })
}
fn try_identify(path: &str, rap: Option<&str>, work: Option<&str>, depth: usize) -> Res<Dict> {
    if path.trim().is_empty() {
        return Ok(problem("missing", "", "missing", format!("Nothing was given. {WHAT_TO_POINT}."), &[]));
    }
    // a path found in a folder is taken as it is, and so is a given one that is there: its name may end in a quote
    let given = norm(path);
    let p = if depth > 0 || exists(&given) { given } else { norm(unquoted(path)) };
    let rap = rap.filter(|r| !r.is_empty()).map(|r| norm(unquoted(r)));
    let work = work.filter(|w| !w.is_empty());
    if !exists(&p) {
        let text = format!("Nothing is there: the folder or file does not exist. {WHAT_TO_POINT}.");
        return Ok(problem("missing", &p, "missing", text, &[]));
    }
    let ask = Ask { rap: rap.as_deref(), work };
    if isfile(&p) { ask.file(&p, depth) } else { ask.folder(&p, depth) }
}
/// The other answers of one question: the licence the player gave, the port's work folder.
struct Ask<'a> {
    rap: Option<&'a str>,
    work: Option<&'a str>,
}
impl Ask<'_> {
    fn file(&self, p: &str, depth: usize) -> Res<Dict> {
        let name = basename(p);
        let low = name.to_lowercase();
        let no = |code, text: String| Ok(problem("unknown", p, code, text, &[]));
        if low.ends_with(".rap") {
            return no(
                "no_pkg",
                "That is a PlayStation Store licence (.rap), not the game. Point at the game's .pkg and give this .rap \
                 with it (or keep it beside the .pkg, named after its content ID)."
                    .into(),
            );
        }
        if ARCHIVES.iter().any(|a| low.ends_with(a)) {
            return no(
                "archive",
                "That is a compressed archive. Unpack it first, then point at what was inside it (the game's folder, \
                 the .pkg or the .iso)."
                    .into(),
            );
        }
        let h = start_of(p, 0x8006);
        if h.starts_with(rd::PKG_MAGIC) {
            return Ok(self.pkg(p));
        }
        if h.get(0x8001..0x8006) == Some(b"CD001") || low.ends_with(".iso") {
            return self.iso(p);
        }
        const PARTS: [&str; 6] =
            ["param.sfo", "eboot.bin", "eboot.elf", "data_ps3.psarc", "data_ps3.psarc.edat", "ps3_disc.sfb"];
        if PARTS.contains(&low.as_str()) {
            let mut d = dirname(p);
            if basename(&d).to_uppercase() == "USRDIR" && low != "eboot.elf" {
                d = dirname(&d);
            }
            if (low == "eboot.elf" || low == "data_ps3.psarc")
                && let Some(dec) = self.decrypted(&d)
            {
                return Ok(dec);
            }
            return self.folder(&d, depth);
        }
        no("not_a_game", format!("That file ({name}) is not part of Killzone HD. {WHAT_TO_POINT}."))
    }

    fn pkg(&self, p: &str) -> Dict {
        let cid = rd::pkg_content_id(p).unwrap_or_default();
        let id = |c: &str| if c.is_empty() { Value::Null } else { json!(c) };
        let Some(title) = store_title(&cid) else {
            let shown = if cid.is_empty() { "no content ID" } else { &cid };
            let text = format!("That package is another game's ({shown}), not Killzone HD (NPUA80856 or NPEA00418).");
            return problem("pkg", p, "not_a_game", text, &[("content_id", id(&cid)), ("edition", json!("unknown"))]);
        };
        let edition = edition_key(title);
        let copy = copy_first(p, self.work);
        let no_rap = |text: String| {
            let more = [
                ("content_id", json!(cid)),
                ("title", json!(title)),
                ("edition", json!(edition)),
                ("need_rap", json!(1)),
                ("need_rpcs3", json!(1)),
            ];
            problem("pkg-store", p, "no_rap", text, &more)
        };
        if let Some(rap) = self.rap.filter(|r| !isfile(r)) {
            return no_rap(format!(
                "The licence given ({}) is not there. Give the .rap of this package, or put it beside the package \
                 named {cid}.rap.",
                basename(rap)
            ));
        }
        let size = size_or0(p);
        if let Some(found) = find_rap(&dirname(p), &cid, self.rap) {
            return Good {
                kind: "pkg-store",
                path: p,
                edition,
                message: format!(
                    "The PlayStation Store package of Killzone HD ({}, {title}) with its licence: the official RPCS3 \
                     installs it in the port's work folder and makes the decrypted copies {RAP_NOTE}.",
                    edition_name(edition)
                ),
                firstrun: argv(["--copy", p, "--rap", &found]),
                route: "store",
                need_rpcs3: true,
                need_bytes: total(&[
                    size,
                    size,
                    if copy { size } else { 0 },
                    decrypted_bytes(edition),
                    rpcs3_bytes(self.work),
                ]),
                copy_first: copy,
            }
            .with(&[
                ("title", json!(title)),
                ("content_id", json!(cid)),
                ("src", json!(p)),
                ("rap", json!(found)),
                ("need_rap", json!(0)),
            ]);
        }
        if cid == EU_CID {
            return no_rap(format!(
                "That is the European PlayStation Store package ({cid}), but its licence was not found. Give its .rap \
                 too, or put it beside the package named {cid}.rap."
            ));
        }
        // The US content ID without a licence: the Killzone Trilogy disc's package (the Store's has the same content
        // ID and size; rpcs3_disc tells them apart by SHA-256 and names a Store package then)
        Good {
            kind: "pkg",
            path: p,
            edition: "trilogy-us",
            message:
                "The Killzone HD package of the Killzone Trilogy disc (NPUA80856): the official RPCS3 installs it \
                      in the port's work folder (a PlayStation Store package needs its .rap too)."
                    .into(),
            firstrun: argv([if copy { "--copy" } else { "--disc" }, p]),
            route: "disc",
            need_rpcs3: true,
            need_bytes: total(&[if copy { size } else { 0 }, rd::NEED_FREE, rpcs3_bytes(self.work)]),
            copy_first: copy,
        }
        .with(&[
            ("title", json!(imp::TITLE)),
            ("content_id", json!(cid)),
            ("src", json!(p)),
            ("need_rap", json!(0)),
        ])
    }

    fn iso(&self, p: &str) -> Res<Dict> {
        let mut iso = match Iso::open(p) {
            Ok(i) => i,
            Err(e) => {
                let text = format!(
                    "That file is not a disc image this port can read ({e}). Point at a .iso made from the disc, or \
                     at the disc's folder."
                );
                return Ok(problem("iso", p, "not_iso", text, &[]));
            }
        };
        let no = |text: String, more: &[(&str, Value)]| Ok(problem("iso", p, "not_a_game", text, more));
        let copy = copy_first(p, self.work);
        let (sfo, eboot) = (iso.lookup("PS3_GAME/PARAM.SFO")?, iso.lookup("PS3_GAME/USRDIR/EBOOT.BIN")?);
        let Some(sfo) = sfo else {
            let text = "That disc image has no PS3_GAME/PARAM.SFO: it is not a PS3 game disc.";
            return no(format!("{text} {WHAT_TO_POINT}."), &[]);
        };
        let sfo = iso.head(&sfo, 1 << 16)?;
        let eboot = eboot.map(|e| iso.head(&e, 4)).transpose()?;
        // An image whose files are still encrypted as on the disc has neither file's signature; a decrypted image has
        // both. Tried on Windows (2026-12-23) with the US disc's decrypted image encrypted again as on the disc; not
        // with an original image.
        if !sfo.starts_with(b"\0PSF") || eboot.is_some_and(|e| e != b"SCE\0") {
            let text = "That disc image is still encrypted as it is on the disc, and this port cannot read that kind \
                        of image. Use a decrypted image, or a copy of the disc's folder whose files read as the game \
                        reads them (docs/GETTING-FILES.md).";
            return Ok(problem("iso-encrypted", p, "iso_encrypted", text, &[("edition", json!("unknown"))]));
        }
        let fields = edition::sfo_fields_bytes(&sfo);
        let title = fields.get("TITLE_ID").map_or("", String::as_str);
        let mut good = Good {
            kind: "iso",
            path: p,
            edition: "eu",
            message: "A decrypted image of the European Killzone HD disc (BCES01743): its game files are extracted \
                      into the port's work folder and the official RPCS3 decrypts a copy of its EBOOT."
                .into(),
            firstrun: argv(["--copy", p]),
            route: "iso",
            need_rpcs3: true,
            need_bytes: 0,
            copy_first: copy,
        };
        if title == imp::EU_DISC_TITLE {
            let game = iso.lookup("PS3_GAME")?.ok_or_else(|| iso_error("no PS3_GAME folder"))?;
            let size = iso.walk(&game, "")?.iter().fold(0, |a, x| total(&[a, x.1.size]));
            if let Some(bad) = other_version(&fields, title) {
                let more = [("title", json!(title)), ("edition", json!("eu"))];
                return Ok(problem("iso", p, "other_edition", bad, &more));
            }
            good.need_bytes = total(&[size, edition::EU.eboot.0, rpcs3_bytes(self.work)]);
            return Ok(good.with(&[("title", json!(title)), ("src", json!(p))]));
        }
        if title == TRILOGY_DISC {
            let Some(pkg) = iso.pkgs()?.into_iter().find(|x| x.2.as_deref() == Some(US_CID)) else {
                return no(
                    "That image of the Killzone Trilogy disc has no Killzone HD package in its PS3_EXTRA folder."
                        .into(),
                    &[("edition", json!("trilogy-us"))],
                );
            };
            good.edition = "trilogy-us";
            good.message = "A decrypted image of the Killzone Trilogy disc: its Killzone HD package is extracted into \
                            the port's work folder and the official RPCS3 installs it."
                .into();
            good.need_bytes = total(&[pkg.1.size, rd::NEED_FREE, rpcs3_bytes(self.work)]);
            return Ok(good.with(&[("title", json!(imp::TITLE)), ("content_id", json!(US_CID)), ("src", json!(p))]));
        }
        no(
            format!(
                "That is the disc image of another game ({}), not Killzone HD (the Killzone Trilogy disc BCUS98116 or \
                 the European disc BCES01743).",
                if title.is_empty() { "no title" } else { title }
            ),
            &[("edition", json!("unknown"))],
        )
    }

    /// The decrypted files EBOOT.elf and data_ps3.psarc in d (or its USRDIR), judged by their first bytes and size
    /// (the check step hashes them), with the game folder found beside them; None when they are not there.
    fn decrypted(&self, d: &str) -> Option<Dict> {
        let both = |b: &String| isfile(&join2(b, "EBOOT.elf")) && isfile(&join2(b, "data_ps3.psarc"));
        let base = [d.to_string(), join2(d, "USRDIR")].into_iter().find(both)?;
        let (eboot, psarc) = (join2(&base, "EBOOT.elf"), join2(&base, "data_ps3.psarc"));
        if start_of(&eboot, 4) != b"\x7fELF" || start_of(&psarc, 4) != b"PSAR" {
            let text = "EBOOT.elf and data_ps3.psarc are there but are not decrypted files (an ELF and a PSARC).";
            return Some(problem("decrypted", d, "not_a_game", format!("{text} {WHAT_TO_POINT}."), &[]));
        }
        let size = size_or0(&psarc);
        let edition = match edition::EDITIONS.iter().find(|e| e.psarc.0 == size) {
            Some(e) if e.name == "US" => "us",
            Some(_) => "eu",
            None => "unknown",
        };
        let sfo_in = |g: &String| isfile(&join2(g, "PARAM.SFO"));
        let game = [d.to_string(), dirname(d), dirname(&base)].into_iter().find(sfo_in);
        let title = game.as_ref().and_then(|g| edition::sfo_title(&join2(g, "PARAM.SFO")));
        let mut firstrun = game.as_ref().map_or(vec![], |g| argv(["--game", g]));
        firstrun.extend(argv(["--eboot", &eboot, "--psarc", &psarc]));
        let copy = copy_first(&eboot, self.work);
        let named = if edition == "unknown" { String::new() } else { format!(", {}", edition_name(edition)) };
        let mut message = format!(
            "Decrypted files (EBOOT.elf and data_ps3.psarc{named}): used as they are; the check step compares them \
             with the tested files."
        );
        if game.is_none() {
            message += " The installed game's folder (with PARAM.SFO) is needed too: give it under Advanced.";
        }
        let good = Good {
            kind: "decrypted",
            path: d,
            edition,
            message,
            firstrun,
            route: "decrypted",
            need_rpcs3: false,
            need_bytes: if copy { total(&[size_or0(&eboot), size]) } else { 0 },
            copy_first: copy,
        };
        let more = [("title", json!(title)), ("eboot", json!(eboot)), ("psarc", json!(psarc)), ("game", json!(game))];
        Some(good.with(&more))
    }

    /// An installed game folder (PARAM.SFO and USRDIR) of NPUA80856 or NPEA00418. r: resolve() of the RPCS3 that has
    /// it, when the player gave that RPCS3 (its vfs.yml may keep the game where the game's folder does not tell).
    fn installed(&self, game: &str, title: &str, r: Option<Dict>) -> Dict {
        let edition = edition_key(title);
        let known = [("title", json!(title)), ("edition", json!(edition))];
        if let Some(bad) = other_version(&edition::sfo_fields(&join2(game, "PARAM.SFO")), title) {
            return problem("installed", game, "other_edition", bad, &known);
        }
        let usr = join2(game, "USRDIR");
        let missing: Vec<&str> =
            ["EBOOT.BIN", "data_ps3.psarc.edat"].into_iter().filter(|n| !isfile(&join2(&usr, n))).collect();
        if !missing.is_empty() {
            let text = format!(
                "That Killzone HD folder ({title}) is missing USRDIR/{}: install or copy the game again.",
                missing.join(" and USRDIR/")
            );
            return problem("installed", game, "game_incomplete", text, &known);
        }
        let mut good = Good {
            kind: "installed",
            path: game,
            edition,
            message: format!(
                "Killzone HD ({}, {title}) installed in your RPCS3: your RPCS3 makes the decrypted copies in the \
                 port's work folder.",
                edition_name(edition)
            ),
            firstrun: argv(["--rpcs3", game]),
            route: "rpcs3",
            need_rpcs3: false,
            need_bytes: decrypted_bytes(edition),
            copy_first: false,
        };
        let r = r.or_else(|| in_rpcs3(game));
        if r.as_ref().is_some_and(|r| r.text("status") == "ok") {
            return good.with(&[("title", json!(title)), ("src", json!(game)), ("game", json!(game))]);
        }
        // No RPCS3 of the player's has it (copied from a PS3, or an RPCS3 whose program is not found): the official
        // RPCS3 decrypts the copies. A Store copy's archive (licence type 1 or 2) needs its .rap.
        let edat = join2(&usr, "data_ps3.psarc.edat");
        let cid = edat_content_id(&edat);
        let hdd0 = r.map(|r| r.text("dev_hdd0").to_string());
        let mut found = None;
        if matches!(imp::edat_license(&edat), Some(1 | 2)) {
            found = match (self.rap, &cid) {
                (Some(rap), _) => isfile(rap).then(|| rap.to_string()),
                (None, Some(cid)) => find_rap(game, cid, None).or_else(|| find_rap(&dirname(game), cid, None)),
                (None, None) => None,
            };
            if found.is_none() && hdd0.as_deref().unwrap_or("").is_empty() {
                let beside =
                    cid.as_ref().map_or(".".into(), |c| format!(", or put it beside the folder named {c}.rap."));
                let text = format!(
                    "That Killzone HD folder ({title}) is a PlayStation Store copy, and its data archive needs its \
                     licence: give its .rap too{beside}"
                );
                let more = [
                    ("title", json!(title)),
                    ("edition", json!(edition)),
                    ("need_rap", json!(1)),
                    ("need_rpcs3", json!(1)),
                    ("content_id", json!(cid)),
                ];
                return problem("installed", game, "no_rap", text, &more);
            }
        }
        let copy = copy_first(game, self.work);
        good.message = format!(
            "Killzone HD ({}, {title}), an installed game folder that no RPCS3 of yours has: the official RPCS3 makes \
             the decrypted copies in the port's work folder{}.",
            edition_name(edition),
            if found.is_some() { format!(" {RAP_NOTE}") } else { String::new() }
        );
        good.firstrun = argv(["--copy", game]);
        if let Some(f) = &found {
            good.firstrun.extend(argv(["--rap", f]));
        }
        good.route = "official";
        good.need_rpcs3 = true;
        let copied = if copy { tree_bytes(game) } else { 0 };
        good.need_bytes = total(&[good.need_bytes, copied, rpcs3_bytes(self.work)]);
        good.copy_first = copy;
        good.with(&[
            ("title", json!(title)),
            ("src", json!(game)),
            ("game", json!(game)),
            ("rap", json!(found)),
            ("hdd0", json!(hdd0)),
            ("content_id", json!(cid)),
            ("need_rap", json!(0)),
        ])
    }

    fn disc_eu(&self, p: &str, g: &str) -> Res<Dict> {
        let known = [("title", json!(imp::EU_DISC_TITLE)), ("edition", json!("eu"))];
        if let Some(code) = rd::eu_disc_problem(g, edition::EU.psarc.0)? {
            return Ok(problem("disc-eu", p, code, rd::help(code), &known));
        }
        if let Some(bad) = other_version(&edition::sfo_fields(&join2(g, "PARAM.SFO")), imp::EU_DISC_TITLE) {
            return Ok(problem("disc-eu", p, "other_edition", bad, &known));
        }
        let copy = copy_first(g, self.work);
        Ok(Good {
            kind: "disc-eu",
            path: p,
            edition: "eu",
            message: format!(
                "A copy of the European Killzone HD disc (BCES01743): the official RPCS3 decrypts a copy of its EBOOT, \
                 and its data archive is read {}",
                if copy { "from the copy made in the port's work folder." } else { "where it is." }
            ),
            firstrun: argv([if copy { "--copy" } else { "--disc" }, p]),
            route: "disc",
            need_rpcs3: true,
            need_bytes: total(&[edition::EU.eboot.0, if copy { tree_bytes(g) } else { 0 }, rpcs3_bytes(self.work)]),
            copy_first: copy,
        }
        .with(&[("title", json!(imp::EU_DISC_TITLE)), ("src", json!(p)), ("game", json!(g))]))
    }

    /// An RPCS3 folder: the game installed in it, else a Killzone HD disc its games.yml lists.
    fn rpcs3(&self, p: &str, depth: usize) -> Res<Dict> {
        let r = imp::resolve(Some(p), None);
        if let Some(game) = some(&r, "game").map(String::from) {
            let ready = r.text("status") == "ok";
            let title = some(&r, "title").unwrap_or(imp::TITLE).to_string();
            if ready && title == imp::EU_DISC_TITLE {
                return self.folder(&game, depth + 1);
            }
            let mut a = self.installed(&game, &title, Some(r));
            // p, not the game: the build looks the game up again from there
            let first = match a.text("route") {
                "rpcs3" if ready => "--rpcs3",
                "official" if !ready => "--copy",
                _ => return Ok(a),
            };
            let mut args = argv([first, p]);
            args.extend(a["args"].as_array().into_iter().flatten().skip(2).map(py_str));
            a.set("firstrun", quote_args(&args));
            a.set("args", args);
            a.set("path", p);
            return Ok(a);
        }
        for serial in [imp::EU_DISC_TITLE, TRILOGY_DISC] {
            let g = loc::game_path(p, serial);
            if g.truthy("ok") && depth < 2 {
                let mut a = identify_at(g.text("disc_dir"), self.rap, self.work, depth + 1);
                if a.text("result") == "ok" {
                    a.set("kind", "rpcs3-listed");
                    let m = a.text("message").to_string();
                    let at = g.text("disc_dir");
                    a.set("message", format!("RPCS3 lists a Killzone HD disc ({serial}) at {at}. {m}"));
                }
                return Ok(a);
            }
        }
        let text = format!(
            "That RPCS3 folder has no Killzone HD: it is not installed in its dev_hdd0/game and no Killzone HD disc is \
             in its game list. Install the game in RPCS3, or point at your copy itself ({}).",
            &WHAT_TO_POINT[9..]
        );
        Ok(problem("unknown", p, "not_found", text, &[]))
    }

    fn folder(&self, p: &str, depth: usize) -> Res<Dict> {
        let names = names_in(p);
        // the name as the folder has it (a copy made on Windows may say Ps3_game); the last one when two differ in case
        let child =
            |want: &str| join2(p, names.iter().rfind(|n| n.to_uppercase() == want).map_or(want, String::as_str));
        let up = dirname(p);
        if loc::is_rpcs3(p) {
            return self.rpcs3(p, depth);
        }
        if basename(p).to_uppercase() == "USRDIR" && isfile(&join2(&up, "PARAM.SFO")) {
            return self.folder(&up, depth);
        }
        if let Some(g) = rd::find_eu_disc(p) {
            return self.disc_eu(p, &g);
        }
        let sfo = child("PARAM.SFO");
        if isfile(&sfo) {
            let title = edition::sfo_title(&sfo).unwrap_or_default();
            if let Some(dec) = self.decrypted(p) {
                return Ok(dec); // decrypted files kept beside the game's PARAM.SFO
            }
            if imp::TITLES.contains(&title.as_str()) {
                return Ok(self.installed(p, &title, None));
            }
            if title == TRILOGY_DISC && up != p {
                return self.folder(&up, depth); // the Trilogy disc's PS3_GAME: its package is in PS3_EXTRA, beside it
            }
            let shown = if title.is_empty() { "its PARAM.SFO has no title" } else { &title };
            let text = format!(
                "That is another game's folder ({shown}), not Killzone HD (NPUA80856, NPEA00418 or BCES01743). \
                 {WHAT_TO_POINT}."
            );
            return Ok(problem("unknown", p, "not_a_game", text, &[("edition", json!("unknown"))]));
        }
        if let Some(dec) = self.decrypted(p) {
            return Ok(dec);
        }
        if looks_like_disc(p) {
            let (pkg, eu) = find_pkg(p, WALK_DIRS);
            if let Some(pkg) = pkg {
                let mut a = self.pkg(&pkg);
                if a.text("result") == "ok" && a.text("kind") == "pkg" {
                    // the disc's folder: the route takes it as it is
                    let copy = a.truthy("copy_first");
                    let args = argv(if copy { ["--copy", &pkg] } else { ["--disc", p] });
                    a.set("kind", "disc-us");
                    a.set("path", p);
                    a.set("src", if copy { &pkg } else { p });
                    a.set(
                        "message",
                        "A copy of the Killzone Trilogy disc: the official RPCS3 installs its Killzone HD package in \
                         the port's work folder.",
                    );
                    a.set("firstrun", quote_args(&args));
                    a.set("args", args);
                }
                return Ok(a);
            }
            if let Some(first) = eu {
                return Ok(self.pkg(&first));
            }
            let title = edition::sfo_title(&join2(&child("PS3_GAME"), "PARAM.SFO")).unwrap_or_default();
            let other = !title.is_empty() && title != TRILOGY_DISC;
            let text = format!(
                "That is a PS3 disc copy{}, but no Killzone HD package or game is in it. Point at the Killzone Trilogy \
                 disc's folder (with PS3_EXTRA in it) or the European Killzone HD disc's (with PS3_GAME in it).",
                if other { format!(" of another game ({title})") } else { String::new() }
            );
            return Ok(problem("unknown", p, "not_a_game", text, &[("edition", json!("unknown"))]));
        }
        // A folder that holds the copy: a Store package (with its licence), one disc image, one game folder
        let with = |ext: &str| -> Vec<String> {
            names.iter().filter(|n| n.to_lowercase().ends_with(ext)).map(|n| join2(p, n)).collect()
        };
        let next = |q: &str| Ok(identify_at(q, self.rap, self.work, depth + 1));
        let ours = |x: &String| rd::pkg_content_id(x).is_some_and(|c| store_title(&c).is_some());
        if depth < 2
            && let Some(pkg) = with(".pkg").into_iter().find(ours)
        {
            return next(&pkg);
        }
        let isos: Vec<String> = with(".iso").into_iter().filter(|x| isfile(x)).collect();
        if isos.len() == 1 && depth < 2 {
            return next(&isos[0]);
        }
        let inside = games_inside(p);
        if inside.len() == 1 && depth < 2 {
            return next(&join2(p, &inside[0]));
        }
        let no = |code: &str, text: String| Ok(problem("unknown", p, code, text, &[]));
        if !inside.is_empty() {
            return no(
                "games_inside",
                format!(
                    "Killzone HD is in more than one folder inside that one ({}): point at the one to use.",
                    inside.join(", ")
                ),
            );
        }
        if names.iter().any(|n| is_rap(n)) {
            return no(
                "no_pkg",
                "That folder holds a PlayStation Store licence (.rap) but not the game's package (.pkg) of Killzone HD. \
                 Point at the .pkg and give the .rap with it."
                    .into(),
            );
        }
        if isos.len() > 1 {
            let text = "That folder holds several disc images: point at the one of Killzone HD.";
            return no("not_a_game", text.into());
        }
        let what = match names.len() {
            0 => "nothing".to_string(),
            n => format!("{n} item(s), none of them Killzone HD"),
        };
        no("not_a_game", format!("That folder holds {what}. {WHAT_TO_POINT}."))
    }
}
/// The licence for a Store package: the one given (it must be there), else <content ID>.rap in `folder` (any case).
/// Only names are compared: the file is never read here.
fn find_rap(folder: &str, cid: &str, rap: Option<&str>) -> Option<String> {
    if let Some(r) = rap {
        return isfile(r).then(|| r.to_string());
    }
    let want = format!("{cid}.rap").to_lowercase();
    names_in(folder).into_iter().find(|n| n.to_lowercase() == want).map(|n| join2(folder, &n))
}
/// A sentence when a known title's PARAM.SFO names another version than 01.00 (only a field that is there).
fn other_version(fields: &BTreeMap<String, String>, title: &str) -> Option<String> {
    let v = ["VERSION", "APP_VER"].iter().filter_map(|k| fields.get(*k)).find(|v| !v.is_empty() && *v != "01.00")?;
    Some(format!(
        "That is Killzone HD {title} version {v}, and the port was made from version 01.00. The port cannot use this \
         version yet. Please report it at github.com/gustavomorinaga/project-vekta/issues, with the edition and version \
         named here."
    ))
}
/// rpcs3_import::resolve() of the RPCS3 that has this very game folder, or None.
fn in_rpcs3(game: &str) -> Option<Dict> {
    if imp::rpcs3_root_of(game).is_none() && imp::game_of(game).is_none() {
        return None;
    }
    let r = imp::resolve(Some(game), None);
    let same = |a: &str, b: &str| normcase(&realpath(a)) == normcase(&realpath(b));
    some(&r, "game").is_some_and(|g| same(g, game)).then_some(r)
}
/// The content ID in an .edat's NPD header (bytes 0x10 to 0x40), or None. It becomes a file's name (its licence's), so
/// only the characters a content ID has are taken.
fn edat_content_id(edat: &str) -> Option<String> {
    let h = start_of(edat, 0x40);
    if h.len() < 0x40 || !h.starts_with(b"NPD\0") {
        return None;
    }
    let id = ascii0(&h[0x10..0x40]);
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

// How far the search for a disc's package looks under a folder (without a limit a stray .pkg in a big folder, such as
// Downloads, made identify walk it all, longer than the setup's 60 s wait). PS3_EXTRA/<folder>/DATA000.PKG is 2 folders
// down, and the disc's folder may be one more below the answer.
const WALK_DEPTH: usize = 4;
const WALK_DIRS: usize = 400;
const WALK_SECS: f64 = 3.0;
const WALK_PKGS: usize = 40;
/// The disc's package (the US content ID) under folder p, PS3_EXTRA first, looking at most WALK_DEPTH folders deep,
/// max_dirs folders, WALK_SECS seconds and WALK_PKGS package headers; else the first European Store package seen.
fn find_pkg(p: &str, max_dirs: usize) -> (Option<String>, Option<String>) {
    let t0 = Instant::now();
    let hits = rd::pkgs_under(p, WALK_DEPTH, |dirs, pkgs| {
        dirs >= max_dirs || pkgs >= WALK_PKGS || t0.elapsed().as_secs_f64() > WALK_SECS
    });
    let mut eu = None;
    for h in hits.into_iter().take(WALK_PKGS) {
        match rd::pkg_content_id(&h).as_deref() {
            Some(US_CID) => return (Some(h), None),
            Some(EU_CID) if eu.is_none() => eu = Some(h),
            _ => {}
        }
    }
    (None, eu)
}
/// A folder laid out as a PS3 disc (or a part of one) whatever the game: PS3_GAME, PS3_EXTRA or PS3_DISC.SFB in it,
/// PS3_EXTRA itself, or a folder holding a .pkg and no .rap.
fn looks_like_disc(p: &str) -> bool {
    let names: Vec<String> = names_in(p).iter().map(|n| n.to_uppercase()).collect();
    let has = |ext: &str| names.iter().any(|n| n.ends_with(ext));
    basename(&normpath(p)).to_uppercase() == "PS3_EXTRA"
        || (has(".PKG") && !has(".RAP"))
        || names.iter().any(|n| ["PS3_GAME", "PS3_EXTRA", "PS3_DISC.SFB"].contains(&n.as_str()))
}
/// The folders right inside d whose PARAM.SFO names Killzone HD (NPUA80856, NPEA00418 or the European disc's
/// BCES01743), by name.
pub fn games_inside(d: &str) -> Vec<String> {
    let ours = |t: &str| imp::TITLES.contains(&t) || t == imp::EU_DISC_TITLE;
    let title = |n: &String| edition::sfo_title(&join!(d, n, "PARAM.SFO"));
    names_in(d).into_iter().filter(|n| title(n).is_some_and(|t| ours(&t))).collect()
}

// ---------------------------------------------------------------------------------- the old rules, answered here
/// The disc route's copies: the Killzone Trilogy disc or its package, the European disc; also a folder laid out as a PS3
/// disc that is not Killzone HD, so that the disc route names what is wrong with it. A Store package with its licence,
/// an image, an installed game or decrypted files are not.
pub fn is_disc(path: &str) -> bool {
    let a = identify(path, None, None);
    match a.text("kind") {
        "disc-us" | "disc-eu" | "pkg" => true,
        "unknown" | "missing" if a.text("code") != "no_pkg" => {
            let p = norm(path);
            exists(&p) && if isfile(&p) { p.to_lowercase().ends_with(".pkg") } else { looks_like_disc(&p) }
        }
        _ => false,
    }
}
/// The RPCS3 folder one of the given paths lies in (the player pointed into RPCS3's dev_hdd0 or dev_flash), or a game
/// folder that an RPCS3 found elsewhere has (its vfs.yml keeps games outside its folder); else None.
pub fn rpcs3_hint(paths: &Dict) -> Option<String> {
    if let Some(r) = ["game", "eboot", "psarc"].iter().filter_map(|k| some(paths, k)).find_map(imp::rpcs3_root_of) {
        return Some(r);
    }
    ["game", "eboot"].iter().filter_map(|k| some(paths, k)).find_map(|p| {
        imp::game_of(p)?;
        let r = imp::resolve(Some(p), None);
        (r.truthy("root") && r.truthy("game")).then(|| p.to_string())
    })
}

// ------------------------------------------------------------------------------------------------------- find
/// The top folder of each drive: on Windows every drive letter that is a local, removable or optical drive (not a
/// network drive); on Linux every mounted block device, but the system's own folders.
fn drive_roots() -> Vec<String> {
    #[cfg(windows)]
    {
        let mask = crate::win::drives();
        (b'A'..=b'Z')
            .filter(|c| mask >> (c - b'A') & 1 == 1)
            .map(|c| format!("{}:", c as char))
            .filter(|d| matches!(crate::win::drive_type(d), 2 | 3 | 5 | 6))
            .map(|d| d + "\\")
            .collect()
    }
    #[cfg(not(windows))]
    {
        let skip = ["/boot", "/snap", "/proc", "/sys", "/dev", "/run/user", "/var/lib"];
        let mut out = vec![];
        for (dev, mp, _) in mounts("/proc/self/mounts") {
            if dev.starts_with("/dev/") && mp != "/" && !skip.iter().any(|s| mp.starts_with(s)) && !out.contains(&mp) {
                out.push(mp);
            }
        }
        out
    }
}
/// The copies found without asking: the game in RPCS3's usual places (or hint) and the Killzone HD discs its games.yml
/// lists (no wide scans, never a .rap, act.dat or exdata), and a PS3 disc at the top folder of a drive (PS3_DISC.SFB:
/// only whether it is there). identify()'s answers, those that can be used first; copies that are not Killzone HD are
/// left out.
pub fn find(hint: Option<&str>, work: Option<&str>) -> Vec<Dict> {
    find_in(hint, &drive_roots(), work)
}
fn find_in(hint: Option<&str>, drives: &[String], work: Option<&str>) -> Vec<Dict> {
    let hint = hint.filter(|h| !h.is_empty());
    let mut roots: Vec<String> =
        loc::find_rpcs3(hint).iter().filter_map(|c| some(c, "root").map(String::from)).collect();
    if hint.is_none() {
        roots.extend(imp::nested_portables());
    }
    roots.retain(|r| loc::is_rpcs3(r));
    // no "There is no disk in the drive" box while drives are looked at (SEM_FAILCRITICALERRORS)
    #[cfg(windows)]
    let old = crate::win::error_mode(1);
    roots.extend(drives.iter().filter(|d| isfile(&join2(d, "PS3_DISC.SFB"))).cloned());
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    for path in roots {
        if seen.insert(normcase(&realpath(&path))) {
            let a = identify(&path, None, work);
            if !["unknown", "missing"].contains(&a.text("kind")) {
                out.push(a);
            }
        }
    }
    #[cfg(windows)]
    crate::win::error_mode(old);
    out.sort_by_key(|a| a.text("result") != "ok");
    out
}

// ---------------------------------------------------------------------------------------------------- prepare
/// dst as a hard link to src (no second copy, and the file is not even opened), else (another drive, or a file system
/// without hard links) a byte-for-byte copy, which opens it but never looks at what is in it. Used for the .rap too: it
/// is only ever handed on.
fn place(src: &str, dst: &str) -> Res<()> {
    let up = dirname(dst);
    fs::create_dir_all(&up).at(&up)?;
    let _ = fs::remove_file(dst);
    // the file a link names, not the link: a relative one would lead nowhere from the staging folder
    if fs::hard_link(realpath(src), dst).is_ok() { Ok(()) } else { copy_bytes(src, dst) }
}
/// shutil.copyfile that a Ctrl+C ends.
fn copy_bytes(src: &str, dst: &str) -> Res<()> {
    let (mut a, mut b) = (File::open(src).at(src)?, File::create(dst).at(dst)?);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        interrupted()?;
        let n = a.read(&mut buf).at(src)?;
        if n == 0 {
            return Ok(());
        }
        b.write_all(&buf[..n]).at(dst)?;
    }
}
/// src (a file or a folder) copied into dst; files already there with the same size are kept (a run stopped half-way
/// goes on).
fn copy_tree(src: &str, dst: &str, log: Log, step: Step) -> Res<String> {
    let mut files = vec![];
    if isfile(src) {
        files.push((src.to_string(), dst.to_string()));
    } else {
        for (d, _, names) in walk(src) {
            for n in names {
                let s = join2(&d, &n);
                let rel = relpath(&s, src).ok_or_else(|| Error::new("ValueError", "path is on another drive"))?;
                files.push((s, join2(dst, &rel)));
            }
        }
    }
    for (i, (s, d)) in files.iter().enumerate() {
        if isfile(d) && size_or0(d) == size_or0(s) {
            continue;
        }
        step(i, files.len(), &basename(s));
        let up = dirname(d);
        fs::create_dir_all(&up).at(&up)?;
        let part = format!("{d}.part");
        copy_bytes(s, &part)?;
        replace(&part, d).at(d)?;
    }
    log(&format!("intake: {} file(s) copied from {} into {}", files.len(), redact(src), redact(dst)));
    Ok(dst.to_string())
}
fn space(work: &str, need: u64) -> Res<bool> {
    fs::create_dir_all(work).at(work)?;
    Ok(disk_free(work).at(work)? >= need)
}
fn fail(status: &str, code: &str, text: impl Into<String>) -> Dict {
    let mut d = Dict::new();
    d.set("status", status);
    d.set("problems", json!([{"code": code, "text": text.into()}]));
    d
}
/// The pinned RPCS3, or the one given (tests); Err(the answer) when it could not be fetched.
fn official(work: &str, exe: Option<&[String]>, log: Log) -> Res<Result<Vec<String>, Dict>> {
    Ok(match exe {
        Some(e) => Ok(e.to_vec()),
        None => rd::fetch(work, log)?.map_err(|code| fail("failed", code, rd::help(code))),
    })
}

/// Runs the route identify() chose: the paths firstrun saves, as rpcs3_import::prepare and rpcs3_disc::prepare give
/// them ({"status": ok|problems|failed, "game", "eboot", "psarc", "pending", "exe", "problems"}). exe: an official
/// RPCS3 (argv) instead of the pinned download (tests).
pub fn prepare(work: &str, ident: &Dict, exe: Option<&[String]>, log: Log, step: Step) -> Res<Dict> {
    prepare_with(work, ident, exe, log, step, &rd::PINS)
}
fn prepare_with(work: &str, ident: &Dict, exe: Option<&[String]>, log: Log, step: Step, pins: &rd::Pins) -> Res<Dict> {
    if ident.text("result") != "ok" {
        let code = some(ident, "code").unwrap_or("not_a_game");
        return Ok(fail("problems", code, some(ident, "message").unwrap_or("That copy cannot be used.")));
    }
    let work = &abspath(work);
    let (route, kind, path) = (ident.text("route"), ident.text("kind"), ident.text("path"));
    let mut src = some(ident, "src").unwrap_or(path).to_string();
    let edition = some(ident, "edition").unwrap_or("unknown");
    log(&format!("intake: {kind} ({edition}) at {}", redact(path)));
    let prep = join2(work, "prep");
    let copy = ident.truthy("copy_first");
    let full = |what| Ok(fail("problems", "no_space", what));
    match route {
        "rpcs3" => return imp::prepare(work, Some(path), None, log, step),
        "decrypted" => {
            let mut res = Dict::new();
            res.set("status", "ok");
            res.set("problems", json!([]));
            for k in ["game", "eboot", "psarc"] {
                res.set(k, ident.text(k));
            }
            if copy {
                if !space(work, bytes_of(ident, "need_bytes"))? {
                    return full("Not enough free space in the install folder to copy the files in.");
                }
                for (k, name) in [("eboot", "EBOOT.elf"), ("psarc", "data_ps3.psarc")] {
                    res.set(k, copy_tree(ident.text(k), &join2(&prep, name), log, step)?);
                }
            }
            return Ok(res);
        }
        "iso" => return prepare_iso(work, ident, exe, log, step, pins),
        "store" => return prepare_store(work, ident, exe, log, step, pins),
        _ => {}
    }
    let mut game = ident.text("game").to_string();
    if copy {
        if !space(work, tree_bytes(&src))? {
            return full("Not enough free space in the install folder to copy the game in from its drive.");
        }
        let to = join2(&prep, "copy");
        if route == "disc" && kind == "disc-eu" {
            src = join2(&to, imp::EU_DISC_TITLE);
            copy_tree(&game, &join2(&src, "PS3_GAME"), log, step)?;
        } else if route == "official" {
            game = copy_tree(&game, &join2(&to, ident.text("title")), log, step)?;
        } else {
            src = copy_tree(&src, &join2(&to, &basename(&src)), log, step)?;
        }
    }
    match route {
        "disc" => rd::prepare_with(work, &src, exe, log, step, pins),
        "official" => prepare_official(work, ident, &game, exe, log, step, pins),
        _ => Ok(fail("problems", "not_a_game", format!("intake: no route {route}"))),
    }
}

/// What the decryption of an installed game needs: the official RPCS3, the game's folder and a dev_hdd0 that may hold
/// its licence.
struct Installed<'a> {
    exe: &'a [String],
    game: &'a str,
    title: &'a str,
    hdd0: Option<&'a str>,
}
/// The official RPCS3 decrypts copies of the installed game's EBOOT.BIN and, unless it waits for the game's key
/// (licence type 3), its data archive into work/prep, judged by SHA-256.
fn decrypt_into(work: &str, g: &Installed, log: Log, step: Step, pins: &rd::Pins) -> Res<Dict> {
    let prep = join2(work, "prep");
    let (eboot_spec, archive) = (pins.specs)(g.title);
    let edat = join!(g.game, "USRDIR", "data_ps3.psarc.edat");
    let (eboot, psarc) = (join2(&prep, &eboot_spec.out_name), join2(&prep, imp::PSARC_NAME));
    let mut want = vec![];
    if !(isfile(&eboot) && rd::sha256(&eboot)? == eboot_spec.sha) {
        want.push((join!(g.game, "USRDIR", &eboot_spec.in_name), eboot_spec));
    }
    let pending = imp::needs_game_key(&edat);
    if !pending && !(isfile(&psarc) && size_or0(&psarc) == archive.size && rd::sha256(&psarc)? == archive.sha) {
        want.push((edat.clone(), archive.clone()));
    }
    let mut res = Dict::new();
    res.set("status", "failed");
    res.set("problems", json!([]));
    res.set("game", g.game);
    res.set("edat", edat);
    res.set("exe", g.exe.to_vec());
    if !want.is_empty() {
        let how = imp::Decrypt { exe: g.exe, sources: &want, prep: &prep, hdd0: g.hdd0, title: g.title, key: None };
        let d = imp::decrypt(&how, log, step);
        let _ = fs::remove_file(join2(&prep, "rpcs3-decrypt.log")); // RPCS3's own lines may name the licence: not kept
        let d = d?;
        if !d.truthy("ok") {
            res.set("problems", d.get("problems").cloned().unwrap_or(json!([])));
            return Ok(res);
        }
        if let Some(made) = d.get("files").and_then(|f| f.get(&archive.out_name)).and_then(Value::as_str) {
            replace(made, &psarc).at(made)?;
        }
    }
    if pending && !isfile(&psarc) {
        imp::record_exe(&prep, g.exe)?; // the data step uses this RPCS3
        res.set("pending", "key");
        log("rpcs3: the game's data archive needs the key the game passes when it starts: it is made after the build");
    }
    res.set("status", "ok");
    res.set("eboot", eboot);
    res.set("psarc", psarc);
    Ok(res)
}
/// A dev_hdd0 of the staging folder with the licence where RPCS3 looks for it (home/00000001/exdata/<content ID>.rap),
/// linked or copied (place), never read.
fn rap_home(stage: &str, rap: &str, cid: &str) -> Res<String> {
    let hdd0 = join2(stage, "dev_hdd0");
    place(rap, &join!(&hdd0, "home", "00000001", "exdata", format!("{cid}.rap")))?;
    Ok(hdd0)
}
/// An installed game folder no RPCS3 of the player's has: the pinned official RPCS3 decrypts the copies.
fn prepare_official(
    work: &str,
    ident: &Dict,
    game: &str,
    exe: Option<&[String]>,
    log: Log,
    step: Step,
    pins: &rd::Pins,
) -> Res<Dict> {
    let (title, prep) = (ident.text("title"), join2(work, "prep"));
    fs::create_dir_all(&prep).at(&prep)?;
    let exe = match official(work, exe, log)? {
        Ok(e) => e,
        Err(answer) => return Ok(answer),
    };
    let stage = join2(&prep, "stage");
    let mut run = || {
        let cid = some(ident, "content_id").unwrap_or(if title == imp::TITLE { US_CID } else { EU_CID });
        let hdd0 = match some(ident, "rap") {
            Some(rap) => Some(rap_home(&stage, rap, cid)?),
            None => some(ident, "hdd0").map(String::from),
        };
        decrypt_into(work, &Installed { exe: &exe, game, title, hdd0: hdd0.as_deref() }, log, step, pins)
    };
    let r = run();
    rmtree(&stage);
    r
}

fn store_ok(game: &str, title: &str) -> bool {
    edition::sfo_title(&join2(game, "PARAM.SFO")).as_deref() == Some(title)
        && ["EBOOT.BIN", "data_ps3.psarc.edat"].iter().all(|n| isfile(&join!(game, "USRDIR", n)))
}
/// rpcs3 --headless --installpkg STAGE (the staging folder with the package and its .rap) with RPCS3's settings in
/// prep/store-rpcs3; then the game folder moved to prep/store/<title> and RPCS3's settings and logs removed. Run on
/// Windows (2026-12-23) with the real European package and its .rap, not yet on Linux. RPCS3's sources say that
/// --installpkg given a folder installs its packages and takes the .rap files beside them; when that installs nothing,
/// the package file itself is tried once. The install is judged by the files, and the decrypted copies by SHA-256
/// afterwards, not by RPCS3's exit code.
fn install_store(
    exe: &[String],
    stage: &str,
    prep: &str,
    title: &str,
    log: Log,
    pins: &rd::Pins,
) -> Res<Result<String, Dict>> {
    let (cfg, last) = (join2(prep, "store-rpcs3"), join!(prep, "store", title));
    let pkg = names_in(stage).into_iter().find(|n| n.to_lowercase().ends_with(".pkg")).map(|n| join2(stage, &n));
    let game = join2(&dirname(&rd::game_dir(&cfg)), title);
    let mut timed_out = false;
    for target in [Some(stage.to_string()), pkg].into_iter().flatten() {
        timed_out = rd::run_install(exe, &target, &cfg, &mut || false, log, (pins.timeout, pins.grace))?;
        if store_ok(&game, title) || timed_out {
            break;
        }
    }
    if !store_ok(&game, title) {
        rmtree(&cfg);
        let code = if timed_out { "install_timeout" } else { "install_failed" };
        let text = rd::help(code).replace(
            "Copy the package from the disc again; a damaged copy is refused.",
            "Check the package and its .rap, then try again.",
        );
        let mut d = fail("failed", code, text);
        d.set("exe", exe.to_vec());
        return Ok(Err(d));
    }
    rd::keep_install(&game, &last, &cfg)?; // the settings go, with RPCS3's own copy of the licence
    log(&format!("rpcs3: the game is installed in {}", redact(&last)));
    Ok(Ok(last))
}
/// A PlayStation Store package with its .rap: both linked (else copied) into work/prep/store-in, installed there by the
/// official RPCS3 (install_store), then its EBOOT.BIN and .edat decrypted (with the licence in a staging dev_hdd0 of the
/// same folder); the staging folder, with the licence, is removed afterwards.
fn prepare_store(work: &str, ident: &Dict, exe: Option<&[String]>, log: Log, step: Step, pins: &rd::Pins) -> Res<Dict> {
    let (title, cid, src) = (ident.text("title"), ident.text("content_id"), ident.text("src"));
    let prep = join2(work, "prep");
    let (last, stage) = (join!(&prep, "store", title), join2(&prep, "store-in"));
    let ready = store_ok(&last, title);
    let need = bytes_of(ident, "need_bytes");
    if !ready && !space(work, need.saturating_sub(rpcs3_bytes(None)))? {
        let text = format!(
            "Not enough free space in the install folder: about {:.1} GB is needed to install the Store package.",
            need as f64 / GIB as f64
        );
        return Ok(fail("problems", "no_space", text));
    }
    fs::create_dir_all(&prep).at(&prep)?;
    let exe = match official(work, exe, log)? {
        Ok(e) => e,
        Err(answer) => return Ok(answer),
    };
    let mut run = || {
        rmtree(&stage);
        fs::create_dir(&stage).at(&stage)?;
        let rap = join2(&stage, &format!("{cid}.rap"));
        place(ident.text("rap"), &rap)?;
        if !ready {
            step(0, 3, &basename(src));
            place(src, &join2(&stage, &basename(src)))?;
            if let Err(answer) = install_store(&exe, &stage, &prep, title, log, pins)? {
                return Ok(answer);
            }
        }
        let hdd0 = rap_home(&stage, &rap, cid)?;
        let game = Installed { exe: &exe, game: &last, title, hdd0: Some(&hdd0) };
        let mut res = decrypt_into(work, &game, log, &mut |i, n, name| step(1 + i, 1 + n, name), pins)?;
        res.set("pkg", src);
        Ok(res)
    };
    let r = run();
    rmtree(&stage);
    r
}
/// A decrypted disc image: the files the route needs extracted into work/prep/iso (kept from an earlier run when their
/// size is right), then the disc route on them. The European disc: its PS3_GAME folder (about 3.5 GB) and
/// PS3_DISC.SFB, read there afterwards. The Trilogy disc: its Killzone HD package, removed once installed.
fn prepare_iso(work: &str, ident: &Dict, exe: Option<&[String]>, log: Log, step: Step, pins: &rd::Pins) -> Res<Dict> {
    let (src, eu) = (ident.text("src"), ident.text("edition") == "eu");
    let dest = join!(work, "prep", "iso", some(ident, "title").unwrap_or("disc"));
    let mut iso = Iso::open(src)?;
    let mut files = vec![];
    if eu {
        if let Some(game) = iso.lookup("PS3_GAME")? {
            files = iso.walk(&game, "PS3_GAME")?;
        }
        files.extend(iso.lookup("PS3_DISC.SFB")?.filter(|e| !e.dir).map(|e| ("PS3_DISC.SFB".to_string(), e)));
    } else {
        files.extend(iso.pkgs()?.into_iter().find(|x| x.2.as_deref() == Some(US_CID)).map(|x| (x.0, x.1)));
    }
    let Some(first) = files.first().map(|f| out_path(&dest, &f.0)) else {
        return Ok(fail("problems", "not_a_game", "That disc image no longer has Killzone HD in it."));
    };
    let there = |r: &str, e: &Entry| size_or0(&out_path(&dest, r)) == e.size;
    let left = files.iter().filter(|(r, e)| !there(r, e)).fold(0, |a, x| total(&[a, x.1.size]));
    if left > 0 && !space(work, left)? {
        let text = format!(
            "Not enough free space in the install folder: about {:.1} GB is needed to extract the disc image.",
            left as f64 / GIB as f64
        );
        return Ok(fail("problems", "no_space", text));
    }
    for (i, (r, e)) in files.iter().enumerate() {
        let out = out_path(&dest, r);
        if isfile(&out) && there(r, e) {
            continue;
        }
        step(i, files.len(), &e.name);
        iso.extract(e, &out)?;
    }
    drop(iso);
    log(&format!("intake: {} file(s) of the image extracted into {}", files.len(), redact(&dest)));
    let target = if eu { &dest } else { &first };
    let res = rd::prepare_with(work, target, exe, log, step, pins)?;
    if res.text("status") == "ok" && !eu {
        let _ = fs::remove_file(target); // installed into work/prep/disc: the extracted package is not read again
    }
    Ok(res)
}

// ------------------------------------------------------------------------------------------------ command line
pub fn main(argv: &[String]) -> i32 {
    match run(argv) {
        Ok(rc) | Err(rc) => rc,
    }
}
fn run(argv: &[String]) -> Result<i32, i32> {
    let about = "The one door for the player's copy of the game: what a folder, a .pkg or an .iso is, and its route.";
    let (cmd, rest) = args::sub("vekta intake", about, argv, &["identify", "find", "prepare"])?;
    let spec = args::Spec::new(format!("vekta intake {cmd}"), about);
    let rap = "the PlayStation Store licence (.rap) of a .pkg (never read: linked or copied)";
    let spec = match cmd {
        "identify" => spec
            .pos("path", "what the player points at")
            .opt("--rap", rap)
            .opt("--work", "the port's work folder (the RPCS3 download is left out of need_bytes when there)"),
        "find" => spec
            .opt("--hint", "an RPCS3 folder to look at instead of the usual places")
            .opt("--work", "the port's work folder"),
        _ => spec
            .pos("path", "what the player points at")
            .opt("--rap", rap)
            .opt("--work", "the port's work folder (the decrypted copies go to WORK/prep)")
            .required()
            .opt("--rpcs3-exe", "an official RPCS3 to use instead of the pinned download (tests)"),
    };
    let a = spec.parse(rest)?;
    let (path, work) = (a.get("path").unwrap_or(""), a.get("--work"));
    if cmd == "find" {
        let found = find(a.get("--hint"), work);
        let mut out = vec![];
        for (i, ans) in found.iter().enumerate() {
            out.push(format!("copy={}", i + 1));
            let mut l = lines(ans);
            l.pop();
            out.extend(l);
            out.push(format!("copy_result={}", ans.text("result")));
        }
        out.push(format!("found={}", found.len()));
        let good = found.iter().any(|x| x.text("result") == "ok");
        if good {
            out.push("result=ok".into());
        } else {
            out.push("code=not_found".into());
            out.push(format!(
                "message=No copy of Killzone HD was found in RPCS3 or at the top of a drive. {WHAT_TO_POINT}."
            ));
            out.push("result=problem".into());
        }
        outln!("{}", out.join("\n"));
        return Ok(i32::from(!good));
    }
    let ans = identify(path, a.get("--rap"), work);
    if cmd == "identify" {
        outln!("{}", lines(&ans).join("\n"));
        return Ok(i32::from(ans.text("result") != "ok"));
    }
    stop::catch(true);
    let exe = a.get("--rpcs3-exe").filter(|e| !e.is_empty()).map(|e| vec![e.to_string()]);
    match prepare(work.unwrap_or(""), &ans, exe.as_deref(), &mut |l| errln!("{l}"), &mut |_, _, _| {}) {
        Ok(res) => {
            outln!("{}", rd::lines(&res).join("\n"));
            Ok(i32::from(res.text("status") != "ok"))
        }
        Err(e) => Ok(rd::failed(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpcs3_disc::tests::{Tmp, pkg};
    use std::cell::Cell;
    thread_local! {
        /// on_removable's answer in this test.
        pub static REMOVABLE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    /// The bytes of an image, written here from the standard's fields (the reader above is what is under test): each
    /// folder is a list of (name, first sector, bytes, flags), at a sector of its own.
    struct Image(Vec<u8>);
    type Rec<'a> = (&'a [u8], u32, u32, u8);
    impl Image {
        fn record(&(name, at, size, flags): &Rec) -> Vec<u8> {
            let n = 33 + name.len() + (1 - name.len() % 2);
            let mut r = vec![0u8; n];
            r[0] = n as u8;
            r[2..6].copy_from_slice(&at.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = flags;
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        }
        /// kind 1: the primary tree, 2: Joliet's.
        fn new(kind: u8, root: u32) -> Image {
            let mut i = Image(vec![]);
            let mut volume = vec![kind];
            volume.extend(b"CD001");
            i.put(16, &volume);
            i.put_at(16 * SECTOR + 88, b"%/E");
            i.put_at(16 * SECTOR + 156, &Image::record(&(b"\0", root, SECTOR as u32, 2)));
            i.put(17, b"\xffCD001");
            i
        }
        fn put_at(&mut self, at: usize, data: &[u8]) {
            let end = (at + data.len()).next_multiple_of(SECTOR);
            self.0.resize(self.0.len().max(end), 0);
            self.0[at..at + data.len()].copy_from_slice(data);
        }
        fn put(&mut self, sector: usize, data: &[u8]) {
            self.put_at(sector * SECTOR, data);
        }
        fn folder(&mut self, sector: u32, recs: &[Rec]) {
            let own: [Rec; 2] = [(b"\0", sector, 2048, 2), (b"\x01", 20, 2048, 2)];
            let body: Vec<u8> = own.iter().chain(recs).flat_map(Image::record).collect();
            self.put(sector as usize, &body);
        }
        fn open(&self, t: &Tmp) -> Iso {
            Iso::open(&t.write("x.iso", &self.0)).unwrap()
        }
    }
    /// A disc whose root holds PS3_GAME (sector 21) with these files and folders.
    fn disc(recs: &[Rec]) -> Image {
        let mut i = Image::new(1, 20);
        i.folder(20, &[(b"PS3_GAME", 21, 2048, 2)]);
        i.folder(21, recs);
        i
    }
    fn names(r: Res<Vec<(String, Entry)>>) -> Vec<String> {
        r.unwrap().into_iter().map(|x| x.0).collect()
    }
    fn walked(i: &Image, t: &Tmp) -> Res<Vec<(String, Entry)>> {
        let mut iso = i.open(t);
        let root = iso.root.clone();
        iso.walk(&root, "")
    }

    #[test]
    fn an_image() {
        let t = Tmp::new();
        // a file of two extents, a name in lower case that only its key folds, a version, a trailing dot
        let mut i = disc(&[(b"BIG.BIN;1", 30, 2048, 0x80), (b"BIG.BIN;1", 33, 3, 0), (b"Low.;1", 34, 2, 0)]);
        i.put(30, &[b'a'; SECTOR]);
        i.put(33, b"end");
        i.put(34, b"ok");
        let mut iso = i.open(&t);
        let e = iso.lookup("ps3_game/big.bin").unwrap().unwrap();
        assert_eq!((e.size, e.extents.len()), (2051, 2));
        iso.extract(&e, &t.p("out/a/big.bin")).unwrap();
        assert!(t.read("out/a/big.bin").ends_with("aaend"));
        let low = iso.lookup("PS3_GAME/LOW").unwrap().unwrap();
        assert_eq!((low.name.as_str(), iso.head(&low, 99).unwrap()), ("Low", b"ok".to_vec()));
        assert!(iso.lookup("PS3_GAME/LOW/X").unwrap().is_none());
        assert!(iso.lookup(&["A"; 40].join("/")).unwrap().is_none(), "deeper than MAX_DEPTH");
        assert_eq!(names(walked(&i, &t)), ["PS3_GAME/BIG.BIN", "PS3_GAME/Low"]);
        // Joliet: names as the disc has them; a name cut inside a character is no reason to stop
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let mut j = Image::new(2, 20);
        j.folder(20, &[(&wide("Intro \u{e9}.bik;1"), 30, 1, 0), (&wide("ab")[..3], 30, 1, 0)]);
        let mut iso = j.open(&t);
        assert!(iso.joliet);
        let root = iso.root.clone();
        assert_eq!(names(iso.walk(&root, "")), ["Intro \u{e9}.bik", "a\u{fffd}"]);
        assert_eq!(out_path("d", "PS3_GAME/USRDIR/DATA_PS3.PSARC"), join!("d", "PS3_GAME", "USRDIR", "data_ps3.psarc"));
        assert_eq!(out_path("d", "X"), join2("d", "X"));
    }
    #[test]
    fn hostile_images() {
        let t = Tmp::new();
        let stops = |i: &Image, why: &str| {
            let e = walked(i, &t).unwrap_err();
            assert!(e.name == "IsoError" && e.text.contains(why), "{e:?}");
        };
        // a folder that leads back to itself; one that is too large; folders without an end
        stops(&disc(&[(b"LOOP", 21, 2048, 2)]), "leads back to itself");
        stops(&disc(&[(b"BIG", 22, 64 << 20, 2)]), "a directory of 67108864 bytes");
        stops(&disc(&[(b"BIG", 22, u32::MAX, 0x82), (b"BIG", 23, u32::MAX, 2)]), "a directory of");
        let mut deep = disc(&[(b"D", 22, 2048, 2)]);
        (22..60).for_each(|s| deep.folder(s, &[(b"D", s + 1, 2048, 2)]));
        stops(&deep, "deep");
        // 100 folders of 1 MB that lie over each other: each one read would be 100 MB from a small image
        let many: Vec<Vec<u8>> = (0..45).map(|n| format!("F{n}").into_bytes()).collect();
        let over: Vec<Rec> = many.iter().zip(100..).map(|(n, s)| (n.as_slice(), s, 1 << 20, 2)).collect();
        let mut i = disc(&[(b"A", 22, 2048, 2), (b"B", 23, 2048, 2)]);
        i.folder(22, &over);
        let shifted: Vec<Rec> = over.iter().map(|r| (r.0, r.1 + 100, r.2, r.3)).collect();
        i.folder(23, &shifted);
        stops(&i, "more than 64 MB of folders");
        // no name leaves its folder, or opens a device on Windows
        let bad: [&[u8]; 12] =
            [b"..;1", b"../X", b"..\\X", b"/ETC", b"C:X", b"A\0B", b"A\nB", b".. ", b"X ", b"NUL.TXT", b"com1", b"..."];
        let recs: Vec<Rec> = bad.iter().map(|n| (*n, 30, 1, 0)).chain([(&b"COMMON.BIN"[..], 30, 1, 0)]).collect();
        assert_eq!(names(walked(&disc(&recs), &t)), ["PS3_GAME/COMMON.BIN"]);
        // a file that lies beyond the image: refused, and nothing takes its name
        let mut iso = disc(&[(b"FAR", u32::MAX, u32::MAX, 0), (b"CUT", 21, 9000, 0)]).open(&t);
        for n in ["FAR", "CUT"] {
            let e = iso.lookup(&format!("PS3_GAME/{n}")).unwrap().unwrap();
            assert!(iso.extract(&e, &t.p(n)).unwrap_err().text.contains("the image ends inside the file"));
            assert!(!exists(&t.p(n)));
        }
        // records cut short, of length 1 or with a name longer than the record
        for (at, b) in [(0, 33), (0, 255), (34 + 34, 1), (34 + 34 + 32, 255)] {
            let mut i = disc(&[(b"A", 30, 1, 0)]);
            i.put_at(21 * SECTOR + at, &[b]);
            let _ = walked(&i, &t);
        }
        // cut off anywhere: an answer, never a panic
        let whole = disc(&[(b"PARAM.SFO", 22, 100, 0)]).0;
        for n in (0..whole.len()).step_by(511) {
            let a = identify(&t.write("cut.iso", &whole[..n]), None, None);
            assert!(a.text("result") == "problem" && a.text("kind").starts_with("iso"), "{n}: {a:?}");
        }
    }
    #[test]
    fn mounts_and_drives() {
        let t = Tmp::new();
        let table =
            t.write("mounts", "/dev/sda1 / ext4 rw 0 0\nshort\n/dev/loop3 /media/pc/KZ\\040HD iso9660 ro 0 0\n");
        let m = |p| linux_mount(p, &table).map(|m| (m.0, m.1));
        if !WINDOWS {
            assert_eq!(m("/media/pc/KZ HD/PS3_GAME"), Some(("/dev/loop3".into(), "/media/pc/KZ HD".into())));
            assert_eq!(m("/media/pc/KZ HDX").unwrap().1, "/");
        }
        assert_eq!(linux_mount("/srv", &t.p("none")), None);
        assert_eq!(device(&t.0), device(&t.p("not/made/yet")));
        assert!(device(&t.0).is_some());
        // on one drive (an SD card with both the port and the game) nothing is copied
        REMOVABLE.set(Some(true));
        assert!(copy_first(&t.0, None) && !copy_first(&t.0, Some(&t.p("work"))));
        REMOVABLE.set(Some(false));
        assert!(!copy_first(&t.0, None));
    }
    #[test]
    fn a_licence_is_only_handed_on() {
        let t = Tmp::new();
        let rap = t.write("real/a.rap", [7u8; 16]);
        assert_eq!(start_of(&rap, 4), b"", "no first bytes of a .rap");
        place(&rap, &t.p("stage/b.rap")).unwrap();
        assert_eq!(fs::read(t.p("stage/b.rap")).unwrap(), [7u8; 16]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, symlink};
            assert_eq!(fs::metadata(t.p("stage/b.rap")).unwrap().ino(), fs::metadata(&rap).unwrap().ino());
            symlink("real/a.rap", t.p("link.rap")).unwrap();
            place(&t.p("link.rap"), &t.p("stage/c.rap")).unwrap();
            assert!(isfile(&t.p("stage/c.rap")), "the file a link names, not the link");
        }
        // the content ID in an .edat becomes the licence's file name: nothing but a content ID is taken
        for (cid, good) in [(EU_CID, true), ("../../../x", false), ("/etc/x", false), ("C:x", false), ("", false)] {
            let mut b = b"NPD\0".to_vec();
            b.resize(0x10, 0);
            b.extend(cid.bytes());
            b.resize(0x48, 0);
            assert_eq!(edat_content_id(&t.write("x.edat", b)).is_some(), good, "{cid}");
        }
    }
    #[test]
    fn answers() {
        let mut d = problem("pkg", "/x", "no_rap", "two\nlines", &[("need_rap", json!(1)), ("title", Value::Null)]);
        assert_eq!(
            lines(&d),
            ["kind=pkg", "path=/x", "need_rap=1", "code=no_rap", "message=two lines", "result=problem"]
        );
        d.remove("result");
        assert_eq!(lines(&d).last().unwrap(), "result=problem");
        assert_eq!(total(&[u64::MAX, 5]), u64::MAX);
        assert_eq!((unquoted(" \"/a b\" "), unquoted("'x'")), ("/a b", "x"));
        let t = Tmp::new();
        // a package whose size is any number
        t.sparse("big/p.pkg", &pkg(US_CID, ""), 1 << 42);
        REMOVABLE.set(Some(true));
        let a = identify(&t.p("big/p.pkg"), None, None);
        assert_eq!((a.text("result"), a.text("firstrun").starts_with("--copy ")), ("ok", true));
        assert!(bytes_of(&a, "need_bytes") > 1 << 42);
    }
    /// These ask rpcs3_import and rpcs3_locate: they pass when those modules are in. (toolkit/tests/parity/
    /// case_intake.py has every kind and problem.)
    #[cfg(unix)]
    mod after_merge {
        use super::*;
        use crate::rpcs3_disc::tests::{FILES, pins, sfo, stand_in};
        fn go(t: &Tmp, work: &str, a: &Dict, exe: &[String]) -> Dict {
            let r = prepare_with(&t.p(work), a, Some(exe), &mut |_| {}, &mut |_, _, _| {}, &pins()).unwrap();
            assert_eq!(r.text("status"), "ok", "{r:?}");
            r
        }
        fn edat(license: u8, cid: &str) -> Vec<u8> {
            let mut b = b"NPD\0\0\0\0\x01\0\0\0".to_vec();
            b.push(license);
            b.resize(0x10, 0);
            b.extend(cid.bytes());
            b.resize(0x48, 0);
            b
        }
        fn raps(t: &Tmp, work: &str) -> usize {
            walk(&t.p(work)).iter().flat_map(|w| &w.2).filter(|n| is_rap(n)).count()
        }
        #[test]
        fn copies_go_on_where_they_stopped() {
            let t = Tmp::new();
            t.write("src/a", "new");
            t.write("src/d/b", "b");
            t.write("dst/a", "old");
            t.write("dst/d/b.part", "half");
            let mut steps = vec![];
            copy_tree(&t.p("src"), &t.p("dst"), &mut |_| {}, &mut |i, n, name| steps.push((i, n, name.to_string())))
                .unwrap();
            assert_eq!(steps, [(1, 2, "b".to_string())], "a file of the same size is kept");
            assert_eq!(
                (t.read("dst/a"), t.read("dst/d/b"), exists(&t.p("dst/d/b.part"))),
                ("old".into(), "b".into(), false)
            );
        }
        #[test]
        fn a_store_package() {
            let t = Tmp::new();
            let p = t.write("s/kz.pkg", pkg(EU_CID, "store"));
            assert_eq!(identify(&p, None, None).text("code"), "no_rap");
            let rap = t.write("elsewhere/mine.rap", [9u8; 16]);
            let a = identify(&p, Some(&rap), None);
            assert_eq!(a["args"], json!(["--copy", p, "--rap", rap]));
            t.write("fake/files/PARAM.SFO", sfo(&[("TITLE_ID", imp::EU_TITLE)]));
            t.write("fake/files/USRDIR/data_ps3.psarc.edat", edat(2, EU_CID));
            let exe = stand_in(&t, imp::EU_TITLE, "ok");
            let r = go(&t, "w", &a, &exe);
            assert_eq!(r.text("game"), t.p("w/prep/store/NPEA00418"));
            assert_eq!(
                (t.read("w/prep/EBOOT.elf"), t.read("w/prep/data_ps3.psarc")),
                ("plain EBOOT".into(), "plain edat".into())
            );
            assert_eq!(listdir(&t.p("w/prep")).unwrap(), ["EBOOT.elf", "data_ps3.psarc", "store"]);
            assert_eq!(raps(&t, "w"), 0, "no copy of the licence is left");
            let log = t.read("fake/log");
            assert!(log.starts_with(&format!("--headless --installpkg {}\n", t.p("w/prep/store-in"))), "{log}");
            assert_eq!(log.matches(&format!("{EU_CID}.rap")).count(), 2, "the licence where RPCS3 looks for it: {log}");
            go(&t, "w", &a, &exe);
            assert_eq!(t.read("fake/log").matches("--installpkg").count(), 1, "a second run keeps the install");
        }
        #[test]
        fn an_installed_folder_on_a_stick() {
            let t = Tmp::new();
            t.write("ps3/NPUA80856/PARAM.SFO", sfo(&[("TITLE_ID", imp::TITLE), ("APP_VER", "01.00")]));
            t.write("ps3/NPUA80856/USRDIR/EBOOT.BIN", "SCE\0");
            t.write("ps3/NPUA80856/USRDIR/data_ps3.psarc.edat", edat(3, ""));
            REMOVABLE.set(Some(true));
            let a = identify(&t.p("ps3/NPUA80856"), None, None);
            assert_eq!((a.text("route"), a.int("copy_first")), ("official", 1), "{a:?}");
            let r = go(&t, "w", &a, &stand_in(&t, "", "ok"));
            assert_eq!((r.text("game"), r.text("pending")), (t.p("w/prep/copy/NPUA80856").as_str(), "key"));
            assert!(isfile(&t.p("w/prep/rpcs3-exe.json")), "the data step uses this RPCS3");
        }
        #[test]
        fn a_disc_and_its_image() {
            let t = Tmp::new();
            let own = pkg(US_CID, "package body");
            t.write("disc/PS3_EXTRA/D0F4/DATA000.PKG", &own);
            REMOVABLE.set(Some(true));
            let a = identify(&t.p("disc"), None, None);
            assert_eq!((a.text("kind"), a.int("copy_first")), ("disc-us", 1), "{a:?}");
            let exe = stand_in(&t, imp::TITLE, "ok");
            assert_eq!(go(&t, "w", &a, &exe).text("pkg"), t.p("w/prep/copy/DATA000.PKG"));
            let mut i = disc(&[(b"PARAM.SFO", 22, 0, 0)]);
            let s = sfo(&[("TITLE_ID", TRILOGY_DISC)]);
            i.folder(20, &[(b"PS3_GAME", 21, 2048, 2), (b"PS3_EXTRA", 23, 2048, 2)]);
            i.folder(21, &[(b"PARAM.SFO", 22, s.len() as u32, 0)]);
            i.put(22, &s);
            i.folder(23, &[(b"DATA000.PKG", 24, own.len() as u32, 0)]);
            i.put(24, &own);
            let a = identify(&t.write("t.iso", &i.0), None, None);
            assert_eq!((a.text("kind"), a.text("edition")), ("iso", "trilogy-us"));
            let r = go(&t, "w2", &a, &exe);
            assert_eq!(tree_bytes(r.text("game")), FILES.iter().map(|f| f.1.len() as u64).sum::<u64>());
            assert!(!exists(&t.p("w2/prep/iso/NPUA80856/PS3_EXTRA/DATA000.PKG")), "removed once installed");
        }
        #[test]
        fn a_big_folder_and_a_quote_in_a_name() {
            let t = Tmp::new();
            (0..30).for_each(|i| fs::create_dir_all(t.p(&format!("dl/a{i:02}/x/y"))).unwrap());
            t.write("dl/zz/PS3_EXTRA/D0F4/DATA000.PKG", pkg(US_CID, ""));
            assert!(find_pkg(&t.p("dl"), WALK_DIRS).0.is_some());
            assert_eq!(find_pkg(&t.p("dl"), 20), (None, None), "the walk stops");
            t.write("box/Killzone HD'/PARAM.SFO", sfo(&[("TITLE_ID", imp::TITLE)]));
            assert_eq!(identify(&t.p("box"), None, None).text("code"), "game_incomplete");
        }
        #[test]
        fn finding() {
            let t = Tmp::new();
            t.write("eu/PS3_DISC.SFB", "");
            t.write("eu/PS3_GAME/PARAM.SFO", sfo(&[("TITLE_ID", "BCES01743")]));
            t.write("other/PS3_DISC.SFB", "");
            let found = find_in(Some(&t.p("none")), &[t.p("eu"), t.p("eu"), t.p("other"), t.p("gone")], None);
            assert_eq!(found.iter().map(|a| a.text("code")).collect::<Vec<_>>(), ["eu_disc_files"]);
            assert!(is_disc(&t.p("eu")) && is_disc(&t.p("other")) && !is_disc(&t.p("gone")));
        }
    }
}
