//! tools/release/launch.py: starts the game from a built tree. Project Vekta.exe, project-vekta and scripts/play.* run
//! this.
//!
//!     vekta launch [--root DIR] [--dry-run] [--fullscreen] [--build-if-needed] ...
//!
//! - The build (KZ_BIN, default work/build-win/KZ1HD.exe on Windows, work/build/KZ1HD elsewhere) and the run folder
//!   (KZ_VFS, default work/vfs) are kzbuild's. The game gets tools/play.sh's settings (each one a default: the
//!   environment wins) and its log goes to work/play.log. When the window closes the game is stopped.
//! - Where the saves and settings are (kz1hd_pc.ini, kz1hd_keys.ini, gamedata/): the game runs from that folder. In a
//!   copy the setup program installed (vekta-install.ini next to run.cmd) it is %APPDATA%/Project Vekta, unless the
//!   install is portable ([install] portable=1): then it is the run folder, as in a Git clone or the Windows zip. Saves
//!   an earlier version left in the run folder are moved there once (migrate), never over a file already there.
//!   --move-data appdata|portable changes the choice later and moves them; nothing is overwritten.
//! - --build-if-needed: before the first build with nothing given or saved, the one question, "Where is your game?"
//!   (oneq), then firstrun --copy with one bar, then the game starts if it built. A build this install's files did not
//!   make (stale_build) is rebuilt first, so the game of an earlier version never starts from the new install.
//! - --prepare: the same without a window or a question, for a launcher (docs/dev/launchers.md).
//! - --repair ("Verify and rebuild"): the install's own files against manifest.json first (a missing or changed one
//!   means "run the setup again over this folder"; nothing is rebuilt from a damaged install), then, after a yes,
//!   firstrun --bar. --open-data ("Open saves folder"), --support-package ("Make a support package").
//! - A game that ends within EARLY_EXIT seconds without its window being closed or the player quitting it did not
//!   start: a message says so, with the end of its log. One of the exe's own exit codes (EXE_LINES) gets its own message
//!   instead; the EBOOT's comes with an offer to rebuild, and the game starts once that build is done.
//! - Each session is recorded (sessions). One that ends abnormally gets a message with what the code means and the crash
//!   signature, and the offer of a support package; after it is made, the offer to open GitHub's bug form in the
//!   browser, filled in (only on a yes: nothing is sent, the player attaches the zip). One that started and never ended
//!   (the PC lost power, the launcher was stopped) is named once at the next start, with the same offer.
//! - On Linux Ctrl+C, SIGTERM or a closed terminal while the game runs is the player ending the game: it is waited for,
//!   the session gets its end, and the launcher ends as that signal ends a program (Python lost the session's end).
//! - Every message goes to stderr and, on Linux with no terminal, to a window too (zenity or kdialog); on Windows with
//!   no console it is a message box. Children that need a console get one of their own.
//!
//! After Project Pyrrhus's and Project Helghast's tools/release/launch.py (undecuple, MIT), which decide the same things
//! for their launchers. Exit: the game's own code, or one of port/kz1hd/kz_exit.h.
use crate::args::{Args, Spec};
use crate::firstrun::{self, STEPS};
use crate::oneq::{self, Picked, Ui};
use crate::proc::{Cmd, Env, Out, Proc, code_text, getenv, myself, which};
use crate::py::*;
use crate::sessions::{self, Codes};
use crate::version_check::Ini;
use crate::{errln, join, kzbuild, outln, rpcs3_disc, rpcs3_import, stop, support};
use serde_json::Value;
use std::io::{self, BufRead, IsTerminal, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::{Duration, Instant};

/// tools/play.sh's settings (docs there): the environment wins over each.
const SETTINGS: [(&str, &str); 5] = [
    ("GCM_PARK_SKIP", "1"),
    ("PS3RECOMP_VK_GUEST_PROGRAMS", "1"),
    ("PS3_VERBOSE", "0"),
    ("KZ_STATS", "1"),
    ("PS3_GCM_MAX_QUEUED_FLIPS", "1"),
];
const FIXED: [(&str, &str); 2] = [("PS3RECOMP_VK_WINDOW", "1"), ("PS3_TITLE", "Killzone HD")];
/// The game's own "[kz] quitting (<why>)" line (main.cpp kz_quit: the window closed, Quit Game, a signal) means the
/// player ended it on purpose, however soon: Quit Game from the main menu within seconds is not a failed start.
const CLOSED: [&[u8]; 3] = [b"window closed", b"window disabled", b"[kz] quitting ("];
/// The setup program writes it in the install folder ([INI] in installer/vekta.iss).
const INSTALL_INI: &str = "vekta-install.ini";
/// Under %APPDATA% when the install is not portable.
const SAVE_FOLDER: &str = "Project Vekta";
/// What the game writes in the folder it runs from.
const PLAYER_FILES: [&str; 3] = ["kz1hd_pc.ini", "kz1hd_keys.ini", "gamedata"];
/// Seconds: a game that ends sooner, its window not closed, did not start.
const EARLY_EXIT: i64 = 20;
const ISSUE_FORM: &str = "https://github.com/gustavomorinaga/project-vekta/issues/new";
const INPUTS: [(&str, &str); 3] = [("game", "KZ_GAME"), ("eboot", "KZ_EBOOT"), ("psarc", "KZ_PSARC")];

/// The times of a game's run; the tests have shorter ones.
struct Pace {
    /// Between two looks at the log.
    poll: Duration,
    /// For a game that says it is quitting: main.cpp's kz_quit writes that line first, then waits up to 5 s for a save
    /// that is being written.
    quit: Duration,
    /// For the game to answer a signal it got together with the launcher: its frame clock does at once, its quit watch
    /// after 2 s.
    #[cfg_attr(windows, allow(dead_code))]
    own: Duration,
}
const PACE: Pace = Pace { poll: Duration::from_secs(1), quit: Duration::from_secs(10), own: Duration::from_secs(3) };

// ------------------------------------------------------------------------------------------------------ exit codes
/// The one table of exit codes (KZ1HD's own and this launcher's, each with the line the player is told), so the exe,
/// this program, the docs and recomplauncher.json never disagree.
const KZ_EXIT_H: &str = include_str!("../../port/kz1hd/kz_exit.h");
static EXIT: LazyLock<Codes> = LazyLock::new(|| exit_codes(KZ_EXIT_H));

/// {name: (code, fix text)} from the '#define KZ_EXIT_<NAME> <code> /* <text> */' lines.
fn exit_codes(header: &str) -> Codes {
    let line = |l: &str| {
        let (name, rest) = l.strip_prefix("#define KZ_EXIT_")?.split_once(char::is_whitespace)?;
        let (code, text) = rest.split_once("/*")?;
        Some((name.to_string(), (code.trim().parse().ok()?, text.split_once("*/")?.0.trim().to_string())))
    };
    header.lines().filter_map(line).collect()
}
fn code(name: &str) -> i32 {
    EXIT.get(name).map_or(1, |c| c.0)
}
/// EXIT_TEXT[code]
fn exit_text(rc: i32) -> &'static str {
    EXIT.values().find(|c| c.0 == rc).map_or("", |c| &c.1)
}
/// KZ1HD writes its own line for these into the log: (the code, the start of that line, the part of it not shown)
const EXE_LINES: [(&str, &str, &str); 3] = [
    ("CPU", "[kz] CPU check: ", "[kz] CPU check: "),
    ("EBOOT", "[kz] EBOOT check: This build", "[kz] EBOOT check: "),
    ("NO_VULKAN", "[kz] Vulkan check: ", "[kz] Vulkan check: "),
];
/// The code as sessions.rs and Python have it: unsigned on Windows (0xC0000005), minus the signal on Linux.
fn wide_code(rc: i32) -> i64 {
    if WINDOWS { i64::from(rc as u32) } else { i64::from(rc) }
}

// ------------------------------------------------------------------------------------------- the saves and settings
/// vekta-install.ini's portable, or None in a folder the setup program did not install. A file that cannot be read
/// counts as portable: the saves stay where they are.
fn portable(root: &str) -> Option<bool> {
    let path = join!(root, INSTALL_INI);
    if !isfile(&path) {
        return None;
    }
    let (ini, ok) = Ini::read(&path);
    Some(!ok || strip(ini.get("install", "portable").unwrap_or("1")) != "0")
}
/// The folder the game runs from, which holds the saves and settings.
fn data_dir(root: &str, run_folder: &str, env: &Env) -> String {
    match (portable(root), env.text("APPDATA")) {
        (Some(false), appdata) if !appdata.is_empty() => join!(appdata, SAVE_FOLDER),
        _ => run_folder.to_string(),
    }
}
fn same_folder(a: &str, b: &str) -> bool {
    normcase(&abspath(a)) == normcase(&abspath(b))
}
/// Moves the saves and settings an earlier version left in the run folder to data; returns what moved.
fn migrate(run_folder: &str, data: &str) -> Res<Vec<&'static str>> {
    let mut moved = vec![];
    if same_folder(run_folder, data) {
        return Ok(moved);
    }
    for name in PLAYER_FILES {
        let (src, dst) = (join!(run_folder, name), join!(data, name));
        if lexists(&src) && !lexists(&dst) {
            makedirs(data)?;
            move_path(&src, &dst).at(&src)?;
            moved.push(name);
        }
    }
    Ok(moved)
}
/// --move-data: the message, Ok when it is done. to: "appdata" or "portable".
fn move_data(root: &str, to: &str, env: &Env) -> Result<String, String> {
    if portable(root).is_none() {
        return Err(
            "only an install made by the setup program keeps its saves apart; here they are in the run folder".into()
        );
    }
    let run_folder = kzbuild::resolve(env, root).text("KZ_VFS").to_string();
    let old = data_dir(root, &run_folder, env);
    let appdata = env.text("APPDATA");
    if to == "appdata" && appdata.is_empty() {
        return Err("there is no %APPDATA% folder here".into());
    }
    let new = if to == "appdata" { join!(appdata, SAVE_FOLDER) } else { run_folder };
    if !same_folder(&old, &new) {
        let there: Vec<&str> = PLAYER_FILES.into_iter().filter(|n| lexists(&join!(&old, n))).collect();
        let clash: Vec<&str> = there.iter().copied().filter(|n| lexists(&join!(&new, n))).collect();
        if !clash.is_empty() {
            return Err(format!(
                "{new} already has {}: nothing was moved. Move or remove them there first, so no save is overwritten",
                clash.join(", ")
            ));
        }
        makedirs(&new).map_err(|e| e.text)?;
        for n in there {
            let src = join!(&old, n);
            move_path(&src, &join!(&new, n)).at(&src).map_err(|e| e.text)?;
        }
    }
    let path = join!(root, INSTALL_INI);
    let (mut ini, _) = Ini::read(&path);
    ini.set("install", "portable", if to == "portable" { "1" } else { "0" });
    ini.write(&path).map_err(|e| e.text)?;
    Ok(format!("the saves and settings are now in {new}"))
}

