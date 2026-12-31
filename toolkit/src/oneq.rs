//! One question: "Where is your game?" (tools/release/oneq.py). Every way in (the first run's console, the launcher's
//! first start on Windows and on Linux without a terminal, the Windows setup and RecompLauncher's game field) asks only
//! this, answered by pointing at a folder, a .pkg or an .iso; the port works out what kind of copy it is.
//!
//! The flow (`choose`): look for a copy first, only where the port already looks (`intake::find`: RPCS3's usual places,
//! its games.yml, the root of each drive for a PS3 disc; never Downloads, the Desktop or a whole disk); exactly one copy
//! found is offered as the answer. Two extra ways out of the question: "I don't know what to pick" (`HELP_ROWS`) and
//! "Advanced" (decrypted files, or an RPCS3 kept in another place). The answer goes to `intake::identify`; a PlayStation
//! Store package without its .rap beside it asks for the .rap. Then one confirmation: the edition found, what is
//! downloaded (the official RPCS3, only when the copy needs it and it is not already in work/), the space needed and
//! free, a time estimate from this PC's cores and memory and the PC check's warnings with their fixes (`precheck`).
//!
//! The doors: `ConsoleUi` (firstrun --interactive), `WinUi` (small windows of the system's own, winform.rs), `LinuxUi`
//! (zenity or kdialog, when the launcher starts with no terminal: the Steam Deck, a file manager, a desktop shortcut)
//! and the setup program (it runs `find` and `check` and reads their key=value lines). `pick_ui` chooses.
//!
//! `check` and `find` print key=value lines, one per line (`line=` and `copy=` repeat), the first `oneq=1`, the last
//! `result=ok|problem`; --out writes them to a file in one rename, UTF-8 with a byte order mark, for the setup.
use crate::precheck::Item;
use crate::proc::{Cmd, Env, In, Out, Proc, getenv, which};
use crate::{args, errln, firstrun, intake, join, outln, precheck, py::*, rpcs3_disc, stop};
use serde_json::Value;
use std::io::{self, BufRead, Write};
use std::time::Duration;

// ------------------------------------------------------------------------------------------------- the words
const QUESTION: &str = "Where is your game?";
const QUESTION_HINT: &str = "Pick a folder, a .pkg file or an .iso file.";
const HELP: &str = "I don't know what to pick";
const ADVANCED: &str = "Advanced";
/// What to pick for each kind of copy the port takes (docs/INSTALL.md has the same list).
const HELP_ROWS: [(&str, &str); 6] = [
    (
        "Killzone HD installed in RPCS3",
        "It is found by itself. If it was not, pick your RPCS3 folder (where rpcs3.exe is).",
    ),
    (
        "The Killzone Trilogy disc, copied to this PC",
        "The disc's folder (it has PS3_EXTRA in it), or the file DATA000.PKG.",
    ),
    ("The European Killzone HD disc (BCES-01743)", "The disc's folder (it has PS3_GAME in it)."),
    ("A disc image", "The .iso file."),
    (
        "A PlayStation Store download",
        "The .pkg file. If its .rap licence file is not in the same folder, you are asked for it.",
    ),
    ("A game folder copied from a PS3", "That folder (it has PARAM.SFO and USRDIR in it)."),
];
const HELP_FOOT: &str = "Not sure? Pick the top folder of your copy. You see what was found before anything happens.";
const ADVANCED_ROWS: [&str; 2] =
    ["My RPCS3 is in another place", "I have decrypted files (EBOOT.elf and data_ps3.psarc)"];
const RAP_QUESTION: &str = "This is a PlayStation Store package. Pick its licence file (.rap).";
const EDITIONS: [(&str, &str); 3] = [
    ("us", "Killzone HD, USA edition"),
    ("eu", "Killzone HD, European edition"),
    ("trilogy-us", "Killzone HD from the Killzone Trilogy disc (USA)"),
];
/// The confirmation's "Found:" line: the edition in short, then where the copy is (WHERE by kind; an installed game
/// that the player's own RPCS3 reads, need_rpcs3=0, is "installed in your RPCS3").
const FOUND: [(&str, &str); 3] = [
    ("us", "Killzone HD (USA)"),
    ("eu", "Killzone HD (Europe)"),
    ("trilogy-us", "Killzone HD (USA, from the Killzone Trilogy disc)"),
];
const WHERE: [(&str, &str); 9] = [
    ("installed", "in a game folder"),
    ("disc-us", "in a copy of the disc"),
    ("disc-eu", "in a copy of the disc"),
    ("pkg", "in a .pkg file"),
    ("pkg-store", "in a .pkg file"),
    ("iso", "in a disc image (.iso)"),
    ("rpcs3-listed", "in your RPCS3's game list"),
    ("decrypted", "in your decrypted files"),
    ("saved", "in the files you used last time"),
];
/// The first install's time, measured: a fast Windows PC 238 s (2026-11-21; 7 check, 49 lift, 60 data, 121 compile),
/// the Linux desktop (VADER) 5 to 7 minutes, a Steam Deck about 20 minutes (#209: 4 cores, so 4 jobs) and a VM with 4
/// cores, 8 GB and a hard disk 22 to 24 minutes (#134: one job). By the jobs firstrun would run (jobs_for: physical
/// cores, 1.5 GB of free memory each): (at least this many jobs, fewest minutes, most minutes).
const ESTIMATES: [(usize, u32, u32); 4] = [(8, 4, 8), (4, 8, 20), (2, 15, 25), (1, 20, 30)];
/// rpcs3.exe is Windows' name; on Linux RPCS3 keeps its settings (games.yml, vfs.yml) in a folder of their own, hidden
/// in the file pickers.
const RPCS3_WHERE: (&str, &str) =
    ("where rpcs3.exe is", "usually .config/rpcs3 in your home folder; Ctrl+H shows hidden folders");

fn help_text(windows: bool) -> String {
    let mut l = vec![format!("{HELP}:"), String::new()];
    for (what, pick) in HELP_ROWS {
        let pick = if windows { pick.to_string() } else { pick.replace(RPCS3_WHERE.0, RPCS3_WHERE.1) };
        l.push(format!("- {what}: {pick}"));
    }
    l.extend([String::new(), HELP_FOOT.to_string()]);
    l.join("\n")
}
fn named<'a>(table: &[(&str, &'a str)], k: &str) -> Option<&'a str> {
    table.iter().find(|r| r.0 == k).map(|r| r.1)
}

// ---------------------------------------------------------------------------------------------------- the copies
/// An answer's yes: intake gives 1, true or their texts.
fn flag(v: Option<&Value>) -> bool {
    v.is_some_and(|v| matches!(strip(&py_str(v)).to_lowercase().as_str(), "1" | "true" | "yes"))
}
/// The copies `intake::find` sees (only where the port already looks), usable ones only.
fn find_copies(hint: Option<&str>) -> Vec<Dict> {
    let mut found = intake::find(hint.filter(|h| !h.is_empty()), None);
    found.retain(|f| {
        f.get("result").is_none_or(|r| r == "ok")
            && f.truthy("path")
            && !matches!(f.text("kind"), "unknown" | "missing" | "iso-encrypted")
    });
    found
}
/// `intake::identify`; work lets it leave out a copy to work/ that is not needed (the copy already on work/'s drive).
fn identify(path: &str, rap: Option<&str>, work: &str) -> Dict {
    let mut r = intake::identify(path, rap.filter(|s| !s.is_empty()), Some(work).filter(|s| !s.is_empty()));
    if !r.contains_key("path") {
        r.set("path", path);
    }
    r
}
/// A PlayStation Store copy whose licence (.rap) was not found: intake answers result=problem, code=no_rap,
/// need_rap=1 (an answer that is ok but still needs the .rap is taken the same way).
fn needs_rap(ident: &Dict) -> bool {
    flag(ident.get("need_rap")) && (ident.text("result") == "ok" || ident.text("code") == "no_rap")
}
/// firstrun's options for a copy the question took.
fn copy_args(ident: &Dict, rap: Option<&str>) -> Vec<String> {
    let mut a = vec!["--copy".to_string(), ident.text("path").to_string()];
    let rap = rap.unwrap_or_else(|| ident.text("rap"));
    if !rap.is_empty() {
        a.extend(["--rap".to_string(), rap.to_string()]);
    }
    a
}
fn edition_text(ident: &Dict) -> String {
    let name = named(&EDITIONS, ident.text("edition")).unwrap_or("Killzone HD");
    if ident.truthy("title") { format!("{name} ({})", ident.text("title")) } else { name.to_string() }
}
/// The Windows window's line above the question about the copies found (the setup says the same).
fn found_note(found: &[Dict]) -> String {
    match found {
        [] => String::new(),
        [f] => {
            let what = named(&EDITIONS, f.text("edition")).unwrap_or(if f.text("kind") == "saved" {
                "the files you used last time"
            } else {
                "Killzone HD"
            });
            format!("Found on this PC: {what}. Press Next to use it, or pick another copy.\n")
        }
        _ => format!("Found {} copies on this PC: open the list to choose one.\n", found.len()),
    }
}
/// One line for a copy in a list: the edition and the path.
fn label(ident: &Dict) -> String {
    format!("{}: {}", edition_text(ident), ident.text("path"))
}

