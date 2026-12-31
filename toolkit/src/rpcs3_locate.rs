//! tools/release/rpcs3_locate.py: what a player already has in RPCS3 (disc, update, saves, fonts, decrypted EBOOT).
//! From Project Pyrrhus (undecuple, MIT, tools/release/rpcs3_locate.py at commit 1b11f54;
//! licenses/Project-Pyrrhus-LICENSE.txt).
//!
//! Rules: read-only; never opens *.rap, act.dat, exdata/ or cache/; no wide scans (known places and the caller's folder
//! only); no decryption and no keys. What goes wrong is an answer ({"ok": false, "code", "text"}), never a failure.
//!
//! copy_save and sha256 of the Python module are not here: no tool of this program calls them.
use crate::args::Spec;
use crate::join;
use crate::proc::getenv;
use crate::py::*;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, Read};
use std::sync::Mutex;

const MAX_SFO: usize = 1 << 20;

fn err(code: &str, text: impl Into<String>, extra: &[(&str, &str)]) -> Dict {
    let mut d = Dict::new();
    d.set("ok", false);
    d.set("code", code);
    d.set("text", text.into());
    for (k, v) in extra {
        d.set(k, *v);
    }
    d
}
fn is_ok(d: &Dict) -> bool {
    d.truthy("ok")
}
fn problem(code: &str, text: &str) -> Value {
    json!({"code": code, "text": text})
}

// ------------------------------------------------------------------------------------------------ pathlib's texts
/// str(pathlib.Path(p)): no doubled or trailing separators and no "." parts, but ".." stays.
fn path(p: &str) -> String {
    let (mut head, rel) = if WINDOWS {
        let (d, r) = splitdrive(&p.replace('/', "\\"));
        // \\server\share is a root by itself
        let share = d.starts_with("\\\\") && d.split('\\').filter(|x| !x.is_empty()).count() >= 2;
        (d + if share || r.starts_with('\\') { "\\" } else { "" }, r)
    } else {
        let lead = p.len() - p.trim_start_matches('/').len();
        (["", "/", "//", "/"][lead.min(3)].to_string(), p.to_string())
    };
    head += &rel.split(SEP).filter(|x| !x.is_empty() && *x != ".").collect::<Vec<_>>().join(&SEP.to_string());
    if head.is_empty() { ".".into() } else { head }
}
/// Path(a) / b
fn slash(a: &str, b: &str) -> String {
    path(&join2(a, b))
}
fn parent(p: &str) -> String {
    let d = dirname(p);
    if d.is_empty() { ".".into() } else { d }
}

// ------------------------------------------------------------------------------------------------ the one read funnel
/// RPCS3 roots seen so far (root, dev_hdd0 in use). "cache" and "exdata" are forbidden only relative to these, so a
/// game under D:\cache\... is fine.
static ROOTS: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);

fn nc(p: &str) -> String {
    normcase(&abspath(p))
}
fn register(root: &str, hdd0: &str) {
    let t = (nc(root), nc(hdd0));
    let mut r = ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    if !r.contains(&t) {
        r.push(t);
    }
}
/// The parts of p below base, or None.
fn under<'a>(p: &'a str, base: &str) -> Option<Vec<&'a str>> {
    if p == base {
        return Some(vec![]);
    }
    let rest = p.strip_prefix(base.trim_end_matches(SEP))?.strip_prefix(SEP)?;
    Some(rest.split(SEP).collect())
}
fn forbidden(p: &str) -> bool {
    let name = posix::split(&p.replace('\\', "/")).1.to_lowercase();
    if name.ends_with(".rap") || name == "act.dat" {
        return true;
    }
    let p = nc(p);
    ROOTS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(root, hdd0)| {
        under(&p, &join2(root, "cache")).is_some()
            || under(&p, &join2(hdd0, "home")).is_some_and(|r| r.len() >= 2 && r[1].to_lowercase() == "exdata")
    })
}
/// Python's error for an open() that failed. open() goes through the C runtime there: "[Errno 2]" on Windows too,
/// where the other calls say "[WinError N]".
pub fn open_error(e: &io::Error, p: &str) -> Error {
    if WINDOWS {
        let words = match e.raw_os_error() {
            Some(2 | 3 | 53 | 67) => "[Errno 2] No such file or directory",
            Some(5 | 32 | 33) => "[Errno 13] Permission denied",
            Some(123) => "[Errno 22] Invalid argument",
            _ => return Error::new(error_name(e), error_text(e, Some(p))),
        };
        return Error::new(error_name(e), format!("{words}: {}", repr(p)));
    }
    Error::new(error_name(e), error_text(e, Some(p)))
}
/// Every read goes through here. Refuses licence and key files and caches.
fn open_ro(p: &str) -> Res<File> {
    if forbidden(p) {
        return Err(Error::new("PermissionError", format!("refusing to open {p}")));
    }
    let f = File::open(p).map_err(|e| open_error(&e, p))?;
    #[cfg(unix)]
    if f.metadata().is_ok_and(|m| m.is_dir()) {
        return Err(open_error(&io::Error::from_raw_os_error(libc::EISDIR), p)); // open() says so, not the first read
    }
    Ok(f)
}
/// The first n bytes of p, through open_ro.
fn read_ro(p: &str, n: usize) -> Res<Vec<u8>> {
    let mut b = vec![];
    open_ro(p)?.take(n as u64).read_to_end(&mut b)?;
    Ok(b)
}
fn read_yml(p: &str) -> Option<String> {
    read_ro(p, MAX_SFO * 4).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

// ------------------------------------------------------------------------------------------------------ minimal YAML
/// str.isspace: Rust's white space and the four separators U+001C to U+001F.
fn space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}
fn unquote(s: &str) -> String {
    let s = s.trim_matches(space);
    for q in ['\'', '"'] {
        if s.len() >= 2 && s.starts_with(q) && s.ends_with(q) {
            return s[1..s.len() - 1].to_string();
        }
    }
    s.to_string()
}
/// `key: value` lines only. Splits at the first ':' followed by space or end, so Windows paths (C:\x) in values and
/// '/dev_hdd0/' keys work.
pub fn parse_kv(text: &str) -> Dict {
    let mut out = Dict::new();
    for line in splitlines(text) {
        let line = line.trim_end_matches(space);
        if line.trim_start_matches(space).starts_with('#') {
            continue;
        }
        for (i, _) in line.match_indices(':') {
            let mut rest = line[i + 1..].chars();
            if rest.next().is_none_or(space) {
                out.set(&unquote(&line[..i]), unquote(rest.as_str()));
                break;
            }
        }
    }
    out
}
fn expand(value: &str, root: &str) -> String {
    value.replace("$(EmulatorDir)", &format!("{}{SEP}", root.trim_end_matches(['/', '\\'])))
}
fn config_dir(root: &str) -> String {
    let c = slash(root, "config");
    if isdir(&c) { c } else { root.to_string() }
}
/// The path without trailing slashes and backslashes, normalised.
fn norm(p: &str) -> String {
    let q = p.trim_end_matches(['/', '\\']);
    if q.is_empty() { p.to_string() } else { normpath(q) }
}

