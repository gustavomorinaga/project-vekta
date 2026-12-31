//! tools/release/rpcs3_import.py: "use my RPCS3 install". Finds Killzone HD (NPUA80856, or the EU edition NPEA00418)
//! in the player's RPCS3 and makes the decrypted files the port needs (EBOOT.elf and data_ps3.psarc) by asking that
//! same RPCS3 to decrypt a copy of each (`rpcs3 --decrypt`) in a folder of the port (work/prep). The port opens no
//! encrypted file itself (since 0.9.0, patch 4023): the game's data_ps3.psarc.edat goes to RPCS3 and comes back as
//! work/prep/data_ps3.psarc. A PlayStation Store copy's (licence type 2 or 1, bound to the buyer's .rap) is decrypted
//! here. The disc package's (licence type 3, free) needs the key the game itself passes when it starts, which RPCS3
//! does not have: --prepare decrypts only the EBOOT and says `pending=key`, and the install's data step (kzbuild data,
//! after the build) starts the game once to get that key and gives it to the same RPCS3 on its input (Decrypt::key).
//! On Windows RPCS3 then runs in a hidden console of its own, which console_feed.rs reads for its output.
//!
//! Results are `key=value` lines, on stdout or in --out (UTF-8 with a BOM, which Inno Setup reads):
//!   --detect   status=ok|not_found, root=, source=
//!   --resolve  status=ok|problems|not_found, root=, title=, game=, edat=, exe=, problem=code|text (one per line)
//!   --prepare  the same, then status=ok|failed, eboot=, psarc= (the decrypted copies in DIR/prep; the European disc's
//!              game kept as an installed folder, dev_hdd0/game/BCES01743: its own data_ps3.psarc, where it is),
//!              pending=key (the archive is made after the build, where psarc= says), problem=
//! Exit 0 when status=ok.
//!
//! Rules (after Project Pyrrhus's rpcs3_import.py):
//!   - the player's game and RPCS3 folders are only read: the copies, RPCS3's own settings for this run and the results
//!     are all in DIR/prep (RPCS3_CONFIG_DIR on Windows, XDG_CONFIG_HOME and XDG_CACHE_HOME on Linux point there);
//!   - no keys and no decryption here: the player's RPCS3 decrypts, with what it already has;
//!   - RPCS3's exit code proves nothing (it is 0 after a failure too): each result is judged by its size and SHA-256
//!     against the tested files (docs/GETTING-FILES.md); stdin is the null device and a watchdog ends RPCS3 after
//!     WATCHDOG without a new result (on Windows it waits on its console for a key when a file does not decrypt);
//!   - log text goes through rpcs3_locate::redact.
//!
//! rpcs3_locate is written for disc games listed in RPCS3's games.yml; Killzone HD is a game installed in dev_hdd0/game,
//! which it finds as an "update" folder and reports with the problems missing_disc and no_decrypted_eboot. This module
//! drops those two for its titles. The `--decrypt` route (copies, redirected settings, null stdin, watchdog, judged by
//! hash) follows Soulbrandt's docs/90 (JonathanDC64, MIT); the code is written here.
use crate::args::Spec;
use crate::kzbuild::wipe;
use crate::proc::{Cmd, Env, In, Out, Proc, code_text, which};
use crate::py::*;
use crate::rpcs3_locate as loc;
use crate::{console_feed, edition, join, stop as signals};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub const TITLE: &str = "NPUA80856";
pub const EU_TITLE: &str = "NPEA00418";
/// Looked for in this order: the US edition when RPCS3 has both.
pub const TITLES: [&str; 2] = [TITLE, EU_TITLE];
/// The European disc (BCES-01743): RPCS3 lists it in games.yml (a folder or an .iso). It goes through the disc route
/// (rpcs3_disc.rs); resolve only says so, with where RPCS3 has it (#202). A copy of it made into an installed folder
/// (dev_hdd0/game/BCES01743) is taken here when RPCS3 has neither of TITLES (eu_disc_installed).
pub const EU_DISC_TITLE: &str = "BCES01743";
/// The tested files' names: what RPCS3 gets, what it makes of it. files_for has their sizes and SHA-256.
const EBOOT: (&str, &str) = ("EBOOT.BIN", "EBOOT.elf");
/// The data archive: the player's RPCS3 opens the game's .edat (a PSN copy's with the buyer's .rap) and writes
/// <name>.unedat; a PSN copy's result is the same data_ps3.psarc as the disc copy's (measured 2026-11-19).
/// Measured 2026-12-11 (RPCS3 0.0.43-20623, the US disc package's installed .edat, licence type 3): with no game
/// running RPCS3 has not the key the game passes at run time, asks for it on its input ("Enter KLIC"), gets end of file
/// and exits 0 with no file. So that .edat waits for the data step (pending), which gives RPCS3 the key.
const PSARC: (&str, &str) = ("data_ps3.psarc.edat", "data_ps3.psarc.edat.unedat");
pub const PSARC_NAME: &str = "data_ps3.psarc";
/// In work/prep: the RPCS3 route's command, for the data step (recorded_exe).
const EXE_RECORD: &str = "rpcs3-exe.json";
const WATCHDOG: Duration = Duration::from_secs(30);
const FLATPAK_ID: &str = "net.rpcs3.RPCS3";
/// The folders of a licence under dev_hdd0 (EXDATA): where RPCS3 looks for a game's .rap for its first user.
pub const EXDATA: [&str; 3] = ["home", "00000001", "exdata"];

/// One file RPCS3 makes: (in name, out name, size, sha256).
#[derive(Clone, Debug, PartialEq)]
pub struct FileSpec {
    pub in_name: String,
    pub out_name: String,
    pub size: u64,
    pub sha: String,
}

const HELP: &[(&str, &str)] = &[
    (
        "not_found",
        "No RPCS3 folder was found. Pick RPCS3's folder (where rpcs3.exe is, or its config folder on Linux), \
         or pick your files yourself.",
    ),
    ("not_rpcs3", "That folder is not an RPCS3 folder (no rpcs3.exe, vfs.yml or games.yml)."),
    (
        "no_game",
        "RPCS3 has no Killzone HD (NPUA80856, or NPEA00418 in Europe) installed in dev_hdd0/game. Install the \
         game's package from the Killzone Trilogy disc, or your PlayStation Store copy with its licence, in \
         RPCS3 (see its documentation), then check again.",
    ),
    (
        "eu_disc_listed",
        "RPCS3 has the European Killzone HD disc (BCES01743) in its game list, at the place named below. A \
         disc game is not installed in dev_hdd0/game, so this way cannot take it: give that disc folder (the \
         one with PS3_GAME in it) or its decrypted image (.iso) when asked \"Where is your game?\".",
    ),
    (
        "game_incomplete",
        "The Killzone HD folder in RPCS3 is missing a file (named below). Install the game again in RPCS3, \
         then check again.",
    ),
    (
        "no_exe",
        "The RPCS3 program itself was not found (rpcs3.exe, the rpcs3 command, an AppImage or the Flatpak). \
         Pick it, or pick your files yourself.",
    ),
    (
        "no_license",
        "RPCS3 needs this game's licence file (a .rap in its dev_hdd0/home/00000001/exdata folder) to decrypt \
         the file named below, and did not find it. Your copy is the PSN version of the game: install its \
         licence in RPCS3 as for playing it (see RPCS3's documentation), then try again.",
    ),
    (
        "decrypt_failed",
        "RPCS3 did not make the file named below. Check that this RPCS3 runs the game, then try again, or \
         pick your files yourself.",
    ),
    (
        "flatpak_failed",
        "Your RPCS3 is the Flatpak one, and it did not make the file named below. Check that the game starts \
         in it, then try again. If it still fails, put the official RPCS3 AppImage (rpcs3.net) in your \
         Downloads folder, allow it to run as a program and start again: it is used instead of the Flatpak, \
         which you can keep.",
    ),
    (
        "bad_runtime",
        "RPCS3 stopped at its start-up check of the Visual C++ runtime: it loaded the DLL named below from \
         another program's folder. Install the latest Microsoft Visual C++ 2015-2022 Redistributable (x64), \
         start this setup from File Explorer rather than from another program, then try again.",
    ),
    (
        "wrong_file",
        "RPCS3 made the file named below, but it is not the tested one: the game must be NPUA80856 or \
         NPEA00418, version 01.00.",
    ),
    (
        "no_game_here",
        "It is not in that folder, which has no PARAM.SFO and no USRDIR. Pick the installed game's folder \
         (NPUA80856, or NPEA00418 in Europe), the one with PARAM.SFO and USRDIR in it; or, with no RPCS3, \
         your copied disc's folder (with PS3_EXTRA or PS3_GAME in it) or its DATA000.PKG.",
    ),
    (
        "games_inside",
        "It is not in that folder itself (no PARAM.SFO and no USRDIR), but in more than one folder inside it \
         (named below). Pick the one to use.",
    ),
    (
        "store_pkg",
        "That folder holds a PlayStation Store copy's licence (a .rap file), not the installed game. Answer \
         \"Where is your game?\" with the Store package (.pkg), its .rap in the same folder: the official RPCS3 \
         installs it in the port's folder. Or install it in your RPCS3 and pick the game folder RPCS3 \
         installed (dev_hdd0/game/NPUA80856, or NPEA00418 in Europe).",
    ),
    (
        "game_no_rpcs3",
        "Its EBOOT.BIN in that folder is encrypted, and no RPCS3 with this game was found to make the \
         decrypted copy. Pick the game folder your RPCS3 installed (dev_hdd0/game/NPUA80856, or NPEA00418 in \
         Europe), give a decrypted EBOOT.elf too, or pick your copied disc instead.",
    ),
];
/// HELP[code], "" for a code that is not in the table.
pub fn help(code: &str) -> &'static str {
    HELP.iter().find(|h| h.0 == code).map_or("", |h| h.1)
}
/// {"code", "text"}: the help text, then the detail in brackets.
fn problem(code: &str, detail: &str) -> Value {
    let more = if detail.is_empty() { String::new() } else { format!(" ({detail})") };
    json!({"code": code, "text": help(code).to_string() + &more})
}