// ---------------------------------------------------------------------------------------------- the confirmation
/// Bytes of the official RPCS3 download this copy needs (intake's need_rpcs3, and not yet in work/), else 0.
fn rpcs3_download(work: &str, ident: &Dict) -> u64 {
    if flag(ident.get("need_rpcs3")) && rpcs3_disc::installed_exe(work).is_none() { rpcs3_disc::pin_size() } else { 0 }
}
fn windows_build() -> u32 {
    #[cfg(windows)]
    return crate::win::os_version().2;
    #[cfg(not(windows))]
    0
}
/// Bytes of 7-Zip's 7zr.exe that the RPCS3 download brings along on this PC, else 0: Windows 10 (Windows 11's own tar
/// opens RPCS3's .7z) with no 7-Zip installed and no 7zr.exe in work/ yet (rpcs3_disc::fetch, #202).
fn sevenzr_download(work: &str, windows: bool, build: u32, seven_zip: impl Fn() -> bool) -> u64 {
    let (ver, _, size, _) = rpcs3_disc::SEVENZR;
    if !windows || build >= 22000 || seven_zip() || isfile(&join!(work, "toolchain-cache", "7zr", ver, "7zr.exe")) {
        return 0;
    }
    size
}
/// (physical cores, free memory in bytes, the build's jobs): what firstrun would use.
type Machine = (usize, Option<u64>, usize);
fn machine() -> Machine {
    let cores = firstrun::physical_cores()
        .filter(|n| *n > 0)
        .or_else(|| std::thread::available_parallelism().ok().map(|n| n.get()))
        .unwrap_or(1);
    let free = firstrun::available_ram();
    let jobs = firstrun::env_jobs(&Env::os()).unwrap_or_else(|| firstrun::jobs_for(free, Some(cores)));
    (cores, free, jobs)
}
/// (fewest, most) minutes for the first install with this many build jobs (ESTIMATES).
fn estimate(jobs: usize) -> (u32, u32) {
    let e = ESTIMATES.iter().find(|e| jobs >= e.0).unwrap_or(&ESTIMATES[3]);
    (e.1, e.2)
}
fn estimate_line((cores, free, jobs): Machine) -> String {
    let (lo, hi) = estimate(jobs);
    let mem = match free {
        Some(f) if f > 0 => format!(", {:.0} GB of free memory", f as f64 / GIB as f64),
        _ => String::new(),
    };
    format!(
        "Time: about {lo} to {hi} minutes on this PC ({cores} cores{mem}). Longer on a hard disk. You can stop and go \
         on later."
    )
}
/// One unit for every size shown, the PC check's: "GB" as Windows' Explorer counts them.
fn gb(n: u64) -> String {
    format!("{:.1} GB", n as f64 / GIB as f64)
}
/// "Found: Killzone HD (USA, from the Killzone Trilogy disc), in a .pkg file."
fn found_line(ident: &Dict) -> String {
    let kind = ident.text("kind");
    let place = if kind == "installed" && !flag(ident.get("need_rpcs3")) {
        "installed in your RPCS3"
    } else {
        named(&WHERE, kind).unwrap_or("")
    };
    let what = named(&FOUND, ident.text("edition")).unwrap_or("Killzone HD");
    if place.is_empty() { format!("Found: {what}.") } else { format!("Found: {what}, {place}.") }
}
/// (lines, problems) for the confirmation: what was found, what is downloaded (only when download > 0), the space, the
/// time, then the PC check's warnings. problems are the lines that stop the install (a failed check, too little space
/// among them); the player fixes them and answers again. space: (bytes needed, bytes free) of the work folder's drive,
/// as the PC check's space item counted them. extra: more download lines (DLSS, the build tools).
fn confirmation(
    ident: &Dict,
    download: u64,
    space: Option<(u64, Option<u64>)>,
    machine: Option<Machine>,
    checks: &[Item],
    extra: &[String],
) -> (Vec<String>, Vec<String>) {
    let (mut lines, mut problems) = (vec![found_line(ident)], vec![]);
    if download > 0 {
        lines.push(format!(
            "Download: RPCS3, the PS3 emulator ({:.0} MB, from RPCS3's own GitHub releases). The port uses it to read \
             your game's files. It stays inside the port's folder.",
            download as f64 / 1e6
        ));
    }
    lines.extend_from_slice(extra);
    match space {
        Some((need, Some(free))) => lines.push(format!("Space: {} needed, {} free.", gb(need), gb(free))),
        Some((need, None)) => lines.push(format!("Space: about {} needed.", gb(need))),
        None => {}
    }
    lines.extend(machine.map(estimate_line));
    for c in checks.iter().filter(|c| c.status != "ok" && !c.fix.is_empty()) {
        let fail = c.status == "fail";
        let line = format!("{}{}", if fail { "Problem: " } else { "Warning: " }, c.fix);
        lines.push(line.clone());
        if fail {
            problems.push(line);
        }
    }
    (lines, problems)
}
/// `confirmation` for this PC: the download, the free space in work/, the time and the PC check.
fn summarise(root: &str, work: &str, ident: &Dict, extra: &[String]) -> (Vec<String>, Vec<String>) {
    // intake's bytes for the copy's route; the PC check adds the build's
    let need = strip(&ident.get("need_bytes").map(py_str).unwrap_or_default()).parse().unwrap_or(0);
    let download = rpcs3_download(work, ident);
    let seven_zip = || !rpcs3_disc::seven_zip_exes().is_empty();
    let seven = if download > 0 { sevenzr_download(work, WINDOWS, windows_build(), seven_zip) } else { 0 };
    let mut more = vec![];
    if seven > 0 {
        more.push(format!(
            "Download: 7zr.exe, 7-Zip's small unpacker ({:.1} MB, from 7-Zip's own GitHub releases). It unpacks RPCS3 \
             on this PC. It stays inside the port's folder.",
            seven as f64 / 1e6
        ));
    }
    more.extend_from_slice(extra);
    let checks = precheck::check(root, work, Some(ident.text("path")), Some(need), false);
    let space = checks.iter().find(|c| c.item == "space").and_then(|c| Some((c.need.filter(|n| *n > 0)?, c.free)));
    confirmation(ident, download, space, Some(machine()), &checks, &more)
}

// ----------------------------------------------------------------------------------------------------- the flow
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChoiceKind {
    /// --copy PATH [--rap FILE]
    Copy,
    /// --game, --eboot, --psarc: the decrypted files
    Files,
    /// The paths saved last time; no options.
    Saved,
}
/// What the player chose.
#[derive(Clone, Debug)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub ident: Dict,
    /// firstrun's options for it.
    pub args: Vec<String>,
    /// game, eboot and psarc, for Files.
    pub paths: Dict,
}
/// A window's progress: show(percent, label).
pub trait Progress {
    fn show(&mut self, pct: i64, label: &str);
    fn end(&mut self);
}
/// ConsoleUi, LinuxUi and WinUi.
pub trait Ui {
    /// The answer: a path, HELP or ADVANCED; None when the player quits.
    fn question(&mut self, found: &[Dict], default: &str) -> Option<String>;
    fn info(&mut self, text: &str, error: bool);
    fn confirm(&mut self, text: &str) -> bool;
    fn yes_no(&mut self, text: &str) -> bool;
    fn choose(&mut self, title: &str, options: &[&str]) -> Option<usize>;
    fn pick_folder(&mut self, title: &str) -> Option<String>;
    fn pick_file(&mut self, title: &str, exts: &[&str]) -> Option<String>;
    /// True once a window could not be shown (the caller then asks in a terminal), or once the console's input ended
    /// or Ctrl+C was pressed at a question (Python's EOFError and KeyboardInterrupt).
    fn failed(&self) -> bool {
        false
    }
    /// The progress window, for a UI that has one.
    fn progress(&mut self) -> Option<Box<dyn Progress>> {
        None
    }
}
fn dict(rows: &[(&str, Value)]) -> Dict {
    rows.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}