// ------------------------------------------------------------------------------------------------------ finding RPCS3
/// The Linux home folder Wine and Proton give (Z:\home\user).
fn wine_home() -> Option<String> {
    let v = getenv("WINEHOMEDIR");
    let v = v.strip_prefix("\\??\\").unwrap_or(&v);
    (!v.is_empty()).then(|| v.to_string())
}

// The official Windows build is a portable zip, unpacked wherever the player likes. Beside the two installer places,
// a set of usual places is looked at (portable_bases): Documents, Desktop and Downloads (where Windows has them, from
// the registry: moved to another drive, OneDrive-redirected or localised, and the defaults under USERPROFILE), Games
// and Emulators in the home folder and the home folder itself, Program Files and Public, and each fixed drive's root
// with its Games, Emulators, Emulator and PS3 folders. In each: the folder itself, its "RPCS3" child, and its direct
// children whose name contains "rpcs3" (an unzipped "rpcs3-v0.0.34-...-win64"). Never recursive, at most PORTABLE_MAX
// children per place, and only a folder that looks like RPCS3 (is_rpcs3; the place itself only with a portable layout)
// is kept. The wider list is from Project Helghast's launcher (tools/release/rpcs3_locate.py _portable_bases, same
// author, MIT), after a portable RPCS3 was found only through a hint (pyrrhus issue #9).
const USER_FOLDERS: [(&str, &str, &str); 3] = [
    ("Personal", "Documents", "windows-documents"),
    ("Desktop", "Desktop", "windows-desktop"),
    ("{374DE290-123F-4565-9164-39C4925E467B}", "Downloads", "windows-downloads"),
];
const MUST_LOOK_LIKE_RPCS3: [&str; 6] = [
    "windows-documents",
    "windows-desktop",
    "windows-downloads",
    "windows-drive-root",
    "windows-home",
    "windows-programs",
];
/// Children examined per place, so a huge Downloads folder cannot stall the wizard.
const PORTABLE_MAX: usize = 40;