/// The licence type in an .edat's NPD header (big-endian word at 0x08): 3 = free (the disc's package), 2 = local / 1 =
/// network (a PSN copy, bound to the buyer's .rap); None when not an NPD file.
pub fn edat_license(path: &str) -> Option<u32> {
    let b = head(path, 12).ok()?;
    (b.len() == 12 && b[..4] == *b"NPD\0").then(|| u32::from_be_bytes([b[8], b[9], b[10], b[11]]))
}
/// True for an .edat RPCS3 can decrypt only with the key the game passes at run time: licence type 3 (free, as on the
/// disc's package).
pub fn needs_game_key(path: &str) -> bool {
    edat_license(path) == Some(3)
}
/// A Store copy's .edat: its licence is a .rap.
fn needs_rap(path: &str) -> bool {
    matches!(edat_license(path), Some(1 | 2))
}
/// text with every copy of the key's hex (either case) replaced by <key>.
pub fn redact_key(text: &str, key: &str) -> String {
    if key.is_empty() {
        return text.to_string();
    }
    // letters outside ASCII keep their bytes, so a match starts and ends between characters
    let (low, key) = (text.to_ascii_lowercase(), key.to_ascii_lowercase());
    let mut out = String::new();
    let mut at = 0;
    for (i, m) in low.match_indices(&key) {
        out += &text[at..i];
        out += "<key>";
        at = i + m.len();
    }
    out + &text[at..]
}

// ------------------------------------------------------------------------------------------------------- the program
/// glob's *[Rr][Pp][Cc][Ss]3*TAIL: names with a leading dot are not taken.
fn named_rpcs3(name: &str, tail: &str) -> bool {
    let at = name.to_ascii_lowercase().find("rpcs3");
    !name.starts_with('.') && at.is_some_and(|i| name[i + 5..].ends_with(tail))
}
/// The command that starts the player's RPCS3, as an argv prefix, or None. given (a file the player picked) first; then
/// rpcs3.exe in the RPCS3 folder (Windows and portable installs); then the rpcs3 command, an AppImage in the usual
/// folders and the Flatpak.
pub fn find_exe(root: Option<&str>, given: Option<&str>, home: Option<&str>) -> Option<Vec<String>> {
    let set = |x: Option<&str>| x.filter(|s| !s.is_empty()).map(String::from);
    if let Some(g) = set(given) {
        return isfile(&g).then(|| vec![g]);
    }
    let home = set(home).unwrap_or_else(|| expanduser("~"));
    if let Some(root) = set(root)
        && let Some(p) = ["rpcs3.exe", "rpcs3"].iter().map(|n| join2(&root, n)).find(|p| isfile(p))
    {
        return Some(vec![p]);
    }
    if WINDOWS {
        return None;
    }
    if let Some(p) = which("rpcs3") {
        return Some(vec![p]);
    }
    let mut newest: Option<(f64, String)> = None;
    for d in ["Applications", ".local/bin", "Downloads", "bin", "Games", "AppImages"] {
        let d = join2(&home, d);
        for n in listdir(&d).unwrap_or_default().iter().filter(|n| named_rpcs3(n, ".AppImage")) {
            let p = join2(&d, n);
            let t = getmtime(&p).unwrap_or(f64::MIN);
            if newest.as_ref().is_none_or(|x| t > x.0) {
                newest = Some((t, p));
            }
        }
    }
    if let Some((_, p)) = newest {
        return Some(vec![p]);
    }
    let there = which("flatpak").is_some()
        && Cmd::new(&["flatpak", "info", FLATPAK_ID])
            .stdout(Out::Null)
            .stderr(Out::Null)
            .status()
            .is_ok_and(|rc| rc == 0);
    there.then(|| ["flatpak", "run", FLATPAK_ID].map(String::from).to_vec())
}
/// The command the RPCS3 route recorded in prep (EXE_RECORD) when it left the archive to the data step, if its program
/// is still there; else None.
pub fn recorded_exe(prep: &str) -> Option<Vec<String>> {
    let exe: Vec<String> = serde_json::from_slice(&fs::read(join2(prep, EXE_RECORD)).ok()?).ok()?;
    let first = exe.first()?;
    (isfile(first) || which(first).is_some()).then_some(exe)
}
/// Writes EXE_RECORD in prep.
pub fn record_exe(prep: &str, exe: &[String]) -> Res<()> {
    let p = join2(prep, EXE_RECORD);
    fs::write(&p, dumps(&json!(exe))).at(&p)
}

// ---------------------------------------------------------------------------------------------------------- resolve
/// The RPCS3 folder a path lies in (the first of it and its parents, up to 6 levels, that rpcs3_locate takes for
/// RPCS3), else None. A player who points at RPCS3's dev_hdd0/game/NPUA80856, dev_flash or any file in them means that
/// RPCS3: rpcs3_locate itself only climbs out of config/, dev_hdd0/ and dev_flash/.
pub fn rpcs3_root_of(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let mut p = abspath(&expanduser(path));
    if isfile(&p) {
        p = dirname(&p);
    }
    for _ in 0..7 {
        if isdir(&p) && loc::is_rpcs3(&p) {
            return Some(p);
        }
        let up = dirname(&p);
        if up == p {
            break;
        }
        p = up;
    }
    None
}

/// Where a portable RPCS3 is unzipped one level deeper than rpcs3_locate looks (it checks D:\Games\*rpcs3* and
/// D:\PS3\*rpcs3*, not D:\Games\PS3\*rpcs3*): <fixed drive or home>\<one of these>\<one of these>\*rpcs3*\
const NESTED: [&str; 5] = ["Games", "Emulators", "Emulator", "Emulation", "PS3"];