// ------------------------------------------------------------------------------------------------------- the plan
/// How this copy was installed and started, for the game's log ([kz-sys] started-by): recomplauncher or quiver when
/// their variables are set (RecompLauncher sets RECOMPLAUNCHER=1 and RECOMPLAUNCHER_* for every game it starts, its
/// docs/DEVELOPERS.md; for Quiver any QUIVER* variable, not yet confirmed), setup when the setup program installed it
/// (vekta-install.ini), source in a Git clone, else zip (the Windows zip or the Linux folder).
pub fn started_by(root: &str, env: &Env) -> String {
    let any = |start: &str| env.0.keys().any(|k| k.to_uppercase().starts_with(start));
    if any("RECOMPLAUNCHER") {
        "recomplauncher"
    } else if any("QUIVER") {
        "quiver"
    } else if isfile(&join!(root, INSTALL_INI)) {
        "setup"
    } else if exists(&join!(root, ".git")) {
        "source"
    } else {
        "zip"
    }
    .into()
}
/// Why a path that exists is no file isfile() accepts: it hides the system's error (WinError 448 is a link that
/// Windows' RedirectionGuard refuses to follow).
fn open_error(path: &str) -> String {
    match std::fs::metadata(path) {
        Err(e) => {
            let number = e.raw_os_error().unwrap_or(0);
            format!("{} ({} {number})", strerror(&e), if WINDOWS { "WinError" } else { "errno" })
        }
        Ok(_) => "it is not a file".into(),
    }
}
/// (argv, cwd, env, log path) of the game; Err (ValueError's text) names the missing step. cwd is data_dir's folder.
/// data_step: the call from kzbuild data, which starts the game while work/vfs has only the .edat.
pub fn plan(
    root: &str,
    environ: Option<&Env>,
    fullscreen: bool,
    data_step: bool,
) -> Result<(Vec<String>, String, Env, String), String> {
    let mut e = environ.map_or_else(|| kzbuild::resolve(&Env::os(), root), |env| kzbuild::resolve(env, root));
    e.remove("KZ_KLIC_PIPE"); // only the install's data step starts the game in its prepare mode (kzbuild data)
    let w = e.text("KZ_WORK").to_string();
    let vfs = e.text("KZ_VFS").to_string();
    let exe = match e.text("KZ_BIN") {
        "" if WINDOWS => join!(&w, "build-win", "KZ1HD.exe"),
        "" => join!(&w, "build", "KZ1HD"),
        exe => exe.to_string(),
    };
    let first = if WINDOWS { "run.cmd" } else { "tools/install.sh" };
    let usr = join!(&vfs, "PS3_GAME", "USRDIR");
    let eboot = join!(&usr, "EBOOT.elf");
    if !isfile(&eboot) {
        if lexists(&eboot) {
            return Err(format!("{eboot} is there but cannot be opened: {}", open_error(&eboot)));
        }
        return Err(format!("no game folder at {vfs} yet: run {first} first"));
    }
    if !isfile(&exe) {
        return Err(format!("no build at {exe} yet: run {first} first"));
    }
    if !data_step && isfile(&join!(&usr, "data_ps3.psarc.edat")) && !isfile(&join!(&usr, "data_ps3.psarc")) {
        return Err(format!("the game's data archive is not made yet: run {first} again (or tools/kzbuild.py data)"));
    }
    for (k, v) in SETTINGS {
        e.setdefault(k, v);
    }
    for (k, v) in FIXED {
        e.set(k, v);
    }
    if fullscreen || e.text("KZ_FULLSCREEN") == "1" {
        e.set("PS3RECOMP_VK_DISPLAY", "borderless");
    }
    let log = join!(&w, "play.log");
    e.setdefault("KZ_CRASH_DIR", join!(&w, "crash")); // the game's crash and hang reports
    let by = started_by(root, &e);
    e.setdefault("KZ_STARTED_BY", by);
    if WINDOWS {
        e.setdefault("KZ_LOG", log.as_str()); // the exe is a GUI program: it writes its own log there
    }
    let cwd = data_dir(root, &vfs, &e);
    if cwd != vfs {
        // The game runs from the saves folder, so the folder it reads the game from is named: main.cpp takes it from
        // the EBOOT's path, but the raw file syscalls (sys_fs.c) and cellFs.c fall back to the working folder.
        e.setdefault("PS3_VFS_ROOT", vfs.replace('\\', "/"));
    }
    Ok((vec![exe, eboot], cwd, e, log))
}

// ---------------------------------------------------------------------------------------------------- the game's run
fn holds(data: &[u8], what: &[u8]) -> bool {
    data.windows(what.len()).any(|w| w == what)
}
fn window_closed(log: &str) -> bool {
    std::fs::read(log).is_ok_and(|data| CLOSED.iter().any(|c| holds(&data, c)))
}
/// window_closed for a log that is being written, reading only what it gained since the last look: the whole file every
/// second was a read as long as the session's log, for as long as the game ran.
#[derive(Debug, Default, PartialEq)]
struct Watch {
    /// Bytes read so far.
    at: u64,
    /// The last few of them: a mark may lie across two reads.
    tail: Vec<u8>,
}
impl Watch {
    /// A log shorter than what was read was emptied (the exe does that when it starts): it is read from its start.
    fn closed(&mut self, log: &str) -> bool {
        let mut new = vec![];
        let mut look = || -> io::Result<()> {
            let mut f = std::fs::File::open(log)?;
            if f.metadata()?.len() < self.at {
                *self = Watch::default();
            }
            f.seek(SeekFrom::Start(self.at))?;
            f.read_to_end(&mut new).map(|_| ())
        };
        if look().is_err() {
            return false;
        }
        self.at += new.len() as u64;
        let mut data = std::mem::take(&mut self.tail);
        data.append(&mut new);
        let keep = CLOSED.iter().map(|c| c.len()).max().unwrap_or(1) - 1;
        self.tail = data[data.len().saturating_sub(keep)..].to_vec();
        CLOSED.iter().any(|c| holds(&data, c))
    }
}
/// How the game's run ended.
#[derive(Debug, PartialEq)]
enum Run {
    /// Its exit code, and whether a signal to the launcher ended it.
    Ended(i32, bool),
    /// It went on after that signal; it is left alone.
    #[cfg_attr(windows, allow(dead_code))]
    GoesOn,
}
/// Runs the game; its output goes to log (on Windows the exe writes KZ_LOG itself). stopped: stop::seen, the signal the
/// launcher got.
fn run(argv: &[String], cwd: &str, env: &Env, log: &str, pace: &Pace, stopped: &dyn Fn() -> i32) -> Res<Run> {
    let own = env.get("KZ_LOG") == Some(log);
    // The exe empties its log only once it runs: until then the file holds the last session, whose "window closed"
    // would stop this one at once (an install over an earlier version keeps that log). It is emptied here first.
    let file = std::fs::File::create(log).at_open(log)?;
    let out = if own {
        drop(file);
        Out::Null
    } else {
        Out::File(file)
    };
    let mut p = Cmd::new(argv).cwd(cwd).env(env).stdout(out).merge().spawn().at(&argv[0])?;
    let mut seen = Watch::default();
    let (mut looked, mut quitting) = (None::<Instant>, None::<Instant>);
    #[cfg(unix)]
    let (mut signalled, mut passed_on) = (None::<Instant>, false);
    while p.poll()?.is_none() {
        if quitting.is_none() && looked.is_none_or(|t| t.elapsed() >= pace.poll) {
            looked = Some(Instant::now());
            quitting = seen.closed(log).then(Instant::now);
        }
        // The window closing can leave the process running headless: it is stopped then, but not before it had the time
        // to finish a save (Python killed it at once).
        if quitting.is_some_and(|t| t.elapsed() >= pace.quit) {
            p.kill();
            break;
        }
        #[cfg(unix)]
        if stopped() != 0 {
            let since = signalled.get_or_insert_with(Instant::now).elapsed();
            // Ctrl+C in a terminal and Steam's stop reach the game too, and a second signal ends it at once, in the
            // middle of a save: it is passed on only to a game that does not say it is quitting.
            if since >= pace.own && !passed_on && quitting.is_none() {
                p.signal(stopped());
                passed_on = true;
            }
            if since >= pace.own + pace.quit && quitting.is_none() {
                return Ok(Run::GoesOn);
            }
        }
        std::thread::sleep(pace.poll);
    }
    let rc = p.wait()?;
    // also one that came in the last moment
    Ok(Run::Ended(rc, stopped() != 0))
}

// ------------------------------------------------------------------------------------------------- the player's side
/// A terminal the player reads: stdin and stderr are one (Linux started from a shell, not from Steam, a file manager or
/// a menu entry).
fn in_terminal() -> bool {
    has_stdin() && has_stderr() && io::stdin().is_terminal() && io::stderr().is_terminal()
}
/// A message the player sees: stderr, or a message box when Project Vekta.exe started this program (no console). On
/// Linux with no terminal (the Steam Deck, a file manager, a menu entry) a window too (zenity or kdialog, else a
/// notification), as stderr is read by no one there.
fn notify(text: &str, error: bool) {
    #[cfg(windows)]
    if !has_stderr() {
        crate::win::message_box(text, if error { 0x10 } else { 0x40 });
        return;
    }
    errln!("launch: {text}");
    if !WINDOWS && !in_terminal() {
        oneq::linux_message(text, error);
    }
}
/// input(prompt): None at the end of the input.
fn input(prompt: &str) -> Option<String> {
    write_std(false, prompt, false);
    let mut line = vec![];
    match io::stdin().lock().read_until(b'\n', &mut line) {
        Ok(1..) => Some(String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string()),
        _ => None,
    }
}
/// Yes or no: a message box without a console, else a question on the console; on Linux with no terminal zenity or
/// kdialog (neither there: no).
fn ask(text: &str) -> bool {
    if !WINDOWS && !in_terminal() {
        errln!("launch: {text}"); // as notify: Steam's or the session's log keeps what the window said
        return oneq::linux_ask(text).unwrap_or(false);
    }
    #[cfg(windows)]
    if !has_stdin() || !has_stdout() {
        return crate::win::message_box(text, 0x24) == 6; // MB_YESNO | MB_ICONQUESTION, IDYES
    }
    input(&format!("{text} [y/N] ")).is_some_and(|a| ["y", "yes"].contains(&strip(&a).to_lowercase().as_str()))
}
/// Whether a yes or no can be asked: a message box on Windows, a terminal on Linux (a launcher's pipe never answers), or
/// on Linux with no terminal a zenity or kdialog window (ask() uses it).
fn can_ask() -> bool {
    WINDOWS || io::stdin().is_terminal() || oneq::linux_tool().is_some()
}
/// report.txt's text: a line typed in a terminal (Enter skips); nothing under a message box or a window.
fn ask_note() -> String {
    if WINDOWS || !in_terminal() {
        return String::new();
    }
    input("What were you doing when it happened? One line for report.txt in the package (Enter skips): ")
        .unwrap_or_default()
}
/// A desktop on Linux with xdg-open: opens a folder or an address there. In a session of its own: a terminal that
/// closes with this program would take it along before it did anything.
fn xdg_open(what: &str) -> bool {
    if getenv("DISPLAY").is_empty() && getenv("WAYLAND_DISPLAY").is_empty() || which("xdg-open").is_none() {
        return false;
    }
    Cmd::new(&["xdg-open", what]).stdout(Out::Null).stderr(Out::Null).session().spawn().is_ok()
}
/// Explorer, with the file selected; on Linux the folder in the desktop's file manager (xdg-open) when there is a
/// desktop, and the path printed.
fn open_folder(path: &str, select: bool) {
    if WINDOWS {
        let what = if select { format!("/select,{path}") } else { path.to_string() };
        let _ = Cmd::new(&["explorer.exe", &what]).spawn();
        return;
    }
    outln!("{path}");
    xdg_open(&if select { dirname(path) } else { path.to_string() });
}
/// The address in the player's browser.
fn open_browser(url: &str) -> bool {
    #[cfg(windows)]
    return crate::win::shell_open(url);
    #[cfg(not(windows))]
    xdg_open(url)
}