/// %NAME% expanded case-insensitively (REG_EXPAND_SZ values), on any system; None when a name is unknown.
#[cfg(any(windows, test))]
fn expand_percent(v: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = v;
    while let Some(i) = rest.find('%') {
        out += &rest[..i];
        rest = &rest[i + 1..];
        let j = rest.find('%').filter(|j| *j > 0)?;
        let (_, x) =
            std::env::vars_os().find(|(k, _)| k.to_string_lossy().to_uppercase() == rest[..j].to_uppercase())?;
        out += &x.to_string_lossy();
        rest = &rest[j + 1..];
    }
    out += rest;
    (!out.contains('%')).then_some(out)
}
/// (folder, source) for Documents, Desktop and Downloads as the registry names them (HKCU Explorer "User Shell
/// Folders": moved, OneDrive-redirected or localised). read gives a value of that key.
#[cfg(any(windows, test))]
fn shell_folders_of(read: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    USER_FOLDERS
        .iter()
        .filter_map(|(value, _, src)| {
            let v = read(value)?;
            let v = expand_percent(v.trim_matches(space))?;
            (!v.is_empty()).then(|| (v, src.to_string()))
        })
        .collect()
}
fn shell_folders() -> Vec<(String, String)> {
    #[cfg(windows)]
    {
        use crate::win::{HKCU, reg_text};
        let key = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
        shell_folders_of(|v| reg_text(HKCU, key, v, 0))
    }
    #[cfg(not(windows))]
    vec![]
}
fn dedup(pairs: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut seen = vec![];
    pairs
        .into_iter()
        .filter(|(p, _)| {
            let k = normcase(&normpath(p));
            let new = !seen.contains(&k);
            seen.push(k);
            new
        })
        .collect()
}
/// Roots of the fixed local drives (C:\, D:\, ...). Network, removable and optical drives are left out, so nothing
/// slow or asleep is touched.
fn fixed_drives() -> Vec<String> {
    #[cfg(windows)]
    {
        let mask = crate::win::drives();
        ('A'..='Z')
            .enumerate()
            .filter(|(i, _)| mask >> i & 1 == 1)
            .map(|(_, c)| format!("{c}:"))
            .filter(|d| crate::win::drive_type(d) == 3) // DRIVE_FIXED
            .map(|d| d + "\\")
            .collect()
    }
    #[cfg(not(windows))]
    vec![]
}
/// (place, source) where a portable RPCS3 is usually unzipped (see the comment above USER_FOLDERS).
pub fn portable_bases() -> Vec<(String, String)> {
    let mut out = shell_folders();
    let mut add = |p: String, src: &str| out.push((p, src.to_string()));
    let prof = getenv("USERPROFILE");
    if !prof.is_empty() {
        // the defaults too: a player may have left RPCS3 in the old place after moving the folder
        for (_, default, src) in USER_FOLDERS {
            add(join2(&prof, default), src);
        }
        for n in ["Games", "Emulators"] {
            add(join2(&prof, n), "windows-home");
        }
        add(prof, "windows-home");
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)", "PUBLIC"] {
        let v = getenv(var);
        if !v.is_empty() {
            add(v, "windows-programs");
        }
    }
    for d in fixed_drives() {
        add(d.clone(), "windows-drive-root");
        for n in ["Games", "Emulators", "Emulator", "PS3"] {
            add(join2(&d, n), "windows-drive-root");
        }
    }
    dedup(out)
}
/// rpcs3.exe beside its own config/ or dev_hdd0/ or a vfs.yml/games.yml: an unzipped RPCS3 in that very folder.
fn portable_layout(d: &str) -> bool {
    isfile(&slash(d, "rpcs3.exe"))
        && ["config", "dev_hdd0", "vfs.yml", "games.yml"].iter().any(|n| exists(&slash(d, n)))
}
/// The RPCS3 candidates in one place: its "RPCS3" child, its children named like rpcs3, the place itself.
fn portable_in(base: &str, src: &str) -> Vec<(String, String)> {
    let b = path(base);
    let mut out = vec![slash(&b, "RPCS3")];
    if let Ok(dir) = fs::read_dir(&b) {
        let mut kids: Vec<String> = dir
            .take(PORTABLE_MAX * 20)
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.to_lowercase().contains("rpcs3") && n.to_lowercase() != "rpcs3")
            .map(|n| slash(&b, &n))
            .filter(|d| isdir(d))
            .collect();
        kids.sort_by_key(|d| normcase(d));
        kids.truncate(PORTABLE_MAX);
        out.extend(kids);
    }
    if portable_layout(&b) {
        out.push(b);
    }
    out.into_iter().map(|p| (p, src.to_string())).collect()
}
fn candidate_paths(hint: Option<&str>) -> Vec<(String, String)> {
    let mut c: Vec<(String, String)> = vec![];
    if let Some(h) = hint {
        let mut h = path(h);
        if isfile(&h) {
            h = parent(&h);
        }
        if ["config", "dev_hdd0", "dev_flash"].contains(&basename(&h).to_lowercase().as_str())
            && isfile(&slash(&parent(&h), "rpcs3.exe"))
        {
            h = parent(&h); // the player picked the portable folder's config/ or dev_hdd0/ child
        }
        c.push((h, "hint".into()));
    }
    let mut add = |p: String, src: &str| c.push((path(&p), src.to_string()));
    if WINDOWS {
        let (local, roaming) = (getenv("LOCALAPPDATA"), getenv("APPDATA"));
        if !local.is_empty() {
            add(join!(local, "Programs", "rpcs3"), "windows-localappdata");
        }
        if !roaming.is_empty() {
            add(join!(roaming, "rpcs3"), "windows-appdata");
        }
        for (base, src) in portable_bases() {
            for (p, src) in portable_in(&base, &src) {
                add(p, &src);
            }
        }
        if let Some(wh) = wine_home() {
            add(format!("{wh}\\.config\\rpcs3"), "wine-z-linux-config");
            add(format!("{wh}\\.var\\app\\net.rpcs3.RPCS3\\config\\rpcs3"), "wine-z-flatpak");
        }
    } else {
        let xdg = getenv("XDG_CONFIG_HOME");
        if !xdg.is_empty() {
            add(join!(xdg, "rpcs3"), "xdg-config");
        }
        add(join!(home(), ".config", "rpcs3"), "linux-config");
        add(join!(home(), ".var/app/net.rpcs3.RPCS3/config/rpcs3"), "flatpak");
    }
    c
}
/// A folder is RPCS3 when rpcs3.exe is beside it or vfs.yml/games.yml is in it or in config/.
pub fn is_rpcs3(root: &str) -> bool {
    let r = path(root);
    isfile(&slash(&r, "rpcs3.exe"))
        || [slash(&r, "config"), r].iter().any(|d| ["vfs.yml", "games.yml"].iter().any(|n| isfile(&slash(d, n))))
}
fn make_candidate(root: &str, source: &str) -> Dict {
    let r = path(root);
    let cfg = config_dir(&r);
    register(&r, &slash(&r, "dev_hdd0"));
    let vfs = parse_kv(&read_yml(&slash(&cfg, "vfs.yml")).unwrap_or_default());
    let pick = |key: &str, default: &str| match vfs.text(key) {
        "" => slash(&r, default),
        v => norm(&expand(v, &r)),
    };
    let hdd0 = pick("/dev_hdd0/", "dev_hdd0");
    register(&r, &hdd0);
    let mut c = Dict::new();
    c.set("root", r.as_str());
    c.set("config_dir", cfg);
    c.set("dev_hdd0", hdd0);
    c.set("dev_flash", pick("/dev_flash/", "dev_flash"));
    c.set("source", source);
    c
}
/// Each RPCS3 found, {root, config_dir, dev_hdd0, dev_flash, source}, the one at hint first. A hint that is not one
/// gives a {"ok": false, "code": "not_rpcs3"} answer, with no root, in its place.
pub fn find_rpcs3(hint: Option<&str>) -> Vec<Dict> {
    let hint = hint.filter(|h| !h.is_empty());
    let mut seen: Vec<String> = vec![];
    let mut out: Vec<Dict> = vec![];
    for (p, source) in candidate_paths(hint) {
        let key = normcase(&p);
        if !isdir(&p) || seen.contains(&key) || (MUST_LOOK_LIKE_RPCS3.contains(&source.as_str()) && !is_rpcs3(&p)) {
            continue;
        }
        seen.push(key);
        if source == "hint" && !is_rpcs3(&p) {
            let text = format!("{p} is not an RPCS3 folder (no rpcs3.exe, vfs.yml or games.yml)");
            out.push(err("not_rpcs3", text, &[("hint", &p), ("source", "hint")]));
            continue;
        }
        out.push(make_candidate(&p, &source));
    }
    if let Some(h) = hint
        && !out.iter().any(|c| c.text("source") == "hint")
    {
        let text = format!("{h} is not an existing RPCS3 folder");
        out.insert(0, err("not_rpcs3", text, &[("hint", h), ("source", "hint")]));
    }
    out
}