/// Portable RPCS3 folders (rpcs3.exe beside them) two folders down a drive root or the home folder, as
/// D:/Games/PS3/rpcs3-v0.0.28-...; Windows only, reads directory listings only.
pub fn nested_portables() -> Vec<String> {
    if !WINDOWS {
        return vec![];
    }
    let mut bases: Vec<String> = loc::portable_bases()
        .into_iter()
        .map(|b| b.0)
        .filter(|d| matches!(splitdrive(d).1.as_str(), "\\" | "/"))
        .collect();
    let prof = crate::proc::getenv("USERPROFILE");
    if !prof.is_empty() {
        bases.push(prof);
    }
    nested_in(&bases)
}
fn nested_in(bases: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for b in bases {
        for (a, c) in NESTED.iter().flat_map(|a| NESTED.iter().map(move |c| (a, c))).filter(|(a, c)| a != c) {
            let d = join!(b, a, c);
            let names = listdir(&d).unwrap_or_default();
            let mut exes: Vec<String> = names
                .iter()
                .filter(|n| named_rpcs3(n, ""))
                .map(|n| join!(d, n, "rpcs3.exe"))
                .filter(|p| lexists(p))
                .collect();
            exes.sort();
            for d in exes.iter().map(|e| dirname(e)) {
                if !out.contains(&d) {
                    out.push(d);
                }
            }
        }
    }
    out
}
fn given(hint: Option<&str>) -> Option<&str> {
    hint.filter(|h| !h.is_empty())
}
/// The hints to try in turn: the RPCS3 folder the given path lies in (or the path itself); with none given, the usual
/// places (None) and then the nested portable folders. A given path that is in no RPCS3 folder (a game folder that
/// RPCS3's vfs.yml puts elsewhere) is tried as it is, then the usual places; see game_of. nested: nested_portables.
fn hints(hint: Option<&str>, nested: &dyn Fn() -> Vec<String>) -> Vec<Option<String>> {
    let usual = || std::iter::once(None).chain(nested().into_iter().map(Some));
    let Some(h) = given(hint) else { return usual().collect() };
    if let Some(root) = rpcs3_root_of(h) {
        return vec![Some(root)];
    }
    // only a game folder falls back to the usual places; any other folder must be RPCS3 itself, so a wrong pick says
    // "not an RPCS3 folder" instead of quietly using another RPCS3
    let own = std::iter::once(Some(h.to_string()));
    if game_of(h).is_some() { own.chain(usual()).collect() } else { own.collect() }
}
/// The game folder a hint names when it is not in an RPCS3 folder: the hint itself or the folder it is in, when a
/// PARAM.SFO is there (else None). An RPCS3 found elsewhere counts only when its game (NPUA80856 or NPEA00418) is that
/// folder.
pub fn game_of(hint: &str) -> Option<String> {
    if hint.is_empty() || rpcs3_root_of(hint).is_some() {
        return None;
    }
    let p = abspath(&expanduser(hint));
    let (up, top) = (dirname(&p), dirname(&dirname(&p)));
    [p, up, top].iter().find(|d| isfile(&join2(d, "PARAM.SFO"))).map(|d| normcase(&realpath(d)))
}
/// A path from launch's game box, which it passes as --game and as the --rpcs3 hint: {"hint": text, "problem": null or
/// {"code", "text"}}. When it is neither a game folder nor an RPCS3 folder: the one folder inside it that holds
/// Killzone HD (its PARAM.SFO's title), else a problem saying what is there instead of "not an RPCS3 folder" (the player
/// never saw an RPCS3 box). Any other path is returned as it is, for resolve to judge.
pub fn game_field(path: &str) -> Dict {
    let answer = |hint: &str, problem: Value| {
        let mut d = Dict::new();
        d.set("hint", hint);
        d.set("problem", problem);
        d
    };
    let p = abspath(&expanduser(path));
    let d = if isfile(&p) { dirname(&p) } else { p.clone() };
    if !isdir(&d) || game_of(&p).is_some() || detect(Some(&p)).text("status") == "ok" {
        return answer(path, Value::Null);
    }
    let names = listdir(&d).unwrap_or_default();
    // the same rule as every entry door's (intake::identify)
    let games = crate::intake::games_inside(&d);
    if let [one] = &games[..] {
        return answer(&join2(&d, one), Value::Null);
    }
    if !games.is_empty() {
        return answer(path, problem("games_inside", &games.join(", ")));
    }
    let rap = names.iter().any(|n| n.to_lowercase().ends_with(".rap"));
    answer(path, problem(if rap { "store_pkg" } else { "no_game_here" }, ""))
}

/// The folder of a title in the RPCS3 that res (rpcs3_locate::locate) describes: its "update", else the install folder
/// with that very name.
fn title_dir(res: &Dict, title: &str) -> Option<String> {
    let t = res.get("titles")?.get(title)?;
    if t["update"]["ok"] == true {
        return t["update"]["path"].as_str().map(String::from);
    }
    let all = t["installs"].as_array()?;
    all.iter().find(|i| i["name"] == title).and_then(|i| i["path"].as_str()).map(String::from)
}
/// The first of TITLES installed in the RPCS3 that res describes, with its folder.
fn title_of(res: &Dict) -> Option<(&'static str, String)> {
    TITLES.iter().find_map(|t| Some((*t, title_dir(res, t)?)))
}
/// files_for(title): (the EBOOT, the archive).
pub fn files_for(title: &str) -> (FileSpec, FileSpec) {
    let ed = edition::edition_of(title).unwrap_or(&edition::US);
    let spec = |names: (&str, &str), (size, sha): (u64, &str)| FileSpec {
        in_name: names.0.into(),
        out_name: names.1.into(),
        size,
        sha: sha.into(),
    };
    (spec(EBOOT, ed.eboot), spec(PSARC, ed.psarc))
}
/// The European disc's game kept as an installed folder, dev_hdd0/game/BCES01743 with that title in its PARAM.SFO (a
/// copy of the disc made into an HDD game: CATEGORY HG, measured 2026-12-05). It holds the disc's own files: EBOOT.BIN
/// and a plain data_ps3.psarc, no .edat.
fn eu_disc_installed(hdd0: &str) -> Option<String> {
    if hdd0.is_empty() {
        return None;
    }
    let game = join!(hdd0, "game", EU_DISC_TITLE);
    (edition::sfo_title(&join2(&game, "PARAM.SFO")).as_deref() == Some(EU_DISC_TITLE)).then_some(game)
}
/// The game folder in the RPCS3 that res describes: one of TITLES', else the European disc's installed folder.
fn found_game(res: &Dict) -> Option<String> {
    title_of(res).map(|t| t.1).or_else(|| eu_disc_installed(res.text("dev_hdd0")))
}
/// Whether that RPCS3 has the very folder game_of gave.
fn has_folder(res: &Dict, game: &str) -> bool {
    res.truthy("ok") && found_game(res).is_some_and(|g| normcase(&realpath(&g)) == game)
}

/// The RPCS3 at hint, or in the usual places: {"status": ok|not_found, "root", "source"}.
pub fn detect(hint: Option<&str>) -> Dict {
    detect_in(hint, &nested_portables)
}
fn detect_in(hint: Option<&str>, nested: &dyn Fn() -> Vec<String>) -> Dict {
    let game = given(hint).and_then(game_of);
    let mut out = Dict::new();
    for h in hints(hint, nested) {
        let h = h.as_deref();
        let found = match &game {
            Some(g) if h != hint => {
                let r = loc::locate(h, &TITLES, &[]);
                if !has_folder(&r, g) {
                    continue;
                }
                Some(r)
            }
            // rpcs3_locate lists the usual places after a given folder: with one given, only that folder counts
            _ => loc::find_rpcs3(h)
                .into_iter()
                .find(|c| !c.text("root").is_empty() && (h.is_none() || c.text("source") == "hint")),
        };
        if let Some(c) = found {
            out.set("status", "ok");
            out.set("root", c.text("root"));
            out.set("source", c.text("source"));
            return out;
        }
    }
    out.set("status", "not_found");
    out
}
/// What the player's RPCS3 has for the port: {"status", "root", "game", "edat", "exe" (argv), "problems": [{"code",
/// "text"}]}. Reads only.
pub fn resolve(hint: Option<&str>, exe: Option<&str>) -> Dict {
    resolve_in(hint, exe, &nested_portables)
}
fn resolve_in(hint: Option<&str>, exe: Option<&str>, nested: &dyn Fn() -> Vec<String>) -> Dict {
    let game = given(hint).and_then(game_of);
    let mut res: Option<Dict> = None;
    for h in hints(hint, nested) {
        let h = h.as_deref();
        let r = loc::locate(h, &TITLES, &[]);
        if game.as_ref().is_some_and(|g| h != hint && !has_folder(&r, g)) {
            continue; // the game folder was given: only the RPCS3 that has that very folder
        }
        if r.truthy("ok") && found_game(&r).is_some() {
            res = Some(r);
            break;
        }
        if res.as_ref().is_none_or(|x| r.truthy("ok") && !x.truthy("ok")) {
            res = Some(r); // the first RPCS3 found (without the game) explains the problem best
        }
    }
    let res = res.unwrap_or_default();
    let mut out = Dict::new();
    out.set("status", "not_found");
    out.set("root", res.get("root").cloned());
    out.set("dev_hdd0", res.text("dev_hdd0"));
    out.set("game", "");
    out.set("edat", "");
    out.set("exe", Value::Null);
    out.set("problems", json!([]));
    if !res.truthy("ok") {
        let code = if res.text("code") == "not_rpcs3" { "not_rpcs3" } else { "not_found" };
        out.set("problems", vec![problem(code, "")]);
        return out;
    }
    let missing = |game: &str, names: &[&str]| {
        let l: Vec<&str> = names.iter().filter(|n| !isfile(&join2(game, n))).copied().collect();
        if l.is_empty() { vec![] } else { vec![problem("game_incomplete", &l.join(", "))] }
    };
    let mut probs;
    if let Some((title, game)) = title_of(&res) {
        // the disc's two problems do not apply to a game installed in dev_hdd0/game, which has no update either
        probs = res["titles"][title]["problems"].as_array().cloned().unwrap_or_default();
        probs.retain(|p| {
            !["missing_disc", "no_decrypted_eboot", "missing_update"].contains(&p["code"].as_str().unwrap_or(""))
        });
        probs.extend(missing(&game, &["PARAM.SFO", "USRDIR/EBOOT.BIN", "USRDIR/data_ps3.psarc.edat"]));
        out.set("title", title);
        out.set("edat", join!(game, "USRDIR", PSARC.0));
        out.set("game", game);
    } else if let Some(game) = eu_disc_installed(res.text("dev_hdd0")) {
        // its archive is a plain data_ps3.psarc, read where it is
        probs = missing(&game, &["USRDIR/EBOOT.BIN", "USRDIR/data_ps3.psarc"]);
        out.set("title", EU_DISC_TITLE);
        out.set("psarc", join!(game, "USRDIR", PSARC_NAME));
        out.set("game", game);
    } else {
        out.set("title", TITLE);
        probs = vec![problem("no_game", "")];
        let disc = loc::game_path(res.text("root"), EU_DISC_TITLE);
        if disc.truthy("ok") {
            probs.push(problem("eu_disc_listed", disc.text("disc_dir")));
        }
    }
    match find_exe(Some(res.text("root")), exe, None) {
        Some(exe) => out.set("exe", exe),
        None => probs.push(problem("no_exe", "")),
    }
    out.set("status", if probs.is_empty() { "ok" } else { "problems" });
    out.set("problems", probs);
    out
}