/// The answer for files that need no RPCS3 and no copy: kind "saved" or "decrypted".
fn ready_files(kind: &str, game: &str) -> Dict {
    dict(&[
        ("kind", kind.into()),
        ("result", "ok".into()),
        ("path", game.into()),
        ("need_bytes", 0.into()),
        ("need_rpcs3", 0.into()),
    ])
}
/// The paths saved by an earlier run (work/paths.env), as a found copy, when all three files are still there.
fn saved_copy(saved: Option<&Dict>) -> Option<Dict> {
    let s = saved?;
    ["game", "eboot", "psarc"].iter().all(|n| exists(s.text(n))).then(|| ready_files("saved", s.text("game")))
}
enum Advanced {
    /// Back to the question with nothing changed.
    Back,
    /// The search ran in another RPCS3: the new list of copies.
    Found(Vec<Dict>),
    Take(Choice),
}
/// The Advanced choices: RPCS3 in another place, or the decrypted files.
fn advanced(ui: &mut dyn Ui) -> Advanced {
    match ui.choose(ADVANCED, &ADVANCED_ROWS) {
        Some(0) => {
            let title = if WINDOWS {
                "Your RPCS3 folder (where rpcs3.exe is, or its config folder)".to_string()
            } else {
                format!("Your RPCS3 folder ({})", RPCS3_WHERE.1)
            };
            let Some(d) = ui.pick_folder(&title) else { return Advanced::Back };
            let more = find_copies(Some(&d));
            if more.is_empty() {
                let text = format!(
                    "No Killzone HD was found in the RPCS3 at {d}. Install the game in that RPCS3 first, or answer the \
                     question with your copy."
                );
                ui.info(&text, true);
                return Advanced::Back;
            }
            Advanced::Found(more)
        }
        Some(1) => decrypted(ui).map_or(Advanced::Back, Advanced::Take),
        _ => Advanced::Back,
    }
}
fn decrypted(ui: &mut dyn Ui) -> Option<Choice> {
    let game = ui.pick_folder("Your installed game folder (it has PARAM.SFO and USRDIR in it)")?;
    let eboot = ui.pick_file("Your decrypted EBOOT.elf", &["elf"])?;
    let psarc = ui.pick_file("Your decrypted data_ps3.psarc", &["psarc"])?;
    Some(Choice {
        kind: ChoiceKind::Files,
        ident: ready_files("decrypted", &game),
        args: ["--game", &game, "--eboot", &eboot, "--psarc", &psarc].map(String::from).to_vec(),
        paths: dict(&[("game", game.into()), ("eboot", eboot.into()), ("psarc", psarc.into())]),
    })
}
/// Asks the DLSS question with this UI: the confirmation's download line, or None.
pub type AskDlss<'a> = &'a mut dyn FnMut(&mut dyn Ui) -> Option<String>;
/// The path the player typed, pasted or picked: quotes around it are not part of it, but the name of a folder that is
/// there may start or end in one (intake reads it the same way).
fn given_path(got: &str) -> String {
    let whole = abspath(&expanduser(strip(got)));
    if exists(&whole) { whole } else { abspath(&expanduser(strip(got).trim_matches(QUOTES))) }
}
const QUOTES: [char; 2] = ['\'', '"'];

/// The question, its help and Advanced, the .rap when needed, then the confirmation: a Choice, or None when the player
/// quits. dlss: called once before the first confirmation (the DLSS question), returns a download line or None. extra:
/// download lines that always apply (the build tools on a source checkout).
pub fn choose(
    ui: &mut dyn Ui,
    root: &str,
    work: &str,
    hint: Option<&str>,
    saved: Option<&Dict>,
    mut dlss: Option<AskDlss>,
    extra: &[String],
) -> Option<Choice> {
    let mut found: Vec<Dict> = saved_copy(saved).into_iter().collect();
    found.extend(find_copies(hint));
    let mut extra = extra.to_vec();
    loop {
        let default = if let [f] = &found[..] { f.text("path").to_string() } else { String::new() };
        let got = ui.question(&found, &default)?;
        let choice = if got == HELP {
            ui.info(&help_text(WINDOWS), false);
            continue;
        } else if got == ADVANCED {
            match advanced(ui) {
                Advanced::Back => continue,
                Advanced::Found(f) => {
                    found = f;
                    continue;
                }
                Advanced::Take(c) => c,
            }
        } else {
            let path = given_path(&got);
            if let Some(f) = found.iter().find(|f| f.text("path") == path).filter(|f| f.text("kind") == "saved") {
                Choice { kind: ChoiceKind::Saved, ident: f.clone(), args: vec![], paths: Dict::new() }
            } else {
                let mut ident = identify(&path, None, work);
                let mut rap = None;
                if needs_rap(&ident) {
                    ui.info(RAP_QUESTION, false); // the system's file pickers do not show their title
                    rap = ui.pick_file(RAP_QUESTION, &["rap"]);
                    if rap.is_none() {
                        continue;
                    }
                    ident = identify(&path, rap.as_deref(), work);
                }
                if ident.text("result") != "ok" {
                    let other = format!("That is not a copy of Killzone HD the port can use. {HELP_FOOT}");
                    ui.info(Some(ident.text("message")).filter(|m| !m.is_empty()).unwrap_or(&other), true);
                    continue;
                }
                let args = copy_args(&ident, rap.as_deref());
                Choice { kind: ChoiceKind::Copy, ident, args, paths: Dict::new() }
            }
        };
        if let Some(ask) = dlss.take() {
            extra.extend(ask(ui).filter(|l| !l.is_empty()));
        }
        let (mut lines, problems) = summarise(root, work, &choice.ident, &extra);
        if !problems.is_empty() {
            lines.extend([String::new(), "Fix the problem above, then answer again.".to_string()]);
            ui.info(&lines.join("\n"), true);
            continue;
        }
        if ui.confirm(&lines.join("\n")) {
            return Some(choice);
        }
    }
}

// --------------------------------------------------------------------------------------------------------- the UIs
/// input(prompt): the line without its end; None when the input ended or Ctrl+C was pressed (with stop::catch on).
/// The line is read on a thread of its own: Rust's reader goes on reading after a Ctrl+C.
pub fn input(prompt: &str) -> Option<String> {
    crate::py::write_std(false, prompt, false);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let n = io::stdin().lock().read_until(b'\n', &mut b).unwrap_or(0);
        let _ = tx.send((n > 0).then_some(b));
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            // read_until gives a last line without its end too, as input() does
            Ok(line) => return line.map(|b| String::from_utf8_lossy(&b).trim_end_matches(['\n', '\r']).to_string()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if stop::seen() == 0 => {}
            Err(_) => return None,
        }
    }
}
/// ask=
type Ask = Box<dyn FnMut(&str) -> Option<String>>;
/// The question in a console: typed or pasted paths, numbers for the found copies.
struct ConsoleUi {
    ask: Ask,
    say: Box<dyn FnMut(&str)>,
    /// No more answers: nothing more is said, and the question answers None at once.
    ended: bool,
}
pub fn console_ui() -> Box<dyn Ui> {
    Box::new(ConsoleUi { ask: Box::new(input), say: Box::new(|t| outln!("{t}")), ended: false })
}
/// "2" for the second of n: its index.
fn numbered(got: &str, n: usize) -> Option<usize> {
    let i: usize = got.parse().ok().filter(|_| got.bytes().all(|b| b.is_ascii_digit()))?;
    (1..=n).contains(&i).then(|| i - 1)
}
impl ConsoleUi {
    fn ask(&mut self, prompt: &str) -> Option<String> {
        if self.ended {
            return None;
        }
        let got = (self.ask)(prompt);
        self.ended = got.is_none();
        got.map(|g| strip(&g).to_string())
    }
    fn say(&mut self, text: &str) {
        if !self.ended {
            (self.say)(text);
        }
    }
    fn path(&mut self, title: &str) -> Option<String> {
        let got = self.ask(&format!("{title}: "))?;
        (!got.trim_matches(QUOTES).is_empty()).then(|| given_path(&got))
    }
}
impl Ui for ConsoleUi {
    fn question(&mut self, found: &[Dict], default: &str) -> Option<String> {
        self.say(&format!("\n{QUESTION}\n{QUESTION_HINT} Type or paste its path (or drag it here)."));
        if !found.is_empty() {
            self.say("Found on this PC:");
            for (i, f) in found.iter().enumerate() {
                let what = if f.text("kind") == "saved" {
                    format!("The files you used last time: {}", f.text("path"))
                } else {
                    label(f)
                };
                self.say(&format!("  {}. {what}", i + 1));
            }
        }
        self.say(&format!("  ? = {HELP}    a = {ADVANCED}    q = quit"));
        let prompt = if default.is_empty() { "Your game: ".to_string() } else { format!("Your game [{default}]: ") };
        loop {
            let got = self.ask(&prompt)?;
            if got.is_empty() {
                if default.is_empty() {
                    continue;
                }
                return Some(default.to_string());
            }
            return match (got.as_str(), got.to_lowercase().as_str()) {
                (_, "q" | "quit") => None,
                ("?" | "h" | "help", _) => Some(HELP.to_string()),
                (_, "a" | "advanced") => Some(ADVANCED.to_string()),
                _ => Some(match numbered(&got, found.len()) {
                    Some(i) => found[i].text("path").to_string(),
                    None => got,
                }),
            };
        }
    }
    fn info(&mut self, text: &str, _error: bool) {
        self.say(&format!("\n{text}"));
    }
    fn confirm(&mut self, text: &str) -> bool {
        self.say(&format!("\n{text}"));
        self.ask("Install now? [Y/n] ").is_some_and(|a| !matches!(a.to_lowercase().as_str(), "n" | "no"))
    }
    fn yes_no(&mut self, text: &str) -> bool {
        self.say(&format!("\n{text}"));
        self.ask("[y/N] ").is_some_and(|a| matches!(a.to_lowercase().as_str(), "y" | "yes"))
    }
    fn choose(&mut self, title: &str, options: &[&str]) -> Option<usize> {
        let rows: String = options.iter().enumerate().map(|(i, o)| format!("\n  {}. {o}", i + 1)).collect();
        self.say(&format!("\n{title}:{rows}"));
        numbered(&self.ask("Your choice (Enter: back): ")?, options.len())
    }
    fn pick_folder(&mut self, title: &str) -> Option<String> {
        self.path(title)
    }
    fn pick_file(&mut self, title: &str, _exts: &[&str]) -> Option<String> {
        self.path(title)
    }
    fn failed(&self) -> bool {
        self.ended
    }
}