// -------------------------------------------------------------------------------------------------------- PARAM.SFO
/// The fields of a PARAM.SFO (or of the one in a folder); Err is the answer {code, text}.
fn param_sfo(p: &str) -> Result<Dict, Dict> {
    let mut p = path(p);
    if isdir(&p) {
        p = slash(&p, "PARAM.SFO");
    }
    let data = read_ro(&p, MAX_SFO + 1).map_err(|e| match e.name {
        "FileNotFoundError" => err("not_found", format!("no PARAM.SFO at {p}"), &[]),
        _ => err("unreadable", format!("cannot read {p}: {e}"), &[]),
    })?;
    if data.len() > MAX_SFO || data.len() < 20 || data[..4] != *b"\0PSF" {
        return Err(err("bad_sfo", format!("{p} is not a PARAM.SFO"), &[]));
    }
    sfo_keys(&data).ok_or_else(|| err("bad_sfo", format!("{p} is truncated or malformed"), &[]))
}
fn sfo_keys(b: &[u8]) -> Option<Dict> {
    let u32at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    let u16at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
    let (ktab, dtab, count) = (u32at(8)?, u32at(12)?, u32at(16)?);
    let mut keys = Dict::new();
    for i in 0..count {
        let e = 20 + 16 * i;
        let (koff, fmt, ln, doff) = (u16at(e)?, u16at(e + 2)?, u32at(e + 4)?, u32at(e + 12)?);
        let name = b.get(ktab + koff..)?;
        let name = &name[..name.iter().position(|c| *c == 0)?];
        let name: String = name.iter().map(|c| if c.is_ascii() { *c as char } else { '\u{fffd}' }).collect();
        let raw = &b[(dtab + doff).min(b.len())..(dtab + doff + ln).min(b.len())];
        match fmt {
            0x0204 | 0x0004 => {
                let text = raw.split(|c| *c == 0).next().unwrap_or(&[]);
                keys.set(&name, String::from_utf8_lossy(text));
            }
            0x0404 if raw.len() >= 4 => keys.set(&name, i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])),
            _ => {}
        }
    }
    Some(keys)
}

