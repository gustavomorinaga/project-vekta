//! tools/release/rpcs3_disc.py: the game straight from the disc, with no RPCS3 installed. The official RPCS3,
//! downloaded at a pinned version and checked by SHA-256, installs the Killzone HD package of the player's own
//! Killzone Trilogy disc (PS3_EXTRA) into a folder of the port with no window, then decrypts a copy of its EBOOT
//! (rpcs3_import::decrypt). The package's data_ps3.psarc.edat (licence type 3) needs the key the game passes when it
//! starts: it is decrypted by the same RPCS3 in the install's data step, after the build (`pending=key`).
//! A folder copy of the European disc (BCES-01743) is the game itself: only its EBOOT.BIN is decrypted.
//!
//! Rules:
//! - no keys and no decryption here: RPCS3 installs and decrypts, on the player's PC, from the player's own disc;
//! - RPCS3 is never shipped: it is downloaded from its own GitHub releases, only when the player chooses this route;
//! - the player's disc is only read, and an RPCS3 the player has is never used or touched: the install, RPCS3's
//!   settings and its cache all go to work/prep;
//! - RPCS3's exit code proves nothing (143 on Linux and 0xC0000409 on Windows after good installs and failed ones):
//!   the install is judged by the files' count, size and SHA-256;
//! - RPCS3's log names the package's licence in plain text: it is never shown, copied or attached, only a few known
//!   lines are read, and it is deleted after each run, also after one that was stopped.
use crate::proc::{Cmd, Env, In, Out, code_text};
use crate::py::*;
use crate::rpcs3_import::{self as imp, FileSpec};
use crate::rpcs3_locate::redact;
use crate::{args, edition, errln, join, stop};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::time::{Duration, Instant};

pub const CONTENT_ID: &str = "UP9000-NPUA80856_00-GKILLZONE1000001";
/// The EU edition's package (NPEA00418, the PlayStation Store's). ASSUMPTION: the EU disc's names the same content ID.
pub const EU_CONTENT_ID: &str = "EP9000-NPEA00418_00-GKILLZONE1000001";
pub const PKG_MAGIC: &[u8; 4] = b"\x7fPKG";
pub const NEED_FREE: u64 = 7 * GIB; // the installed game (3.2 GB), the decrypted EBOOT and data archive (3.1 GB), with room
pub const INSTALL_TIMEOUT: f64 = 15.0 * 60.0; // 34 s on a ~115 MB/s hard disk, 6 s on an SSD
pub const GRACE: f64 = 20.0; // RPCS3 still running this long after the files are all there is ended

/// The official RPCS3 build: (url, size, sha256), as RPCS3's update API published them.
pub const VERSION: &str = "0.0.43-20640";
const PIN_LINUX: (&str, u64, &str) = (
    "https://github.com/RPCS3/rpcs3-binaries-linux/releases/download/build-1808e241d7b1bfb1c521e392b4c51a7d5494e9ca/\
     rpcs3-v0.0.43-20640-1808e241_linux64.AppImage",
    83306630,
    "8dba392a13a816a2383def9e47f3f95b67f9fd6ceacc37805b9bc00933772a80",
);
const PIN_WINDOWS: (&str, u64, &str) = (
    "https://github.com/RPCS3/rpcs3-binaries-win/releases/download/build-1808e241d7b1bfb1c521e392b4c51a7d5494e9ca/\
     rpcs3-v0.0.43-20640-1808e241_win64_msvc.7z",
    37334950,
    "954321803df9bd812137088b7c5cdddfb731c26301f72c3cc16c9642d22960f5",
);
const PIN: (&str, u64, &str) = if WINDOWS { PIN_WINDOWS } else { PIN_LINUX };
/// 7-Zip's own small console program for .7z archives (7zr.exe, LGPL): (version, url, size, sha256). Downloaded only
/// when neither Windows' tar nor an installed 7-Zip unpacked RPCS3's build (Windows 10 without 7-Zip; #202). It is
/// kept in work/toolchain-cache/7zr/<version>/ and never shipped.
pub const SEVENZR: (&str, &str, u64, &str) = (
    "26.00",
    "https://github.com/ip7z/7zip/releases/download/26.00/7zr.exe",
    601088,
    "4bec0bc59836a890a11568b58bd12a3e7b23a683557340562da211b6088058ba",
);

/// The tested files and the limits of an install. The unit tests give their own small ones.
pub struct Pins<'a> {
    /// The Killzone HD package of the Killzone Trilogy disc (size, SHA-256). The PlayStation Store's package has the
    /// same content ID and size but another SHA-256, and needs the buyer's licence.
    pub disc_pkg: (u64, &'a str),
    /// What that package installs: how many files and bytes, and the files checked by SHA-256.
    pub files: u64,
    pub bytes: u64,
    pub installed: &'a [(&'a str, u64, &'a str)],
    pub need_free: u64,
    pub timeout: f64,
    pub grace: f64,
    /// rpcs3_import::files_for
    pub specs: fn(&str) -> (FileSpec, FileSpec),
}
pub const PINS: Pins = Pins {
    disc_pkg: (3182645568, "94e8db935dca69b5c8b46f21196a923da957fcaf123c895c51cdc6dde4f50179"),
    files: 8,
    bytes: 3182644484,
    installed: &[
        ("PARAM.SFO", 1040, "352712c456e94be80fca0cd46dda271b96e81d7bf39365cf13448415dca6f642"),
        ("USRDIR/EBOOT.BIN", 19708816, "942758774dc7c5f41f0a077776fde84610e186af03911e9479476b7073f005f8"),
        ("USRDIR/data_ps3.psarc.edat", 3153321376, "3c85c5321bccab33079896f5e74c06902e84648154b315af21e14878d93fe58b"),
    ],
    need_free: NEED_FREE,
    timeout: INSTALL_TIMEOUT,
    grace: GRACE,
    specs: imp::files_for,
};

/// HELP[code], "" for a code that is not in the table.
pub fn help(code: &str) -> &'static str {
    match code {
        "no_pkg" => {
            "No Killzone HD package was found there. Pick the disc's folder (the one with PS3_EXTRA in it) or the \
             package itself (PS3_EXTRA/.../DATA000.PKG)."
        }
        "iso" => {
            "A disc image (.iso) is not opened here: answer \"Where is your game?\" with the .iso itself, which is \
             read without mounting it."
        }
        "not_pkg" => "That file is not a PS3 package of Killzone HD (NPUA80856).",
        "eu_pkg" => {
            "That is the European Killzone HD package (NPEA00418). It needs its licence file (.rap). Put the .rap in \
             the same folder as the .pkg, named EP9000-NPEA00418_00-GKILLZONE1000001.rap, then answer \"Where is \
             your game?\" again. Or install it in your RPCS3, then start again: it is found by itself."
        }
        "eu_disc_raw" => {
            "The files of this European disc copy are still encrypted as they are on the disc (its EBOOT.BIN or \
             data_ps3.psarc does not start as the game reads it). The port needs a copy of the disc's files \
             as the game reads them: docs/GETTING-FILES.md."
        }
        "eu_disc_files" => {
            "This European disc copy is not the one the port was made from: PS3_GAME/USRDIR/EBOOT.BIN or \
             data_ps3.psarc is missing or its size differs. Copy the disc again."
        }
        "psn_pkg" => {
            "That is the PlayStation Store package of Killzone HD. It needs its licence file (.rap). Put the .rap in \
             the same folder as the .pkg, named UP9000-NPUA80856_00-GKILLZONE1000001.rap, then answer \"Where is \
             your game?\" again."
        }
        "bad_pkg" => {
            "The package is not the Killzone Trilogy disc's (its size or SHA-256 differs): the disc copy may be \
             damaged. Copy it from the disc again."
        }
        "no_space" => {
            "Not enough free space in the install folder: about 7 GB more is needed for the game installed from \
             the disc."
        }
        "download" => {
            "The official RPCS3 could not be downloaded from RPCS3's GitHub releases. Check the connection and \
             try again, or install the game in your own RPCS3, then start again: it is found by itself."
        }
        "bad_download" => {
            "The RPCS3 download is not the pinned file (its size or SHA-256 differs); it was deleted. Try \
             again later."
        }
        "unpack" => {
            "The RPCS3 download could not be unpacked, neither by Windows nor by 7-Zip (the log names each try). \
             Install 7-Zip (free, https://www.7-zip.org) and try again."
        }
        "download_7zr" => {
            "7-Zip's 7zr.exe, needed to unpack RPCS3 on this PC, could not be downloaded from 7-Zip's GitHub \
             releases. Check the connection, or install 7-Zip (https://www.7-zip.org), and try again."
        }
        "bad_7zr" => {
            "The 7zr.exe download is not the pinned file (its size or SHA-256 differs); it was deleted and not run."
        }
        "install_failed" => {
            "RPCS3 did not install the package (the files below are missing or differ). Copy the package \
             from the disc again; a damaged copy is refused."
        }
        "install_timeout" => "RPCS3 did not finish installing the package in time and was stopped.",
        _ => "",
    }
}
fn problem(code: &str, detail: &str) -> Value {
    let d = if detail.is_empty() { String::new() } else { format!(" ({detail})") };
    json!({"code": code, "text": format!("{}{d}", help(code))})
}