/// (exit code, stdout) of a dialog program; (None, "") when it cannot be started.
fn run_quiet<S: AsRef<str>>(argv: &[S]) -> (Option<i32>, String) {
    match Cmd::new(argv).env(&dialog_env(Env::os())).stdout(Out::Pipe).stderr(Out::Pipe).capture(None) {
        Ok((rc, out, _)) => (Some(rc), newlines(&String::from_utf8_lossy(&out))),
        Err(_) => (None, String::new()),
    }
}
/// The environment for a dialog program: under Steam, the system's library path instead of Steam's. Steam's runtime
/// puts its own libraries first (LD_LIBRARY_PATH, LD_PRELOAD); the system's zenity or kdialog may not start with them.
/// Steam keeps the system's values in SYSTEM_LD_LIBRARY_PATH and SYSTEM_LD_PRELOAD.
fn dialog_env(mut env: Env) -> Env {
    const MARKS: [&str; 5] = ["STEAM_RUNTIME", "SteamAppId", "SteamGameId", "STEAM_COMPAT_DATA_PATH", "SteamEnv"];
    if MARKS.iter().any(|k| !env.text(k).is_empty()) || env.text("LD_LIBRARY_PATH").to_lowercase().contains("steam") {
        for var in ["LD_LIBRARY_PATH", "LD_PRELOAD"] {
            match env.remove(&format!("SYSTEM_{var}")).filter(|v| !v.is_empty()) {
                Some(system) => env.set(var, system),
                None => {
                    env.remove(var);
                }
            }
        }
    }
    env
}
/// text for zenity's --text: markup, in which zenity also reads backslash escapes (a \r in a path was lost).
fn zenity_text(text: &str) -> String {
    let mut o = String::new();
    for c in text.chars() {
        match c {
            '&' => o += "&amp;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            '"' => o += "&quot;",
            '\'' => o += "&#x27;",
            '\\' => o += "\\\\",
            c => o.push(c),
        }
    }
    o
}
/// One line for zenity's progress window: zenity 3 reads it as markup and zenity 4.0 as plain text, so the characters
/// that differ are left out instead of escaped.
fn zenity_label(text: &str) -> String {
    one_line(&text.replace('&', "and").replace('<', "(").replace('>', ")").replace('\\', "/"))
}
/// " ".join(s.split())
fn one_line(s: &str) -> String {
    s.split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
/// text for kdialog's --msgbox, --error and --yesno: a backslash starts an escape there (utils.cpp, parseString), and
/// Qt shows a text whose first line holds a tag it knows as HTML (Qt::mightBeRichText). A zero-width space after the
/// "<" makes it no tag; the player sees the same text.
fn kdialog_text(text: &str) -> String {
    text.replace('\\', "\\\\").replace('<', "<\u{200b}")
}
/// A list window's height that shows every row (zenity 4.0.1: 42 pixels a row), at most a Steam Deck's screen.
fn zenity_height(rows: usize) -> String {
    format!("--height={}", (220 + 44 * rows).min(720))
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Copy,
    Folder,
    File,
    Help,
    Advanced,
}
/// zenity or kdialog: a list for the question, the system's own file and folder pickers, message boxes, and a progress
/// window fed by firstrun's PROGRESS lines. failed is true once the dialog program did not answer as it should (an exit
/// code other than 0, OK, and 1, Cancel, or it could not start): the caller then asks in a terminal.
struct LinuxUi {
    tool: &'static str,
    failed: bool,
}
const TITLE: &str = "Project Vekta";
impl LinuxUi {
    fn new(tool: &'static str) -> LinuxUi {
        LinuxUi { tool, failed: false }
    }
    fn zenity(&self) -> bool {
        self.tool == "zenity"
    }
    /// The tool with its title and args: (exit code, what it printed, without the space around it).
    fn call<S: AsRef<str>>(&mut self, args: &[S]) -> (Option<i32>, String) {
        let mut argv = if self.zenity() {
            vec![self.tool.to_string(), format!("--title={TITLE}")]
        } else {
            [self.tool, "--title", TITLE].map(String::from).to_vec()
        };
        argv.extend(args.iter().map(|a| a.as_ref().to_string()));
        let (rc, out) = run_quiet(&argv);
        self.failed |= !matches!(rc, Some(0 | 1));
        (rc, strip(&out).to_string())
    }
    /// The number a list window answered (zenity 3 prints it twice: "1|1").
    fn row(out: &str, n: usize) -> Option<usize> {
        let first = out.split('|').next().unwrap_or("");
        first.parse().ok().filter(|i| *i < n && first.bytes().all(|b| b.is_ascii_digit()))
    }
    /// zenity's picker opened in the home folder: a name in it that is not there (zenity 4 opens the folder above the
    /// one it is given and marks it).
    fn start() -> String {
        format!("--filename={}", join2(&expanduser("~"), "Killzone HD"))
    }
    fn zenity_window(&self, pulsate: bool) -> Option<Proc> {
        let title = format!("--title={TITLE}");
        let mut argv =
            vec![self.tool, &title, "--progress", "--auto-close", "--no-cancel", "--width=480", "--text=Installing..."];
        if pulsate {
            argv.push("--pulsate");
        }
        Cmd::new(&argv).stdin(In::Pipe).env(&dialog_env(Env::os())).spawn().ok()
    }
}
impl Ui for LinuxUi {
    fn question(&mut self, found: &[Dict], default: &str) -> Option<String> {
        let mut rows: Vec<(Row, String)> = found
            .iter()
            .map(|f| {
                let what = if f.text("kind") == "saved" {
                    format!("the files you used last time: {}", f.text("path"))
                } else {
                    label(f)
                };
                (Row::Copy, format!("Use {what}"))
            })
            .collect();
        rows.extend([
            (Row::Folder, "Pick a folder...".into()),
            (Row::File, "Pick a .pkg or .iso file...".into()),
            (Row::Help, HELP.into()),
            (Row::Advanced, format!("{ADVANCED}...")),
        ]);
        let text = format!("{QUESTION}\n{QUESTION_HINT}");
        let pick = found.iter().position(|f| !default.is_empty() && f.text("path") == default).unwrap_or(0);
        loop {
            let (mut rc, mut out) = (None, String::new());
            for _ in 0..5 {
                let mut argv: Vec<String>;
                if self.zenity() {
                    // a radio list: one row is always chosen (the copy found, else the first), so Next always answers
                    argv = ["--list", "--radiolist"].map(String::from).to_vec();
                    argv.push(format!("--text={}", zenity_text(&text)));
                    argv.extend(["--column=", "--column=", "--column=Your game"].map(String::from));
                    argv.extend(["--hide-column=2", "--print-column=2", "--width=640"].map(String::from));
                    argv.push(zenity_height(rows.len()));
                    argv.extend(["--ok-label=Next", "--cancel-label=Quit"].map(String::from));
                } else {
                    argv = vec!["--menu".into(), text.clone()];
                }
                for (i, (_, shown)) in rows.iter().enumerate() {
                    if self.zenity() {
                        argv.push(if i == pick { "TRUE" } else { "FALSE" }.into());
                    }
                    argv.extend([i.to_string(), shown.clone()]);
                }
                (rc, out) = self.call(&argv);
                if rc != Some(0) || !out.split('|').next().unwrap_or("").is_empty() {
                    break;
                }
                // Next with no row chosen: the question again, not a silent quit
            }
            let i = Self::row(&out, rows.len()).filter(|_| rc == Some(0))?;
            let got = match rows[i].0 {
                Row::Copy => return Some(found[i].text("path").to_string()),
                Row::Help => return Some(HELP.to_string()),
                Row::Advanced => return Some(ADVANCED.to_string()),
                Row::Folder => self.pick_folder(QUESTION),
                Row::File => self.pick_file(QUESTION, &["pkg", "iso"]),
            };
            if got.is_some() {
                return got;
            }
        }
    }
    fn info(&mut self, text: &str, error: bool) {
        if self.zenity() {
            let kind = if error { "--error" } else { "--info" };
            self.call(&[kind, &format!("--text={}", zenity_text(text)), "--width=520"]);
        } else {
            self.call(&[if error { "--error" } else { "--msgbox" }, &kdialog_text(text)]);
        }
    }
    fn confirm(&mut self, text: &str) -> bool {
        let (rc, _) = if self.zenity() {
            let text = format!("--text={}", zenity_text(text));
            self.call(&["--question", &text, "--ok-label=Install", "--cancel-label=Back", "--width=560"])
        } else {
            self.call(&["--yes-label", "Install", "--no-label", "Back", "--yesno", &kdialog_text(text)])
        };
        rc == Some(0)
    }
    fn yes_no(&mut self, text: &str) -> bool {
        tool_yes_no(self.tool, text)
    }
    fn choose(&mut self, title: &str, options: &[&str]) -> Option<usize> {
        let mut argv: Vec<String>;
        if self.zenity() {
            argv = vec!["--list".into(), format!("--text={}", zenity_text(title)), "--column=".into()];
            argv.push(format!("--column={title}"));
            argv.extend(["--hide-column=1", "--print-column=1", "--width=520"].map(String::from));
            argv.push(zenity_height(options.len()));
            argv.extend(["--ok-label=Next", "--cancel-label=Back"].map(String::from));
        } else {
            argv = vec!["--menu".into(), title.into()];
        }
        for (i, o) in options.iter().enumerate() {
            argv.extend([i.to_string(), o.to_string()]);
        }
        let (rc, out) = self.call(&argv);
        Self::row(&out, options.len()).filter(|_| rc == Some(0))
    }
    fn pick_folder(&mut self, _title: &str) -> Option<String> {
        let (rc, out) = if self.zenity() {
            self.call(&["--file-selection", "--directory", &Self::start()])
        } else {
            self.call(&["--getexistingdirectory", &expanduser("~")])
        };
        (rc == Some(0) && !out.is_empty()).then_some(out)
    }
    fn pick_file(&mut self, title: &str, exts: &[&str]) -> Option<String> {
        let pats: Vec<String> = exts.iter().map(|e| format!("*.{e} *.{}", e.to_uppercase())).collect();
        let pats = pats.join(" ");
        let (rc, out) = if self.zenity() {
            // one filter: with two, zenity 4.0.1 chooses neither and shows "(None)"
            let names: Vec<String> = exts.iter().map(|e| format!(".{e}")).collect();
            let filter = format!("--file-filter={} | {pats}", names.join(", "));
            self.call(&["--file-selection", &Self::start(), &filter])
        } else {
            self.call(&["--getopenfilename", &expanduser("~"), &format!("{pats}|{title}")])
        };
        (rc == Some(0) && !out.is_empty()).then_some(out)
    }
    fn failed(&self) -> bool {
        self.failed
    }
    fn progress(&mut self) -> Option<Box<dyn Progress>> {
        if self.zenity() {
            // the window is opened at once, so that something shows from the first second
            let pulse = Some(self.zenity_window(true)?);
            return Some(Box::new(ZenityBar { ui: LinuxUi::new(self.tool), pulse, bar: None }));
        }
        // qdbus-qt6 and qdbus-qt5 are Fedora's names
        let Some(qdbus) = ["qdbus", "qdbus6", "qdbus-qt6", "qdbus-qt5"].into_iter().find(|q| which(q).is_some()) else {
            if which("zenity").is_some() {
                return LinuxUi::new("zenity").progress();
            }
            return PlainBox::open(self.tool);
        };
        let (rc, out) = self.call(&["--progressbar", "Installing...", "100"]);
        let reference: Vec<String> = out.split_whitespace().map(String::from).collect();
        if rc != Some(0) || reference.len() != 2 {
            return None;
        }
        Some(Box::new(KdialogBar { qdbus, reference }))
    }
}
/// zenity's bar: a moving (pulsating) bar while the copy is made ready at 0 % (it can take minutes and shows no
/// percentage), then the real bar from the first percentage on.
struct ZenityBar {
    ui: LinuxUi,
    pulse: Option<Proc>,
    bar: Option<Proc>,
}
/// A window the player closed is no reason to stop.
fn feed(p: &mut Proc, text: &str) {
    if let Some(i) = p.stdin.as_mut() {
        let _ = i.write_all(text.as_bytes()).and_then(|_| i.flush());
    }
}
impl Progress for ZenityBar {
    fn show(&mut self, pct: i64, label: &str) {
        let label = format!("# {}\n", zenity_label(label));
        if pct <= 0 && self.bar.is_none() {
            if self.pulse.is_none() {
                self.pulse = self.ui.zenity_window(true);
            }
            if let Some(p) = &mut self.pulse {
                feed(p, &label);
            }
            return;
        }
        if let Some(mut p) = self.pulse.take() {
            p.stdin = None;
            // not one that ended and was collected: its number may be another program's by now
            if matches!(p.poll(), Ok(None)) {
                p.terminate();
            }
        }
        if self.bar.is_none() {
            self.bar = self.ui.zenity_window(false);
        }
        if let Some(p) = &mut self.bar {
            feed(p, &format!("{pct}\n{label}"));
        }
    }
    fn end(&mut self) {
        for mut p in [self.pulse.take(), self.bar.take()].into_iter().flatten() {
            feed(&mut p, "100\n");
            p.stdin = None;
        }
    }
}
/// kdialog's bar, fed through qdbus.
struct KdialogBar {
    qdbus: &'static str,
    reference: Vec<String>,
}
impl KdialogBar {
    fn tell(&self, more: &[&str]) {
        let mut argv = vec![self.qdbus];
        argv.extend(self.reference.iter().map(String::as_str));
        argv.extend(more);
        run_quiet(&argv);
    }
}
impl Progress for KdialogBar {
    fn show(&mut self, pct: i64, label: &str) {
        self.tell(&["Set", "", "value", &pct.to_string()]);
        self.tell(&["setLabelText", &label.replace('<', "<\u{200b}")]); // no HTML: see kdialog_text
    }
    fn end(&mut self) {
        self.tell(&["close"]);
    }
}
/// kdialog without qdbus (which feeds its bar): a box that says the install is running and about how long it takes,
/// closed when it ends.
struct PlainBox(Proc);
impl PlainBox {
    fn open(tool: &str) -> Option<Box<dyn Progress>> {
        let (lo, hi) = estimate(machine().2);
        let text = format!(
            "Installing Project Vekta. This takes about {lo} to {hi} minutes. You can use the PC meanwhile. This window \
             closes by itself when the install ends."
        );
        let p = Cmd::new(&[tool, "--title", TITLE, "--msgbox", &text]).env(&dialog_env(Env::os())).spawn().ok()?;
        Some(Box::new(PlainBox(p)))
    }
}
impl Progress for PlainBox {
    fn show(&mut self, _pct: i64, _label: &str) {}
    fn end(&mut self) {
        if matches!(self.0.poll(), Ok(None)) {
            self.0.terminate();
        }
    }
}

/// The Windows launcher's first start: the system's own windows (winform.rs) for the question, the confirmation and the
/// pickers; message boxes for the rest. failed is true once a window could not be made (the caller then falls back to
/// the console).
#[cfg(windows)]
#[derive(Default)]
struct WinUi {
    failed: bool,
}
#[cfg(windows)]
impl WinUi {
    fn note<T>(&mut self, r: Option<T>) -> Option<T> {
        self.failed |= r.is_none();
        r
    }
}
#[cfg(windows)]
impl Ui for WinUi {
    fn question(&mut self, found: &[Dict], default: &str) -> Option<String> {
        use crate::winform::{Answer, Question};
        let copies: Vec<&str> = found.iter().map(|f| f.text("path")).collect();
        let q = Question {
            head: QUESTION,
            text: &(found_note(found) + QUESTION_HINT),
            copies: &copies,
            default,
            help: HELP,
            advanced: &format!("{ADVANCED}..."),
            filter: &[("Game files (*.pkg, *.iso)", "*.pkg;*.iso"), ("All files", "*.*")],
        };
        loop {
            match self.note(crate::winform::question(&q))? {
                Answer::Path(p) if strip(&p).is_empty() => {}
                Answer::Path(p) => return Some(strip(&p).to_string()),
                Answer::Help => return Some(HELP.to_string()),
                Answer::Advanced => return Some(ADVANCED.to_string()),
                Answer::Quit => return None,
            }
        }
    }
    fn info(&mut self, text: &str, error: bool) {
        crate::winform::message(text, if error { 0x10 } else { 0x40 });
    }
    fn yes_no(&mut self, text: &str) -> bool {
        crate::winform::message(text, 0x124) == 6 // MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 (No), IDYES
    }
    fn confirm(&mut self, text: &str) -> bool {
        self.note(crate::winform::confirm("Ready to install", text, "Install", "Back")) == Some(true)
    }
    fn choose(&mut self, title: &str, options: &[&str]) -> Option<usize> {
        // one button for each choice, named by it, and Back
        self.note(crate::winform::choose(title, options, "Back"))?
    }
    fn pick_folder(&mut self, title: &str) -> Option<String> {
        self.note(crate::winform::pick_folder(title))?
    }
    fn pick_file(&mut self, title: &str, exts: &[&str]) -> Option<String> {
        let pats: Vec<String> = exts.iter().map(|e| format!("*.{e}")).collect();
        let pats = pats.join(";");
        let filter = [(&*format!("{title} ({pats})"), &*pats), ("All files", "*.*")];
        self.note(crate::winform::pick_file(title, &filter))?
    }
    fn failed(&self) -> bool {
        self.failed
    }
}

/// Whether to ask the DLSS question: on Windows only when an NVIDIA driver is installed (its nvapi64.dll in System32;
/// DLSS runs on NVIDIA RTX cards only). On Linux always (no such simple sign).
pub fn nvidia_present() -> bool {
    nvidia_in(WINDOWS, Env::os().get("SystemRoot").unwrap_or("C:\\Windows"))
}
fn nvidia_in(windows: bool, system_root: &str) -> bool {
    !windows || isfile(&join!(system_root, "System32", "nvapi64.dll"))
}
fn display(env: &Env) -> bool {
    !env.text("DISPLAY").is_empty() || !env.text("WAYLAND_DISPLAY").is_empty()
}
/// zenity or kdialog (KDE's first on KDE, the Steam Deck's desktop), when there is a display; else None.
pub fn linux_tool() -> Option<&'static str> {
    linux_tool_in(&Env::os(), &|t| which(t).is_some())
}
fn linux_tool_in(env: &Env, have: &dyn Fn(&str) -> bool) -> Option<&'static str> {
    if !display(env) {
        return None;
    }
    let kde = env.text("XDG_CURRENT_DESKTOP").to_uppercase().contains("KDE");
    let order = if kde { ["kdialog", "zenity"] } else { ["zenity", "kdialog"] };
    order.into_iter().find(|t| have(t))
}
/// The UI for a door.
pub enum Picked {
    /// There is a terminal: the console's question.
    Console,
    Window(Box<dyn Ui>),
    /// No way to show a window: the caller opens a terminal, or says why in a notification.
    /// Linux without a window program or a display.
    #[cfg_attr(windows, allow(dead_code))]
    None,
}
pub fn pick_ui(_work: &str, tty: bool) -> Picked {
    if tty {
        return Picked::Console;
    }
    #[cfg(windows)]
    return Picked::Window(Box::<WinUi>::default());
    #[cfg(not(windows))]
    linux_tool().map_or(Picked::None, |t| Picked::Window(Box::new(LinuxUi::new(t))))
}