// ---------------------------------------------------------------------------------------- the install and its build
/// (files checked, [problems]): the install's own files against manifest.json's sizes and SHA-256.
fn verify_install(root: &str) -> (usize, Vec<String>) {
    let man = support::manifest(root);
    let entry = |e: &Value| {
        let e = e.as_object()?;
        Some((e.get("path")?.as_str()?.to_string(), e.get("size")?.as_u64()?, e.get("sha256")?.as_str()?.to_string()))
    };
    let files = man.get("files").and_then(Value::as_array);
    let Some(files) = files.and_then(|l| l.iter().map(entry).collect::<Option<Vec<_>>>()) else {
        return (0, vec!["manifest.json (missing or unreadable)".into()]);
    };
    let mut bad = vec![];
    for (path, size, sha256) in &files {
        let p = path.split('/').fold(root.to_string(), |p, part| join2(&p, part));
        if !isfile(&p) {
            // zlib's CMake renames its zconf.h in the source tree
            if !isfile(&format!("{p}.included")) {
                bad.push(format!("{path} (missing)"));
            }
            continue;
        }
        match sha256_file(&p) {
            Err(_) => bad.push(format!("{path} (unreadable)")),
            Ok(h) if size_or0(&p) != *size || h != *sha256 => bad.push(format!("{path} (changed)")),
            Ok(_) => {}
        }
    }
    (files.len(), bad)
}
/// How a firstrun ended.
#[derive(Clone, Debug, Default, PartialEq)]
struct Built {
    rc: i32,
    /// The RESULT line.
    result: String,
    /// The REASON texts.
    reasons: Vec<String>,
}
impl Built {
    fn ok(&self) -> bool {
        self.rc == 0 && self.result.contains("ok=1")
    }
    /// The step that stopped it (step=(\S+)).
    fn step(&self) -> &str {
        let after = |i: usize| self.result[i + 5..].split(is_space).next().filter(|s| !s.is_empty());
        self.result.match_indices("step=").find_map(|(i, _)| after(i)).unwrap_or("")
    }
    /// What to tell the player: the reasons, else the RESULT line, else the exit code.
    fn why(&self) -> String {
        match (self.reasons.is_empty(), self.result.is_empty()) {
            (false, _) => self.reasons.join("\n"),
            (true, false) => self.result.clone(),
            (true, true) => format!("exit {}", code_text(self.rc)),
        }
    }
    fn code(&self) -> i32 {
        classify(self.step(), &self.reasons, self.rc, false)
    }
}
/// (the RESULT line, [REASON texts]) from firstrun's --status-file.
fn status_reasons(path: &str) -> (String, Vec<String>) {
    let text = read_text(path).unwrap_or_default();
    let lines = splitlines(&text);
    let result = lines.iter().find(|l| l.starts_with("RESULT ")).map_or(String::new(), |l| l.to_string());
    (result, lines.iter().filter_map(|l| l.strip_prefix("REASON ")).map(String::from).collect())
}
/// What starts firstrun: this program's own tool. In a debug build VEKTA_FIRSTRUN names a stand-in for the tests, its
/// words separated by "|".
fn firstrun_tool() -> Vec<String> {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("VEKTA_FIRSTRUN") {
        return v.split('|').map(String::from).collect();
    }
    myself("firstrun")
}
/// firstrun's exit code; one that could not start says why in its place.
fn exit_of(r: io::Result<i32>, reasons: &mut Vec<String>) -> i32 {
    r.unwrap_or_else(|e| {
        reasons.push(error_text(&e, None));
        1
    })
}
/// work/logs/<name>, its folder made and the file of an earlier run removed.
fn fresh_log_file(root: &str, name: &str) -> Res<String> {
    let p = join!(root, "work", "logs", name);
    makedirs(&dirname(&p))?;
    if exists(&p) {
        std::fs::remove_file(&p).at(&p)?;
    }
    Ok(p)
}
/// firstrun --bar in a console of its own.
fn rebuild(root: &str, tool: &[String]) -> Built {
    run_build(root, &[], None, tool, "repair-status.txt")
}
/// Why the build in this release folder is not the one its files make, or None. Only a folder that ships the patched
/// ps3recomp is checked: a Git clone builds with tools/build.sh, which writes no stamp.
fn stale_build(root: &str) -> Option<String> {
    let w = join!(root, "work");
    let patchset = firstrun::read_patchset(&w)?;
    let Some(stamp) = firstrun::read_stamp(&w) else { return Some("the build has no stamp".into()) };
    let shown = |k: &str| stamp.get(k).map_or("None".into(), py_str);
    for (key, want) in [("version", firstrun::read_version(root)), ("patchset", patchset)] {
        if stamp.get(key).and_then(Value::as_str) != Some(&want) {
            return Some(format!("the build is {key} {}, this install {want}", shown(key)));
        }
    }
    let choice = firstrun::read_dlss(&w).filter(|c| !c.is_empty())?;
    if stamp.get("dlss").and_then(Value::as_bool) != Some(choice == "accept") {
        let was = if stamp.truthy("dlss") { "built in" } else { "left out" };
        return Some(format!("DLSS was {was}, the choice is now {choice}"));
    }
    None
}
/// Linux with no terminal (the Steam Deck, a file manager): the zenity or kdialog UI whose progress window shows a
/// build, else None (Windows opens a console of its own; a terminal shows the bar).
fn window_ui(root: &str) -> Option<Box<dyn Ui>> {
    if WINDOWS || in_terminal() {
        return None;
    }
    match oneq::pick_ui(&join!(root, "work"), false) {
        Picked::Window(ui) => Some(ui),
        _ => None,
    }
}
/// --build-if-needed with a stale build: rebuild it; true when the game may start.
fn update_build(root: &str) -> bool {
    if !isfile(&join!(root, "work", "paths.env")) {
        return first_run(root, &Given::default()) == 0;
    }
    let tool = firstrun_tool();
    let b = match window_ui(root) {
        Some(mut ui) => run_build(root, &[], Some(&mut *ui), &tool, FIRST_STATUS),
        None => rebuild(root, &tool),
    };
    if b.ok() {
        return true;
    }
    notify(
        &format!(
            "Project Vekta was updated, and the build for the new version did not finish:\n\n{}\n\nThe log is in {}. \
             Start Project Vekta again after a fix: the build resumes where it stopped.",
            b.why(),
            join!(root, "work", "logs")
        ),
        true,
    );
    false
}
/// --repair: verify the install, then check the game files again and rebuild what changed.
fn repair(root: &str) -> i32 {
    let (checked, bad) = verify_install(root);
    if !bad.is_empty() {
        let more = if bad.len() > 5 { format!("\n... and {} more", bad.len() - 5) } else { String::new() };
        notify(
            &format!(
                "{} of the {checked} files of this install are missing or changed:\n{}{more}\n\nRun the setup program \
                 again over this folder; your saves and settings stay.",
                bad.len(),
                bad[..bad.len().min(5)].join("\n")
            ),
            true,
        );
        return 1;
    }
    if !ask(&format!(
        "The {checked} files of this install are intact.\n\nCheck your game files again and rebuild what changed? Steps \
         whose inputs did not change are kept, so this takes from a minute to a full build; a console window shows the \
         progress."
    )) {
        return 0;
    }
    let b = rebuild(root, &firstrun_tool());
    if b.ok() {
        notify(
            "Verified: the install's files are intact, your game files pass the check and the port is up to date.",
            false,
        );
        return 0;
    }
    notify(
        &format!(
            "The check or the build did not finish:\n\n{}\n\nThe log is in {}.",
            b.why(),
            join!(root, "work", "logs")
        ),
        true,
    );
    if b.rc == 0 { 1 } else { b.rc }
}

// ----------------------------------------------------------------------------------------------- how the game ended
fn log_tail(log: &str) -> String {
    let text = read_text(log).unwrap_or_default();
    let lines: Vec<&str> =
        splitlines(&text).into_iter().map(|l| l.trim_end_matches(is_space)).filter(|l| !l.is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(12)..].join("\n");
    let skip = tail.chars().count().saturating_sub(1500);
    tail.chars().skip(skip).collect()
}
/// The message for one of KZ1HD's own exit codes (EXE_LINES): the exe's own line from the log, else kz_exit.h's text;
/// None for any other code.
fn exit_code_text(rc: i32, log: &str) -> Option<String> {
    let (_, start, skip) = EXE_LINES.iter().find(|l| code(l.0) == rc)?;
    let text = read_text(log).unwrap_or_default();
    let line = text.split('\n').find(|l| l.starts_with(start)).map(|l| strip(&l[skip.len()..]));
    Some(line.unwrap_or(exit_text(rc)).to_string())
}
fn early_exit_text(rc: i32, log: &str) -> String {
    let tail = log_tail(log);
    format!(
        "The game stopped right after it started (exit code {}).\n\n{}The whole log: {log}",
        code_text(rc),
        if tail.is_empty() { "It wrote no log.\n\n".into() } else { format!("The end of its log:\n{tail}\n\n") }
    )
}
/// The message for a session that ended abnormally: what the code means and the crash signature.
fn unexpected_text(rec: &Dict, log: &str) -> String {
    let mut s = format!(
        "The game closed unexpectedly.\n\nExit {}: {} ({}, after {} s).",
        rec.text("exit_text"),
        rec.text("meaning"),
        rec.text("kind"),
        rec.int("seconds")
    );
    if rec.text("kind") == "gpu-lost" && EXIT.contains_key("GPU_LOST") {
        s += &format!("\n{}", exit_text(code("GPU_LOST")));
    }
    if rec.truthy("signature") {
        s += &format!("\nSignature: {}", rec.text("signature"));
    }
    s + &format!("\n\nThe log: {log}")
}