/// Python's KeyboardInterrupt: an error of that name when Ctrl+C or SIGTERM was seen since stop::catch. The long
/// steps ask here, and the RPCS3 they started (in a session of its own, so it never gets the Ctrl+C) is stopped.
pub fn interrupted() -> Res<()> {
    if stop::seen() == 0 { Ok(()) } else { Err(Error::new("KeyboardInterrupt", "stopped")) }
}
/// The file's SHA-256, a block at a time: it takes about half a minute for the package on a hard disk.
pub fn sha256(path: &str) -> Res<String> {
    use sha2::{Digest, Sha256};
    let mut f = File::open(path).at(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    loop {
        interrupted()?;
        let n = f.read(&mut buf).at(path)?;
        if n == 0 {
            return Ok(hex(&h.finalize()));
        }
        h.update(&buf[..n]);
    }
}
/// bytes.decode("ascii", "replace") up to the first zero byte.
pub fn ascii0(b: &[u8]) -> String {
    b.iter().take_while(|c| **c != 0).map(|c| if c.is_ascii() { *c as char } else { '\u{fffd}' }).collect()
}
/// The path as os.path.join(a, *rel.split("/")) gives it.
fn join_rel(a: &str, rel: &str) -> String {
    rel.split('/').fold(a.to_string(), |p, c| join2(&p, c))
}

// ---------------------------------------------------------------------------------------------- the package
/// The content ID in a PS3 package's header, or None when the file is not one.
pub fn pkg_content_id(path: &str) -> Option<String> {
    let h = head(path, 0x80).ok()?;
    (h.len() == 0x80 && h[..4] == *PKG_MAGIC).then(|| ascii0(&h[0x30..0x54]))
}
/// Every .pkg under a folder, PS3_EXTRA first, then by name, at most `depth` folders down (links to folders are not
/// followed). `enough(folders seen, packages found)` after each folder ends the search.
pub fn pkgs_under(top: &str, depth: usize, mut enough: impl FnMut(usize, usize) -> bool) -> Vec<String> {
    let (mut hits, mut seen, mut todo) = (vec![], 0, vec![top.to_string()]);
    while let Some(d) = todo.pop() {
        let Ok(names) = listdir(&d) else { continue };
        seen += 1;
        let (mut dirs, files): (Vec<_>, Vec<_>) = names.into_iter().partition(|n| isdir(&join2(&d, n)));
        hits.extend(files.iter().filter(|n| n.to_lowercase().ends_with(".pkg")).map(|n| join2(&d, n)));
        if d[top.len()..].matches(SEP).count() < depth {
            dirs.sort_by_key(|n| (n.to_uppercase() != "PS3_EXTRA", n.to_uppercase()));
            todo.extend(dirs.iter().rev().map(|n| join2(&d, n)).filter(|p| !islink(p)));
        }
        if enough(seen, hits.len()) {
            break;
        }
    }
    hits
}
/// The package of this game at path: the file itself, or the first .pkg under the folder (PS3_EXTRA first) whose
/// header names CONTENT_ID; else the problem's code.
fn find_pkg(path: &str) -> Result<String, &'static str> {
    let path = abspath(path);
    if isfile(&path) {
        if path.to_lowercase().ends_with(".iso") {
            return Err("iso");
        }
        return match pkg_content_id(&path).as_deref() {
            Some(CONTENT_ID) => Ok(path),
            Some(EU_CONTENT_ID) => Err("eu_pkg"),
            _ => Err("not_pkg"),
        };
    }
    let mut code = "no_pkg";
    if isdir(&path) {
        for p in pkgs_under(&path, 5, |_, _| stop::seen() != 0) {
            match pkg_content_id(&p).as_deref() {
                Some(CONTENT_ID) => return Ok(p),
                Some(EU_CONTENT_ID) => code = "eu_pkg",
                _ => {}
            }
        }
    }
    Err(code)
}
/// None when pkg is the disc's package, else a problem code (the hash takes about 30 s on a hard disk).
fn check_pkg(pkg: &str, pins: &Pins) -> Res<Option<&'static str>> {
    if getsize(pkg).at(pkg)? != pins.disc_pkg.0 {
        return Ok(Some("bad_pkg"));
    }
    Ok((sha256(pkg)? != pins.disc_pkg.1).then_some("psn_pkg"))
}

// ------------------------------------------------------------------------------------------------ the EU disc
/// The PS3_GAME folder of a European disc copy at path (the disc's folder, its PS3_GAME or its USRDIR), or None. The
/// disc's game kept as an installed folder (dev_hdd0/game/BCES01743: the same files, no PS3_GAME above them) is found
/// the same way.
pub fn find_eu_disc(path: &str) -> Option<String> {
    let path = abspath(path);
    [join2(&path, "PS3_GAME"), path.clone(), dirname(&path)]
        .into_iter()
        .find(|d| edition::sfo_title(&join2(d, "PARAM.SFO")).as_deref() == Some(imp::EU_DISC_TITLE))
}
/// None when the EU disc copy's EBOOT.BIN and data_ps3.psarc are there and readable as the game reads them (size and
/// first bytes; the check step hashes the archive), else a problem code. Err: a file is there but cannot be read.
pub fn eu_disc_problem(game: &str, psarc_size: u64) -> Res<Option<&'static str>> {
    let (eboot, psarc) = (join!(game, "USRDIR", "EBOOT.BIN"), join!(game, "USRDIR", "data_ps3.psarc"));
    if !(isfile(&eboot) && isfile(&psarc)) || getsize(&psarc).at(&psarc)? != psarc_size {
        return Ok(Some("eu_disc_files"));
    }
    let good = head(&eboot, 4).at(&eboot)? == b"SCE\0" && head(&psarc, 4).at(&psarc)? == b"PSAR";
    Ok((!good).then_some("eu_disc_raw"))
}
/// The EU disc copy at game (its PS3_GAME): the pinned RPCS3 decrypts a copy of its EBOOT.BIN into work/prep (kept
/// from an earlier run when its SHA-256 is right); its data_ps3.psarc is read where it is. Same result as prepare.
fn prepare_eu_disc(work: &str, game: &str, exe: Option<&[String]>, log: Log, step: Step, pins: &Pins) -> Res<Dict> {
    let (eboot_spec, psarc_spec) = (pins.specs)(imp::EU_DISC_TITLE);
    let mut res = result("problems");
    res.set("game", game);
    if let Some(code) = eu_disc_problem(game, psarc_spec.size)? {
        res.set("problems", vec![problem(code, "")]);
        return Ok(res);
    }
    let prep = join2(work, "prep");
    fs::create_dir_all(&prep).at(&prep)?;
    res.set("status", "failed");
    let eboot = join2(&prep, &eboot_spec.out_name);
    let mut exe = exe.map(<[String]>::to_vec);
    if !(isfile(&eboot) && sha256(&eboot)? == eboot_spec.sha) {
        let run = match exe {
            Some(e) => e,
            None => match fetch(work, log)? {
                Ok(e) => e,
                Err(code) => {
                    res.set("problems", vec![problem(code, "")]);
                    return Ok(res);
                }
            },
        };
        step(0, 1, &eboot_spec.out_name);
        let sources = [(join!(game, "USRDIR", &eboot_spec.in_name), eboot_spec)];
        let how = imp::Decrypt {
            exe: &run,
            sources: &sources,
            prep: &prep,
            hdd0: None,
            title: imp::EU_DISC_TITLE,
            key: None,
        };
        let d = imp::decrypt(&how, log, &mut |_, _, _| {})?;
        if !d.truthy("ok") {
            res.set("problems", d.get("problems").cloned().unwrap_or(json!([])));
            return Ok(res);
        }
        exe = Some(run);
    }
    if let Some(e) = exe {
        res.set("exe", e);
    }
    log(&format!("rpcs3: the European disc in {}; EBOOT.elf in {}", redact(game), redact(&prep)));
    res.set("eboot", eboot);
    res.set("psarc", join!(game, "USRDIR", "data_ps3.psarc"));
    res.set("status", "ok");
    Ok(res)
}
fn result(status: &str) -> Dict {
    let mut d = Dict::new();
    d.set("status", status);
    d.set("problems", json!([]));
    d
}