const TERMINALS: [(&str, &str); 6] = [
    ("x-terminal-emulator", "-e"),
    ("konsole", "-e"),
    ("gnome-terminal", "--"),
    ("xfce4-terminal", "-x"),
    ("kgx", "--"),
    ("xterm", "-e"),
];
/// The shell around the questions in a new terminal (terminal_argv's done): it writes its process id to DONE.started
/// when it starts and the exit code to DONE when it ends, so that the launcher waits for the questions even when the
/// terminal program returns at once (gnome-terminal hands the window to its server); after a failure it keeps the
/// window open until Enter, so the last lines can be read.
const TERMINAL_WRAP: &str = "d=$0; echo $$ > \"$d.started\"; \"$@\"; rc=$?; if [ \"$rc\" != 0 ]; then printf \
                             \"\\n%s\" \"Press Enter to close this window. \"; read -r _; fi; echo \"$rc\" > \
                             \"$d.tmp\"; mv -f \"$d.tmp\" \"$d\"; exit \"$rc\"";
/// argv in a new terminal window (Linux, a display and one of TERMINALS), else None. done: a file for TERMINAL_WRAP's
/// markers (launch waits for it).
pub fn terminal_argv(argv: &[String], done: Option<&str>) -> Option<Vec<String>> {
    terminal_in(&Env::os(), &|t| which(t).is_some(), argv, done)
}
fn terminal_in(env: &Env, have: &dyn Fn(&str) -> bool, argv: &[String], done: Option<&str>) -> Option<Vec<String>> {
    if !display(env) {
        return None;
    }
    let (t, opt) = TERMINALS.iter().find(|t| have(t.0))?;
    let mut out = vec![t.to_string(), opt.to_string()];
    if let Some(d) = done.filter(|d| !d.is_empty()) {
        out.extend(["sh", "-c", TERMINAL_WRAP, d].map(String::from));
    }
    out.extend_from_slice(argv);
    Some(out)
}
/// A message the player sees with no terminal on Linux: zenity, kdialog, else notify-send. True when shown.
pub fn linux_message(text: &str, error: bool) -> bool {
    if let Some(t) = linux_tool() {
        LinuxUi::new(t).info(text, error);
        return true;
    }
    if !display(&Env::os()) || which("notify-send").is_none() {
        return false;
    }
    run_quiet(&["notify-send", "-a", TITLE, TITLE, &notify_text(text)]).0 == Some(0)
}
/// text for notify-send: it reads backslash escapes in the body, and most desktops show the body as markup. Only what
/// markup is made of is escaped: a desktop without markup shows the escapes as they are.
fn notify_text(text: &str) -> String {
    let t = text.replace('\\', "\\\\");
    if t.contains('<') { t.replace('&', "&amp;").replace('<', "&lt;") } else { t }
}
/// Yes or no with no terminal on Linux (zenity or kdialog); None when neither can be shown.
pub fn linux_ask(text: &str) -> Option<bool> {
    linux_tool().map(|t| tool_yes_no(t, text))
}
fn tool_yes_no(tool: &str, text: &str) -> bool {
    let title = format!("--title={TITLE}");
    let (rc, _) = if tool == "zenity" {
        run_quiet(&[tool, &title, "--question", &format!("--text={}", zenity_text(text)), "--width=520"])
    } else {
        run_quiet(&[tool, "--title", TITLE, "--yesno", &kdialog_text(text)])
    };
    rc == Some(0)
}