// ---------------------------------------------------------------------------------------------- the support package
fn saves_folder(root: &str, env: &Env) -> String {
    let e = kzbuild::resolve(env, root);
    data_dir(root, e.text("KZ_VFS"), &e)
}
/// --open-data: the saves and settings folder in Explorer (made if it is not there yet).
fn open_data(root: &str) -> i32 {
    let d = saves_folder(root, &Env::os());
    if let Err(e) = makedirs(&d) {
        notify(&format!("cannot open {d}: {e}"), true);
        return 1;
    }
    open_folder(&d, false);
    0
}
fn desktop(env: &Env) -> String {
    let home = env.get("USERPROFILE").filter(|h| !h.is_empty()).map_or_else(home, String::from);
    let d = join!(&home, "Desktop");
    if isdir(&d) { d } else { home }
}
/// The bug form's "How did you install it" answer.
fn install_kind(root: &str, env: &Env) -> &'static str {
    let kind = match env.text("KZ_STARTED_BY") {
        "" => started_by(root, env),
        k => k.to_string(),
    };
    match kind.as_str() {
        "setup" => "Setup program (Windows)",
        "recomplauncher" => "RecompLauncher",
        "quiver" => "Quiver Launcher",
        "source" => "From source (Git)",
        _ if WINDOWS => "Windows zip",
        _ => "Linux folder",
    }
}
/// urllib.parse.quote_plus
fn quote_plus(s: &str) -> String {
    let one = |b: u8| match b {
        b' ' => "+".to_string(),
        b if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    s.bytes().map(one).collect()
}
/// GitHub's bug form (.github/ISSUE_TEMPLATE/bug_report.yml), its fields filled from the package's facts.
fn issue_url(root: &str, env: &Env) -> String {
    let s = support::summary(root);
    let mut system = vec![s.text("system").to_string()];
    system.extend(s.truthy("gpu").then(|| format!("GPU {}", s.text("gpu"))));
    system.extend(s.truthy("driver").then(|| format!("driver {}", s.text("driver"))));
    system.retain(|x| !x.is_empty());
    let mut log = vec![];
    if let Some(sess) = s.get("session").and_then(Value::as_object).filter(|d| !d.is_empty()) {
        let or = |k: &str, other: &str| sess.get(k).map_or(other.to_string(), py_str);
        log.push(format!(
            "Last session: exit {} ({}) after {} s, {}",
            or("exit_text", &or("exit", "None")),
            or("meaning", ""),
            or("seconds", "?"),
            or("kind", "?")
        ));
    }
    if s.truthy("signature") {
        log.push(format!("Crash signature: {}", s.get("signature").map_or(String::new(), py_str)));
    }
    log.push("The support package (project-vekta-support-*.zip) is attached above.".into());
    let red = firstrun::redactor();
    let fields = [
        ("template", "bug_report.yml".to_string()),
        ("version", s.get("version").map_or(String::new(), py_str)),
        ("platform", if WINDOWS { "Windows" } else { "Linux" }.into()),
        ("install", install_kind(root, env).into()),
        ("system", system.join("; ").chars().take(300).collect()),
        ("logs", log.join("\n")),
    ];
    let query: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", quote_plus(&red(v)))).collect();
    format!("{ISSUE_FORM}?{}", query.join("&"))
}
/// --support-package: support's zip; says where it is, opens its folder, then offers GitHub's bug form. note: the
/// player's words, None to ask for them.
fn support_package(root: &str, out: &str, note: Option<&str>) -> i32 {
    let env = Env::os();
    let note = note.map_or_else(ask_note, String::from);
    let out = if out.is_empty() { desktop(&env) } else { out.to_string() };
    let red = firstrun::redactor();
    let (dest, skipped) = match support::build(root, &saves_folder(root, &env), &out, &*red, &now().stamp(), &note) {
        Ok(r) => r,
        Err(e) => {
            notify(&format!("the support package could not be written: {e}"), true);
            return 1;
        }
    };
    if dest.is_empty() {
        notify(
            "Nothing to put in a support package yet: no logs and no settings. Start the game once, then try again.",
            false,
        );
        return 1;
    }
    let left = if skipped.is_empty() { String::new() } else { format!("\n\nLeft out: {}", skipped.join(", ")) };
    let ready = format!(
        "The support package is ready:\n{dest}\n\nIt holds the logs, the crash reports and the settings (your user \
         folder is written as ~), not your saves or game files. Attach it to your bug report.{left}"
    );
    let form = format!("The bug report form: {ISSUE_FORM}?template=bug_report.yml");
    open_folder(&dest, true);
    if !can_ask() {
        notify(&format!("{ready}\n\n{form}"), false);
    } else if ask(&format!(
        "{ready}\n\nOpen the bug report form on GitHub in your browser? The version, your system and the crash signature \
         are filled in; you attach the zip there yourself, and nothing is sent until you submit it."
    )) && !open_browser(&issue_url(root, &env))
    {
        notify(&form, false); // no desktop, or no browser: the address to type
    }
    0
}
/// text, then "Make a support package now?": yes makes it (support_package). Without a way to ask, the text and how to
/// make one later.
fn offer_report(root: &str, text: &str) {
    if !can_ask() {
        let how =
            if WINDOWS { "scripts\\support.cmd" } else { "scripts/support.sh or ./project-vekta --support-package" };
        notify(&format!("{text}\n\nFor a bug report, make a support package: {how}"), true);
    } else if ask(&format!(
        "{text}\n\nMake a support package now? It is a zip of the logs and crash reports for a bug report; nothing is \
         sent anywhere."
    )) {
        support_package(root, "", None);
    }
}

// --------------------------------------------------------------------------------------------------------- a session
/// At start: the last session never ended (sessions.jsonl): said once, with the support package's offer.
fn check_unfinished(root: &str, work: &str, log: &str) -> bool {
    let Some(last) = sessions::unfinished(work) else { return false };
    offer_report(
        root,
        &format!(
            "The last session (started {}) did not end normally: the PC lost power or restarted, or the game or the \
             launcher was stopped from outside.",
            last.get("start").map_or("?".into(), py_str)
        ),
    );
    let _ = sessions::mark_interrupted(work, log);
    true
}
/// `play`, with Ctrl+C, SIGTERM and a closed terminal caught meanwhile: after one of them this program ends as the
/// signal says, once the session has its end.
fn play_or_stop(root: &str, argv: &[String], cwd: &str, env: &Env, log: &str) -> (i32, Dict) {
    // Windows: the game is on no console, so Ctrl+C there ends the launcher alone, as before
    #[cfg(unix)]
    stop::catch(true);
    let played = play(root, argv, cwd, env, log, &PACE, &stop::seen);
    #[cfg(unix)]
    {
        stop::release();
        if stop::seen() != 0 {
            stop::end_by(stop::seen());
        }
    }
    played.unwrap_or_default() // None only after a signal
}
/// One session: the log history, the run, the session's line and record (sessions). (exit code, record), None for a game
/// that goes on after a signal to the launcher. A game that cannot be started is a session that failed, with the
/// system's reason in its log.
fn play(
    root: &str,
    argv: &[String],
    cwd: &str,
    env: &Env,
    log: &str,
    pace: &Pace,
    stopped: &dyn Fn() -> i32,
) -> Option<(i32, Dict)> {
    let work = env.text("KZ_WORK");
    let start = || -> Res<Dict> {
        makedirs(env.text("KZ_CRASH_DIR"))?;
        sessions::rotate(work, log)?;
        sessions::prune(work);
        let of = |d: Option<Dict>| d.filter(|d| d.truthy("version")).map(|d| py_str(&d["version"]));
        let version = of(Some(support::manifest(root)))
            .or_else(|| of(firstrun::read_stamp(work)))
            .unwrap_or_else(|| firstrun::read_version(root));
        sessions::begin(work, &version, env.text("KZ_STARTED_BY"))
    };
    let sess = start().ok();
    let before = sessions::report_files(work);
    let t0 = Instant::now();
    let ended = run(argv, cwd, env, log, pace, stopped).unwrap_or_else(|e| {
        let _ = std::fs::write(log, format!("[launcher] the game could not be started: {e}\n"));
        Run::Ended(1, false)
    });
    let Run::Ended(rc, by_player) = ended else { return None };
    let seconds = t0.elapsed().as_secs_f64();
    let seen = sessions::scan(log);
    let reports = sessions::reports_since(work, &before);
    let wide = wide_code(rc);
    let mut kind = sessions::classify(wide, &seen, &EXIT, &reports);
    if by_player && !sessions::is_bad(&kind) {
        kind = "quit".into(); // also a game that was still starting, and ended by the signal itself
    }
    let line = sessions::end_line(wide, seconds, &kind, &EXIT);
    // each on its own: a log that cannot be written again (a full disk) does not leave the session without its end
    let _ = sessions::tidy(log, &*firstrun::redactor(), &line);
    let done = sess
        .and_then(|s| sessions::finish(work, s, wide, seconds, &kind, &reports, seen.text("signature"), &EXIT).ok());
    let rec = done.unwrap_or_else(|| {
        let mut rec = Dict::new();
        rec.set("exit", wide);
        rec.set("exit_text", sessions::exit_text(wide));
        rec.set("meaning", sessions::meaning(wide, &EXIT));
        rec.set("kind", kind);
        rec.set("seconds", seconds as i64);
        rec.set("reports", reports);
        rec.set("signature", seen.text("signature"));
        rec
    });
    Some((rc, rec))
}

// ------------------------------------------------------------------------------------------ what the launcher was given
/// The options about the game and its build.
#[derive(Clone, Debug, Default)]
struct Given {
    game: Option<String>,
    eboot: Option<String>,
    psarc: Option<String>,
    /// "" for --rpcs3 alone: its usual places.
    rpcs3: Option<String>,
    copy: Option<String>,
    rap: Option<String>,
    disc: Option<String>,
    dlss: Option<String>,
    jobs: Option<i64>,
    timeout: Option<f64>,
}
impl Given {
    fn new(a: &Args) -> Given {
        let text = |n: &str| a.get(n).map(String::from);
        let some = |n: &str| text(n).filter(|v| !v.is_empty());
        Given {
            game: some("--game"),
            eboot: some("--eboot"),
            psarc: some("--psarc"),
            rpcs3: text("--rpcs3"),
            copy: some("--copy"),
            rap: some("--rap"),
            disc: some("--disc"),
            dlss: some("--dlss"),
            jobs: a.int("--jobs").filter(|n| *n != 0),
            timeout: a.float("--timeout").filter(|t| *t != 0.0),
        }
    }
    fn jobs(&self) -> Vec<String> {
        self.jobs.map_or(vec![], |n| vec!["--jobs".into(), n.to_string()])
    }
}
/// No copy, no file, no RPCS3 folder given, none in the environment, and no paths saved by an earlier run.
fn nothing_given(root: &str, a: &Given, env: &Env) -> bool {
    [&a.game, &a.eboot, &a.psarc, &a.disc, &a.copy, &a.rpcs3].into_iter().all(Option::is_none)
        && INPUTS.iter().all(|(_, var)| env.text(var).is_empty())
        && !isfile(&join!(root, "work", "paths.env"))
}
/// firstrun's options for what the launcher was given. The game field (--game alone, as RecompLauncher's one box passes
/// it: an installed game folder, a disc's folder, a .pkg or an .iso) and --copy go to firstrun --copy PATH (intake says
/// what the copy is and how to make it ready), with --rap FILE for a PlayStation Store package's licence. --game with
/// --eboot (or KZ_EBOOT) and --psarc are the decrypted files, passed on as they are (all of them are saved in
/// work/paths.env once the check passes); --disc PATH and --rpcs3 [DIR] too. With nothing given or saved, --rpcs3: RPCS3
/// and the game in their usual places, for a launcher that asks nothing (--prepare); the launcher's own first start asks
/// the one question first (first_run).
fn firstrun_args(root: &str, a: &Given, env: &Env) -> Vec<String> {
    let (mut game, mut copy) = (a.game.as_deref(), a.copy.as_deref());
    // --game X --rpcs3 DIR keeps both: the game in that RPCS3 (firstrun's --rpcs3 way, which reads the hint); a --copy
    // would drop the RPCS3 the player named
    let rpcs3_named = a.rpcs3.as_deref().is_some_and(|r| !r.is_empty());
    if copy.is_none() && a.disc.is_none() && a.eboot.is_none() && env.text("KZ_EBOOT").is_empty() && !rpcs3_named {
        copy = game.take();
    }
    let mut out: Vec<String> = vec![];
    let mut add = |opt: &str, path: Option<&str>| {
        if let Some(p) = path {
            out.extend([opt.to_string(), abspath(p)]);
        }
        path.is_some()
    };
    add("--game", game);
    add("--eboot", a.eboot.as_deref());
    add("--psarc", a.psarc.as_deref());
    if add("--copy", copy) {
        add("--rap", a.rap.as_deref());
    } else if !add("--disc", a.disc.as_deref()) {
        match a.rpcs3.as_deref() {
            Some("") => out.push("--rpcs3".into()),
            Some(dir) => out.extend(["--rpcs3".into(), abspath(dir)]),
            None if nothing_given(root, a, env) => out.push("--rpcs3".into()),
            None => {}
        }
    }
    out.extend(a.jobs());
    // the player's answer to NVIDIA's DLSS SDK licence (recomplauncher.json's tick)
    if let Some(d) = &a.dlss {
        out.extend(["--dlss".to_string(), d.clone()]);
    }
    out
}
/// The environment firstrun builds in: the Linux release folder's pinned toolchain when it is there.
fn firstrun_env(root: &str) -> Env {
    let mut e = Env::os();
    if !WINDOWS && isdir(&join!(root, "work", "toolchain-cache", "zig")) {
        e.set("KZ_LINUX_TOOLCHAIN", "pinned");
    }
    e
}
/// The exit code (kz_exit.h) for a first run that did not finish: firstrun's failing step and REASON lines.
fn classify(step: &str, reasons: &[String], rc: i32, timed_out: bool) -> i32 {
    let text = reasons.join("\n");
    // the first 40 characters of a help text (all ASCII) are enough to know it by
    let any = |help: fn(&str) -> &'static str, codes: &[&str]| {
        codes.iter().any(|c| help(c).get(..40).is_some_and(|start| text.contains(start)))
    };
    code(if timed_out || rc == 130 || step == "cancelled" {
        "STOPPED"
    } else if rc == 2 {
        "USAGE"
    } else if text.contains("CPU: ") {
        "CPU"
    } else if any(rpcs3_import::help, &["not_found", "not_rpcs3", "no_exe", "game_no_rpcs3"]) {
        "NO_RPCS3"
    } else if step == "data" {
        "NO_DATA_KEY"
    } else if any(rpcs3_disc::help, &["psn_pkg", "eu_pkg"]) {
        "FILE_MISSING" // a Store package that needs its .rap: "answer the question again", not another edition
    } else if text.contains("DIFFERENT")
        || any(rpcs3_import::help, &["wrong_file"])
        || any(rpcs3_disc::help, &["not_pkg", "bad_pkg"])
    {
        "WRONG_EDITION"
    } else if ["check", "rpcs3", "disc", "copy"].contains(&step) {
        "FILE_MISSING"
    } else {
        "BUILD_FAILED"
    })
}

// --------------------------------------------------------------------------------------------- firstrun's progress
/// A "PROGRESS ..." or "RESULT ..." line's key=value field.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().skip(1).filter_map(|kv| kv.split_once('=')).filter(|kv| kv.0 == key).last().map(|kv| kv.1)
}
/// A PROGRESS line: (percent, what the bar says). file=, always the last field, is the rest of the line (names have
/// spaces).
fn progress(line: &str) -> (f64, String) {
    let (head, file) = line.split_once(" file=").unwrap_or((line, ""));
    let name = field(head, "name").unwrap_or("");
    let label = match name {
        "rpcs3" => "Making the decrypted copies with your RPCS3",
        "disc" => "Installing the game from your disc with the official RPCS3",
        "copy" => "Getting your game ready",
        _ => STEPS.iter().find(|s| s.0 == name).map_or(name, |s| s.1),
    };
    let file = strip(file);
    let label = if file.is_empty() { label.to_string() } else { format!("{label} ({file})") };
    (field(head, "pct").and_then(|p| p.parse().ok()).unwrap_or(0.0), label)
}
/// The child's lines as they come, until it closes its output.
fn each_line(p: &mut Proc, mut f: impl FnMut(&str)) {
    let Some(out) = p.out.take() else { return };
    let mut out = io::BufReader::new(out);
    let mut raw = vec![];
    while matches!(out.read_until(b'\n', &mut raw), Ok(1..)) {
        f(String::from_utf8_lossy(&raw).trim_end_matches(['\r', '\n']));
        raw.clear();
    }
}
/// --prepare: firstrun without a window or a question. Prints 'progress <0..1> <text>' lines, and on a failure one
/// 'Reason: <text>' line at the end (RecompLauncher shows it to the player as it is); returns 0 when built, else
/// kz_exit.h's code. --timeout SECS stops the run cleanly (firstrun's stop file; the next run resumes) and returns
/// STOPPED.
fn prepare(root: &str, a: &Given, tool: &[String], out: &mut dyn FnMut(&str)) -> i32 {
    let started = || -> Res<(String, Proc)> {
        let stop = fresh_log_file(root, "prepare-stop")?;
        let mut argv = tool.to_vec();
        argv.extend(["--root", root, "--stop-file", &stop].map(String::from));
        argv.extend(firstrun_args(root, a, &Env::os()));
        let p =
            Cmd::new(&argv).cwd(root).env(&firstrun_env(root)).stdout(Out::Pipe).merge().tree().no_window().spawn()?;
        Ok((stop, p))
    };
    let (stop, mut p) = match started() {
        Ok(r) => r,
        Err(e) => {
            out(&format!("Reason: {}", squash(&e.text)));
            return code("FAILED");
        }
    };
    let timed = Arc::new(AtomicBool::new(false));
    let (ended, wait_end) = mpsc::channel::<()>();
    if let Some(secs) = a.timeout {
        let timed = timed.clone();
        let limit = Duration::try_from_secs_f64(secs.max(0.0)).unwrap_or(Duration::MAX);
        std::thread::spawn(move || {
            if wait_end.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                timed.store(true, Ordering::SeqCst);
                let _ = std::fs::write(&stop, "");
            }
        });
    }
    let (mut ok, mut step, mut reasons) = (false, String::new(), vec![]);
    each_line(&mut p, |line| {
        if line.starts_with("PROGRESS ") {
            let (pct, label) = progress(line);
            out(&format!("progress {:.3} {label}", (pct / 100.0).min(1.0)));
        } else if let Some(why) = line.strip_prefix("REASON ") {
            reasons.push(why.to_string());
        } else if line.starts_with("RESULT ") {
            ok = field(line, "ok") == Some("1");
            step = field(line, "step").unwrap_or("").to_string();
        }
    });
    let rc = exit_of(p.wait(), &mut reasons);
    drop(ended);
    if ok && rc == 0 {
        out("progress 1.000 Ready");
        return 0;
    }
    let timed = timed.load(Ordering::SeqCst);
    let code = classify(&step, &reasons, rc, timed);
    let why = match (timed, reasons.first()) {
        (true, _) => {
            format!("stopped after {:?} s (--timeout): {}", a.timeout.unwrap_or_default(), exit_text(code))
        }
        (false, Some(r)) => r.clone(),
        (false, None) => exit_text(code).to_string(),
    };
    out(&format!("Reason: {}", squash(&why)));
    code
}
const FIRST_STATUS: &str = "first-status.txt";
/// firstrun --bar with args: on Windows in a console of its own (its one bar), on Linux into ui's progress window (fed
/// by the PROGRESS lines), else in this terminal. status: the name of its status file in work/logs.
fn run_build(root: &str, args: &[String], ui: Option<&mut dyn Ui>, tool: &[String], status: &str) -> Built {
    let status = match fresh_log_file(root, status) {
        Ok(p) => p,
        Err(e) => return Built { rc: 1, result: String::new(), reasons: vec![e.text] },
    };
    let argv = |bar: &[&str]| -> Vec<String> {
        let own = [&["--root", root], bar, &["--status-file", &status]].concat();
        tool.iter().cloned().chain(own.into_iter().map(String::from)).chain(args.iter().cloned()).collect()
    };
    let env = firstrun_env(root);
    let mut failed = vec![];
    let rc = match ui.and_then(|ui| ui.progress()) {
        None => exit_of(Cmd::new(&argv(&["--bar"])).cwd(root).env(&env).tree().new_console().status(), &mut failed),
        Some(mut window) => {
            let p = Cmd::new(&argv(&[])).cwd(root).env(&env).stdout(Out::Pipe).merge().tree().spawn();
            let rc = p.and_then(|mut p| {
                each_line(&mut p, |line| {
                    if line.starts_with("PROGRESS ") {
                        let (pct, label) = progress(line);
                        window.show(pct.min(99.0) as i64, &label);
                    }
                });
                p.wait()
            });
            window.end();
            exit_of(rc, &mut failed)
        }
    };
    let (result, mut reasons) = status_reasons(&status);
    reasons.extend(failed);
    Built { rc, result, reasons }
}