// ------------------------------------------------------------------------------------------- the official RPCS3
/// PIN[os_key()][1]: the bytes of the RPCS3 download on this system.
pub fn pin_size() -> u64 {
    PIN.1
}
/// The pinned RPCS3 already fetched into work, as an argv list, or None.
pub fn installed_exe(work: &str) -> Option<Vec<String>> {
    Source::pinned().have(work)
}

/// The folders 7-Zip's installer records (Path, Path64) in HKLM and HKCU, in both registry views: 7-Zip may be
/// installed on any drive (#202: D:\Program Files (x86)\7-Zip). None of them off Windows.
fn registry_7zip_dirs() -> Vec<String> {
    #[allow(unused_mut)]
    let mut dirs = vec![];
    #[cfg(windows)]
    {
        use crate::win::{HKCU, HKLM, reg_text};
        for hive in [HKLM, HKCU] {
            for view in [0x100, 0x200] {
                // KEY_WOW64_64KEY, KEY_WOW64_32KEY
                dirs.extend(["Path64", "Path"].iter().filter_map(|n| reg_text(hive, "SOFTWARE\\7-Zip", n, view)));
            }
        }
        dirs.retain(|d: &String| !d.is_empty());
    }
    dirs
}
/// Every installed 7-Zip's 7z.exe, without repeats: the one on PATH, the folders 7-Zip's installer recorded in the
/// registry, then 7-Zip in the Program Files folders. Only files that are there.
pub fn seven_zip_exes() -> Vec<String> {
    seven_zips(&Env::os(), &registry_7zip_dirs(), crate::proc::which("7z"))
}
fn seven_zips(env: &Env, registry: &[String], which: Option<String>) -> Vec<String> {
    let mut found: Vec<String> = which.into_iter().collect();
    found.extend(registry.iter().map(|d| join2(d, "7z.exe")));
    for v in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(d) = env.get(v).filter(|d| !d.is_empty()) {
            found.push(join!(d, "7-Zip", "7z.exe"));
        }
    }
    let (mut out, mut seen) = (vec![], vec![]);
    for p in found {
        let key = normcase(&abspath(&p));
        if isfile(&p) && !seen.contains(&key) {
            seen.push(key);
            out.push(p);
        }
    }
    out
}
/// The commands tried in turn on RPCS3's .7z: Windows' own tar.exe (Windows 11 opens it; Windows 10's does not), then
/// each installed 7-Zip.
pub fn unpack_tools(archive: &str, dest: &str) -> Vec<Vec<String>> {
    unpackers(archive, dest, &Env::os(), &seven_zip_exes())
}
fn unpackers(archive: &str, dest: &str, env: &Env, sevens: &[String]) -> Vec<Vec<String>> {
    let tar = join!(env.get("SystemRoot").unwrap_or("C:\\Windows"), "System32", "tar.exe");
    let mut tools = vec![[&tar, "-xf", archive, "-C", dest].map(String::from).to_vec()];
    tools.extend(sevens.iter().map(|exe| seven_argv(exe, archive, dest)));
    tools
}
fn seven_argv(exe: &str, archive: &str, dest: &str) -> Vec<String> {
    [exe, "x", "-y", &format!("-o{dest}"), archive].map(String::from).to_vec()
}
fn last_line(data: &[u8]) -> String {
    let t = String::from_utf8_lossy(data);
    let l = splitlines(&t).into_iter().map(str::trim).rfind(|x| !x.is_empty()).unwrap_or("");
    l.chars().take(200).collect()
}
/// RPCS3's Windows build is a solid .7z (LZMA2, BCJ2): each command of tools is tried until one ends well and rpcs3.exe
/// is there (with a full disk it can be, without its DLLs). Each try is logged (the program, its exit code and its last
/// error line, paths redacted).
fn unpack_7z(dest: &str, tools: &[Vec<String>], log: Log) -> Res<bool> {
    for argv in tools {
        interrupted()?;
        if !isfile(&argv[0]) {
            log(&format!("rpcs3: unpack: {} is not there", basename(&argv[0])));
            continue;
        }
        fresh_dir(dest)?;
        let who = redact(&argv[0]);
        let run = Cmd::new(argv).stdin(In::Null).stdout(Out::Null).stderr(Out::Pipe).no_window();
        let (rc, err) = match run.capture(Some(Duration::from_secs(900))) {
            Ok((rc, _, err)) => (rc, err),
            Err(e) => {
                let name = if e.kind() == std::io::ErrorKind::TimedOut { "TimeoutExpired" } else { error_name(&e) };
                log(&format!("rpcs3: unpack with {who} did not run: {name}"));
                continue;
            }
        };
        if rc == 0 && isfile(&join2(dest, "rpcs3.exe")) {
            log(&format!("rpcs3: unpacked with {who}"));
            return Ok(true);
        }
        let err = redact(&last_line(&err));
        let err = if err.is_empty() { err } else { format!(": {err}") };
        log(&format!("rpcs3: unpack with {who} failed (exit {}){err}", code_text(rc)));
    }
    Ok(false)
}
/// An empty folder at d. Err when what was there could not be removed: nothing old is ever taken for a new result.
fn fresh_dir(d: &str) -> Res<()> {
    rmtree(d);
    let up = dirname(d);
    fs::create_dir_all(&up).at(&up)?;
    fs::create_dir(d).at(d)
}