// ------------------------------------------------------------------------------------------------------ game lookups
fn field(keys: &Dict, k: &str) -> Value {
    keys.get(k).cloned().unwrap_or(Value::Null)
}
/// Where games.yml of the RPCS3 at root puts a serial.
pub fn game_path(root: &str, serial: &str) -> Dict {
    game_path_in(&make_candidate(root, "given"), serial)
}
fn game_path_in(c: &Dict, serial: &str) -> Dict {
    let extra = [("serial", serial)];
    let Some(text) = read_yml(&slash(c.text("config_dir"), "games.yml")) else {
        return err("not_found", "config/games.yml not found", &extra);
    };
    let games = parse_kv(&text);
    if !games.contains_key(serial) {
        return err("not_found", format!("{serial} is not in games.yml"), &extra);
    }
    let d = norm(&expand(games.text(serial), c.text("root")));
    let dp = path(&d);
    let mut res = Dict::new();
    res.set("ok", true);
    res.set("serial", serial);
    res.set("disc_dir", d.as_str());
    if isfile(&dp) && dp.to_lowercase().ends_with(".iso") {
        // RPCS3 can list a game as a disc ISO file. The caller reads it with the same ISO checks as a picked ISO; no
        // second reader here.
        res.set("is_iso", true);
        res.set("has_ps3_game", true);
        res.set("has_psn_game", false);
        for k in ["title_id", "version", "app_ver"] {
            res.set(k, Value::Null);
        }
        return res;
    }
    if !isdir(&dp) {
        let what = if isfile(&dp) { "a file that is not an .iso disc image" } else { "not there" };
        let text = format!("games.yml points at {d}, which is {what}, not a folder or an .iso file");
        return err("missing_disc", text, &[("serial", serial), ("disc_dir", &d)]);
    }
    let ps3 = isdir(&slash(&dp, "PS3_GAME"));
    res.set("has_ps3_game", ps3);
    res.set("has_psn_game", !ps3 && isdir(&slash(&dp, "USRDIR")));
    let k = param_sfo(&slash(&dp, if ps3 { "PS3_GAME/PARAM.SFO" } else { "PARAM.SFO" })).unwrap_or_default();
    res.set("title_id", field(&k, "TITLE_ID"));
    res.set("version", field(&k, "VERSION"));
    res.set("app_ver", field(&k, "APP_VER"));
    res
}
fn game_root(c: &Dict) -> String {
    slash(c.text("dev_hdd0"), "game")
}
fn is_update_sfo(keys: &Dict) -> bool {
    keys.text("CATEGORY") == "GD" || keys.contains_key("APP_VER")
}
fn install_dirs(c: &Dict, serial: &str) -> Vec<Value> {
    let g = game_root(c);
    let mut out = vec![];
    for n in listdir(&g).unwrap_or_default().iter().filter(|n| n.starts_with(serial)) {
        let p = slash(&g, n);
        if !isdir(&p) {
            continue;
        }
        let mut e = Dict::new();
        e.set("name", n.as_str());
        e.set("path", p.as_str());
        e.set("app_ver", Value::Null);
        e.set("title_id", Value::Null);
        e.set("kind", "game_data");
        match param_sfo(&p) {
            Ok(k) => {
                e.set("app_ver", field(&k, "APP_VER"));
                e.set("title_id", field(&k, "TITLE_ID"));
                if is_update_sfo(&k) {
                    e.set("kind", "update");
                }
            }
            Err(s) if s.text("code") != "not_found" => {
                e.set("sfo_error", problem(s.text("code"), s.text("text")));
            }
            Err(_) => {}
        }
        out.push(Value::Object(e));
    }
    out
}
/// int(x) of each part of a version: (below zero, digits without leading zeros); None when one is no number.
fn ver_key(v: &str) -> Option<Vec<(bool, String)>> {
    v.trim_matches(space)
        .split('.')
        .map(|x| {
            let x = x.trim_matches(space);
            let (neg, x) = match x.strip_prefix('-') {
                Some(r) => (true, r),
                None => (false, x.strip_prefix('+').unwrap_or(x)),
            };
            if !x.split('_').all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())) {
                return None;
            }
            let d = x.replace('_', "").trim_start_matches('0').to_string();
            Some((neg && !d.is_empty(), d))
        })
        .collect()
}
fn same_ver(a: &str, b: &str) -> bool {
    match (ver_key(a), ver_key(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.trim_matches(space) == b.trim_matches(space),
    }
}
fn update_dir(c: &Dict, serial: &str, want: Option<&str>) -> Dict {
    let p = slash(&game_root(c), serial);
    let extra = [("serial", serial), ("path", p.as_str())];
    if !isdir(&p) {
        return err("missing_update", format!("no update folder {p}"), &extra);
    }
    let data_only = || err("game_data_only", format!("{p} is game data, not an update (no update PARAM.SFO)"), &extra);
    let keys = match param_sfo(&p) {
        Ok(k) if is_update_sfo(&k) => k,
        Ok(_) => return data_only(),
        Err(s) if s.text("code") == "not_found" => return data_only(),
        Err(s) => {
            let text = format!("update folder {p} has no readable PARAM.SFO: {}", s.text("text"));
            return err("bad_update", text, &extra);
        }
    };
    let have = field(&keys, "APP_VER");
    if let Some(want) = want
        && (have.is_null() || !same_ver(&py_str(&have), want))
    {
        let mut e = err("wrong_version", format!("update is {}, wanted {want}", py_str(&have)), &extra);
        e.set("app_ver", have);
        e.set("want", want);
        return e;
    }
    let mut res = Dict::new();
    res.set("ok", true);
    res.set("serial", serial);
    res.set("path", p);
    res.set("app_ver", have);
    res
}
/// st_mtime, rounded as Python makes its float (seconds + 1e-9 * nanoseconds).
fn mtime(p: &str) -> f64 {
    let Ok(m) = fs::metadata(p) else { return 0.0 };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        m.mtime() as f64 + 1e-9 * m.mtime_nsec() as f64
    }
    #[cfg(not(unix))]
    {
        let d = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
        d.as_secs() as f64 + 1e-9 * d.subsec_nanos() as f64
    }
}
fn saves(c: &Dict, serial: &str) -> Value {
    let home = slash(c.text("dev_hdd0"), "home");
    let mut users = Dict::new();
    for uid in listdir(&home).unwrap_or_default() {
        let sd = slash(&slash(&home, &uid), "savedata");
        let mut list = vec![];
        for n in listdir(&sd).unwrap_or_default().iter().filter(|n| n.starts_with(serial)) {
            let p = slash(&sd, n);
            if isdir(&p) {
                let title = param_sfo(&p).map_or(Value::Null, |k| field(&k, "TITLE_ID"));
                list.push(json!({"user": uid, "name": n, "path": p, "mtime": mtime(&p), "title_id": title}));
            }
        }
        if !list.is_empty() {
            users.set(&uid, list);
        }
    }
    json!({"ok": true, "users": users})
}
/// The decrypted EBOOT.elf (its first 4 bytes say so) in the folders given: the update's, the disc's, then extras
/// (folders or files).
fn decrypted_eboot(dirs: &[String]) -> Dict {
    let mut seen: Vec<String> = vec![];
    let mut found = vec![];
    for d in dirs.iter().filter(|d| !d.is_empty()) {
        let dp = path(d);
        let cands = if isfile(&dp) {
            vec![dp]
        } else {
            vec![path(&join!(dp, "USRDIR", "EBOOT.elf")), path(&join!(dp, "PS3_GAME", "USRDIR", "EBOOT.elf"))]
        };
        for f in cands {
            if seen.contains(&f) {
                continue;
            }
            // a SELF saved as .elf is not decrypted
            if isfile(&f) && read_ro(&f, 4).is_ok_and(|m| m == b"\x7fELF") {
                found.push(json!({"path": f, "size_hint": size_or0(&f)}));
            }
            seen.push(f);
        }
    }
    let Some(first) = found.first().cloned() else {
        let mut e = err("no_decrypted_eboot", "no decrypted EBOOT.elf found next to the game's EBOOT.BIN", &[]);
        e.set("found", json!([]));
        return e;
    };
    let mut res = Dict::new();
    res.set("ok", true);
    res.set("path", first["path"].clone());
    res.set("size_hint", first["size_hint"].clone());
    res.set("found", found);
    res
}