// ------------------------------------------------------------------------------------------------- the first start
/// The DLSS question's text; {url} and {script} are filled in.
const DLSS_GUI: &str = "NVIDIA DLSS (optional, for NVIDIA RTX graphics cards): download it from NVIDIA during the \
                        build?\n\nYes means you accept NVIDIA's DLSS SDK licence: {url}\n\nNo: the game uses AMD FSR \
                        3.1 instead. You can change this later with {script} --dlss accept.";
/// The DLSS question of the window door, asked once (work/dlss-choice keeps the answer), for oneq::choose: the
/// confirmation's line, or None.
fn dlss_question(root: &str, ui: &mut dyn Ui) -> Option<String> {
    // The Linux release folder's own toolchain cannot link DLSS (firstrun_env sets it for the build, not in this
    // process), or no NVIDIA driver on this Windows PC: DLSS could not run, so it is not asked.
    if firstrun::dlss_unavailable(&firstrun_env(root)).is_some() || !oneq::nvidia_present() {
        return None;
    }
    dlss_answer(root, ui)
}
fn dlss_answer(root: &str, ui: &mut dyn Ui) -> Option<String> {
    let work = join!(root, "work");
    let choice = firstrun::read_dlss(&work).filter(|c| !c.is_empty()).unwrap_or_else(|| {
        let script = if WINDOWS { "scripts\\run.cmd" } else { "scripts/run.sh" };
        let yes = ui.yes_no(&DLSS_GUI.replace("{url}", firstrun::DLSS_LICENSE_URL).replace("{script}", script));
        let choice = if yes { "accept" } else { "decline" };
        let _ = firstrun::write_dlss(&work, choice);
        choice.into()
    });
    (choice == "accept").then(|| "NVIDIA DLSS: downloaded from NVIDIA during the build.".into())
}
const SUPPORT_OFFER: &str =
    "Make a support package now? It is a zip of the logs for a bug report. Nothing is sent anywhere.";

/// The questions' own exit code as the launcher's: 0 built, 130 stopped, any other not prepared.
fn questions_code(rc: i32) -> i32 {
    match rc {
        0 => 0,
        130 => code("STOPPED"),
        _ => code("NOT_PREPARED"),
    }
}
/// argv (the first run's console questions) in this terminal, on Windows in a console of its own.
fn console(root: &str, argv: &[String]) -> i32 {
    questions_code(Cmd::new(argv).cwd(root).tree().new_console().status().unwrap_or(1))
}
/// argv (the first run's console questions) in a new terminal window (oneq::terminal_argv with its markers), waited for
/// until the questions end, even when the terminal program returns at once (gnome-terminal): 0 when built, else
/// kz_exit.h's code; None when no terminal could be opened or it never started the questions.
fn run_in_terminal(root: &str, argv: &[String]) -> Option<i32> {
    let done = fresh_log_file(root, "terminal-done").ok()?;
    let started = fresh_log_file(root, "terminal-done.started").ok()?;
    let mut p = Cmd::new(&oneq::terminal_argv(argv, Some(&done))?).cwd(root).spawn().ok()?;
    let nap = || std::thread::sleep(Duration::from_millis(500));
    wait_terminal(&done, &started, &mut || !matches!(p.poll(), Ok(None)), &nap, Duration::from_secs(20), &pid_alive)
}
/// gone: whether the terminal program ended.
fn wait_terminal(
    done: &str,
    started: &str,
    gone: &mut dyn FnMut() -> bool,
    nap: &dyn Fn(),
    start_wait: Duration,
    alive: &dyn Fn(i32) -> bool,
) -> Option<i32> {
    let number = |p: &str| read_text(p).ok().and_then(|t| strip(&t).parse::<i32>().ok());
    let t0 = Instant::now();
    while !exists(done) {
        if exists(started) {
            let pid = number(started).unwrap_or(0);
            if pid != 0 && !alive(pid) && !exists(done) {
                return Some(code("STOPPED")); // the window was closed while the questions were open
            }
        } else if gone() && t0.elapsed() > start_wait {
            return None;
        }
        nap();
    }
    Some(questions_code(number(done).unwrap_or(1)))
}
#[cfg(unix)]
fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there
    unsafe { libc::kill(pid, 0) == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) }
}
#[cfg(windows)]
fn pid_alive(_: i32) -> bool {
    true // terminals are opened on Linux only
}
/// After an install in zenity's or kdialog's window: offer the applications-menu entry, as scripts/run.sh does in a
/// terminal. Not in the Steam Deck's Game Mode (no such menu), nor when the entry already starts this folder.
fn offer_menu_entry(root: &str, ui: &mut dyn Ui, env: &Env) {
    if WINDOWS || env.text("XDG_CURRENT_DESKTOP").to_lowercase().contains("gamescope") {
        return;
    }
    if read_text(&firstrun::desktop_path()).is_ok_and(|t| t == firstrun::desktop_entry(root))
        || !ui.yes_no("Project Vekta is installed. Add it to the applications menu?")
    {
        return;
    }
    if let Err(e) = firstrun::install_desktop(root) {
        ui.info(&format!("The menu entry could not be written: {e}\n\nThe game starts all the same."), true);
    }
}
/// scripts/run.cmd or scripts/run.sh (the first run's questions on a console) as an argv, when the folder has it.
fn questions_script(root: &str) -> Option<Vec<String>> {
    let script = join!(root, "scripts", if WINDOWS { "run.cmd" } else { "run.sh" });
    if !isfile(&script) {
        return None;
    }
    let shell: &[&str] = if WINDOWS { &["cmd.exe", "/c"] } else { &["sh"] };
    Some(shell.iter().map(|s| s.to_string()).chain([script]).collect())
}
/// The launcher's first start with nothing given or saved: the one question (oneq::choose) in the system's own window
/// (WinUi on Windows; zenity or kdialog on Linux with no terminal), or the first run's console questions in this
/// terminal or a new one (scripts/run.sh; run.cmd when PowerShell cannot show the window). Returns 0 when built, else
/// kz_exit.h's code; None when no question can be shown at all (the automatic search then runs, as before 0.9.0).
fn ask_first(root: &str, a: &Given) -> Option<i32> {
    let work = join!(root, "work");
    let questions = questions_script(root).unwrap_or_else(|| {
        let mut v = firstrun_tool();
        v.extend(["--root", root, "--interactive", "--bar"].map(String::from));
        v
    });
    match oneq::pick_ui(&work, !WINDOWS && in_terminal()) {
        Picked::Console => Some(console(root, &questions)),
        Picked::None => run_in_terminal(root, &questions),
        Picked::Window(mut ui) => {
            let mut dlss = |ui: &mut dyn Ui| dlss_question(root, ui);
            let choice = oneq::choose(&mut *ui, root, &work, None, None, Some(&mut dlss), &[]);
            if ui.failed() {
                // PowerShell, zenity or kdialog could not show its window: the console's questions (a new terminal on
                // Linux)
                return if WINDOWS { Some(console(root, &questions)) } else { run_in_terminal(root, &questions) };
            }
            let Some(choice) = choice else { return Some(code("STOPPED")) };
            Some(build_chosen(root, a, &choice.args, &mut *ui, &firstrun_tool()))
        }
    }
}
/// The build after the window's question.
fn build_chosen(root: &str, a: &Given, args: &[String], ui: &mut dyn Ui, tool: &[String]) -> i32 {
    let args: Vec<String> = args.iter().cloned().chain(a.jobs()).collect();
    let b = run_build(root, &args, Some(&mut *ui), tool, FIRST_STATUS);
    if b.ok() {
        offer_menu_entry(root, ui, &Env::os());
        return 0;
    }
    let rc = b.code();
    if rc != code("STOPPED") && ui.yes_no(&format!("{}\n\n{SUPPORT_OFFER}", why_failed(rc, &b))) {
        support_package(root, "", Some(""));
    }
    rc
}
/// kz_exit.h's text for the code, then the first reasons.
fn why_failed(rc: i32, b: &Built) -> String {
    std::iter::once(exit_text(rc)).chain(b.reasons.iter().take(3).map(String::as_str)).collect::<Vec<_>>().join("\n")
}
/// Before the first build (--build-if-needed). With nothing given or saved: the one question first (ask_first). Else
/// firstrun --bar in a console of its own (on Windows; on Linux in this terminal) with what the launcher was given. When
/// no question could be shown and the automatic search finds no RPCS3, the first run's questions (scripts/run.cmd,
/// scripts/run.sh) where a console can show them. Returns 0 when built, else kz_exit.h's code; the reason is told.
fn first_run(root: &str, a: &Given) -> i32 {
    let env = Env::os();
    if nothing_given(root, a, &env)
        && let Some(rc) = ask_first(root, a)
    {
        return rc;
    }
    let args = firstrun_args(root, a, &env);
    // Linux with no terminal: the build in zenity's or kdialog's progress window (it ran out of sight before)
    let mut ui = window_ui(root);
    let ui = ui.as_mut().map(|u| &mut **u as &mut dyn Ui);
    let b = run_build(root, &args, ui, &firstrun_tool(), FIRST_STATUS);
    if b.ok() {
        return 0;
    }
    let rc = b.code();
    if rc == code("NO_RPCS3")
        && args == ["--rpcs3"]
        && (WINDOWS || in_terminal())
        && let Some(questions) = questions_script(root)
    {
        return console(root, &questions);
    }
    if rc == code("STOPPED") {
        notify(&why_failed(rc, &b), true);
    } else {
        offer_report(root, &why_failed(rc, &b));
    }
    rc
}

/// Whether a Vulkan loader can be opened (vulkan-1.dll, libvulkan.so.1): without one the game cannot draw.
pub fn vulkan_present() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::FreeLibrary;
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
        // SAFETY: the system's own search for its loader, as the game does it
        unsafe {
            let h = LoadLibraryW(crate::win::wide("vulkan-1.dll").as_ptr());
            !h.is_null() && FreeLibrary(h) != 0
        }
    }
    #[cfg(not(windows))]
    crate::precheck::has_library("libvulkan.so.1") // a static program opens no library: it is looked for
}