// --------------------------------------------------------------------------------------------- the command line
fn lines_of(pairs: &[(&str, String)]) -> Vec<String> {
    let mut l = vec!["oneq=1".to_string()];
    l.extend(pairs.iter().map(|(k, v)| format!("{k}={}", one_line(v))));
    l
}
fn cmd_find(a: &args::Args) -> Vec<String> {
    let found = find_copies(a.get("--hint"));
    let mut pairs: Vec<_> = found.iter().map(|f| ("copy", format!("{}|{}", f.text("path"), edition_text(f)))).collect();
    pairs.push(("result", "ok".into()));
    lines_of(&pairs)
}
fn cmd_check(a: &args::Args) -> Vec<String> {
    let root = a.get("--root").map_or_else(root, abspath);
    let work = Some(getenv("KZ_WORK")).filter(|w| !w.is_empty()).unwrap_or_else(|| join2(&root, "work"));
    let path = abspath(a.get("path").unwrap_or(""));
    let ident =
        if a.has("--decrypted") { ready_files("decrypted", &path) } else { identify(&path, a.get("--rap"), &work) };
    let mut pairs: Vec<(&str, String)> = ident
        .iter()
        .filter(|(k, v)| *k != "result" && !v.is_array() && !v.is_object())
        .map(|(k, v)| (k.as_str(), py_str(v)))
        .collect();
    let ok = ident.text("result") == "ok";
    // a Store package without its .rap asks for the .rap (need_rap=1, code=no_rap): it is no dead end, and there is no
    // confirmation yet
    if !ok || needs_rap(&ident) {
        pairs.push(("result", if ok { "ok" } else { "problem" }.into()));
        return lines_of(&pairs);
    }
    let (lines, problems) = summarise(&root, &work, &ident, &[]);
    pairs.extend(lines.into_iter().map(|l| ("line", l)));
    pairs.push(("block", i32::from(!problems.is_empty()).to_string()));
    pairs.push(("result", "ok".into()));
    lines_of(&pairs)
}
pub fn main(argv: &[String]) -> i32 {
    run(argv).unwrap_or_else(|rc| rc)
}
fn run(argv: &[String]) -> Result<i32, i32> {
    let about = "One question: \"Where is your game?\", for the setup and the launchers.";
    let (cmd, rest) = args::sub("vekta oneq", about, argv, &["find", "check"])?;
    let spec = args::Spec::new(format!("vekta oneq {cmd}"), about);
    let spec = match cmd {
        "find" => spec.opt("--hint", "look in this RPCS3 folder too").opt("--out", "write the lines to this file"),
        _ => spec
            .pos("path", "the copy")
            .opt("--rap", "the .rap licence file of a PlayStation Store package")
            .flag("--decrypted", "PATH is the game folder of decrypted files")
            .opt("--root", "the port's folder")
            .opt("--out", "write the lines to this file"),
    };
    let a = spec.parse(rest)?;
    let lines = if cmd == "find" { cmd_find(&a) } else { cmd_check(&a) };
    match a.get("--out").filter(|o| !o.is_empty()) {
        None => outln!("{}", lines.join("\n")),
        Some(out) => {
            if let Err(e) = write_out(out, &(lines.join("\n") + "\n")).at_open(out) {
                errln!("oneq: {}: {e}", e.name);
                return Ok(1);
            }
        }
    }
    Ok(0)
}