// ---------------------------------------------------------------------------------------------------------- decrypt
/// The PATH a child RPCS3 gets on Windows: the Windows folders only. RPCS3 needs nothing from the player's PATH (its
/// own DLLs are beside rpcs3.exe), and a PATH inherited from whatever started the setup can hold another program's
/// Visual C++ runtime: in a report on 0.5.3 (issue #94) RPCS3 started by the setup loaded msvcp140.dll from a download
/// manager's runtime\bin and stopped at its start-up check of these DLLs ("The module msvcp140.dll was incorrectly
/// installed at ..."), with exit code 0 and no file, while the same RPCS3 run by hand from PowerShell decrypted the same
/// EBOOT.
fn windows_path(e: &Env) -> String {
    let root = ["SystemRoot", "SYSTEMROOT", "windir"].iter().map(|k| e.text(k)).find(|v| !v.is_empty());
    let root = root.unwrap_or("C:\\Windows");
    let sys = nt::join(root, "System32");
    [sys.as_str(), root, &nt::join(&sys, "Wbem")].join(";")
}
/// rpcs3_env(cfg) on top of this program's environment: a child RPCS3's settings, cache and log go to cfg, not to the
/// player's own.
pub fn rpcs3_env(cfg: &str) -> Env {
    env_for(cfg, Env::os(), WINDOWS)
}
fn env_for(cfg: &str, mut e: Env, windows: bool) -> Env {
    e.set("QT_COMMAND_LINE_PARSER_NO_GUI_MESSAGE_BOXES", "1");
    if windows {
        e.set("RPCS3_CONFIG_DIR", join2(cfg, "")); // RPCS3 cuts the value after its last separator
        e.0.retain(|k, _| k.to_uppercase() != "PATH");
        e.set("PATH", windows_path(&e));
    } else {
        e.set("XDG_CONFIG_HOME", join2(cfg, "config"));
        e.set("XDG_CACHE_HOME", join2(cfg, "cache"));
        e.setdefault("QT_QPA_PLATFORM", "offscreen");
    }
    e
}
fn is_flatpak(argv: &[String]) -> bool {
    argv.len() >= 2 && argv[0] == "flatpak" && argv[1] == "run"
}
fn argv_for(exe: &[String], cfg: &str, input: &str) -> Vec<String> {
    let mut argv = exe.to_vec();
    if is_flatpak(exe) {
        // Flatpak sets XDG_CONFIG_HOME and XDG_CACHE_HOME to the app's own folders after it applies --env, so --env
        // cannot move them (#277; seen with Flatpak 1.14.6, 2026-12-26): env sets them inside the sandbox. Without that
        // RPCS3 runs on the player's own settings, and stops at a window nobody sees when their RPCS3 is open.
        argv.splice(2..2, [format!("--filesystem={}", dirname(cfg)), "--command=env".into()]);
        argv.extend([format!("XDG_CONFIG_HOME={cfg}/config"), format!("XDG_CACHE_HOME={cfg}/cache"), "rpcs3".into()]);
    }
    argv.extend(["--decrypt".into(), input.into()]); // never "--decrypt=": that form misses RPCS3's headless path
    argv
}
/// Ends an RPCS3 started here, with what it started.
pub fn stop(p: &mut Proc) {
    if WINDOWS {
        return p.kill();
    }
    // the AppImage's runtime and RPCS3 under it: our group only. SIGTERM first, so that the runtime unmounts the
    // AppImage (its FUSE helper, outside the group, outlives a SIGKILL)
    p.kill_group(false);
    let ended = p.wait_timeout(Duration::from_secs(5)).ok().flatten().is_some();
    // flatpak run ends first: an RPCS3 left in its sandbox goes too
    if !ended || is_flatpak(&p.argv) {
        p.kill_group(true);
    }
}
/// The input RPCS3 decrypts: a hard link when src is on the same drive (instant, no second copy of a 3 GB file, and the
/// file is not even opened; RPCS3 only reads its input and writes the result beside it), else a copy. Removing it never
/// touches src.
fn place(src: &str, copy: &str) -> Res<()> {
    match fs::hard_link(src, copy) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e).at(copy), // never written over: it may be src
        Err(_) => copyfile(src, copy).map_err(|e| loc::open_error(&e, src)),
        Ok(()) => Ok(()),
    }
}
/// Gives RPCS3 the player's licence for this game (dev_hdd0/home/00000001/exdata/*NPUA80856*.rap or *NPEA00418*.rap, by
/// name) where it looks under the redirected settings (RPCS3_CONFIG_DIR's dev_hdd0 on Windows,
/// XDG_CONFIG_HOME/rpcs3/dev_hdd0 on Linux): a PSN copy of the game needs it to decrypt the EBOOT and the .edat. They
/// live in cfg and go with it. Files, not a link to the player's folder: on Windows neither a symbolic link nor a
/// junction to exdata was followed in a 0.5.3 test (2026-11-19). The player's folder is only read. Returns the names.
fn exdata_copies(cfg: &str, hdd0: &str) -> Res<Vec<String>> {
    let exdata = |top: String| EXDATA.iter().fold(top, |d, n| join2(&d, n));
    let src = exdata(hdd0.to_string());
    let Ok(mut names) = listdir(&src) else { return Ok(vec![]) };
    names.retain(|n| n.to_lowercase().ends_with(".rap") && TITLES.iter().any(|t| n.to_uppercase().contains(t)));
    for d in [exdata(join2(cfg, "dev_hdd0")), exdata(join!(cfg, "config", "rpcs3", "dev_hdd0"))] {
        fs::create_dir_all(&d).at(&d)?;
        for n in &names {
            place(&join2(&src, n), &join2(&d, n))?;
        }
    }
    Ok(names)
}

/// Copies RPCS3's output to the log, line by line, with any copy of the key taken out, so no file ever holds it, even
/// when RPCS3 stops half-way.
struct Pump {
    ended: mpsc::Receiver<()>,
    quit: Arc<AtomicBool>,
}
impl Pump {
    fn start(from: impl Read + Send + 'static, mut log: File, key: &str) -> Pump {
        let (tx, ended) = mpsc::channel::<()>();
        let quit = Arc::new(AtomicBool::new(false));
        let (mut key, stop) = (key.to_string().into_bytes(), quit.clone());
        std::thread::spawn(move || {
            let _tx = tx; // dropped at the end: the receiver sees it
            let mut from = BufReader::new(from);
            let mut line = vec![];
            while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) && !stop.load(Ordering::SeqCst) {
                let hex = std::str::from_utf8(&key).unwrap_or_default();
                let _ = log.write_all(redact_key(&String::from_utf8_lossy(&line), hex).as_bytes());
                line.clear();
            }
            wipe(&mut key);
        });
        Pump { ended, quit }
    }
    /// Waits for the end of the output; a program RPCS3 left behind that keeps the pipe open is not waited on, and
    /// nothing it says is written any more.
    fn join(self) {
        let _ = self.ended.recv_timeout(Duration::from_secs(10));
        self.quit.store(true, Ordering::SeqCst);
    }
}
/// The key's hex and a newline on RPCS3's input, which is then closed (RPCS3 asks again after a wrong key and stops at
/// end of file).
fn feed(p: &mut Proc, key: &str) {
    if let Some(mut to) = p.stdin.take() {
        let mut line = Vec::with_capacity(key.len() + 1);
        line.extend_from_slice(key.as_bytes());
        line.push(b'\n');
        let _ = to.write_all(&line); // RPCS3 already gone (a broken pipe): judged by its result like any other run
        wipe(&mut line);
    }
}
/// What runs console_feed.rs. The unit tests are not this program: VEKTA_BIN names it for them.
fn feeder() -> Vec<String> {
    #[cfg(test)]
    if let Ok(p) = std::env::var("VEKTA_BIN") {
        return vec![p, "console-feed".into()];
    }
    crate::proc::myself("console-feed")
}
/// One RPCS3 --decrypt run on one copy (RPCS3 stops a batch at its first failure): (exit code, timed out).
#[allow(clippy::too_many_arguments)]
fn run_one(
    exe: &[String],
    cfg: &str,
    src: &str,
    out: &str,
    prep: &str,
    log: &File,
    watchdog: Duration,
    key: Option<&str>,
) -> Res<(i32, bool)> {
    let mut argv = argv_for(exe, cfg, src);
    if key.is_some() && WINDOWS {
        // RPCS3 writes on a console: console_feed gives it a hidden one and the key on its input
        argv = feeder().into_iter().chain(["--".to_string()]).chain(argv).collect();
    }
    // no_window: on Windows console_feed gets a console of its own with no window, never one in Windows Terminal
    let cmd = Cmd::new(&argv).cwd(prep).env(&rpcs3_env(cfg)).merge().session().no_window();
    let cmd = match key {
        Some(_) => cmd.stdin(In::Pipe).stdout(Out::Pipe),
        None => cmd.stdin(In::Null).stdout(Out::File(log.try_clone()?)),
    };
    let pumped = log.try_clone()?; // before the start: no error in between leaves RPCS3 running
    let mut p = cmd.spawn().at(&argv[0])?;
    let mut job = None; // RPCS3 under console_feed ends with it
    if key.is_some() && WINDOWS {
        match console_feed::kill_on_close(&p) {
            Ok(j) => job = Some(j),
            Err(e) => {
                p.kill();
                let _ = p.wait();
                return Err(e);
            }
        }
    }
    let mut pump = None;
    if let (Some(key), Some(from)) = (key, p.out.take()) {
        pump = Some(Pump::start(from, pumped, key));
        feed(&mut p, key);
    }
    let t0 = Instant::now();
    let mut timed_out = false;
    let mut stopped = false;
    while p.wait_timeout(Duration::from_millis(250))?.is_none() {
        timed_out = !isfile(out) && t0.elapsed() > watchdog;
        stopped = signals::seen() != 0; // RPCS3 is in its own session, so stop it here
        if timed_out || stopped {
            stop(&mut p);
            break;
        }
    }
    let rc = p.wait()?;
    if let Some(job) = job {
        console_feed::close(job);
    }
    if let Some(pump) = pump {
        pump.join();
    }
    if stopped {
        return Err(Error::new("KeyboardInterrupt", ""));
    }
    Ok((rc, timed_out))
}