// ---------------------------------------------------------------------------------------------------------- main
fn spec() -> Spec {
    Spec::new(
        "vekta launch",
        "Start the game from a built tree: the release folder's play.cmd (and the launcher) run this on Windows; on \
         Linux tools/play.sh does the same and stays the documented way.",
    )
    .opt("--root", "the port's folder")
    .flag("--dry-run", "print the command, the folders and the settings, and start nothing")
    .flag("--fullscreen", "start in full screen")
    .flag(
        "--build-if-needed",
        "before the first build, check the files and build (the launchers Project Vekta.exe and project-vekta pass it)",
    )
    .flag(
        "--prepare",
        "check the files and build without a window or a question: 'progress <0..1> <text>' lines, a 'Reason: <text>' \
         line on a failure, exit 0 when built (else kz_exit.h's code)",
    )
    .opt("--timeout", "SECS; with --prepare: stop after SECS (it resumes)")
    .float()
    .opt(
        "--jobs",
        "parallel build jobs (default: KZ_JOBS, else from free memory); fewer for a PC that gets too hot or switches \
         off while compiling",
    )
    .int()
    .opt("--game", "your game (KZ_GAME; kept in work/paths.env)")
    .opt("--eboot", "your eboot (KZ_EBOOT; kept in work/paths.env)")
    .opt("--psarc", "your psarc (KZ_PSARC; kept in work/paths.env)")
    .opt_maybe("--rpcs3", "take the game from your RPCS3 (a folder, else its usual places)")
    .opt("--copy", "your game: a folder, a .pkg or an .iso (any copy the port takes: vekta intake)")
    .opt("--rap", "with --copy: the .rap licence file of a PlayStation Store package")
    .opt(
        "--disc",
        "install the game from your Killzone Trilogy disc (its folder, or PS3_EXTRA's package) or your European Killzone \
         disc (a copy of its folder) with the official RPCS3, downloaded for this (no RPCS3 of yours needed)",
    )
    .opt("--dlss", "accept: you accept NVIDIA's DLSS SDK licence and the build downloads it (firstrun --dlss)")
    .choices(&["accept", "decline"])
    .flag("--repair", "\"Verify and rebuild\": check the install, then rebuild")
    .flag("--open-data", "\"Open saves folder\"")
    .flag("--support-package", "\"Make a support package\": a zip of the logs")
    .opt("--out", "with --support-package: the folder for the zip (default: the Desktop)")
    .opt("--move-data", "move the saves and settings to %APPDATA%\\Project Vekta or into the install folder")
    .choices(&["appdata", "portable"])
}
/// An error in this program itself, said where the player sees it: without a console the text on standard error went
/// nowhere, and the window just closed.
fn say_panics() {
    std::panic::set_hook(Box::new(|info| {
        let text = "Project Vekta stopped: there is an error in the program itself. Start it again; if this comes back, \
                    please report it with the text below";
        notify(&format!("{text}: {ISSUE_FORM}\n\n{info}"), true);
        std::process::exit(1);
    }));
}
pub fn main(argv: &[String]) -> i32 {
    say_panics();
    let a = match spec().parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let root = a.get("--root").map_or_else(root, abspath);
    let given = Given::new(&a);
    if a.has("--prepare") {
        return prepare(&root, &given, &firstrun_tool(), &mut |line| outln!("{line}"));
    }
    if a.has("--repair") {
        return repair(&root);
    }
    if a.has("--open-data") {
        return open_data(&root);
    }
    if a.has("--support-package") {
        return support_package(&root, a.get("--out").unwrap_or(""), None);
    }
    if let Some(to) = a.get("--move-data") {
        let r = move_data(&root, to, &Env::os());
        let ok = r.is_ok();
        notify(&r.unwrap_or_else(|e| e), !ok);
        return i32::from(!ok);
    }
    let (dry, build) = (a.has("--dry-run"), a.has("--build-if-needed") && !a.has("--dry-run"));
    let plan = || plan(&root, None, a.has("--fullscreen"), false);
    let planned = match plan() {
        Err(e) if !build => {
            notify(&format!("{e}\n\n{}", exit_text(code("NOT_PREPARED"))), true);
            return code("NOT_PREPARED");
        }
        Err(_) => {
            let rc = first_run(&root, &given);
            if rc != 0 {
                return rc;
            }
            plan() // the first run built it: play
        }
        Ok(p) => {
            if let Some(why) = if build { stale_build(&root) } else { None } {
                outln!("launch: rebuilding first: {why}");
                if !update_build(&root) {
                    return 1;
                }
            }
            Ok(p)
        }
    };
    let (argv, cwd, env, log) = match planned {
        Ok(p) => p,
        Err(e) => {
            notify(&e, true);
            return code("NOT_PREPARED");
        }
    };
    if dry {
        let line: Vec<String> =
            argv.iter().map(|x| if x.contains(' ') { format!("\"{x}\"") } else { x.clone() }).collect();
        outln!("run: {}", line.join(" "));
        outln!("in: {cwd} (saves and settings)");
        outln!("log: {log}");
        let more = ["PS3RECOMP_VK_DISPLAY", "KZ_LOG", "PS3_VFS_ROOT", "KZ_CRASH_DIR", "KZ_STARTED_BY"];
        for k in SETTINGS.iter().chain(&FIXED).map(|s| s.0).chain(more) {
            if let Some(v) = env.get(k) {
                outln!("{k}={v}");
            }
        }
        return 0;
    }
    match makedirs(&cwd).and_then(|_| migrate(env.text("KZ_VFS"), &cwd)) {
        Err(e) => {
            notify(&format!("cannot use {cwd} for the saves: {e}"), true);
            return 1;
        }
        Ok(moved) if !moved.is_empty() => outln!("launch: moved {} to {cwd}", moved.join(", ")),
        Ok(_) => {}
    }
    let work = env.text("KZ_WORK");
    // off unless turned on (version_check; README "What goes online")
    let news = crate::version_check::check(&root, work, false);
    if !news.is_empty() {
        notify(&news, false);
    }
    // KZ_VULKAN_CHECK=0 skips it
    if getenv("KZ_VULKAN_CHECK") != "0" && !vulkan_present() {
        notify(exit_text(code("NO_VULKAN")), true);
        return code("NO_VULKAN");
    }
    check_unfinished(&root, work, &log);
    let play = || play_or_stop(&root, &argv, &cwd, &env, &log);
    let (mut rc, rec) = play();
    let own = exit_code_text(rc, &log);
    let kind = rec.text("kind");
    match own {
        Some(own) if rc == code("EBOOT") && a.has("--build-if-needed") => {
            // the build was lifted from another EBOOT than the game folder's: the same rebuild as a stale build's
            let again = "Rebuild now (as Verify and rebuild does)? This takes as long as the first build.";
            if ask(&format!("{own}\n\n{again}")) && update_build(&root) {
                let rec;
                (rc, rec) = play();
                if sessions::is_abnormal(rec.text("kind")) {
                    offer_report(&root, &unexpected_text(&rec, &log));
                }
            }
        }
        Some(own) => notify(&own, true),
        // a genuine start failure
        None if rec.int("seconds") < EARLY_EXIT && !window_closed(&log) && !sessions::is_bad(kind) => {
            offer_report(&root, &early_exit_text(rc, &log));
        }
        None if sessions::is_abnormal(kind) => offer_report(&root, &unexpected_text(&rec, &log)),
        None => {}
    }
    outln!("log: {log}");
    rc
}