/// toolkit/tests/parity/case_oneq.py's door, and the way to look at the Windows windows: BOX CALLS, a JSON list of
/// [what, arguments...]; "$B" in a text is BOX. Each answer is a line.
#[cfg(debug_assertions)]
pub fn selftest(argv: &[String]) -> i32 {
    use serde_json::json;
    let calls: Vec<Vec<Value>> = serde_json::from_str(&argv[1].replace("$B", &argv[0].replace('\\', "\\\\"))).unwrap();
    let work = join2(&argv[0], "work");
    let mut window = match pick_ui(&work, false) {
        Picked::Window(ui) => Some(ui),
        _ => None,
    };
    let mut console = console_ui();
    for c in &calls {
        let s = |i: usize| c.get(i).and_then(Value::as_str).unwrap_or("");
        let v = |i: usize| c.get(i).cloned().unwrap_or(Value::Null);
        let list = |i: usize| -> Vec<String> { v(i).as_array().unwrap().iter().map(py_str).collect() };
        let dicts = |i: usize| -> Vec<Dict> { v(i).as_array().unwrap().iter().map(|d| dict_of(d.clone())).collect() };
        let number = |i: usize| v(i).as_u64();
        let answer = match s(0) {
            "pick" => json!(match pick_ui(&work, v(1) == json!(true)) {
                Picked::Console => "console",
                Picked::Window(_) if WINDOWS => "window",
                Picked::Window(_) => linux_tool().unwrap_or(""),
                Picked::None => "none",
            }),
            "message" => json!(linux_message(s(1), v(2) == json!(true))),
            "ask" => json!(linux_ask(s(1))),
            "terminal" => json!(terminal_argv(&list(1), c.get(2).and_then(Value::as_str))),
            "help" => json!(help_text(v(1) == json!(true))),
            "estimate" => json!(estimate(number(1).unwrap() as usize)),
            "sevenzr" => {
                json!(sevenzr_download(&work, v(1) == json!(true), number(2).unwrap() as u32, || v(3) == json!(true)))
            }
            "nvidia" => json!(nvidia_in(v(1) == json!(true), s(2))),
            "found" => json!([found_note(&dicts(1)), dicts(1).iter().map(label).collect::<Vec<_>>()]),
            // ident, download, [need, free], [cores, free, jobs], [[item, status, fix]], extra
            "confirmation" => {
                let checks: Vec<Item> = (v(5).as_array().unwrap().iter())
                    .map(|c| Item {
                        status: ["ok", "warn", "fail"].into_iter().find(|s| c[1] == *s).unwrap(),
                        fix: py_str(&c[2]),
                        ..Item::default()
                    })
                    .collect();
                let space = v(3).as_array().map(|a| (a[0].as_u64().unwrap(), a[1].as_u64()));
                let m =
                    v(4).as_array().map(|a| (a[0].as_u64().unwrap() as usize, a[1].as_u64(), a[2].as_u64().unwrap()));
                let m = m.map(|m| (m.0, m.1, m.2 as usize));
                json!(confirmation(&dict_of(v(1)), number(2).unwrap(), space, m, &checks, &list(6)))
            }
            _ => {
                let on_console = s(1) == "console";
                let Some(ui) = (if on_console { Some(&mut console) } else { window.as_mut() }) else {
                    outln!("no window");
                    continue;
                };
                let said = match s(0) {
                    // hint, saved, the DLSS answer's line, extra, the port folder's name
                    "choose" => {
                        let mut dlss = |ui: &mut dyn Ui| ui.yes_no("DLSS?").then(|| s(4).to_string());
                        let saved = v(3).is_object().then(|| dict_of(v(3)));
                        let hint = c[2].as_str();
                        let ask: Option<AskDlss> = if s(4).is_empty() { None } else { Some(&mut dlss) };
                        let got = choose(
                            ui.as_mut(),
                            &join2(&argv[0], if s(6).is_empty() { "port" } else { s(6) }),
                            &work,
                            hint,
                            saved.as_ref(),
                            ask,
                            &list(5),
                        );
                        got.map_or(Value::Null, |g| {
                            json!([format!("{:?}", g.kind).to_lowercase(), g.ident.text("kind"), g.args, g.paths])
                        })
                    }
                    "question" => {
                        let got = ui.question(&dicts(2), s(3));
                        json!(got)
                    }
                    "info" => {
                        ui.info(s(2), v(3) == json!(true));
                        Value::Null
                    }
                    "confirm" => json!(ui.confirm(s(2))),
                    "yes_no" => json!(ui.yes_no(s(2))),
                    "options" => json!(ui.choose(s(2), &list(3).iter().map(String::as_str).collect::<Vec<_>>())),
                    "folder" => json!(ui.pick_folder(s(2))),
                    "file" => json!(ui.pick_file(s(2), &list(3).iter().map(String::as_str).collect::<Vec<_>>())),
                    // steps: [percent, label], or the name of a file to wait for
                    "progress" => {
                        let mut p = ui.progress();
                        if let Some(p) = &mut p {
                            for step in v(2).as_array().unwrap() {
                                match step.as_str() {
                                    Some(f) => (0..1000).take_while(|_| !exists(f)).for_each(|_| {
                                        std::thread::sleep(Duration::from_millis(10));
                                    }),
                                    None => p.show(step[0].as_i64().unwrap(), &py_str(&step[1])),
                                }
                            }
                            p.end();
                        }
                        json!(p.is_some())
                    }
                    other => panic!("no call {other}"),
                };
                // Python has the console's end of input as an exception
                json!([said, if on_console { json!(ui.failed()) } else { json!([ui.failed()]) }])
            }
        };
        outln!("{}", dumps(&answer));
    }
    0
}
#[cfg(debug_assertions)]
fn dict_of(v: Value) -> Dict {
    if let Value::Object(m) = v { m } else { Dict::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn d(v: Value) -> Dict {
        v.as_object().unwrap().clone()
    }
    fn env(rows: &[(&str, &str)]) -> Env {
        let mut e = Env::default();
        rows.iter().for_each(|(k, v)| e.set(k, *v));
        e
    }
    /// A folder of the test's own with a copy that needs nothing: decrypted files.
    fn copy(name: &str) -> (String, String) {
        let top = join2(&std::env::temp_dir().to_string_lossy(), &format!("vekta-oneq-{name}-{}", std::process::id()));
        rmtree(&top);
        let game = join!(&top, "a copy");
        makedirs(&game).unwrap();
        std::fs::write(join2(&game, "EBOOT.elf"), b"\x7fELF stand-in").unwrap();
        std::fs::write(join2(&game, "data_ps3.psarc"), b"PSAR stand-in").unwrap();
        (top, game)
    }
    type Said = Rc<RefCell<Vec<String>>>;
    /// The console with these answers; then its input has ended.
    fn console(replies: &[&str]) -> (ConsoleUi, Said, Said) {
        let mut replies = replies.iter().map(|r| r.to_string()).collect::<Vec<_>>().into_iter();
        let (asked, said) = (Said::default(), Said::default());
        let (a, s) = (asked.clone(), said.clone());
        let ask = Box::new(move |q: &str| {
            a.borrow_mut().push(q.into());
            replies.next()
        });
        (ConsoleUi { ask, say: Box::new(move |t| s.borrow_mut().push(t.into())), ended: false }, asked, said)
    }
    #[test]
    fn the_console_asks_until_a_copy_is_taken() {
        let (top, game) = copy("console");
        let (root, work) = (join2(&top, "port"), join2(&top, "work"));
        let none = join2(&top, "none");
        let saved = d(json!({"game": game, "eboot": game, "psarc": game}));
        let go = |ui: &mut ConsoleUi| choose(ui, &root, &work, Some(&none), Some(&saved), None, &[]);
        // the files used last time are the answer when nothing else is found
        let (mut ui, asked, said) = console(&["", ""]);
        let c = go(&mut ui).unwrap();
        assert_eq!((c.kind, c.args.len()), (ChoiceKind::Saved, 0));
        assert_eq!(*asked.borrow(), [format!("Your game [{game}]: "), "Install now? [Y/n] ".into()]);
        assert!(said.borrow().join("\n").contains("in the files you used last time."));
        // help, no game, Advanced's files, No at the confirmation, then quit
        let holiday = join2(&top, "holiday.jpg");
        std::fs::write(&holiday, b"jpg").unwrap();
        let (mut ui, asked, said) = console(&["?", &holiday, "a", "2", &game, &game, &format!("'{game}'"), "n", "Q"]);
        assert!(go(&mut ui).is_none() && !ui.failed());
        let said = said.borrow().join("\n");
        assert!(said.contains(&help_text(WINDOWS)) && said.contains("in your decrypted files."), "{said}");
        assert_eq!(asked.borrow().iter().filter(|q| q.starts_with("Your game [")).count(), 4);
        // the end of the input: no answer, and nothing more is said
        let (mut ui, _, said) = console(&["a"]);
        assert!(go(&mut ui).is_none() && ui.failed());
        assert!(said.borrow().last().unwrap().starts_with("\nAdvanced:\n  1. "));
        // DLSS: asked once, before the first confirmation; its line goes into both
        let (mut ui, _, said) = console(&["1", "n", "1", "yes"]);
        let mut n = 0;
        let mut dlss = |_: &mut dyn Ui| {
            n += 1;
            Some("NVIDIA DLSS: downloaded.".to_string())
        };
        assert!(choose(&mut ui, &root, &work, Some(&none), Some(&saved), Some(&mut dlss), &[]).is_some());
        assert_eq!((n, said.borrow().iter().filter(|s| s.contains("DLSS: downloaded.")).count()), (1, 2));
        rmtree(&top);
    }
    #[test]
    fn numbers_and_rows() {
        assert_eq!(
            [numbered("2", 2), numbered("02", 2), numbered("0", 2), numbered("+1", 2)],
            [Some(1), Some(1), None, None]
        );
        assert_eq!([LinuxUi::row("1|1", 2), LinuxUi::row("2", 2), LinuxUi::row("", 2)], [Some(1), None, None]);
    }
    #[test]
    fn the_confirmation() {
        let ident = d(json!({"kind": "disc-us", "edition": "trilogy-us", "need_rpcs3": 1}));
        let g = |n: f64| (n * GIB as f64) as u64;
        let (lines, probs) =
            confirmation(&ident, 83306630, Some((g(8.6), Some(g(100.0)))), Some((4, Some(12 * GIB), 4)), &[], &[]);
        assert_eq!(
            lines,
            [
                "Found: Killzone HD (USA, from the Killzone Trilogy disc), in a copy of the disc.",
                "Download: RPCS3, the PS3 emulator (83 MB, from RPCS3's own GitHub releases). The port uses it to read \
                 your game's files. It stays inside the port's folder.",
                "Space: 8.6 GB needed, 100.0 GB free.",
                "Time: about 8 to 20 minutes on this PC (4 cores, 12 GB of free memory). Longer on a hard disk. You can \
                 stop and go on later."
            ]
        );
        assert!(probs.is_empty());
        let item = |status, fix: &str| Item { status, fix: fix.into(), ..Item::default() };
        let checks = [item("fail", "Free some."), item("warn", "Install a driver."), item("ok", "x"), item("fail", "")];
        let (lines, probs) = confirmation(&ident, 0, None, None, &checks, &[]);
        assert_eq!(lines[1..], ["Problem: Free some.", "Warning: Install a driver."]);
        assert_eq!(probs, ["Problem: Free some."]);
        let e = [16, 8, 7, 4, 3, 2, 1, 0].map(estimate);
        assert_eq!(e, [(4, 8), (4, 8), (8, 20), (8, 20), (15, 25), (15, 25), (20, 30), (20, 30)]);
        // 7zr.exe: only Windows 10 without 7-Zip downloads it
        let get = |windows, build, have| sevenzr_download("/none", windows, build, || have);
        assert_eq!([get(true, 19045, false), get(true, 22631, false)], [601088, 0]);
        assert_eq!([get(true, 19045, true), get(false, 0, false)], [0, 0]);
    }
    #[test]
    fn which_window() {
        let shown = env(&[("DISPLAY", ":0")]);
        let kde = env(&[("DISPLAY", ":0"), ("XDG_CURRENT_DESKTOP", "KDE")]);
        let both = |t: &str| t == "zenity" || t == "kdialog";
        assert_eq!(linux_tool_in(&shown, &both), Some("zenity"));
        assert_eq!(linux_tool_in(&kde, &both), Some("kdialog"));
        assert_eq!(linux_tool_in(&kde, &|t| t == "zenity"), Some("zenity"));
        assert_eq!((linux_tool_in(&shown, &|_| false), linux_tool_in(&env(&[]), &both)), (None, None));
        let argv = ["sh".to_string(), "run.sh".to_string()];
        let got = terminal_in(&shown, &|t| t == "konsole", &argv, None).unwrap();
        assert_eq!(got, ["konsole", "-e", "sh", "run.sh"]);
        let got = terminal_in(&shown, &|t| t == "gnome-terminal", &argv, Some("/w/done")).unwrap();
        assert_eq!(got, ["gnome-terminal", "--", "sh", "-c", TERMINAL_WRAP, "/w/done", "sh", "run.sh"]);
        assert!(terminal_in(&env(&[]), &|_| true, &argv, None).is_none());
    }
    #[test]
    fn a_dialog_under_steam_gets_the_systems_libraries() {
        let e = dialog_env(env(&[("SteamAppId", "1"), ("LD_LIBRARY_PATH", "/steam/rt"), ("LD_PRELOAD", "x")]));
        assert!(!e.get("LD_LIBRARY_PATH").is_some() && !e.get("LD_PRELOAD").is_some());
        let e = dialog_env(env(&[("LD_LIBRARY_PATH", "/Steam/rt"), ("SYSTEM_LD_LIBRARY_PATH", "/usr/lib")]));
        assert_eq!((e.text("LD_LIBRARY_PATH"), e.get("SYSTEM_LD_LIBRARY_PATH").is_some()), ("/usr/lib", false));
        assert_eq!(dialog_env(env(&[("LD_LIBRARY_PATH", "/opt/x")])).text("LD_LIBRARY_PATH"), "/opt/x");
    }
    #[test]
    fn a_path_is_no_markup() {
        assert_eq!(zenity_text("C:\\run & <x> it's \"y\""), "C:\\\\run &amp; &lt;x&gt; it&#x27;s &quot;y&quot;");
        assert_eq!(zenity_label("Getting  ready (Tom & Jerry <1>)\n\\x"), "Getting ready (Tom and Jerry (1)) /x");
        assert_eq!(kdialog_text("/g/<b>x</b>\\n"), "/g/<\u{200b}b>x<\u{200b}/b>\\\\n");
        assert_eq!(notify_text("Tom & Jerry's"), "Tom & Jerry's");
        assert_eq!(notify_text("a & <b>\\n"), "a &amp; &lt;b>\\\\n");
        let (top, game) = copy("quotes");
        std::fs::rename(&game, join2(&top, "it's 'mine'")).unwrap();
        let mine = join2(&top, "it's 'mine'");
        assert_eq!(given_path(&mine), mine);
        assert_eq!(given_path(&format!(" \"{top}\"")), top);
        rmtree(&top);
        assert_eq!((zenity_height(4), zenity_height(40)), ("--height=396".into(), "--height=720".into()));
    }
    #[test]
    fn nvidia() {
        let (top, _) = copy("nvidia");
        assert!(!nvidia_in(true, &top) && nvidia_in(false, &top));
        makedirs(&join2(&top, "System32")).unwrap();
        std::fs::write(join!(&top, "System32", "nvapi64.dll"), b"MZ").unwrap();
        assert!(nvidia_in(true, &top));
        rmtree(&top);
    }
    /// The wrapper itself, in sh: the markers, the exit code, and after a failure it waits for Enter.
    #[cfg(unix)]
    #[test]
    fn the_terminal_wrapper() {
        let (top, _) = copy("terminal");
        let done = join2(&top, "done");
        let mut p = Cmd::new(&["sh", "-c", TERMINAL_WRAP, &done, "sh", "-c", "exit 3"])
            .stdin(In::Pipe)
            .stdout(Out::Pipe)
            .spawn()
            .unwrap();
        feed(&mut p, "\n");
        assert_eq!(p.wait().unwrap(), 3);
        assert_eq!(io::read_to_string(p.out.take().unwrap()).unwrap(), "\nPress Enter to close this window. ");
        assert_eq!(read_text(&done).unwrap(), "3\n");
        assert_eq!(read_text(&format!("{done}.started")).unwrap(), format!("{}\n", p.pid()));
        rmtree(&top);
    }
}