// -------------------------------------------------------------------------------------------------------- redaction
fn shell_tag(src: &str) -> Option<&'static str> {
    match src {
        "windows-documents" => Some("<Documents>"),
        "windows-desktop" => Some("<Desktop>"),
        "windows-downloads" => Some("<Downloads>"),
        _ => None,
    }
}
/// redact(path) with no roots: the home folder and the user's name are not in the result.
pub fn redact(p: &str) -> String {
    redact_with(p, &[], &shell_folders())
}
/// Forward-slash text with the RPCS3 root as <RPCS3>, home as <home>, a Documents, Desktop or Downloads folder Windows
/// keeps elsewhere (moved to another drive, where its path can carry the user's name) as <Documents>, <Desktop>,
/// <Downloads>, other users' home folders as <user>.
fn redact_with(p: &str, roots: &[String], shell: &[(String, String)]) -> String {
    let fs = |s: &str| s.replace('\\', "/");
    let cut = |s: &str| fs(s).trim_end_matches('/').to_string();
    let s = fs(p);
    let mut reps: Vec<(String, &str)> = roots.iter().map(|r| (cut(r), "<RPCS3>")).collect();
    let home = cut(&path(&home()));
    for (p, src) in shell {
        let q = cut(p);
        if let Some(tag) = shell_tag(src)
            && q.chars().count() > 3
            && !format!("{}/", q.to_lowercase()).starts_with(&format!("{}/", home.to_lowercase()))
        {
            reps.push((q, tag)); // one inside home stays <home>/...
        }
    }
    reps.push((home.clone(), "<home>"));
    reps.push((format!("Z:{home}"), "<home>"));
    if let Some(wh) = wine_home() {
        reps.push((cut(&wh), "<home>"));
    }
    reps.sort_by_key(|t| std::cmp::Reverse(t.0.chars().count()));
    let low = s.to_lowercase();
    for (pre, tag) in &reps {
        let l = pre.to_lowercase();
        if !pre.is_empty() && (low == l || low.starts_with(&format!("{l}/"))) {
            return tag.to_string() + &s.chars().skip(pre.chars().count()).collect::<String>();
        }
    }
    // /home/<name> or /Users/<name>, with or without a drive letter
    let b = s.as_bytes();
    let rest = if b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':' { &s[2..] } else { &s[..] };
    let mut parts = rest.splitn(4, '/');
    if parts.next() == Some("")
        && parts.next().is_some_and(|x| x.eq_ignore_ascii_case("home") || x.eq_ignore_ascii_case("users"))
        && parts.next().is_some_and(|x| !x.is_empty())
    {
        return "<user>".to_string() + &parts.next().map(|r| format!("/{r}")).unwrap_or_default();
    }
    s
}