const BAD_MODULE: &str = "Found incorrectly installed module: ";

/// The DLL path RPCS3's start-up check refused (its "Found incorrectly installed module" line in RPCS3.log under the
/// redirected settings), or None. RPCS3 shows that error in a window and still exits with 0.
fn bad_module(cfg: &str) -> Option<String> {
    for (d, _, files) in walk(cfg) {
        if !files.iter().any(|f| f == "RPCS3.log") {
            continue;
        }
        let Ok(text) = read_text(&join2(&d, "RPCS3.log")) else { continue };
        for line in text.split('\n') {
            let Some((_, after)) = line.split_once(BAD_MODULE) else { continue };
            return Some(match line.split_once("path='") {
                Some((_, p)) => p.split('\'').next().unwrap_or("").to_string(),
                None => after.trim().to_string(),
            });
        }
    }
    None
}

pub struct Decrypt<'a> {
    pub exe: &'a [String],
    pub sources: &'a [(String, FileSpec)],
    pub prep: &'a str,
    /// The player's dev_hdd0, for the licence RPCS3 may need (exdata_copies).
    pub hdd0: Option<&'a str>,
    pub title: &'a str,
    /// The 32 hex digits the game passed (kzbuild data). Never logged, never in an argv, an environment or a file.
    pub key: Option<&'a str>,
}
/// Copies each source into prep/in, runs RPCS3 --decrypt on each copy and checks each output: {"ok": bool, "files": {out
/// name: path}, "problems": [{"code", "text"}]}. The copies and RPCS3's settings are removed afterwards, also after an
/// error; the good outputs are moved to prep; RPCS3's own lines are kept in prep/rpcs3-decrypt.log. Ctrl+C or a SIGTERM
/// caught by stop::catch ends it with an error named KeyboardInterrupt, RPCS3 stopped.
pub fn decrypt(d: &Decrypt, log: Log, step: Step) -> Res<Dict> {
    decrypt_within(d, WATCHDOG, log, step)
}
/// shutil.rmtree(d, ignore_errors=True). Not py::rmtree, which makes read-only files writable when it has to: these are
/// hard links to the player's own files.
fn clear(d: &str) {
    if !islink(d) {
        let _ = fs::remove_dir_all(d);
    }
}
fn decrypt_within(d: &Decrypt, watchdog: Duration, log: Log, step: Step) -> Res<Dict> {
    let (inp, cfg) = (join2(d.prep, "in"), join2(d.prep, "rpcs3"));
    let r = decrypt_in(d, &inp, &cfg, watchdog, log, step);
    clear(&inp);
    clear(&cfg);
    r
}
fn decrypt_in(d: &Decrypt, inp: &str, cfg: &str, watchdog: Duration, log: Log, step: Step) -> Res<Dict> {
    fs::create_dir_all(d.prep).at(d.prep)?;
    for f in [inp, cfg] {
        clear(f);
        fs::create_dir(f).at(f)?; // it must be new: nothing is ever written over what an older one links to
    }
    let mut raps = None; // not looked for, or not copied
    if d.key.is_some() {
        log("rpcs3: the game's own key opens this file: no licence is needed");
    } else if let Some(hdd0) = d.hdd0.filter(|h| !h.is_empty()) {
        match exdata_copies(cfg, hdd0) {
            Ok(names) => {
                log(&format!(
                    "rpcs3: {} licence file(s) for {} found in {}{}",
                    names.len(),
                    d.title,
                    loc::redact(&join!(hdd0, EXDATA[0], EXDATA[1], EXDATA[2])),
                    if names.is_empty() { " (needed only for a PSN copy)" } else { "" }
                ));
                raps = Some(names);
            }
            Err(e) => {
                log(&format!("rpcs3: the licence could not be copied ({e}); a PSN copy of the game may not decrypt"))
            }
        }
    } else {
        log("rpcs3: no licence folder for this copy (only a PlayStation Store copy needs one)");
    }
    // A Store copy with no licence to give RPCS3: that is why it fails, whatever RPCS3 says (for an .edat, nothing)
    let unlicensed = raps.is_some_and(|r| r.is_empty()) && d.sources.iter().any(|s| needs_rap(&s.0));
    let mut files = Dict::new();
    let mut problems = vec![];
    let logpath = join2(d.prep, "rpcs3-decrypt.log");
    let mut logf = File::create(&logpath).at(&logpath)?;
    for (i, (src, spec)) in d.sources.iter().enumerate() {
        step(i, d.sources.len(), &spec.out_name); // firstrun's PROGRESS line: the setup names the file
        let (copy, out) = (join2(inp, &spec.in_name), join2(inp, &spec.out_name));
        place(src, &copy)?;
        let shown = |a: &String| if isabs(a) { loc::redact(a) } else { a.clone() };
        let line: Vec<String> = argv_for(d.exe, cfg, &copy).iter().map(shown).collect();
        log(&format!("rpcs3: {}", line.join(" ")));
        let before = logf.stream_position()?;
        let (rc, timed_out) = run_one(d.exe, cfg, &copy, &out, d.prep, &logf, watchdog, d.key)?;
        let why = format!(" (stopped after {} s without the file)", watchdog.as_secs());
        log(&format!("rpcs3: exit {}{}", code_text(rc), if timed_out { &why } else { "" }));
        if !isfile(&out) {
            let mut said = vec![];
            let mut f = File::open(&logpath).at(&logpath)?;
            f.seek(SeekFrom::Start(before))?;
            f.read_to_end(&mut said)?;
            let said = String::from_utf8_lossy(&said);
            if let Some(bad) = bad_module(cfg) {
                let bad = loc::redact(&bad);
                log(&format!("rpcs3: RPCS3 stopped at its DLL check: {bad}"));
                problems.push(problem("bad_runtime", &format!("{}: {bad}", spec.out_name)));
                continue;
            }
            let code = if unlicensed || said.contains("license file") || said.contains(".rap") {
                "no_license"
            } else if is_flatpak(d.exe) {
                "flatpak_failed"
            } else {
                "decrypt_failed"
            };
            problems.push(problem(code, &spec.out_name));
            continue;
        }
        let (size, sha) = (getsize(&out).at(&out)?, sha256_file(&out).at(&out)?);
        let got = format!("{size} bytes, SHA-256 {}...", &sha[..16]);
        log(&format!("rpcs3: {} {got}", spec.out_name));
        if size != spec.size || sha != spec.sha {
            // A copy signed again for an older system software: the tested EBOOT.elf but for its SDK version word, which
            // is put back in this copy (resigned_eboot checks the result's SHA-256)
            let word = if spec.out_name == EBOOT.1 {
                edition::resigned_eboot(&out, (spec.size, &spec.sha), Some(&out)).at(&out)?
            } else {
                None
            };
            let Some(word) = word else {
                problems.push(problem("wrong_file", &format!("{}: {got}", spec.out_name)));
                continue;
            };
            log(&format!(
                "rpcs3: {} is {}; the copy kept has the tested word (SHA-256 {}...)",
                spec.out_name,
                edition::resigned_note(word),
                spec.sha.get(..16).unwrap_or(&spec.sha)
            ));
        }
        let kept = join2(d.prep, &spec.out_name);
        replace(&out, &kept).at(&out)?;
        files.set(&spec.out_name, kept);
    }
    let mut res = Dict::new();
    res.set("ok", problems.is_empty());
    res.set("files", files);
    res.set("problems", problems);
    Ok(res)
}