type Download<'a> = &'a mut dyn FnMut(&str, &str) -> Res<()>;
/// unpack(archive, dest, tools or None for this PC's own, log)
type Unpack<'a> = &'a mut dyn FnMut(&str, &str, Option<&[Vec<String>]>, Log) -> Res<bool>;
/// Which RPCS3 is fetched and for which system; the unit tests give small stand-ins.
struct Source<'a> {
    windows: bool,
    version: &'a str,
    pin: (&'a str, u64, &'a str),
    seven: (&'a str, &'a str, u64, &'a str),
}
impl Source<'_> {
    fn pinned() -> Source<'static> {
        Source { windows: WINDOWS, version: VERSION, pin: PIN, seven: SEVENZR }
    }
    fn dir(&self, work: &str) -> String {
        join!(work, "toolchain-cache", "rpcs3", self.version)
    }
    fn have(&self, work: &str) -> Option<Vec<String>> {
        let name = if self.windows { "rpcs3.exe" } else { self.pin.0.rsplit('/').next().unwrap_or("") };
        let exe = join2(&self.dir(work), name);
        (isfile(&exe) && !exists(&self.unpacking(work))).then(|| vec![exe])
    }
    /// There while the .7z is unpacked: what an earlier run left half-way is not taken for a whole RPCS3 (rpcs3.exe can
    /// be there before its DLLs).
    fn unpacking(&self, work: &str) -> String {
        self.dir(work) + ".unpacking"
    }
    /// The pinned 7zr.exe in work/toolchain-cache/7zr/<version>/, downloaded when it is not there yet and checked by
    /// size and SHA-256 (a wrong one is deleted).
    fn fetch_7zr(&self, work: &str, log: Log, download: Download) -> Res<Result<String, &'static str>> {
        let (ver, url, size, want) = self.seven;
        let d = join!(work, "toolchain-cache", "7zr", ver);
        let exe = join2(&d, "7zr.exe");
        let good = |p: &str| Ok::<_, Error>(getsize(p).at(p)? == size && sha256(p)? == want);
        if isfile(&exe) && good(&exe)? {
            return Ok(Ok(exe));
        }
        fs::create_dir_all(&d).at(&d)?;
        log(&format!("rpcs3: downloading 7-Zip's 7zr.exe {ver} ({:.1} MB) from {url}", size as f64 / 1e6));
        if let Err(e) = download(url, &exe) {
            stopped(&e)?;
            log(&format!("rpcs3: 7zr.exe download failed: {}: {e}", e.name));
            return Ok(Err("download_7zr"));
        }
        if !good(&exe)? {
            fs::remove_file(&exe).at(&exe)?;
            return Ok(Err("bad_7zr"));
        }
        Ok(Ok(exe))
    }
    fn fetch(
        &self,
        work: &str,
        log: Log,
        download: Download,
        unpack: Unpack,
    ) -> Res<Result<Vec<String>, &'static str>> {
        if let Some(have) = self.have(work) {
            return Ok(Ok(have));
        }
        let (url, size, want) = self.pin;
        let name = url.rsplit('/').next().unwrap_or("");
        let d = self.dir(work);
        let up = dirname(&d);
        fs::create_dir_all(&up).at(&up)?;
        let dl = join2(&up, name);
        log(&format!(
            "rpcs3: downloading the official RPCS3 {} ({:.0} MB) from {url}",
            self.version,
            size as f64 / 1e6
        ));
        if let Err(e) = download(url, &dl) {
            stopped(&e)?;
            log(&format!("rpcs3: download failed: {}: {e}", e.name));
            return Ok(Err("download"));
        }
        if getsize(&dl).at(&dl)? != size || sha256(&dl)? != want {
            fs::remove_file(&dl).at(&dl)?;
            return Ok(Err("bad_download"));
        }
        if self.windows {
            let half = self.unpacking(work);
            fs::write(&half, "").at(&half)?;
            let mut ok = unpack(&dl, &d, None, log)?;
            if !ok {
                // Neither Windows' tar nor an installed 7-Zip: 7-Zip's own pinned 7zr.exe (#202)
                match self.fetch_7zr(work, log, download)? {
                    Ok(seven) => ok = unpack(&dl, &d, Some(&[seven_argv(&seven, &dl, &d)]), log)?,
                    Err(code) => log(&format!("rpcs3: {}", help(code))),
                }
            }
            fs::remove_file(&dl).at(&dl)?;
            if !ok {
                rmtree(&d);
            }
            fs::remove_file(&half).at(&half)?;
            if !ok {
                return Ok(Err("unpack"));
            }
        } else {
            fs::create_dir_all(&d).at(&d)?;
            let exe = join2(&d, name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(&dl).at(&dl)?.permissions().mode();
                fs::set_permissions(&dl, fs::Permissions::from_mode(mode | 0o111)).at(&dl)?;
            }
            replace(&dl, &exe).at(&exe)?;
        }
        log(&format!("rpcs3: RPCS3 {} ready, SHA-256 checked", self.version));
        Ok(self.have(work).ok_or("unpack"))
    }
}
/// Ctrl+C during a download is not "the download failed".
fn stopped(e: &Error) -> Res<()> {
    if e.name == "KeyboardInterrupt" { Err(e.clone()) } else { interrupted() }
}
/// The pinned official RPCS3 in work/toolchain-cache/rpcs3/<version>/, downloaded when it is not there yet: its argv,
/// or the problem's code.
pub fn fetch(work: &str, log: Log) -> Res<Result<Vec<String>, &'static str>> {
    Source::pinned().fetch(
        work,
        log,
        &mut |url, dest| crate::fetch_toolchain::download(url, dest).map(|_| ()),
        &mut |archive, dest, tools, log| match tools {
            Some(t) => unpack_7z(dest, t, log),
            None => unpack_7z(dest, &unpack_tools(archive, dest), log),
        },
    )
}