// --------------------------------------------------------------------------------------------------------- one call
/// (mode, version): mode "disc" (no update expected), "update" or "any" (no version).
fn parse_want(want: &str) -> (&'static str, Option<String>) {
    let w = want.trim_matches(space);
    if w.is_empty() {
        return ("any", None);
    }
    match w.get(..5) {
        Some(d) if d.eq_ignore_ascii_case("disc:") => {
            let v = w[5..].trim_matches(space);
            ("disc", (!v.is_empty()).then(|| v.to_string()))
        }
        _ => ("update", Some(w.to_string())),
    }
}
/// wants: "ID", or "ID=WANT" as --title takes it. WANT is "VER" (update required) or "disc:VER" (disc only, no update
/// expected); with none, an update is reported only if one exists.
pub fn locate(rpcs3_dir: Option<&str>, wants: &[&str], extra_eboots: &[String]) -> Dict {
    let mut out = Dict::new();
    out.set("ok", false);
    for k in ["root", "config_dir", "dev_hdd0", "dev_flash", "fonts", "source"] {
        out.set(k, Value::Null);
    }
    out.set("candidates", json!([]));
    out.set("titles", json!({}));
    out.set("problems", json!([]));
    let fail = |mut out: Dict, code: &str, text: &str| {
        out.set("code", code);
        out.set("problems", vec![problem(code, text)]);
        out
    };
    if wants.is_empty() {
        return fail(out, "no_titles", "no titles were asked for");
    }
    let cands = find_rpcs3(rpcs3_dir);
    out.set("candidates", cands.iter().filter_map(|c| c.get("root").cloned()).collect::<Vec<_>>());
    let Some(c) = cands.first() else { return fail(out, "not_found", "no RPCS3 folder found") };
    if c.text("code") == "not_rpcs3" {
        return fail(out, "not_rpcs3", c.text("text"));
    }
    out.set("ok", true);
    for k in ["root", "config_dir", "dev_hdd0", "dev_flash", "source"] {
        out.set(k, field(c, k));
    }
    let fonts = path(&join!(c.text("dev_flash"), "data", "font"));
    if isdir(&fonts) {
        out.set("fonts", fonts);
    }
    let mut titles = Dict::new();
    for (tid, want) in wants.iter().map(|w| w.split_once('=').unwrap_or((w, ""))) {
        titles.set(tid, title_answer(c, tid, want, extra_eboots));
    }
    out.set("titles", titles);
    out
}
fn title_answer(c: &Dict, tid: &str, want: &str, extra_eboots: &[String]) -> Dict {
    let (mode, mut ver) = parse_want(want);
    let mut probs = vec![];
    let disc = game_path_in(c, tid);
    if !is_ok(&disc) {
        probs.push(problem("missing_disc", disc.text("text")));
    }
    // Discs differ in which PARAM.SFO key holds "the disc version" (R&C ToD: VERSION 02.00 / APP_VER 01.00; KZ3: APP_VER
    // 01.00 / VERSION 01.01). "disc:KEY=VER" names the key; a plain "disc:VER" matches either.
    let (mut dkey, mut dver, mut dmatch) = (None::<String>, None::<String>, true);
    if let (true, Some(v)) = (is_ok(&disc), ver.clone()) {
        let keys = [("VERSION", field(&disc, "version")), ("APP_VER", field(&disc, "app_ver"))];
        let there: Vec<(&str, String)> =
            keys.iter().filter(|(_, x)| !x.is_null()).map(|(k, x)| (*k, py_str(x))).collect();
        let named = v.split_once('=').map(|(k, x)| (k.to_uppercase(), x.trim_matches(space).to_string()));
        match named {
            Some((k, x)) if k == "VERSION" || k == "APP_VER" => {
                dver = there.iter().find(|t| t.0 == k).map(|t| t.1.clone());
                dmatch = dver.as_ref().is_some_and(|d| same_ver(d, &x));
                dkey = Some(k);
                ver = Some(x);
            }
            _ => {
                dkey = there.iter().find(|t| same_ver(&t.1, &v)).map(|t| t.0.to_string());
                dmatch = dkey.is_some() || there.is_empty();
                let l: Vec<String> = there.iter().map(|(k, x)| format!("{k} {x}")).collect();
                dver = (!l.is_empty()).then(|| l.join("/"));
            }
        }
    }
    let mut upd = None;
    if mode != "disc" {
        let u = update_dir(c, tid, ver.as_deref());
        if !is_ok(&u) {
            if u.text("code") == "wrong_version" {
                probs.push(problem("wrong_version", u.text("text")));
            } else if mode == "update" {
                probs.push(problem("missing_update", u.text("text")));
            }
        }
        upd = Some(u);
    }
    // The disc's own version only matters when no update is expected ("disc:VER"). With an update wanted, a missing
    // update is already missing_update; the disc (often APP_VER 01.01) must not add a second, confusing wrong_version.
    if let (Some(v), Some(have)) = (ver.as_ref().filter(|v| !v.is_empty()), &dver)
        && !dmatch
        && mode == "disc"
    {
        let text = format!("the disc ({}) is {have}, wanted {v}", disc.text("disc_dir"));
        probs.push(problem("wrong_version", &text));
    }
    let mut dirs = vec![];
    if let Some(u) = &upd
        && (is_ok(u) || u.text("code") == "wrong_version")
    {
        dirs.push(u.text("path").to_string()); // game data and bad folders are never EBOOT sources
    }
    if is_ok(&disc) && !disc.truthy("is_iso") {
        // an ISO file holds no loose EBOOT.elf (the update's folder has it)
        dirs.push(disc.text("disc_dir").to_string());
    }
    dirs.extend(extra_eboots.iter().cloned());
    let eb = decrypted_eboot(&dirs);
    if !is_ok(&eb) {
        probs.push(problem("no_decrypted_eboot", eb.text("text")));
    }
    let mut t = Dict::new();
    t.set("disc", disc);
    t.set("disc_ver_key", dkey);
    t.set("update", upd);
    t.set("installs", install_dirs(c, tid));
    t.set("saves", saves(c, tid));
    t.set("decrypted_eboot", eb);
    t.set("problems", probs);
    t
}
fn redact_obj(o: &Value, roots: &[String], shell: &[(String, String)]) -> Value {
    match o {
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), redact_obj(v, roots, shell))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|v| redact_obj(v, roots, shell)).collect()),
        Value::String(s) => {
            let b = s.as_bytes();
            let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
            if isabs(s) || drive { redact_with(s, roots, shell).into() } else { o.clone() }
        }
        _ => o.clone(),
    }
}