/// resolve, then decrypt EBOOT.BIN and the game's .edat into work/prep. The result of resolve plus "eboot", "psarc" and
/// status ok|failed.
pub fn prepare(work: &str, hint: Option<&str>, exe: Option<&str>, log: Log, step: Step) -> Res<Dict> {
    prepare_with(work, hint, exe, &files_for, WATCHDOG, log, step)
}
/// specs: files_for (the unit tests give their stand-ins' sizes and hashes).
fn prepare_with(
    work: &str,
    hint: Option<&str>,
    exe: Option<&str>,
    specs: &dyn Fn(&str) -> (FileSpec, FileSpec),
    watchdog: Duration,
    log: Log,
    step: Step,
) -> Res<Dict> {
    let mut r = resolve(hint, exe);
    if r.text("status") != "ok" {
        return Ok(r);
    }
    let prep = join2(work, "prep");
    fs::create_dir_all(&prep).at(&prep)?;
    let exe: Vec<String> = r["exe"].as_array().into_iter().flatten().map(py_str).collect();
    let (title, edat) = (r.text("title").to_string(), r.text("edat").to_string());
    let (eboot, archive) = specs(&title);
    let have = join2(&prep, &eboot.out_name);
    let mut want = vec![];
    if !(isfile(&have) && sha256_file(&have).at(&have)? == eboot.sha) {
        // else kept from a last run
        want.push((join!(r.text("game"), "USRDIR", eboot.in_name), eboot));
    }
    let psarc = join2(&prep, PSARC_NAME);
    // the European disc's game as an installed folder: its own data_ps3.psarc, and no .edat, unlike every other copy
    let in_game = r.shift_remove("psarc");
    let pending = !edat.is_empty() && needs_game_key(&edat);
    if pending && !isfile(&psarc) {
        log("rpcs3: the game's data archive needs the key the game passes when it starts: it is made after the build");
        record_exe(&prep, &exe)?; // the data step uses this RPCS3, not one found again (kzbuild::data_rpcs3)
    } else if !edat.is_empty()
        && !(isfile(&psarc) && size_or0(&psarc) == archive.size && sha256_file(&psarc).at(&psarc)? == archive.sha)
    {
        log(&format!(
            "rpcs3: your RPCS3 opens the game's data archive too (3 GB, a minute or two){}",
            if needs_rap(&edat) { "; it is a PSN copy's, bound to your licence" } else { "" }
        ));
        want.push((edat.clone(), archive.clone()));
    }
    let mut problems = json!([]);
    if !want.is_empty() {
        let hdd0 = r.text("dev_hdd0").to_string();
        let d = Decrypt { exe: &exe, sources: &want, prep: &prep, hdd0: Some(&hdd0), title: &title, key: None };
        let d = decrypt_within(&d, watchdog, log, step)?;
        if let Some(made) = d["files"].get(&archive.out_name).and_then(Value::as_str) {
            replace(made, &psarc).at(made)?;
        }
        problems = d["problems"].clone();
    }
    let ok = problems.as_array().is_some_and(Vec::is_empty);
    r.set("problems", problems);
    r.set("status", if ok { "ok" } else { "failed" });
    if ok {
        r.set("eboot", have);
        if !edat.is_empty() {
            r.set("psarc", psarc.as_str());
        } else if let Some(p) = in_game {
            r.set("psarc", p);
        }
        if pending && !isfile(&psarc) {
            r.set("pending", "key");
        }
    }
    Ok(r)
}

// ----------------------------------------------------------------------------------------------------- command line
fn lines(res: &Dict) -> Vec<String> {
    let mut out = vec![format!("status={}", res.text("status"))];
    for k in ["root", "source", "title", "game", "edat", "eboot", "psarc", "pending"] {
        if res.truthy(k) {
            out.push(format!("{k}={}", res.text(k)));
        }
    }
    let list = |k: &str| res.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    if res.truthy("exe") {
        out.push(format!("exe={}", list("exe").iter().map(py_str).collect::<Vec<_>>().join(" ")));
    }
    out.extend(list("problems").iter().map(|p| format!("problem={}|{}", py_str(&p["code"]), py_str(&p["text"]))));
    out
}