/// The parity cases' way in (not in the release program). With VEKTA_TTY_DRIVER: the launcher in a terminal of its own
/// (python3 <driver> <this program> launch ARGS). Else a JSON list of calls on stdin, each [function, arguments...];
/// one line of JSON for each answer.
#[cfg(debug_assertions)]
pub fn selftest(argv: &[String]) -> i32 {
    use serde_json::json;
    say_panics();
    let driver = getenv("VEKTA_TTY_DRIVER");
    if !driver.is_empty() {
        let line: Vec<String> =
            ["python3".into(), driver].into_iter().chain(myself("launch")).chain(argv.iter().cloned()).collect();
        return Cmd::new(&line).status().unwrap_or(1);
    }
    let env_of = |v: &Value| {
        let mut e = Env::default();
        for (k, v) in v.as_object().into_iter().flatten() {
            e.set(k, py_str(v));
        }
        e
    };
    let given = |v: &Value| {
        let o = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let some = |k: &str| o(k).filter(|v| !v.is_empty());
        Given {
            game: some("game"),
            eboot: some("eboot"),
            psarc: some("psarc"),
            rpcs3: o("rpcs3"),
            copy: some("copy"),
            rap: some("rap"),
            disc: some("disc"),
            dlss: some("dlss"),
            jobs: v.get("jobs").and_then(Value::as_i64).filter(|n| *n != 0),
            timeout: None,
        }
    };
    let calls: Vec<Vec<Value>> = serde_json::from_reader(io::stdin()).unwrap();
    let mut seen = Watch::default();
    for c in &calls {
        let s = |i: usize| c.get(i).and_then(Value::as_str).unwrap_or("");
        let rc = |i: usize| c[i].as_i64().unwrap() as i32;
        let names = |i: usize| c[i].as_array().unwrap().iter().map(py_str).collect::<Vec<_>>();
        let answer = match s(0) {
            "exit" => json!(EXIT.iter().map(|(k, v)| json!([k, v.0, v.1])).collect::<Vec<_>>()),
            "firstrun_args" => json!(firstrun_args(s(1), &given(&c[2]), &env_of(&c[3]))),
            "nothing_given" => json!(nothing_given(s(1), &given(&c[2]), &env_of(&c[3]))),
            "classify" => json!(classify(s(1), &names(2), rc(3), c[4] == true)),
            "progress" => {
                let (pct, label) = progress(s(1));
                json!([pct, label])
            }
            "data_dir" => json!(data_dir(s(1), s(2), &env_of(&c[3]))),
            "migrate" => json!(migrate(s(1), s(2)).unwrap()),
            "started_by" => json!(started_by(s(1), &env_of(&c[2]))),
            "install_kind" => json!(install_kind(s(1), &env_of(&c[2]))),
            "verify_install" => json!(verify_install(s(1))),
            "status_reasons" => json!(status_reasons(s(1))),
            "stale_build" => json!(stale_build(s(1))),
            "log_tail" => json!(log_tail(s(1))),
            "exit_code_text" => json!(exit_code_text(rc(1), s(2))),
            "early_exit_text" => json!(early_exit_text(rc(1), s(2))),
            "unexpected_text" => json!(unexpected_text(c[1].as_object().unwrap(), s(2))),
            "window_closed" => json!(window_closed(s(1))),
            "closed_since" => json!([seen.closed(s(1)), seen.at]),
            "append" => {
                use io::Write;
                let f = std::fs::File::options().create(true).append(true).open(s(1));
                f.unwrap().write_all(s(2).as_bytes()).unwrap();
                Value::Null
            }
            "write" => json!(std::fs::write(s(1), s(2)).is_err()),
            "issue_url" => json!(issue_url(s(1), &env_of(&c[2]))),
            "desktop" => json!(desktop(&env_of(&c[1]))),
            name => panic!("no call {name}"),
        };
        outln!("{}", dumps(&answer));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::Temp;
    use serde_json::json;

    fn put(p: &str, text: impl AsRef<[u8]>) {
        makedirs(&dirname(p)).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn env(vars: &[(&str, &str)]) -> Env {
        let mut e = Env::default();
        for (k, v) in vars {
            e.set(k, *v);
        }
        e
    }
    /// What an Ui was told; it answers yes_no with `yes`.
    #[derive(Default)]
    struct Fake {
        yes: bool,
        asked: Vec<String>,
        shown: Option<Arc<std::sync::Mutex<Vec<String>>>>,
    }
    struct Bar(Arc<std::sync::Mutex<Vec<String>>>);
    impl oneq::Progress for Bar {
        fn show(&mut self, pct: i64, label: &str) {
            self.0.lock().unwrap().push(format!("{pct} {label}"));
        }
        fn end(&mut self) {
            self.0.lock().unwrap().push("closed".into());
        }
    }
    impl Ui for Fake {
        fn question(&mut self, _: &[Dict], _: &str) -> Option<String> {
            None
        }
        fn info(&mut self, text: &str, _: bool) {
            self.asked.push(text.into());
        }
        fn confirm(&mut self, _: &str) -> bool {
            self.yes
        }
        fn yes_no(&mut self, text: &str) -> bool {
            self.asked.push(text.into());
            self.yes
        }
        fn choose(&mut self, _: &str, _: &[&str]) -> Option<usize> {
            None
        }
        fn pick_folder(&mut self, _: &str) -> Option<String> {
            None
        }
        fn pick_file(&mut self, _: &str, _: &[&str]) -> Option<String> {
            None
        }
        fn progress(&mut self) -> Option<Box<dyn oneq::Progress>> {
            self.shown.clone().map(|s| Box::new(Bar(s)) as Box<dyn oneq::Progress>)
        }
    }

    #[test]
    fn the_exit_codes() {
        // every #define is read, each cause has one code and a line of its own
        let defines = KZ_EXIT_H.lines().filter(|l| l.starts_with("#define KZ_EXIT_") && l.contains("/*")).count();
        let mut codes: Vec<i32> = EXIT.values().map(|c| c.0).collect();
        codes.sort();
        codes.dedup();
        assert_eq!((EXIT.len(), codes.len()), (defines, defines));
        assert!(EXIT.values().all(|c| c.1.ends_with('.')));
        assert_eq!((code("CPU"), code("EBOOT"), code("STOPPED"), code("NO_VULKAN")), (75, 76, 130, 77));
        assert!(EXE_LINES.iter().all(|l| EXIT.contains_key(l.0)));
        assert!(exit_text(75).contains("x86-64-v3"));
    }
    #[test]
    fn the_plan() {
        let t = Temp::new("launch-plan");
        let (root, w) = (t.0.as_str(), join!(&t.0, "work"));
        let e = env(&[("PS3_GCM_MAX_QUEUED_FLIPS", "2"), ("KZ_KLIC_PIPE", "5")]);
        let plan = |e: &Env, data_step| plan(root, Some(e), true, data_step);
        assert!(plan(&e, false).unwrap_err().starts_with("no game folder at "));
        let usr = join!(&w, "vfs", "PS3_GAME", "USRDIR");
        put(&join!(&usr, "EBOOT.elf"), "e");
        assert!(plan(&e, false).unwrap_err().starts_with("no build at "));
        let exe = if WINDOWS { join!(&w, "build-win", "KZ1HD.exe") } else { join!(&w, "build", "KZ1HD") };
        put(&exe, "");
        let (argv, cwd, env, log) = plan(&e, false).unwrap();
        assert_eq!((argv, cwd), (vec![exe, join!(&usr, "EBOOT.elf")], join!(&w, "vfs")));
        assert_eq!(log, join!(&w, "play.log"));
        assert_eq!((env.text("PS3_GCM_MAX_QUEUED_FLIPS"), env.text("GCM_PARK_SKIP")), ("2", "1"));
        assert_eq!((env.text("PS3RECOMP_VK_DISPLAY"), env.text("KZ_STARTED_BY")), ("borderless", "zip"));
        assert!(
            !env.get("KZ_KLIC_PIPE").is_some()
                && !env.get("PS3_VFS_ROOT").is_some()
                && (env.get("KZ_LOG").is_some() == WINDOWS)
        );
        put(&join!(&usr, "data_ps3.psarc.edat"), "NPD\0");
        assert!(plan(&e, false).unwrap_err().starts_with("the game's data archive is not made yet"));
        assert!(plan(&e, true).is_ok(), "the data step itself may start it");
        put(&join!(&usr, "data_ps3.psarc"), "PSAR");
        // an install of the setup program: the game runs from the saves folder and is told where its files are
        put(&join!(root, INSTALL_INI), "[install]\r\nportable=0\r\n");
        let mut e = e.clone();
        e.set("APPDATA", join!(root, "appdata"));
        let (_, cwd, env, _) = plan(&e, false).unwrap();
        assert_eq!(cwd, join!(root, "appdata", "Project Vekta"));
        assert_eq!(env.text("PS3_VFS_ROOT"), join!(&w, "vfs").replace('\\', "/"));
        assert_eq!(env.text("KZ_STARTED_BY"), "setup");
    }
    #[test]
    fn the_saves() {
        let t = Temp::new("launch-saves");
        let (root, appdata) = (t.0.as_str(), join!(&t.0, "appdata"));
        let e = env(&[("APPDATA", &appdata)]);
        let vfs = join!(root, "work", "vfs");
        let ini = join!(root, INSTALL_INI);
        let new = join!(&appdata, SAVE_FOLDER);
        assert_eq!(data_dir(root, &vfs, &e), vfs, "a zip or a Git clone");
        assert!(move_data(root, "appdata", &e).is_err());
        for (text, want) in [("[install]\nportable=1\n", &vfs), ("not an ini", &vfs), ("[install]\nportable=0\n", &new)]
        {
            put(&ini, text);
            assert_eq!(&data_dir(root, &vfs, &e), want, "{text}");
        }
        assert_eq!(data_dir(root, &vfs, &Env::default()), vfs, "no %APPDATA%");
        put(&join!(&vfs, "kz1hd_pc.ini"), "old");
        put(&join!(&vfs, "gamedata", "save", "a"), "1");
        put(&join!(&new, "kz1hd_pc.ini"), "mine");
        assert_eq!(migrate(&vfs, &new).unwrap(), ["gamedata"], "never over a file already there");
        assert_eq!(read_text(&join!(&new, "kz1hd_pc.ini")).unwrap(), "mine");
        assert_eq!(read_text(&join!(&new, "gamedata", "save", "a")).unwrap(), "1");
        assert!(isfile(&join!(&vfs, "kz1hd_pc.ini")) && migrate(&vfs, &vfs).unwrap().is_empty());
        // back into the install folder: refused while a file is in both, and nothing has moved
        assert!(move_data(root, "portable", &e).unwrap_err().contains("already has kz1hd_pc.ini: nothing was moved"));
        assert!(isdir(&join!(&new, "gamedata")) && data_dir(root, &vfs, &e) == new);
        std::fs::remove_file(join!(&vfs, "kz1hd_pc.ini")).unwrap();
        assert!(move_data(root, "portable", &e).unwrap().ends_with(&vfs));
        assert!(isfile(&join!(&vfs, "gamedata", "save", "a")) && data_dir(root, &vfs, &e) == vfs);
        assert_eq!(move_data(root, "appdata", &Env::default()).unwrap_err(), "there is no %APPDATA% folder here");
    }
    /// A move to another drive that fails leaves what was there, and no half of it under its name.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_move_to_another_drive() {
        let t = Temp::new("launch-move");
        let Ok(d) = std::fs::metadata("/dev/shm") else { return };
        use std::os::unix::fs::MetadataExt;
        if d.dev() == std::fs::metadata(&t.0).unwrap().dev() {
            return;
        }
        let other = Temp(format!("/dev/shm/vekta-test-move-{}", std::process::id()));
        makedirs(&other.0).unwrap();
        let (src, dst) = (join!(&t.0, "gamedata"), join!(&other.0, "gamedata"));
        put(&join!(&src, "a", "save"), "1");
        std::os::unix::fs::symlink("a/save", join!(&src, "link")).unwrap();
        move_path(&src, &dst).unwrap();
        assert!(!exists(&src) && read_text(&join!(&dst, "a", "save")).unwrap() == "1" && islink(&join!(&dst, "link")));
        assert_eq!(listdir(&other.0).unwrap(), ["gamedata"]);
        assert!(listdir(&t.0).unwrap().is_empty(), "nor does the source keep another name");
        let gone = join!(&t.0, "no", "folder");
        assert!(move_path(&dst, &gone).is_err() && isfile(&join!(&dst, "a", "save")) && !lexists(&gone));
    }
    #[test]
    fn what_was_given() {
        let t = Temp::new("launch-given");
        let root = t.0.as_str();
        let none = Env::default();
        let args = |a: &Given, e: &Env| firstrun_args(root, a, e).join(" ");
        let s = |v: &str| Some(v.to_string());
        assert_eq!(args(&Given::default(), &none), "--rpcs3");
        assert!(nothing_given(root, &Given::default(), &none));
        assert_eq!(args(&Given { jobs: Some(4), ..Default::default() }, &none), "--rpcs3 --jobs 4");
        assert_eq!(args(&Given { dlss: s("accept"), ..Default::default() }, &none), "--rpcs3 --dlss accept");
        assert_eq!(args(&Given::default(), &env(&[("KZ_GAME", "/g")])), "", "firstrun reads it itself");
        put(&join!(root, "work", "paths.env"), "");
        assert_eq!(args(&Given::default(), &none), "");
        let g = abspath("/g");
        let game = Given { game: s("/g"), ..Default::default() };
        assert_eq!(args(&game, &none), format!("--copy {g}"), "the game field alone is any copy");
        assert_eq!(args(&game, &env(&[("KZ_EBOOT", "/e")])), format!("--game {g}"), "the decrypted files");
        let rap = Given { rap: s("/r"), ..game.clone() };
        assert_eq!(args(&rap, &none), format!("--copy {g} --rap {}", abspath("/r")));
        let both = Given { rpcs3: s("/emu"), ..game.clone() };
        assert_eq!(args(&both, &none), format!("--game {g} --rpcs3 {}", abspath("/emu")));
        let usual = Given { rpcs3: s(""), ..Default::default() };
        assert_eq!(args(&usual, &none), "--rpcs3");
        assert_eq!(args(&Given { eboot: s("/g"), ..game }, &none), format!("--game {g} --eboot {g}"));
    }
    #[test]
    fn why_a_first_run_failed() {
        let (imp, disc) = (rpcs3_import::help, rpcs3_disc::help);
        for (step, reason, rc, want) in [
            ("check", "MISSING  EBOOT.elf (required): nothing at x", 1, "FILE_MISSING"),
            ("check", "DIFFERENT EBOOT.elf: SHA-256 1234...", 1, "WRONG_EDITION"),
            ("copy", disc("psn_pkg"), 1, "FILE_MISSING"),
            ("copy", disc("eu_pkg"), 1, "FILE_MISSING"),
            ("copy", disc("bad_pkg"), 1, "WRONG_EDITION"),
            ("precheck", "FAIL CPU: this build of Project Vekta needs a CPU with x86-64-v3", 1, "CPU"),
            ("rpcs3", imp("not_found"), 1, "NO_RPCS3"),
            ("rpcs3", imp("no_exe"), 1, "NO_RPCS3"),
            ("rpcs3", imp("game_no_rpcs3"), 1, "NO_RPCS3"),
            ("rpcs3", imp("wrong_file"), 1, "WRONG_EDITION"),
            ("rpcs3", imp("no_game"), 1, "FILE_MISSING"),
            ("data", "x", 1, "NO_DATA_KEY"),
            ("compile", "the step \"Compiling\" failed (exit 1): error", 1, "BUILD_FAILED"),
            ("cancelled", "", 130, "STOPPED"),
            ("", "", 2, "USAGE"),
        ] {
            let got = classify(step, &[format!("x: {reason}")], rc, false);
            assert_eq!(got, code(want), "{step} {reason}");
        }
        assert_eq!(classify("compile", &[], 1, true), code("STOPPED"));
        // the start of each help text the classes go by must be there
        for c in ["not_found", "not_rpcs3", "no_exe", "game_no_rpcs3", "wrong_file"] {
            assert!(imp(c).get(..40).is_some_and(|s| s.is_ascii()), "{c}");
        }
        for c in ["psn_pkg", "eu_pkg", "not_pkg", "bad_pkg"] {
            assert!(disc(c).get(..40).is_some_and(|s| s.is_ascii()), "{c}");
        }
    }
    #[test]
    fn progress_lines() {
        assert_eq!(
            progress("PROGRESS step=0/9 name=copy pct=1.5 file=the game from the disc"),
            (1.5, "Getting your game ready (the game from the disc)".into())
        );
        assert_eq!(progress("PROGRESS name=other pct=x"), (0.0, "other".into()));
        let b = |result: &str, reasons: &[&str]| Built {
            rc: 1,
            result: result.into(),
            reasons: reasons.iter().map(|r| r.to_string()).collect(),
        };
        assert_eq!(b("RESULT ok=0 step=check elapsed=2", &[]).step(), "check");
        assert_eq!(b("", &[]).why(), "exit 1");
        assert_eq!(b("RESULT ok=0", &["a", "b"]).why(), "a\nb");
    }
    /// The watcher reads only what the log gained, sees a mark across two reads, and starts over in an emptied log.
    #[test]
    fn the_growing_log() {
        let t = Temp::new("launch-log");
        let log = join!(&t.0, "play.log");
        let mut w = Watch::default();
        assert!(!w.closed(&log) && w == Watch::default());
        put(&log, "[rsx] frame\n".repeat(4000));
        assert!(!w.closed(&log) && w.at == 48000);
        let add = |s: &str| {
            use io::Write;
            std::fs::File::options().append(true).open(&log).unwrap().write_all(s.as_bytes()).unwrap();
        };
        add("[rsx] frame\nwindow clo");
        assert!(!w.closed(&log) && w.at == 48022);
        add("sed\n");
        assert!(w.closed(&log) && window_closed(&log));
        put(&log, "window disabled\n");
        assert!(w.closed(&log) && w.at == 16);
    }
    #[test]
    fn the_install() {
        let t = Temp::new("launch-install");
        let root = t.0.as_str();
        assert_eq!(verify_install(root), (0, vec!["manifest.json (missing or unreadable)".to_string()]));
        let file = |p: &str, text: &str| json!({"path": p, "size": text.len(), "sha256": sha256_hex(text.as_bytes())});
        put(&join!(root, "bin", "vekta"), "program");
        put(&join!(root, "zconf.h.included"), "h");
        let man = json!({"version": "1", "files": [file("bin/vekta", "program"), file("zconf.h", "h")]});
        put(&join!(root, "manifest.json"), dumps(&man));
        assert_eq!(verify_install(root), (2, vec![]));
        put(&join!(root, "bin", "vekta"), "Program");
        assert_eq!(verify_install(root).1, ["bin/vekta (changed)"]);
        std::fs::remove_file(join!(root, "bin", "vekta")).unwrap();
        assert_eq!(verify_install(root).1, ["bin/vekta (missing)"]);
        put(&join!(root, "manifest.json"), "{\"files\": [{\"path\": 1}]}");
        assert_eq!(verify_install(root).0, 0);
    }
    #[test]
    fn the_ends() {
        let t = Temp::new("launch-ends");
        let log = join!(&t.0, "play.log");
        assert_eq!(exit_code_text(75, &log).as_deref(), Some(exit_text(75)));
        assert_eq!(exit_code_text(1, &log), None);
        assert!(early_exit_text(1, &log).contains("(exit code 1).\n\nIt wrote no log.\n\nThe whole log: "));
        put(&log, "[kz] EBOOT check: built from 01\n[kz] EBOOT check: This build was made from \n");
        assert_eq!(exit_code_text(76, &log).as_deref(), Some("This build was made from"));
        let long: Vec<String> = (0..20).map(|i| format!("{i} {}", "é".repeat(200))).collect();
        put(&log, long.join("\n\n"));
        assert!(log_tail(&log).chars().count() == 1500 && log_tail(&log).contains("\n19 "));
        let mut rec = Dict::new();
        for (k, v) in [("exit_text", "78"), ("meaning", "GPU lost"), ("kind", "gpu-lost"), ("signature", "KZ-1")] {
            rec.set(k, v);
        }
        rec.set("seconds", 72);
        let want = format!(
            "The game closed unexpectedly.\n\nExit 78: GPU lost (gpu-lost, after 72 s).\n{}\nSignature: KZ-1\n\nThe \
             log: x",
            exit_text(78)
        );
        assert_eq!(unexpected_text(&rec, "x"), want);
        assert_eq!(quote_plus("a b\n~é&"), "a+b%0A~%C3%A9%26");
    }
    #[cfg(unix)]
    mod with_sh {
        use super::*;
        /// A stand-in program: a shell script.
        fn script(p: &str, body: &str) -> String {
            use std::os::unix::fs::PermissionsExt;
            put(p, format!("#!/bin/sh\n{body}\n"));
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_string()
        }
        /// A root ready to play the script, and its environment.
        fn game(t: &Temp, body: &str) -> Env {
            let w = join!(&t.0, "work");
            put(&join!(&t.0, "manifest.json"), "{\"version\": \"9.8.7\"}");
            put(&join!(&w, "vfs", "PS3_GAME", "USRDIR", "EBOOT.elf"), "e");
            script(&join!(&w, "build", "KZ1HD"), body);
            plan(&t.0, Some(&env(&[("PATH", "/usr/bin:/bin")])), false, false).unwrap().2
        }
        fn one(t: &Temp, body: &str) -> (i32, Dict, String) {
            let e = game(t, body);
            let w = join!(&t.0, "work");
            let (argv, log) = (vec![join!(&w, "build", "KZ1HD")], join!(&w, "play.log"));
            let (rc, rec) = play(&t.0, &argv, &join!(&w, "vfs"), &e, &log, &QUICK, &|| 0).unwrap();
            (rc, rec, read_text(&log).unwrap())
        }
        const QUICK: Pace =
            Pace { poll: Duration::from_millis(20), quit: Duration::from_millis(600), own: Duration::from_millis(300) };
        /// The game says it is quitting before it has finished a save (main.cpp, kz_quit): it gets the time for it.
        #[test]
        fn a_save_is_finished() {
            let t = Temp::new("launch-save");
            let (rc, rec, _) = one(&t, "echo '[kz] quitting (window closed)'; sleep 0.3; echo all > save; exit 0");
            assert_eq!((rc, rec.text("kind")), (0, "quit"));
            assert_eq!(read_text(&join!(&t.0, "work", "vfs", "save")).unwrap(), "all\n");
        }
        /// A signal to the launcher: the game that got it too is only waited for, another gets it now, and one that
        /// goes on is left alone.
        #[test]
        fn stopped_by_the_player() {
            let t = Temp::new("launch-stopped");
            let w = join!(&t.0, "work");
            let log = join!(&w, "play.log");
            let go = |body: &str| {
                let e = game(&t, body);
                let ready = join!(&w, "vfs", "ready");
                let _ = std::fs::remove_file(&ready);
                let stopped = || if exists(&ready) { libc::SIGTERM } else { 0 };
                play(&t.0, &[join!(&w, "build", "KZ1HD")], &join!(&w, "vfs"), &e, &log, &QUICK, &stopped)
            };
            let last = || sessions::read_journal(&w).pop().unwrap();
            let (rc, rec) =
                go("trap 'echo second' TERM; echo > ready; echo '[kz] quitting (signal)'; sleep 0.4").unwrap();
            assert_eq!((rc, rec.text("kind"), last() == rec), (0, "quit", true));
            assert!(!read_text(&log).unwrap().contains("second"), "a second signal would cut a save short");
            let (rc, rec) = go("echo > ready; while :; do sleep 0.02; done").unwrap();
            assert_eq!((rc, rec.text("kind"), last().truthy("end")), (-15, "quit", true));
            let (_, rec) = go("echo > ready; echo '[kz-crash] begin'; kill -SEGV $$").unwrap();
            assert_eq!(rec.text("kind"), "crash", "a crash is no quit");
            let body = "trap '' TERM; echo > ready; while [ ! -e over ]; do sleep 0.02; done; echo > ended";
            assert!(go(body).is_none() && sessions::unfinished(&w).is_some());
            put(&join!(&w, "vfs", "over"), "");
            while !exists(&join!(&w, "vfs", "ended")) {
                std::thread::sleep(Duration::from_millis(20)); // else it looks for "over" in a deleted folder for ever
            }
        }
        /// Every end leaves its line in the log and in sessions.jsonl.
        #[test]
        fn sessions_end() {
            let t = Temp::new("launch-play");
            for (body, want, kind) in [
                ("exit 0", 0, "clean"),
                ("echo '[kz] quitting (Quit Game)'", 0, "quit"),
                ("echo 'x window closed'; exec sleep 30", -9, "quit"),
                ("echo begin > \"$KZ_CRASH_DIR/crash-1.txt\"; kill -SEGV $$", -11, "crash"),
                ("echo '[kz-hang] begin'; kill -KILL $$", -9, "hang-killed"),
                ("exit 78", 78, "gpu-lost"),
                ("kill -TERM $$", -15, "killed"),
                ("exit 3", 3, "failed"),
            ] {
                let (rc, rec, log) = one(&t, body);
                assert_eq!((rc, rec.text("kind")), (want, kind), "{body}");
                let last = log.lines().last().unwrap();
                assert!(last.starts_with("[launcher] session ended: exit ") && last.ends_with(kind), "{last}");
                let j = sessions::read_journal(&join!(&t.0, "work")).pop().unwrap();
                assert!(j == rec && j.truthy("end") && j.text("version") == "9.8.7" && j.text("started_by") == "zip");
            }
            // a build that does not start (no permission, another system's program) is a session that failed too
            let e = game(&t, "");
            let w = join!(&t.0, "work");
            let log = join!(&w, "play.log");
            let (rc, rec) = play(&t.0, &[join!(&w, "vfs")], &w, &e, &log, &QUICK, &|| 0).unwrap();
            assert_eq!((rc, rec.text("kind")), (1, "failed"));
            assert!(read_text(&log).unwrap().starts_with("[launcher] the game could not be started: [Errno 13]"));
            assert!(sessions::unfinished(&w).is_none());
        }
        /// The last session's log does not stop the game that writes its own.
        #[test]
        fn the_games_own_log() {
            let t = Temp::new("launch-own-log");
            let log = join!(&t.0, "play.log");
            put(&log, "[kz] quitting (window closed)\n");
            let p = script(&join!(&t.0, "game"), "sleep 0.2; echo started > \"$KZ_LOG\"");
            let e = env(&[("KZ_LOG", &log), ("PATH", "/usr/bin:/bin")]);
            assert_eq!(run(&[p], &t.0, &e, &log, &QUICK, &|| 0).unwrap(), Run::Ended(0, false));
            assert_eq!(read_text(&log).unwrap(), "started\n");
        }
        #[test]
        fn prepare_lines() {
            let t = Temp::new("launch-prepare");
            let root = t.0.as_str();
            let go = |body: &str, timeout: Option<f64>| {
                let tool = [script(&join!(root, "firstrun"), body)];
                let mut out = vec![];
                let a = Given { game: Some("/g".into()), timeout, ..Default::default() };
                let rc = prepare(root, &a, &tool, &mut |l| out.push(l.to_string()));
                (rc, out)
            };
            let good = "echo \"$@\" > args; echo LOG x; echo 'PROGRESS step=0/8 name=rpcs3 pct=0.0 file=EBOOT.BIN'; \
                        echo 'PROGRESS step=8/8 name=x pct=250'; echo 'RESULT ok=1 step=- elapsed=9'";
            let (rc, out) = go(good, Some(60.0));
            let want = ["progress 0.000 Making the decrypted copies with your RPCS3 (EBOOT.BIN)", "progress 1.000 x"];
            assert_eq!((rc, &out[..2], out[2].as_str()), (0, &want.map(String::from)[..], "progress 1.000 Ready"));
            let args = read_text(&join!(root, "args")).unwrap();
            assert_eq!(args, format!("--root {root} --stop-file {root}/work/logs/prepare-stop --copy /g\n"));
            let bad = "echo 'REASON MISSING  EBOOT.elf'; echo 'REASON b'; echo 'RESULT ok=0 step=check'; exit 1";
            assert_eq!(go(bad, None), (code("FILE_MISSING"), vec!["Reason: MISSING EBOOT.elf".to_string()]));
            let slow = "while [ ! -e \"$4\" ]; do sleep 0.05; done; echo 'RESULT ok=0 step=compile'; exit 130";
            let (rc, out) = go(slow, Some(0.3));
            assert_eq!(rc, code("STOPPED"));
            assert!(out[0].starts_with("Reason: stopped after 0.3 s (--timeout): "), "{out:?}");
        }
        #[test]
        fn a_build_in_a_window() {
            let t = Temp::new("launch-window");
            let root = t.0.as_str();
            let body = "echo \"$@\" > args; echo 'PROGRESS name=copy pct=0.0 file=EBOOT.BIN'\n\
                        echo 'PROGRESS name=zz pct=100'; printf 'RESULT ok=0 step=check\\nREASON no\\n' > \"$4\"; exit 1";
            let tool = [script(&join!(root, "firstrun"), body)];
            let shown = Arc::new(std::sync::Mutex::new(vec![]));
            let mut ui = Fake { shown: Some(shown.clone()), ..Default::default() };
            let rc =
                build_chosen(root, &Given { jobs: Some(2), ..Default::default() }, &["--copy".into()], &mut ui, &tool);
            assert_eq!(rc, code("FILE_MISSING"));
            assert_eq!(*shown.lock().unwrap(), ["0 Getting your game ready (EBOOT.BIN)", "99 zz", "closed"]);
            let args = read_text(&join!(root, "args")).unwrap();
            assert!(!args.contains("--bar") && args.ends_with("--copy --jobs 2\n"), "{args}");
            assert!(ui.asked[0].starts_with(exit_text(rc)) && ui.asked[0].ends_with(SUPPORT_OFFER));
            assert!(ui.asked[0].contains("\nno\n\n"));
            let b = rebuild(root, &["/no/such/program".to_string()]);
            assert!(b.rc == 1 && b.why().contains("No such file"), "{b:?}");
        }
        /// Waited for until the questions end, even when the terminal program returns at once (gnome-terminal).
        #[test]
        fn a_new_terminal() {
            let t = Temp::new("launch-terminal");
            let (done, started) = (join!(&t.0, "done"), join!(&t.0, "done.started"));
            let go = |writes: &[(&str, &str)], alive: bool, wait: u64| {
                let _ = (std::fs::remove_file(&done), std::fs::remove_file(&started));
                let n = std::cell::Cell::new(0);
                let nap = || {
                    if let Some((p, text)) = writes.get(n.get()) {
                        put(p, text);
                    }
                    n.set(n.get() + 1);
                };
                wait_terminal(&done, &started, &mut || true, &nap, Duration::from_secs(wait), &|_| alive)
            };
            assert_eq!(go(&[(&started, "4242\n"), (&done, "0\n")], true, 60), Some(0));
            assert_eq!(go(&[(&started, "4242\n"), (&done, "1\n")], true, 60), Some(code("NOT_PREPARED")));
            assert_eq!(go(&[(&started, "4242\n"), (&done, "130")], true, 60), Some(code("STOPPED")));
            assert_eq!(go(&[(&started, "4242\n")], false, 60), Some(code("STOPPED")), "its window was closed");
            assert_eq!(go(&[], true, 0), None, "it never started the questions");
            assert!(pid_alive(std::process::id() as i32) && !pid_alive(i32::MAX - 1));
        }
    }
}