pub fn main(argv: &[String]) -> i32 {
    let spec = Spec::new("vekta rpcs3-locate", "Locate a player's RPCS3 setup (read-only).")
        .flag("--json", "print the result as JSON (default)")
        .opt("--rpcs3", "RPCS3 folder (portable install or config dir)")
        .append("--title", "ID, ID=VER or ID=disc:VER")
        .required()
        .append("--eboot", "extra EBOOT.elf path or game folder")
        .flag("--redacted", "redact paths (for logs)");
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let wants: Vec<&str> = a.all("--title").iter().map(String::as_str).collect();
    let res = locate(a.get("--rpcs3"), &wants, a.all("--eboot"));
    let ok = is_ok(&res);
    let mut v = Value::Object(res);
    if a.has("--redacted") {
        let roots: Vec<String> = find_rpcs3(a.get("--rpcs3"))
            .iter()
            .filter(|c| c.contains_key("root")) // a --rpcs3 that is no RPCS3 folder has none
            .map(|c| c.text("root").to_string())
            .collect();
        v = redact_obj(&v, &roots, &shell_folders());
    }
    crate::outln!("{}", dumps_indent(&v, 2));
    i32::from(!ok)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder of this test's own, gone at the end.
    pub struct Tmp(pub String);
    impl Tmp {
        pub fn new(name: &str) -> Tmp {
            let d = std::env::temp_dir().to_string_lossy().into_owned();
            let d = realpath(&d);
            let d = join2(&d, &format!("vekta-{}-{name}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
        pub fn at(&self, rel: &str) -> String {
            normpath(&join2(&self.0, rel))
        }
        /// Writes a file, its folders too; its path.
        pub fn file(&self, rel: &str, body: &[u8]) -> String {
            let p = self.at(rel);
            fs::create_dir_all(dirname(&p)).unwrap();
            fs::write(&p, body).unwrap();
            p
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// A PARAM.SFO with text fields.
    pub fn sfo(fields: &[(&str, &str)]) -> Vec<u8> {
        let (mut index, mut keys, mut data) = (vec![], vec![], vec![]);
        for (k, v) in fields {
            index.extend((keys.len() as u16).to_le_bytes());
            index.extend(0x0204u16.to_le_bytes());
            for n in [v.len() + 1, v.len() + 1, data.len()] {
                index.extend((n as u32).to_le_bytes());
            }
            keys.extend([k.as_bytes(), b"\0"].concat());
            data.extend([v.as_bytes(), b"\0"].concat());
        }
        let ktab = 20 + index.len();
        let mut b = b"\0PSF\x01\x01\0\0".to_vec();
        for n in [ktab, ktab + keys.len(), fields.len()] {
            b.extend((n as u32).to_le_bytes());
        }
        [b, index, keys, data].concat()
    }

    #[test]
    fn pathlib_texts() {
        let of = |l: &[(&str, &str)]| l.iter().for_each(|(p, want)| assert_eq!(path(p), *want, "{p}"));
        #[cfg(unix)]
        of(&[("", "."), ("a//b/./c/", "a/b/c"), ("/", "/"), ("//a", "//a"), ("///a/..", "/a/.."), ("./x", "x")]);
        #[cfg(windows)]
        of(&[
            ("", "."),
            ("C:/a//b/", "C:\\a\\b"),
            ("C:\\", "C:\\"),
            ("C:x", "C:x"),
            ("//srv/share", "\\\\srv\\share\\"),
            ("//srv/share/a", "\\\\srv\\share\\a"),
        ]);
        assert_eq!((parent("a").as_str(), parent(&path("a/b")).as_str()), (".", "a"));
    }
    #[test]
    fn yaml_lines() {
        let d = parse_kv("# x: y\n\n '/dev_hdd0/' : \"C:\\PS3\\\"\r\nBCES01743: /a: b\nno colon\nend:\nc:d\n\"\": '\n");
        assert_eq!(Value::Object(d), json!({"/dev_hdd0/": "C:\\PS3\\", "BCES01743": "/a: b", "end": "", "": "'"}));
        assert_eq!(expand("$(EmulatorDir)dev_hdd0/", "/r/"), format!("/r{SEP}dev_hdd0/"));
    }
    #[test]
    fn versions() {
        for (a, b, same) in [("01.00", "1.0", true), ("1_0", "10", true), ("1.0", "1.0.0", false), ("x", " x", true)] {
            assert_eq!(same_ver(a, b), same, "{a} {b}");
        }
        assert_eq!(parse_want(" Disc: 01.00"), ("disc", Some("01.00".into())));
        assert_eq!(
            (parse_want("disc:"), parse_want(" "), parse_want("ééé").0),
            (("disc", None), ("any", None), "update")
        );
    }
    /// Licences, act.dat, exdata and RPCS3's cache are never opened, wherever they are asked for.
    #[test]
    fn what_is_never_opened() {
        let t = Tmp::new("forbidden");
        let root = t.at("RPCS3");
        t.file("RPCS3/config/vfs.yml", b"");
        for f in ["RPCS3/cache/x", "RPCS3/dev_hdd0/home/00000001/exdata/x", "a.RAP", "x/act.dat"] {
            let p = t.file(f, b"x");
            make_candidate(&root, "given");
            assert_eq!(open_ro(&p).unwrap_err().to_string(), format!("refusing to open {p}"));
        }
        assert!(open_ro(&t.file("cache/exdata/x", b"x")).is_ok(), "the names count only inside an RPCS3");
    }
    #[test]
    fn a_damaged_sfo() {
        let b = sfo(&[("TITLE_ID", "NPUA80856"), ("APP_VER", "01.00")]);
        assert_eq!(sfo_keys(&b).unwrap().text("APP_VER"), "01.00");
        for n in 0..b.len() {
            let _ = sfo_keys(&b[..n]);
            let mut x = b.clone();
            x[n] = 0xff;
            let _ = sfo_keys(&x);
        }
    }
    #[test]
    fn portable_places() {
        let t = Tmp::new("portable");
        for d in ["RPCS3", "rpcs3-v0.0.34-win64", "a-RPCS3"] {
            t.file(&format!("Games/{d}/rpcs3.exe"), b"MZ");
        }
        t.file("Games/other/rpcs3.exe", b"MZ");
        let g = t.at("Games");
        let names = |v: Vec<(String, String)>| v.iter().map(|p| basename(&p.0)).collect::<Vec<_>>();
        assert_eq!(names(portable_in(&g, "x")), ["RPCS3", "a-RPCS3", "rpcs3-v0.0.34-win64"]);
        t.file("Games/rpcs3.exe", b"MZ");
        t.file("Games/games.yml", b"");
        assert_eq!(names(portable_in(&g, "x")).last().unwrap(), "Games", "a layout in the place itself");
    }
    #[test]
    fn shell_folders_and_names() {
        let read = |v: &str| match v {
            "Personal" => Some(" E:\\Jane\\Documents ".to_string()),
            "Desktop" => Some("%NO_SUCH_NAME%\\Desktop".to_string()),
            _ => None,
        };
        let shell = shell_folders_of(read);
        assert_eq!(shell, [("E:\\Jane\\Documents".to_string(), "windows-documents".to_string())]);
        assert_eq!(expand_percent("%path%x").is_some(), !getenv("PATH").contains('%'));
        assert_eq!((expand_percent("100%"), expand_percent("%%")), (None, None));
        let h = home();
        for (p, want) in [
            ("e:\\jane\\documents\\RPCS3".to_string(), "<Documents>/RPCS3"),
            (join!(h, "x"), "<home>/x"),
            (format!("Z:{h}"), if WINDOWS { "" } else { "<home>" }),
            ("/HOME/other/x/y".into(), "<user>/x/y"),
            ("C:\\Users\\Jane".into(), "<user>"),
            ("/home".into(), "/home"),
            ("/r/dev_hdd0".into(), "<RPCS3>/dev_hdd0"),
            ("/rx".into(), "/rx"),
        ] {
            if !want.is_empty() {
                assert_eq!(redact_with(&p, &["/r/".to_string()], &shell), want, "{p}");
            }
        }
    }
}