pub fn main(argv: &[String]) -> i32 {
    let about = "Use my RPCS3 install: find Killzone HD (NPUA80856, or the EU edition NPEA00418) in the player's RPCS3, \
                 and make the decrypted files the port needs (EBOOT.elf and data_ps3.psarc) by asking that same RPCS3.";
    let spec = Spec::new("vekta rpcs3-import", about)
        .flag("--detect", "only whether there is an RPCS3")
        .flag("--resolve", "what it has for the port")
        .flag("--prepare", "make the decrypted files")
        .exclusive(3, true)
        .opt("--rpcs3", "RPCS3's folder (default: the usual places)")
        .opt("--exe", "the RPCS3 program (default: found from the folder, PATH, AppImages, the Flatpak)")
        .opt("--work", "with --prepare: the port's work folder (the files go to WORK/prep)")
        .opt("--out", "write the key=value lines here (UTF-8 with a BOM) instead of stdout");
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let work = a.get("--work").unwrap_or("");
    if a.has("--prepare") && work.is_empty() {
        return spec.error("--prepare needs --work");
    }
    let (hint, exe) = (a.get("--rpcs3"), a.get("--exe"));
    let res = if a.has("--detect") {
        detect(hint)
    } else if a.has("--resolve") {
        resolve(hint, exe)
    } else {
        signals::catch(false); // Ctrl+C stops RPCS3 too, and the copies go
        match prepare(work, hint, exe, &mut |line| crate::errln!("{line}"), &mut |_, _, _| {}) {
            Ok(r) => r,
            Err(e) if e.name == "KeyboardInterrupt" => return 130,
            Err(e) => {
                crate::errln!("{}: {e}", e.name);
                return 1;
            }
        }
    };
    let text = lines(&res).join("\n");
    if let Some(out) = a.get("--out").filter(|o| !o.is_empty()) {
        // written aside and renamed: the setup polls for the file and must never read half of it
        if let Err(e) = write_out(out, &format!("{text}\n")).at(out) {
            crate::errln!("{}: {e}", e.name);
            return 1;
        }
    } else {
        crate::outln!("{text}");
    }
    i32::from(res.text("status") != "ok")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpcs3_locate::tests::{Tmp, sfo};
    use std::hash::{BuildHasher, Hasher};

    /// A key made now: no key value is in this file.
    fn random_key() -> String {
        let r = || std::hash::RandomState::new().build_hasher().finish();
        format!("{:016X}{:016X}", r(), r())
    }
    fn spec(names: (&str, &str), body: &[u8]) -> FileSpec {
        let (size, sha) = (body.len() as u64, sha256_hex(body));
        FileSpec { in_name: names.0.into(), out_name: names.1.into(), size, sha }
    }
    fn codes(r: &Dict) -> Vec<&str> {
        r["problems"].as_array().unwrap().iter().map(|p| p["code"].as_str().unwrap()).collect()
    }
    fn quiet() -> impl FnMut(usize, usize, &str) {
        |_, _, _| {}
    }

    #[test]
    fn keys_and_licences() {
        let key = random_key();
        let text = format!("é {} and {}é{}", key, key.to_lowercase(), &key[1..]);
        assert_eq!(redact_key(&text, &key), format!("é <key> and <key>é{}", &key[1..]));
        assert_eq!(redact_key("x", ""), "x");
        let t = Tmp::new("edat");
        for (n, head, want) in [
            ("a", &b"NPD\0\0\0\0\x04\0\0\0\x03."[..], Some(3)),
            ("b", b"NPD\0\0\0\0\x04\0\0\0", None),
            ("c", &[0; 40], None),
        ] {
            assert_eq!(edat_license(&t.file(n, head)), want);
        }
        assert!(needs_game_key(&t.at("a")) && !needs_rap(&t.at("a")) && edat_license(&t.at("none")).is_none());
    }
    #[test]
    fn what_rpcs3_gets() {
        let mut e = Env::default();
        for (k, v) in
            [("PATH", "C:\\Other\\runtime\\bin"), ("SYSTEMROOT", "C:\\Windows"), ("USERPROFILE", "D:\\Profile")]
        {
            e.set(k, v);
        }
        e.0.insert("Path".into(), "C:\\Other\\runtime\\bin".into());
        let w = env_for("cfg", e.clone(), true);
        assert_eq!(w.text("PATH"), "C:\\Windows\\System32;C:\\Windows;C:\\Windows\\System32\\Wbem");
        assert!(!w.0.contains_key("Path") && w.text("USERPROFILE") == "D:\\Profile");
        assert_eq!(w.text("RPCS3_CONFIG_DIR"), format!("cfg{SEP}"));
        let l = env_for("/c", e, false);
        assert_eq!(
            (l.text("PATH"), l.text("XDG_CONFIG_HOME")),
            ("C:\\Other\\runtime\\bin", join2("/c", "config").as_str())
        );
        let flat = ["flatpak", "run", FLATPAK_ID].map(String::from);
        assert_eq!(
            argv_for(&flat, "/w/prep/rpcs3", "/w/in/x")[2..],
            [
                "--filesystem=/w/prep",
                "--command=env",
                FLATPAK_ID,
                "XDG_CONFIG_HOME=/w/prep/rpcs3/config",
                "XDG_CACHE_HOME=/w/prep/rpcs3/cache",
                "rpcs3",
                "--decrypt",
                "/w/in/x"
            ]
        );
    }
    #[test]
    fn editions() {
        let (e, p) = files_for(EU_TITLE);
        assert_eq!((e.size, e.sha.as_str(), p.size, p.sha.as_str()), {
            let ed = &edition::EU;
            (ed.eboot.0, ed.eboot.1, ed.psarc.0, ed.psarc.1)
        });
        assert_eq!(files_for(EU_DISC_TITLE), files_for(EU_TITLE));
        assert_eq!(files_for(TITLE).1.out_name, "data_ps3.psarc.edat.unedat");
        assert!(help("wrong_file").starts_with("RPCS3 made the file") && help("nothing").is_empty());
    }
    #[test]
    fn a_portable_two_folders_down() {
        let t = Tmp::new("nested");
        let deep = join!(t.0, "Games", "PS3", "rpcs3-v0.0.28-15171-c0e97b4e_win64");
        t.file("Games/PS3/rpcs3-v0.0.28-15171-c0e97b4e_win64/rpcs3.exe", b"MZ");
        t.file("Games/PS3/RPCS3 with no program/x", b"");
        assert_eq!(nested_in(std::slice::from_ref(&t.0)), [deep]);
        assert!(nested_in(&[t.at("Games")]).is_empty(), "only two folders down");
    }
    /// The game folder is outside the RPCS3 folder (vfs.yml puts dev_hdd0 elsewhere): given as the hint, it finds the
    /// RPCS3 that has that very folder, and no other.
    #[test]
    fn the_rpcs3_of_a_game_folder() {
        let t = Tmp::new("elsewhere");
        let param = sfo(&[("APP_VER", "01.00"), ("CATEGORY", "HG"), ("TITLE_ID", TITLE)]);
        for f in ["PARAM.SFO", "USRDIR/EBOOT.BIN", "USRDIR/data_ps3.psarc.edat"] {
            t.file(&format!("PS3/game/{TITLE}/{f}"), &param);
        }
        t.file(&format!("other/{TITLE}/PARAM.SFO"), &param);
        t.file("rpcs3cfg/config/vfs.yml", format!("/dev_hdd0/: {}/\n", t.at("PS3")).as_bytes());
        let game = join!(t.at("PS3"), "game", TITLE);
        let nested = || vec![t.at("rpcs3cfg")];
        assert_eq!((rpcs3_root_of(&game), game_of(&game)), (None, Some(normcase(&realpath(&game)))));
        let r = resolve_in(Some(&game), None, &nested);
        assert_eq!((r.text("root"), r.text("game")), (t.at("rpcs3cfg").as_str(), game.as_str()));
        assert_eq!(detect_in(Some(&game), &nested).text("status"), "ok");
        let other = join!(t.at("other"), TITLE);
        assert_ne!(resolve_in(Some(&other), None, &nested).text("status"), "ok");
        // neither RPCS3 nor a game folder: refused, not swapped for another RPCS3
        let r = resolve_in(Some(&t.at("nowhere")), None, &nested);
        assert_eq!((r.text("status"), codes(&r)), ("not_found", vec!["not_rpcs3"]));
        assert_eq!(detect_in(Some(&t.at("nowhere")), &nested).text("status"), "not_found");
        assert_eq!(game_field(&game).get("problem"), Some(&Value::Null));
    }
    #[test]
    fn the_recorded_program() {
        let t = Tmp::new("record");
        assert_eq!(recorded_exe(&t.0), None);
        let exe = vec![t.file("rpcs3", b"x"), "é".to_string()];
        record_exe(&t.0, &exe).unwrap();
        assert_eq!(recorded_exe(&t.0), Some(exe));
        for bad in ["[]", "[1]", "{}", "nothing", "[\"/no/such/program\"]"] {
            t.file(EXE_RECORD, bad.as_bytes());
            assert_eq!(recorded_exe(&t.0), None, "{bad}");
        }
    }

    #[cfg(unix)]
    mod with_a_stand_in {
        use super::*;
        const PLAIN: &str = "plain archive";

        /// A stand-in RPCS3: "$2" is the --decrypt input, "$out" what RPCS3 would make.
        fn rpcs3(t: &Tmp, name: &str, body: &str) -> String {
            use std::os::unix::fs::PermissionsExt;
            let head = "#!/bin/sh\nin=$2\ncase $in in *.edat) out=$in.unedat;; *) out=${in%.BIN}.elf;; esac\n";
            let p = t.file(name, (head.to_string() + body).as_bytes());
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        }
        /// An RPCS3 folder with the game: licence type 2 (a Store copy) or 3 (the disc's package).
        fn install(t: &Tmp, body: &str, licence: u8) -> String {
            let game = format!("RPCS3/dev_hdd0/game/{TITLE}");
            t.file("RPCS3/config/games.yml", b"");
            t.file(&format!("{game}/PARAM.SFO"), &sfo(&[("APP_VER", "01.00"), ("TITLE_ID", TITLE)]));
            t.file(&format!("{game}/USRDIR/EBOOT.BIN"), b"SCE\0");
            t.file(&format!("{game}/USRDIR/data_ps3.psarc.edat"), &[b"NPD\0\0\0\0\x04\0\0\0", &[licence][..]].concat());
            t.file("RPCS3/dev_hdd0/home/00000001/exdata/UP9000-NPUA80856_00-MADEUP.rap", b"x");
            t.file("RPCS3/dev_hdd0/home/00000001/exdata/UP9000-TEST00000_00-OTHER.rap", b"y");
            rpcs3(t, "RPCS3/rpcs3", body);
            t.at("RPCS3")
        }
        fn specs(eboot: &'static [u8]) -> impl Fn(&str) -> (FileSpec, FileSpec) {
            move |_| (spec(EBOOT, eboot), spec(PSARC, PLAIN.as_bytes()))
        }
        fn run(t: &Tmp, root: &str, s: &dyn Fn(&str) -> (FileSpec, FileSpec)) -> (Dict, Vec<String>) {
            let mut said = vec![];
            let mut say = |l: &str| said.push(l.to_string());
            let r = prepare_with(&t.at("work"), Some(root), None, s, WATCHDOG, &mut say, &mut quiet()).unwrap();
            (r, said)
        }
        const MAKE: &str = "ls $XDG_CONFIG_HOME/rpcs3/dev_hdd0/home/00000001/exdata >>$0.log; echo $in >>$0.log
case $in in *.edat) printf 'plain archive' >$out;; *) printf 'plain eboot' >$out;; esac";

        #[test]
        fn a_store_copy() {
            let t = Tmp::new("store");
            let root = install(&t, MAKE, 2);
            let prep = t.at("work/prep");
            for turn in 0..2 {
                let (r, said) = run(&t, &root, &specs(b"plain eboot"));
                assert_eq!(r.text("status"), "ok", "{said:?}");
                assert_eq!(r.text("psarc"), join2(&prep, PSARC_NAME));
                assert_eq!(read_text(r.text("psarc")).unwrap(), PLAIN);
                assert_eq!(said.is_empty(), turn == 1, "the second run keeps the files: {said:?}");
                assert!(lines(&r).contains(&format!("eboot={prep}/EBOOT.elf")));
            }
            let log = read_text(&t.at("RPCS3/rpcs3.log")).unwrap();
            let rap = "UP9000-NPUA80856_00-MADEUP.rap";
            assert_eq!(log, format!("{rap}\n{prep}/in/EBOOT.BIN\n{rap}\n{prep}/in/data_ps3.psarc.edat\n"));
            assert!(!exists(&join2(&prep, "in")) && !exists(&join2(&prep, "rpcs3")));
            assert_eq!(read_text(&t.at(&format!("RPCS3/dev_hdd0/home/00000001/exdata/{rap}"))).unwrap(), "x");
        }
        #[test]
        fn the_disc_package_waits_for_its_key() {
            let t = Tmp::new("pending");
            let root = install(&t, MAKE, 3);
            let (r, said) = run(&t, &root, &specs(b"plain eboot"));
            assert_eq!((r.text("status"), r.text("pending")), ("ok", "key"));
            assert!(!exists(r.text("psarc")) && said[0].contains("made after the build"));
            assert_eq!(recorded_exe(&t.at("work/prep")), Some(vec![join2(&root, "rpcs3")]));
        }
        #[test]
        fn a_store_copy_with_no_licence() {
            let t = Tmp::new("norap");
            let root = install(&t, "exit 0", 1);
            fs::remove_dir_all(t.at("RPCS3/dev_hdd0/home")).unwrap();
            let (r, _) = run(&t, &root, &specs(b""));
            assert_eq!((r.text("status"), codes(&r)), ("failed", vec!["no_license", "no_license"]));
            assert!(!r.contains_key("eboot") && !r.contains_key("psarc"));
        }

        fn decrypt_edat(t: &Tmp, exe: String, key: Option<&str>, secs: u64) -> (Res<Dict>, Vec<String>) {
            let src = (t.file("src.edat", b"NPD\0 key test"), spec(PSARC, PLAIN.as_bytes()));
            let prep = t.at("work/prep");
            let d = Decrypt { exe: &[exe], sources: &[src], prep: &prep, hdd0: None, title: TITLE, key };
            let mut said = vec![];
            let mut say = |l: &str| said.push(l.to_string());
            let r = decrypt_within(&d, Duration::from_secs(secs), &mut say, &mut quiet());
            (r, said)
        }
        /// Every file under d, in one text.
        fn all_text(d: &str) -> String {
            walk(d).iter().flat_map(|(d, _, f)| f.iter().map(move |f| read_text(&join2(d, f)).unwrap())).collect()
        }
        /// The key goes on RPCS3's input; what RPCS3 prints reaches the log without it, no file holds it, and neither
        /// its arguments nor its environment do.
        #[test]
        fn the_games_key() {
            let t = Tmp::new("key");
            let key = random_key();
            // the stand-in keeps only a hash of the key it wants
            let exe = rpcs3(
                &t,
                "rpcs3",
                &format!(
                    "echo Enter KLIC of x; read -r k; echo read $k and $(echo $k | tr A-F a-f); printf %s \"no newline $k\"
case \"$* $(env)\" in *$k*) echo leaked;; esac
[ \"$(printf %s $k | sha256sum | cut -c1-64)\" = {} ] && printf 'plain archive' >$out; read -r k || echo end of file",
                    sha256_hex(key.as_bytes())
                ),
            );
            let (r, said) = decrypt_edat(&t, exe.clone(), Some(&key), 30);
            let r = r.unwrap();
            assert!(r.truthy("ok") && isfile(r["files"][PSARC.1].as_str().unwrap()), "{r:?}");
            let log = read_text(&t.at("work/prep/rpcs3-decrypt.log")).unwrap();
            assert_eq!(log, "Enter KLIC of x\nread <key> and <key>\nno newline <key>end of file\n");
            assert_eq!(said[0], "rpcs3: the game's own key opens this file: no licence is needed");
            let seen = (all_text(&t.0) + &said.join("\n") + &format!("{r:?}")).to_uppercase();
            assert!(!seen.contains(&key));
            let (r, _) = decrypt_edat(&t, exe, Some(&"0".repeat(32)), 30);
            assert_eq!(codes(&r.unwrap()), ["decrypt_failed"]);
        }
        #[test]
        fn the_watchdog() {
            let t = Tmp::new("hang");
            let (r, said) = decrypt_edat(&t, rpcs3(&t, "rpcs3", "sleep 60"), None, 1);
            assert_eq!(codes(&r.unwrap()), ["decrypt_failed"]);
            assert_eq!(said.last().unwrap(), "rpcs3: exit -15 (stopped after 1 s without the file)");
        }
        #[test]
        fn a_program_that_does_not_start() {
            let t = Tmp::new("nostart");
            let (r, _) = decrypt_edat(&t, t.at("nothing"), Some(&random_key()), 1);
            assert_eq!(r.unwrap_err().name, "FileNotFoundError");
            assert!(!exists(&t.at("work/prep/in")) && !exists(&t.at("work/prep/rpcs3")));
        }
        #[test]
        fn a_result_signed_again() {
            let t = Tmp::new("resigned");
            fn elf(sdk: u32) -> Vec<u8> {
                let mut b = vec![0u8; 0x9C];
                b[..6].copy_from_slice(b"\x7fELF\x02\x02");
                b[0x27] = 0x40; // the program headers, 0x38 bytes each, one of them
                b[0x37] = 0x38;
                b[0x39] = 1;
                b[0x40..0x44].copy_from_slice(&0x60000001u32.to_be_bytes());
                b[0x4F] = 0x78;
                b[0x67] = 0x24;
                b[0x7C..0x80].copy_from_slice(&0x13BCC5F6u32.to_be_bytes());
                b[0x84..0x88].copy_from_slice(&sdk.to_be_bytes());
                b
            }
            let tested = elf(edition::SDK_VERSION);
            t.file("resigned.elf", &elf(0x0033_0001));
            let exe = rpcs3(&t, "rpcs3", &format!("cp {} $out", t.at("resigned.elf")));
            let src = [(t.file("E", b"SCE"), spec(EBOOT, &tested))];
            let prep = t.at("prep");
            let d = Decrypt { exe: &[exe], sources: &src, prep: &prep, hdd0: None, title: EU_DISC_TITLE, key: None };
            let mut said = vec![];
            let r = decrypt(&d, &mut |l| said.push(l.to_string()), &mut quiet()).unwrap();
            assert!(r.truthy("ok"), "{said:?}");
            assert_eq!(fs::read(t.at("prep/EBOOT.elf")).unwrap(), tested);
            assert!(said.last().unwrap().contains("signed again") && said.last().unwrap().contains("3.30"));
        }
        /// flatpak run ends at SIGTERM; an RPCS3 left in its sandbox that does not is ended too.
        #[test]
        fn the_flatpaks_sandbox() {
            let mut p = Cmd::new(&["sh", "-c", "(trap '' TERM; echo ready; sleep 60; sleep 60) & wait"])
                .session()
                .stdout(Out::Pipe)
                .spawn()
                .unwrap();
            let mut out = p.out.take().unwrap();
            let mut b = [0u8; 6];
            out.read_exact(&mut b).unwrap();
            p.argv = ["flatpak", "run"].map(String::from).to_vec();
            let t0 = Instant::now();
            stop(&mut p);
            out.read_to_end(&mut vec![]).unwrap(); // its end comes when nothing holds the pipe any more
            assert!(t0.elapsed() < Duration::from_secs(20));
        }
        #[test]
        fn never_over_the_players_file() {
            let t = Tmp::new("place");
            let (src, dst) = (t.file("a", b"the player's"), t.at("b"));
            place(&src, &dst).unwrap();
            assert_eq!(place(&src, &dst).unwrap_err().name, "FileExistsError");
            assert_eq!(read_text(&src).unwrap(), "the player's");
        }
    }

    /// tools/tests/test_console_feed.py's checks. FAKE_RPCS3: fake_rpcs3_console.exe (tools/tests/fake_rpcs3_console.c,
    /// -mwindows); VEKTA_BIN: this program's vekta.exe. Without them there is nothing to run.
    #[cfg(windows)]
    #[test]
    fn a_key_through_the_hidden_console() {
        let (Ok(fake), Ok(_)) = (std::env::var("FAKE_RPCS3"), std::env::var("VEKTA_BIN")) else { return };
        let t = Tmp::new("feed");
        let run = |name: &str, key: &str, secs: u64| {
            let src = t.file(&format!("{name}/data_ps3.psarc.edat"), b"");
            let (prep, out, logp) = (t.at(name), format!("{src}.unedat"), t.at(&format!("{name}.log")));
            let log = File::create(&logp).unwrap();
            let t0 = Instant::now();
            let secs = Duration::from_secs(secs);
            let exe = [fake.clone()];
            let r = run_one(&exe, &join2(&prep, "rpcs3"), &src, &out, &prep, &log, secs, Some(key)).unwrap();
            let pid: u32 = read_text(&format!("{src}.pid")).unwrap().trim().parse().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            assert!(!running(pid), "{name}: RPCS3 has ended");
            (r, read_text(&out).unwrap_or_default(), read_text(&logp).unwrap(), t0.elapsed(), src)
        };
        let key = random_key();
        let (r, got, log, _, src) = run("good", &key, 60);
        assert_eq!((r, got == key), ((0, false), true), "{log}");
        assert!(log.contains("Enter KLIC of data_ps3.psarc.edat"), "{log}");
        assert!(log.contains(&format!("Decrypted {src} -> {src}.unedat")), "a wide line is one line: {log}");
        assert!(!log.to_uppercase().contains(&key) && !log.contains("<key>"));
        let (r, got, log, took, _) = run("wrong", "not-a-key", 60);
        assert!(!r.1 && got.is_empty() && log.contains("retrying") && took < Duration::from_secs(30), "{log}");
        // SAFETY: the only test that sets or needs this name
        unsafe { std::env::set_var("FAKE_RPCS3_HANG", "1") };
        let (r, ..) = run("hang", &key, 5);
        assert!(r.1, "the watchdog's stop ends the RPCS3 under console-feed");
        unsafe { std::env::remove_var("FAKE_RPCS3_HANG") };
    }
    #[cfg(windows)]
    fn running(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if h.is_null() {
                return false;
            }
            let r = WaitForSingleObject(h, 5000);
            CloseHandle(h);
            r == WAIT_TIMEOUT
        }
    }
}