// ------------------------------------------------------------------------------------------------- the install
/// rpcs3_import's environment (settings in cfg, Windows-only PATH), and on Linux an AppImage that runs without FUSE.
pub fn install_env(cfg: &str) -> Env {
    let mut e = imp::rpcs3_env(cfg);
    if !WINDOWS {
        e.set("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    e
}
/// Where RPCS3 installs the game under its redirected settings: cfg/dev_hdd0 on Windows (RPCS3_CONFIG_DIR),
/// cfg/config/rpcs3/dev_hdd0 on Linux (XDG_CONFIG_HOME).
pub fn game_dir(cfg: &str) -> String {
    let hdd0 = if WINDOWS { join2(cfg, "dev_hdd0") } else { join!(cfg, "config", "rpcs3", "dev_hdd0") };
    join!(hdd0, "game", imp::TITLE)
}
/// tree_stats(root): (files, bytes)
pub fn tree_stats(root: &str) -> (u64, u64) {
    let (mut count, mut total) = (0, 0u64);
    for (base, _, files) in walk(root) {
        for n in files {
            if let Ok(s) = getsize(&join2(&base, &n)) {
                total = total.saturating_add(s);
                count += 1;
            }
        }
    }
    (count, total)
}
/// The problems of an installed game folder against the tested files (empty when it is the disc's game).
fn check_installed(game: &str, pins: &Pins) -> Res<Vec<String>> {
    let mut out = vec![];
    let (count, total) = tree_stats(game);
    if (count, total) != (pins.files, pins.bytes) {
        out.push(format!("{count} files, {total} bytes (want {}, {})", pins.files, pins.bytes));
    }
    for (rel, size, want) in pins.installed {
        let p = join_rel(game, rel);
        if !isfile(&p) {
            out.push(format!("{rel} missing"));
        } else if getsize(&p).at(&p)? != *size || sha256(&p)? != *want {
            out.push(format!("{rel} differs"));
        }
    }
    Ok(out)
}
/// The result lines of RPCS3's log and captured output; a line naming the licence is never returned.
pub fn known_lines(cfg: &str, out_file: &str) -> Vec<String> {
    let mut paths = if isfile(out_file) { vec![out_file.to_string()] } else { vec![] };
    for (base, _, files) in walk(cfg) {
        paths.extend(files.iter().filter(|n| n.to_lowercase() == "rpcs3.log").map(|n| join2(&base, n)));
    }
    let mut got = vec![];
    for p in paths {
        let Ok(f) = File::open(&p) else { continue };
        let (mut f, mut raw) = (BufReader::new(f), vec![]);
        while matches!({ raw.clear(); f.read_until(b'\n', &mut raw) }, Ok(n) if n > 0) {
            for l in String::from_utf8_lossy(&raw).split('\r') {
                let low = l.to_lowercase();
                if RESULTS.iter().any(|r| low.contains(r)) && !low.contains("klic") {
                    got.push(l.trim().chars().take(200).collect());
                }
            }
        }
    }
    got
}
const RESULTS: [&str; 6] = [
    "successfully installed",
    "cannot install",
    "failed to install",
    "partially installed",
    "size mismatch",
    "aborted installation",
];
/// Deletes RPCS3's logs (plain and .gz) under cfg: they name the package's licence.
pub fn scrub_logs(cfg: &str) {
    for (base, _, files) in walk(cfg) {
        for n in files {
            let low = n.to_lowercase();
            if low.starts_with("rpcs3.log") || low.starts_with("rpcs3-install") {
                let _ = fs::remove_file(join2(&base, &n));
            }
        }
    }
}
/// `rpcs3 --headless --installpkg TARGET` with its settings in cfg, a folder made anew: until it ends by itself, or
/// `grace` seconds after `done()` or one of the known lines says that the install is over, or at the time limit (the
/// answer is then true). Its logs are deleted; after an error cfg goes too (it may hold a copy of the licence).
pub fn run_install(
    exe: &[String],
    target: &str,
    cfg: &str,
    done: &mut dyn FnMut() -> bool,
    log: Log,
    (timeout, grace): (f64, f64),
) -> Res<bool> {
    fresh_dir(cfg)?;
    let r = install_run(exe, target, cfg, done, log, timeout, grace);
    scrub_logs(cfg);
    if r.is_err() {
        rmtree(cfg);
    }
    r
}
fn install_run(
    exe: &[String],
    target: &str,
    cfg: &str,
    done: &mut dyn FnMut() -> bool,
    log: Log,
    timeout: f64,
    grace: f64,
) -> Res<bool> {
    let out_file = join2(cfg, "rpcs3-install.txt");
    let mut argv = exe.to_vec();
    argv.extend(["--headless", "--installpkg", target].map(String::from)); // exactly these words: RPCS3 matches them
    let shown: Vec<String> = argv.iter().map(|a| if isabs(a) { redact(a) } else { a.clone() }).collect();
    log(&format!("rpcs3: {}", shown.join(" ")));
    let out = File::create(&out_file).at(&out_file)?;
    let (t0, mut done_at, mut timed_out) = (Instant::now(), None, false);
    let mut p = Cmd::new(&argv)
        .cwd(cfg)
        .env(&install_env(cfg))
        .stdin(In::Null)
        .stdout(Out::File(out))
        .merge()
        .session()
        .no_window()
        .spawn()
        .at(argv.first().map_or("", |a| a))?;
    while p.poll()?.is_none() {
        if let Err(e) = interrupted() {
            imp::stop(&mut p);
            let _ = p.wait();
            return Err(e);
        }
        let now = t0.elapsed().as_secs_f64();
        if done_at.is_none() && (done() || !known_lines(cfg, &out_file).is_empty()) {
            done_at = Some(now);
        }
        if done_at.is_some_and(|d| now - d > grace) || now > timeout {
            timed_out = done_at.is_none();
            imp::stop(&mut p);
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let rc = p.wait()?;
    let said: String = known_lines(cfg, &out_file).iter().take(4).map(|s| format!("\nrpcs3: {s}")).collect();
    let late = if timed_out { " (stopped at the time limit)" } else { "" };
    log(&format!("rpcs3: exit {} after {:.0} s{late}{said}", code_text(rc), t0.elapsed().as_secs_f64()));
    Ok(timed_out)
}
/// The installed game folder under RPCS3's settings moved to `last`, and those settings removed.
pub fn keep_install(game: &str, last: &str, cfg: &str) -> Res<()> {
    rmtree(last);
    let up = dirname(last);
    fs::create_dir_all(&up).at(&up)?;
    replace(game, last).at(game)?;
    rmtree(cfg);
    Ok(())
}
/// rpcs3 --headless --installpkg PKG with its settings in prep/disc-rpcs3, then the game folder moved to
/// prep/disc/NPUA80856 and RPCS3's settings and logs removed: the game folder, or the problems.
fn install(exe: &[String], pkg: &str, prep: &str, log: Log, pins: &Pins) -> Res<Result<String, Vec<Value>>> {
    let (cfg, last) = (join2(prep, "disc-rpcs3"), join!(prep, "disc", imp::TITLE));
    let game = game_dir(&cfg);
    let mut done = || tree_stats(&game) == (pins.files, pins.bytes);
    let timed_out = run_install(exe, pkg, &cfg, &mut done, log, (pins.timeout, pins.grace))?;
    let bad = check_installed(&game, pins)?;
    if !bad.is_empty() {
        rmtree(&cfg);
        let code = if timed_out { "install_timeout" } else { "install_failed" };
        return Ok(Err(vec![problem(code, &bad.join("; "))]));
    }
    keep_install(&game, &last, &cfg)?;
    log(&format!("rpcs3: the game is installed in {} (8 files, SHA-256 checked)", redact(&last)));
    Ok(Ok(last))
}

// --------------------------------------------------------------------------------------------------- together
/// find_pkg, check_pkg, fetch, install, then rpcs3_import::decrypt of the installed EBOOT.BIN into work/prep:
/// {"status": ok|problems|failed, "pkg", "game", "edat", "eboot", "psarc", "exe", "problems"}. An install already made
/// (prep/disc/NPUA80856 checked) and a copy already decrypted (checked by SHA-256) are kept.
pub fn prepare(work: &str, disc: &str, exe: Option<&[String]>, log: Log, step: Step) -> Res<Dict> {
    prepare_with(work, disc, exe, log, step, &PINS)
}
pub fn prepare_with(work: &str, disc: &str, exe: Option<&[String]>, log: Log, step: Step, pins: &Pins) -> Res<Dict> {
    if let Some(game) = isdir(disc).then(|| find_eu_disc(disc)).flatten() {
        return prepare_eu_disc(work, &game, exe, log, step, pins);
    }
    let mut res = result("problems");
    let refuse = |mut res: Dict, probs: Vec<Value>| {
        res.set("problems", probs);
        Ok(res)
    };
    let pkg = match find_pkg(disc) {
        Ok(p) => p,
        Err(code) => return refuse(res, vec![problem(code, "")]),
    };
    res.set("pkg", pkg.as_str());
    let prep = join2(work, "prep");
    let mut game = join!(&prep, "disc", imp::TITLE);
    let ready = isdir(&game) && check_installed(&game, pins)?.is_empty(); // installed by an earlier run
    if !ready {
        log("rpcs3: checking the package (its SHA-256, about half a minute)");
        let mut code = check_pkg(&pkg, pins)?;
        if code.is_none() {
            fs::create_dir_all(work).at(work)?;
            if disk_free(work).at(work)? < pins.need_free {
                code = Some("no_space");
            }
        }
        if let Some(code) = code {
            return refuse(res, vec![problem(code, "")]); // before anything is written: no work/prep is left behind
        }
    }
    fs::create_dir_all(&prep).at(&prep)?;
    res.set("status", "failed");
    let exe = match exe {
        Some(e) => e.to_vec(),
        None => match fetch(work, log)? {
            Ok(e) => e,
            Err(code) => return refuse(res, vec![problem(code, "")]),
        },
    };
    res.set("exe", exe.clone());
    if !ready {
        step(0, 2, "the game from the disc");
        match install(&exe, &pkg, &prep, log, pins)? {
            Ok(g) => game = g,
            Err(probs) => return refuse(res, probs),
        }
    }
    res.set("game", game.as_str());
    res.set("edat", join!(&game, "USRDIR", "data_ps3.psarc.edat"));
    let (spec, _) = (pins.specs)(imp::TITLE);
    let (eboot, psarc) = (join2(&prep, &spec.out_name), join2(&prep, imp::PSARC_NAME));
    // The package's .edat (licence type 3) needs the key the game passes when it starts: made in the data step
    let pending = !isfile(&psarc);
    if !(isfile(&eboot) && sha256(&eboot)? == spec.sha) {
        let sources = [(join!(&game, "USRDIR", &spec.in_name), spec)];
        let how = imp::Decrypt { exe: &exe, sources: &sources, prep: &prep, hdd0: None, title: imp::TITLE, key: None };
        // the step lines name each file RPCS3 decrypts, after the install
        let d = imp::decrypt(&how, log, &mut |i, n, name| step(1 + i, 1 + n, name));
        // RPCS3's own lines name the package's licence: not kept (rpcs3_import keeps them for its route)
        let _ = fs::remove_file(join2(&prep, "rpcs3-decrypt.log"));
        let d = d?;
        if !d.truthy("ok") {
            res.set("problems", d.get("problems").cloned().unwrap_or(json!([])));
            return Ok(res);
        }
    }
    res.set("eboot", eboot);
    res.set("psarc", psarc);
    res.set("status", "ok");
    if pending {
        res.set("pending", "key");
        log("rpcs3: the game's data archive needs the key the game passes when it starts: it is made after the build");
    }
    Ok(res)
}
/// The key=value lines of a result.
pub fn lines(res: &Dict) -> Vec<String> {
    let mut out = vec![format!("status={}", res.text("status"))];
    for k in ["pkg", "game", "edat", "eboot", "psarc", "pending"] {
        if res.truthy(k) {
            out.push(format!("{k}={}", res.text(k)));
        }
    }
    let list = |k: &str| res.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let exe: Vec<String> = list("exe").iter().map(py_str).collect();
    if !exe.is_empty() {
        out.push(format!("exe={}", exe.join(" ")));
    }
    let text = |p: &Value, k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    out.extend(list("problems").iter().map(|p| format!("problem={}|{}", text(p, "code"), text(p, "text"))));
    out
}
/// What a tool's own command line says when a step stops with an error (Python's traceback ended with this line).
pub fn failed(e: &Error) -> i32 {
    errln!("{}: {e}", e.name);
    if e.name == "KeyboardInterrupt" { 130 } else { 1 }
}

pub fn main(argv: &[String]) -> i32 {
    let spec = args::Spec::new("vekta rpcs3-disc", "The game straight from the disc, with no RPCS3 installed.")
        .flag("--find", "only find the package (no hash, no download)")
        .flag("--prepare", "fetch RPCS3, install the package, decrypt the EBOOT")
        .exclusive(2, true)
        .opt("--disc", "the disc's folder, or its package (DATA000.PKG)")
        .required()
        .opt("--work", "the port's work folder (with --prepare)")
        .opt("--rpcs3-exe", "an official RPCS3 to use instead of the pinned download (tests)")
        .opt("--out", "write the result lines here (UTF-8 with a BOM) instead of stdout");
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let given = |k: &str| a.get(k).filter(|v| !v.is_empty());
    let disc = a.get("--disc").unwrap_or("");
    let res = if a.has("--find") {
        let mut res = result("ok");
        match isdir(disc).then(|| find_eu_disc(disc)).flatten() {
            Some(game) => res.set("game", game),
            None => match find_pkg(disc) {
                Ok(pkg) => res.set("pkg", pkg),
                Err(code) => {
                    res.set("status", "problems");
                    res.set("problems", vec![problem(code, "")]);
                }
            },
        }
        Ok(res)
    } else {
        let Some(work) = given("--work") else { return spec.error("--prepare needs --work") };
        stop::catch(true);
        let exe = given("--rpcs3-exe").map(|e| vec![e.to_string()]);
        prepare(&abspath(work), disc, exe.as_deref(), &mut |l| errln!("{l}"), &mut |_, _, _| {})
    };
    let res = match res {
        Ok(r) => r,
        Err(e) => return failed(&e),
    };
    let text = lines(&res).join("\n") + "\n";
    match given("--out") {
        Some(p) => {
            if let Err(e) = write_out(p, &text).at(p) {
                return failed(&e);
            }
        }
        None => write_std(false, &text, false),
    }
    i32::from(res.text("status") != "ok")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder of its own for one test, removed at its end.
    pub struct Tmp(pub String);
    impl Tmp {
        pub fn new() -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = format!("vekta-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
            let d = join2(&realpath(&std::env::temp_dir().to_string_lossy()), &n);
            fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
        pub fn p(&self, rel: &str) -> String {
            join_rel(&self.0, rel)
        }
        pub fn write(&self, rel: &str, data: impl AsRef<[u8]>) -> String {
            let p = self.p(rel);
            fs::create_dir_all(dirname(&p)).unwrap();
            fs::write(&p, data).unwrap();
            p
        }
        /// A file of this size that takes no room.
        pub fn sparse(&self, rel: &str, magic: &[u8], size: u64) -> String {
            let p = self.write(rel, magic);
            File::options().write(true).open(&p).unwrap().set_len(size).unwrap();
            p
        }
        pub fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.p(rel)).unwrap_or_default()
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    pub fn pkg(cid: &str, body: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x80];
        b[..4].copy_from_slice(PKG_MAGIC);
        b[0x30..0x30 + cid.len()].copy_from_slice(cid.as_bytes());
        b.extend(body.bytes());
        b
    }
    pub fn sfo(fields: &[(&str, &str)]) -> Vec<u8> {
        let (mut index, mut keys, mut data) = (vec![], vec![], vec![]);
        for (k, v) in fields {
            let n = v.len() as u32 + 1;
            index.extend((keys.len() as u16).to_le_bytes());
            index.extend(0x0204u16.to_le_bytes());
            [n, n, data.len() as u32].iter().for_each(|x| index.extend(x.to_le_bytes()));
            keys.extend(k.bytes().chain([0]));
            data.extend(v.bytes().chain([0]));
        }
        let at = 20 + index.len() as u32;
        let mut b = b"\0PSF".to_vec();
        [0x101, at, at + keys.len() as u32, fields.len() as u32].iter().for_each(|x: &u32| b.extend(x.to_le_bytes()));
        [b, index, keys, data].concat()
    }
    /// The disc's small stand-in: what its package installs, and the pins swapped for it.
    pub const FILES: [(&str, &[u8]); 3] = [
        ("PARAM.SFO", b"sfo"),
        ("USRDIR/EBOOT.BIN", b"SCE\0 eboot"),
        ("USRDIR/data_ps3.psarc.edat", b"NPD\0\0\0\0\x01\0\0\0\x03"),
    ];
    const PKG_BODY: &str = "package body";
    pub fn pins() -> Pins<'static> {
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let own = pkg(CONTENT_ID, PKG_BODY);
        let files: Vec<_> = FILES.iter().map(|(n, b)| (*n, b.len() as u64, leak(sha256_hex(b)))).collect();
        Pins {
            disc_pkg: (own.len() as u64, leak(sha256_hex(&own))),
            files: 3,
            bytes: FILES.iter().map(|f| f.1.len() as u64).sum(),
            installed: Box::leak(files.into_boxed_slice()),
            need_free: 0,
            timeout: 30.0,
            grace: 0.5,
            specs: |title| {
                let spec = |i: &str, o: &str, b: &[u8]| FileSpec {
                    in_name: i.into(),
                    out_name: o.into(),
                    size: b.len() as u64,
                    sha: sha256_hex(b),
                };
                let mut archive = spec("data_ps3.psarc.edat", "data_ps3.psarc.edat.unedat", b"plain edat");
                if title == imp::EU_DISC_TITLE {
                    archive.size = edition::EU.psarc.0;
                }
                (spec("EBOOT.BIN", "EBOOT.elf", b"plain EBOOT"), archive)
            },
        }
    }
    fn code(r: &Dict) -> String {
        lines(r)
            .iter()
            .find_map(|l| l.strip_prefix("problem=")?.split('|').next().map(String::from))
            .unwrap_or_default()
    }

    #[test]
    fn the_package_and_the_disc() {
        let t = Tmp::new();
        t.write("disc/PS3_GAME/other.pkg", pkg("UP9000-BCUS98116_00-OTHERGAME0000001", ""));
        t.write("disc/A/z.pkg", pkg(CONTENT_ID, ""));
        let own = t.write("disc/PS3_EXTRA/D0F4/DATA000.PKG", pkg(CONTENT_ID, PKG_BODY));
        assert_eq!(find_pkg(&t.p("disc")), Ok(own.clone()));
        assert_eq!(find_pkg(&own), Ok(own.clone()));
        assert_eq!(find_pkg(&t.p("disc/PS3_GAME/other.pkg")), Err("not_pkg"));
        assert_eq!(find_pkg(&t.p("disc/PS3_GAME")), Err("no_pkg"));
        assert_eq!(find_pkg(&t.p("nothing")), Err("no_pkg"));
        assert_eq!(find_pkg(&t.write("x.ISO", "iso")), Err("iso"));
        let eu = t.write("eu/PS3_EXTRA/DATA000.PKG", pkg(EU_CONTENT_ID, ""));
        assert_eq!((find_pkg(&t.p("eu")), find_pkg(&eu)), (Err("eu_pkg"), Err("eu_pkg")));
        assert_eq!(pkg_content_id(&t.write("cut.pkg", &pkg(CONTENT_ID, "")[..0x7f])), None);
        assert_eq!(
            pkg_content_id(&t.write("odd.pkg", [&PKG_MAGIC[..], &[0xff; 0x80]].concat())).unwrap().len(),
            36 * 3
        );
        // the disc's package, not the Store's or a damaged one
        let pins = pins();
        assert_eq!(check_pkg(&own, &pins), Ok(None));
        assert_eq!(check_pkg(&t.write("psn.pkg", pkg(CONTENT_ID, "package BODY")), &pins), Ok(Some("psn_pkg")));
        assert_eq!(check_pkg(&t.write("cut.pkg", pkg(CONTENT_ID, "pack")), &pins), Ok(Some("bad_pkg")));
        // the European disc, from its folder, PS3_GAME or USRDIR
        let game = t.p("eud/PS3_GAME");
        t.write("eud/PS3_GAME/PARAM.SFO", sfo(&[("TITLE_ID", "BCES01743")]));
        assert_eq!(eu_disc_problem(&game, 5), Ok(Some("eu_disc_files")));
        t.write("eud/PS3_GAME/USRDIR/EBOOT.BIN", "SCE\0 disc");
        t.write("eud/PS3_GAME/USRDIR/data_ps3.psarc", "PSAR.");
        for p in ["eud", "eud/PS3_GAME", "eud/PS3_GAME/USRDIR"] {
            assert_eq!(find_eu_disc(&t.p(p)), Some(game.clone()), "{p}");
        }
        assert_eq!(find_eu_disc(&t.p("disc")), None);
        assert_eq!((eu_disc_problem(&game, 5), eu_disc_problem(&game, 6)), (Ok(None), Ok(Some("eu_disc_files"))));
        t.write("eud/PS3_GAME/USRDIR/EBOOT.BIN", "\u{93} raw");
        assert_eq!(eu_disc_problem(&game, 5), Ok(Some("eu_disc_raw")));
    }
    #[test]
    fn the_logs_that_name_a_licence() {
        let t = Tmp::new();
        let out = t.write("rpcs3-install.txt", "noise\r\n  Failed to install the package \nklic: 1, size mismatch\n");
        t.write("cache/rpcs3/RPCS3.log", "x\nSUCCESSFULLY INSTALLED it\nKLIC Successfully installed\n");
        t.write("cache/rpcs3/RPCS3.log.gz", "z");
        t.write("config/games.yml", "Aborted installation");
        assert_eq!(known_lines(&t.0, &out), ["Failed to install the package", "SUCCESSFULLY INSTALLED it"]);
        scrub_logs(&t.0);
        assert_eq!(tree_stats(&t.0).0, 1);
    }

    // ---- the pinned download, with small stand-ins
    struct Made {
        got: Vec<String>,
        said: Vec<String>,
        result: Result<Vec<String>, &'static str>,
    }
    const TOOL: &[u8] = b"MZ 7zr stand-in";
    /// fetch in work: `body` is what the RPCS3 download gives, `tool` 7zr.exe's (None: no network); only 7zr.exe unpacks.
    fn fetched(t: &Tmp, windows: bool, body: Option<&[u8]>, tool: Option<&[u8]>) -> Made {
        let (want, seven) = (sha256_hex(b"archive"), sha256_hex(TOOL));
        let pin = (if windows { "https://x/rpcs3.7z" } else { "https://x/rpcs3.AppImage" }, 7, want.as_str());
        let s = Source { windows, version: "test", pin, seven: ("1", "https://x/7zr.exe", TOOL.len() as u64, &seven) };
        let (mut got, mut said) = (vec![], vec![]);
        let result = s.fetch(
            &t.p("work"),
            &mut |l| said.push(l.to_string()),
            &mut |url, dest| {
                got.push(url.to_string());
                let b = if url.ends_with("7zr.exe") { tool } else { body };
                fs::write(dest, b.ok_or_else(|| Error::new("URLError", "no network"))?).at(dest)
            },
            &mut |archive, dest, tools, _| {
                let Some([argv]) = tools else { return Ok(false) };
                assert_eq!(argv[1..], ["x", "-y", &format!("-o{dest}"), archive]);
                fs::create_dir_all(dest).unwrap();
                fs::write(join2(dest, "rpcs3.exe"), "MZ").at(dest)?;
                Ok(true)
            },
        );
        Made { got, said, result: result.unwrap() }
    }
    #[test]
    fn the_download_on_linux() {
        let t = Tmp::new();
        assert_eq!(fetched(&t, false, None, None).result, Err("download"));
        assert_eq!(fetched(&t, false, Some(b"tamperd"), None).result, Err("bad_download"));
        assert_eq!(tree_stats(&t.0).0, 0, "a wrong download is deleted");
        let exe = fetched(&t, false, Some(b"archive"), None).result.unwrap();
        assert_eq!(exe, [t.p("work/toolchain-cache/rpcs3/test/rpcs3.AppImage")]);
        assert!(crate::proc::executable(&exe[0]));
        assert_eq!(fetched(&t, false, None, None).got.len(), 0, "a second run does not download again");
    }
    #[test]
    fn the_download_on_windows() {
        let t = Tmp::new();
        let m = fetched(&t, true, Some(b"archive"), None);
        assert_eq!((m.result, m.got.len()), (Err("unpack"), 2));
        assert!(m.said.iter().any(|l| l == "rpcs3: 7zr.exe download failed: URLError: no network"), "{:?}", m.said);
        assert_eq!(fetched(&t, true, Some(b"archive"), Some(b"tampered")).result, Err("unpack"));
        assert_eq!(tree_stats(&t.0).0, 0, "a wrong 7zr.exe is deleted and not run");
        let exe = [t.p("work/toolchain-cache/rpcs3/test/rpcs3.exe")].to_vec();
        assert_eq!(fetched(&t, true, Some(b"archive"), Some(TOOL)).result, Ok(exe));
        assert!(!exists(&t.p("work/toolchain-cache/rpcs3/rpcs3.7z")));
        rmtree(&t.p("work/toolchain-cache/rpcs3"));
        assert_eq!(fetched(&t, true, Some(b"archive"), None).got.len(), 1, "a good 7zr.exe is kept");
        // ended while it was unpacked (the setup's stop button, a power cut): rpcs3.exe is there, its DLLs are not
        t.write("work/toolchain-cache/rpcs3/test.unpacking", "");
        assert_eq!(fetched(&t, true, Some(b"archive"), None).got, ["https://x/rpcs3.7z"]);
        assert_eq!(fetched(&t, true, Some(b"archive"), None).got.len(), 0, "whole again");
    }
    #[test]
    fn seven_zip() {
        let t = Tmp::new();
        let d = t.write("D/Program Files (x86)/7-Zip/7z.exe", "MZ");
        let c = t.write("C/Program Files/7-Zip/7z.exe", "MZ");
        let mut env = Env::default();
        env.set("ProgramFiles", t.p("C/Program Files"));
        env.set("ProgramW6432", t.p("C/Program Files"));
        env.set("ProgramFiles(x86)", t.p("nothing"));
        env.set("SystemRoot", t.p("C/Windows"));
        let exes = seven_zips(&env, &[dirname(&d), t.p("gone")], None);
        assert_eq!(exes, [d.clone(), c], "where the installer recorded it, then Program Files, once each");
        let tools = unpackers("a.7z", "out", &env, &exes);
        assert_eq!(tools[0], [&t.p("C/Windows/System32/tar.exe"), "-xf", "a.7z", "-C", "out"]);
        assert_eq!(tools[1], [&d, "x", "-y", "-oout", "a.7z"]);
        assert_eq!(last_line(b"one\r\nERROR: \xff\n \n"), "ERROR: \u{fffd}");
    }

    /// A stand-in RPCS3 (a shell script): --installpkg installs FILES, or what `files` beside it holds, under the
    /// redirected settings, as `mode` says; --decrypt makes the plain file beside its input. `log` keeps each run.
    #[cfg(unix)]
    pub fn stand_in(t: &Tmp, title: &str, mode: &str) -> Vec<String> {
        for (n, b) in FILES {
            if !exists(&t.p(&format!("fake/files/{n}"))) {
                t.write(&format!("fake/files/{n}"), b);
            }
        }
        t.write("fake/title", title);
        t.write("fake/mode", mode);
        let sh = r#"
d=$(dirname "$0"); mode=$(cat "$d/mode"); h="$XDG_CONFIG_HOME/rpcs3/dev_hdd0"
echo "$*" >> "$d/log"
case "$1" in
--headless)
  [ "$mode" = hang ] && exec sleep 60
  [ "$mode" = nothing ] && exit 1
  g="$h/game/$(cat "$d/title")"
  mkdir -p "$g" "$XDG_CACHE_HOME/rpcs3"
  printf 'klic: a licence line\nSuccessfully installed the package\n' > "$XDG_CACHE_HOME/rpcs3/RPCS3.log"
  cp -r "$d/files/." "$g/"
  [ "$mode" = bad ] && printf SFO > "$g/PARAM.SFO"
  [ "$mode" = linger ] && exec sleep 60
  exit 143;;
--decrypt)
  ls "$h/home/00000001/exdata" >> "$d/log" 2>/dev/null
  case "$2" in *.edat) printf 'plain edat' > "$2.unedat";; *) printf 'plain EBOOT' > "${2%.*}.elf";; esac;;
esac
"#;
        // run by sh, not as a program: another test's fork may still have the script open for writing (ETXTBSY)
        vec!["/bin/sh".into(), t.write("fake/rpcs3.sh", sh)]
    }
    /// These run rpcs3_import and rpcs3_locate: they pass when those modules are in.
    #[cfg(unix)]
    mod after_merge {
        use super::*;
        fn go(t: &Tmp, work: &str, disc: &str, exe: &[String], pins: &Pins) -> Dict {
            prepare_with(&t.p(work), &t.p(disc), Some(exe), &mut |_| {}, &mut |_, _, _| {}, pins).unwrap()
        }
        #[test]
        fn the_disc_installed_and_decrypted() {
            let (t, pins) = (Tmp::new(), pins());
            let own = t.write("disc/PS3_EXTRA/D0F4/DATA000.PKG", pkg(CONTENT_ID, PKG_BODY));
            let exe = stand_in(&t, imp::TITLE, "ok");
            let res = go(&t, "work", "disc", &exe, &pins);
            assert_eq!(res.text("status"), "ok", "{res:?}");
            assert_eq!((res.text("pending"), res.text("pkg")), ("key", own.as_str()));
            assert_eq!(res.text("game"), t.p("work/prep/disc/NPUA80856"));
            assert_eq!(t.read("work/prep/EBOOT.elf"), "plain EBOOT");
            assert_eq!(listdir(&t.p("work/prep")).unwrap(), ["EBOOT.elf", "disc"], "no settings, log or licence left");
            let log = t.read("fake/log");
            assert_eq!(log.lines().next(), Some(format!("--headless --installpkg {own}").as_str()));
            assert!(!log.contains(".edat"), "the package's .edat waits for the data step");
            assert_eq!(go(&t, "work", "disc", &exe, &pins).text("status"), "ok");
            assert_eq!(t.read("fake/log"), log, "a second run reuses the install and the EBOOT");
            let small = Pins { need_free: u64::MAX, ..pins };
            assert_eq!(code(&go(&t, "w2", "disc", &exe, &small)), "no_space");
            assert!(!exists(&t.p("w2/prep")), "refused before anything is written");
        }
        #[test]
        fn installs_that_fail_and_one_that_stays() {
            let (t, pins) = (Tmp::new(), Pins { timeout: 1.0, ..pins() });
            for (mode, want) in [("bad", "install_failed"), ("nothing", "install_failed"), ("hang", "install_timeout")]
            {
                let exe = stand_in(&t, imp::TITLE, mode);
                let e = install(&exe, "x.pkg", &t.p("prep"), &mut |_| {}, &pins).unwrap().unwrap_err();
                assert_eq!(e[0]["code"], want, "{mode}");
                assert!(!exists(&t.p("prep/disc-rpcs3")), "{mode}: nothing left behind");
            }
            let (exe, t0) = (stand_in(&t, imp::TITLE, "linger"), Instant::now());
            let long = Pins { timeout: 30.0, ..pins };
            assert!(install(&exe, "x.pkg", &t.p("prep"), &mut |_| {}, &long).unwrap().is_ok());
            assert!(t0.elapsed() < Duration::from_secs(10), "ended after the grace time, the install kept");
            let gone = ["/no/such/rpcs3".to_string()];
            assert!(install(&gone, "x.pkg", &t.p("prep"), &mut |_| {}, &long).is_err());
            assert!(!exists(&t.p("prep/disc-rpcs3")));
        }
        #[test]
        fn the_european_disc() {
            let (t, pins) = (Tmp::new(), pins());
            t.write("eu/PS3_GAME/PARAM.SFO", sfo(&[("TITLE_ID", "BCES01743")]));
            t.write("eu/PS3_GAME/USRDIR/EBOOT.BIN", "SCE\0 disc");
            let psarc = t.sparse("eu/PS3_GAME/USRDIR/data_ps3.psarc", b"PSAR", edition::EU.psarc.0);
            let exe = stand_in(&t, "", "ok");
            let res = go(&t, "work", "eu", &exe, &pins);
            assert_eq!((res.text("status"), res.text("psarc")), ("ok", psarc.as_str()), "{res:?}");
            assert_eq!(t.read("work/prep/EBOOT.elf"), "plain EBOOT");
            assert!(!t.read("fake/log").contains("--installpkg"));
        }
        #[test]
        fn unpacking() {
            let t = Tmp::new();
            let bad = t.write("bad.sh", "echo 'ERROR: Unsupported Method : a.7z' >&2\nexit 2\n");
            let good = t.write("good.sh", "touch \"$1/rpcs3.exe\"\n");
            let dest = t.p("rpcs3");
            let sh = |s: &str| vec!["/bin/sh".to_string(), s.to_string(), dest.clone()];
            let mut said = vec![];
            let tools = [vec![t.p("no-tar.exe")], sh(&bad), sh(&good)];
            assert_eq!(unpack_7z(&dest, &tools, &mut |l| said.push(l.to_string())), Ok(true));
            assert_eq!(said[0], "rpcs3: unpack: no-tar.exe is not there");
            assert!(said[1].ends_with("failed (exit 2): ERROR: Unsupported Method : a.7z"), "{said:?}");
            assert_eq!(unpack_7z(&dest, &[sh(&bad)], &mut |_| {}), Ok(false));
            // a full disk: rpcs3.exe came out, what follows it did not
            let full = t.write("full.sh", "touch \"$1/rpcs3.exe\"\necho 'Write error' >&2\nexit 1\n");
            assert_eq!(unpack_7z(&dest, &[sh(&full)], &mut |_| {}), Ok(false));
        }
    }
}
