//! tools/release/support.py: the support package, one zip a player attaches to a bug report.
//!
//!     vekta support [--out DIR]      (launch --support-package; default DIR: the Desktop)
//!
//! After Project Helghast's tools/release/support.py (undecuple, MIT), from which the idea, the file list's shape and
//! the trimming come. It holds text only, all through firstrun::redactor() (the home folder becomes ~) and with the
//! PC's name taken out:
//! - the last game log (work/play.log) and the newest HISTORY earlier ones (work/logs/play-*.log), the newest two
//!   first-run logs (work/logs/firstrun-*.log), work/logs/sessions.jsonl (how each session ended: sessions.rs),
//!   work/install-record.jsonl (each install's steps, times and exit codes, no paths and no names: install_record.rs;
//!   facts.txt says where the last one stopped), vekta-install.ini, work/build-stamp.json, the PC settings and key map
//!   from the saves folder (kz1hd_pc.ini, kz1hd_keys.ini);
//! - the newest CRASH_FILES crash and hang reports the game wrote (work/crash/*.txt), and of each a copy with the
//!   names of the game's own frames, from the local build's symbol table (symbols.rs: `func_0037DE70+0x40`);
//! - on Windows, the Application log's error reports for KZ1HD.exe (events 1000, 1001, 1002) and the System log's
//!   display driver events (event 4101, and the amdkmdag, nvlddmkm and igfx sources) of the last 24 hours, read with
//!   wevtutil, which needs no administrator (EVENTS events at most each); on Linux, the kernel log's GPU lines of the
//!   last 24 hours (journalctl -k, where the user may read it; skipped otherwise);
//! - report.txt, when the player typed a few words when asked;
//! - facts.txt: the port's version and commit from manifest.json, the system, the GPU and driver the game's log names
//!   (its [kz-sys] and [RSX vulkan] driver lines), how the last session ended, and which of the sources above are in
//!   the package.
//!
//! Never included: anything outside the install folder and the saves folder (but the event and kernel log lines
//! above), the saves themselves, the game files, work/paths.env (the folders your files are in). Only .log, .txt, .ini,
//! .json and .jsonl names are read, and a game-file name is refused. Over CAP bytes, the oldest lines of the largest
//! logs go first. Zip name: project-vekta-support-YYYYmmdd-HHMMSS.zip. Nothing is sent anywhere: the player attaches
//! the zip.
use crate::proc::{Cmd, Out, getenv};
use crate::py::*;
use crate::{install_record, join, sessions, symbols};
use serde_json::{Value, json};
use std::time::Duration;

/// Bytes of text in the zip (uncompressed).
const CAP: usize = 20 << 20;
const OK_EXT: [&str; 5] = [".log", ".txt", ".ini", ".json", ".jsonl"];
/// Earlier game logs.
const HISTORY: usize = 3;
/// Crash and hang reports.
const CRASH_FILES: usize = 10;
/// Events for each Windows log query.
const EVENTS: usize = 50;
const KERNEL_LINES: usize = 200;
/// Game-file names, as assemble_payload.GAME_NAMES (the payload's scrub): "eboot.*", "param.sfo" and these ends.
const DENY_ENDS: [&str; 12] =
    [".psarc", ".elf", ".self", ".sprx", ".prx", ".edat", ".sdat", ".pkg", ".rap", ".pup", ".trp", ".pic"];
const MARKER: &str = "[earlier lines removed to keep the package small]\n";
const DAY_MS: u32 = 86400000;

/// The package's texts by their name in the zip, in the order they came.
#[derive(Default)]
struct Texts(Vec<(String, String)>);
impl Texts {
    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|t| t.0 == name).map(|t| t.1.as_str())
    }
    fn set(&mut self, name: &str, text: String) {
        match self.0.iter_mut().find(|t| t.0 == name) {
            Some(t) => t.1 = text,
            None => self.0.push((name.to_string(), text)),
        }
    }
    fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.0.iter().map(|t| t.0.as_str()).collect();
        v.sort();
        v
    }
}

fn refused(name: &str) -> bool {
    let n = basename(name).to_lowercase();
    n.starts_with("eboot.")
        || n == "param.sfo"
        || DENY_ENDS.iter().any(|e| n.ends_with(e))
        || !OK_EXT.iter().any(|e| n.ends_with(e))
}
fn zip_name(stamp: &str) -> String {
    format!("project-vekta-support-{stamp}.zip")
}
/// The file as it is (its line ends too).
fn read_all(path: &str) -> std::io::Result<String> {
    Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
}
/// The newest CRASH_FILES work/crash/*.txt (a refused name never takes a place), newest first.
fn crash_reports(root: &str) -> Vec<String> {
    let d = join!(root, "work", "crash");
    let mut v: Vec<(f64, String)> = names_like(&d, "", ".txt")
        .iter()
        .filter(|n| !refused(n))
        .map(|n| join!(&d, n))
        .filter_map(|p| Some((getmtime(&p).ok()?, p)))
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    v.into_iter().take(CRASH_FILES).map(|f| f.1).collect()
}
/// (name in the zip, path), in the order they are shown.
fn candidates(root: &str, data: &str) -> Vec<(String, String)> {
    let w = join!(root, "work");
    let mut out = vec![("play.log".to_string(), join!(&w, "play.log"))];
    for (start, most) in [("play-", HISTORY), ("firstrun-", 2)] {
        let names = names_like(&join!(&w, "logs"), start, ".log");
        out.extend(names.iter().rev().take(most).map(|n| (format!("logs/{n}"), join!(&w, "logs", n))));
    }
    out.push(("logs/sessions.jsonl".into(), join!(&w, "logs", "sessions.jsonl")));
    out.push(("install-record.jsonl".into(), join!(&w, install_record::NAME)));
    out.extend(crash_reports(root).into_iter().map(|p| (format!("crash/{}", basename(&p)), p)));
    for (name, folder) in [
        ("vekta-install.ini", root),
        ("build-stamp.json", w.as_str()),
        ("kz1hd_pc.ini", data),
        ("kz1hd_keys.ini", data),
    ] {
        out.push((name.into(), join!(folder, name)));
    }
    out
}
fn inside(path: &str, folders: &[&str]) -> bool {
    let p = realpath(path);
    folders.iter().any(|f| {
        let f = realpath(f);
        p == f || p.strip_prefix(&f).is_some_and(|r| r.starts_with(SEP))
    })
}
/// Drops the oldest lines of the largest entries until the total fits; the names of the shortened entries.
fn trim(texts: &mut Texts, cap: usize) -> Vec<String> {
    let mut trimmed = vec![];
    loop {
        let size: usize = texts.0.iter().map(|t| t.1.len()).sum();
        if size <= cap {
            break;
        }
        // the first of the largest
        let Some((name, t)) = texts.0.iter_mut().rev().max_by_key(|t| t.1.len()) else { break };
        let chars = t.chars().count();
        if chars <= MARKER.len() {
            break;
        }
        let cut = (chars / 4).max(size - cap).min(chars - 1);
        let from = t.char_indices().nth(cut).map_or(t.len(), |c| c.0);
        let keep = t[from..].find('\n').map_or("", |nl| &t[from + nl + 1..]);
        *t = format!("{MARKER}{keep}");
        if !trimmed.contains(name) {
            trimmed.push(name.clone());
        }
    }
    trimmed
}

/// The local build of the game (KZ_BIN, else work/build-win/KZ1HD.exe or work/build/KZ1HD), or "".
fn find_exe(root: &str) -> String {
    let w = join!(root, "work");
    [getenv("KZ_BIN"), join!(&w, "build-win", "KZ1HD.exe"), join!(&w, "build", "KZ1HD")]
        .into_iter()
        .find(|p| isfile(p))
        .unwrap_or_default()
}
/// (name in the zip, report with names) for each crash or hang report in texts, and the note for facts.txt.
fn symbolized(texts: &Texts, exe: &str) -> (Vec<(String, String)>, String) {
    let reports: Vec<&(String, String)> = texts
        .0
        .iter()
        .filter(|t| t.0.strip_prefix("crash/").is_some_and(|n| n.starts_with("crash-") || n.starts_with("hang-")))
        .collect();
    if reports.is_empty() {
        return (vec![], String::new());
    }
    let table = if exe.is_empty() { None } else { symbols::load(exe).ok().filter(|t| t.len() > 0) };
    let Some(table) = table else {
        let why =
            if exe.is_empty() { "no local build".into() } else { format!("no symbol table in {}", basename(exe)) };
        return (vec![], format!("Frame names: none ({why})."));
    };
    let mut named = 0;
    let mut out = vec![];
    for (name, text) in reports {
        let (text, k) = symbols::symbolize(text, &table);
        named += k;
        // the name ends in .txt, in capitals too on Windows
        out.push((format!("{}.symbolized.txt", &name[..name.len() - 4]), text));
    }
    let from = basename(exe);
    let note = format!("Frame names: {named} frames named from {from} ({}, {} symbols).", table.kind, table.len());
    (out, note)
}

/// Runs a command: its output as text, or None when it cannot run or fails.
type Run<'a> = &'a dyn Fn(&[&str], u64) -> Option<String>;
fn run_text(argv: &[&str], timeout: u64) -> Option<String> {
    let r = Cmd::new(argv).stdout(Out::Pipe).stderr(Out::Pipe).no_window().capture(Some(Duration::from_secs(timeout)));
    let (0, out, _) = r.ok()? else { return None };
    #[cfg(windows)]
    return Some(crate::win::from_oem(&out));
    #[cfg(not(windows))]
    Some(String::from_utf8_lossy(&out).into_owned())
}
/// Whether a line of an event names the PC or the user: the Computer, User and User Name lines, and, as wevtutil
/// writes the labels in the system's language, any line whose value is a user's SID or a name on this PC (PC\name).
fn names_someone(line: &str, host: &str) -> bool {
    let Some((label, value)) = line.split_once(':') else { return false };
    let value = strip(value);
    ["Computer", "User", "User Name"].contains(&strip(label))
        || value.starts_with("S-1-5-21-")
        || !host.is_empty() && starts_with_name(value, host).is_some_and(|r| r.starts_with('\\'))
}
/// wevtutil /f:text's events ("Event[N]:" blocks), without the lines that name the PC or the user; keep filters them.
fn event_blocks(text: &str, host: &str, keep: &dyn Fn(&str) -> bool) -> Vec<String> {
    let head = |l: &str| {
        let r = l.strip_prefix("Event[").map(|r| (r.len(), r.trim_start_matches(char::is_numeric)));
        r.is_some_and(|(n, r)| r.len() < n && r.starts_with("]:"))
    };
    let mut blocks: Vec<String> = vec![];
    for l in text.split_inclusive('\n') {
        if blocks.is_empty() || head(l) {
            blocks.push(String::new());
        }
        blocks.last_mut().unwrap().push_str(l);
    }
    blocks.retain(|b| !strip(b).is_empty() && keep(b));
    let clean = |b: &String| {
        let lines: Vec<&str> = splitlines(b).into_iter().filter(|l| !names_someone(l, host)).collect();
        let text = lines.join("\n");
        format!("{}\n", text.trim_end_matches(is_space))
    };
    blocks.iter().map(clean).collect()
}
/// What the system's own logs gave: (name in the zip, text), and the lines for facts.txt.
type Found = (Vec<(String, String)>, Vec<String>);
/// The Windows event logs (see the top).
fn windows_events(run: Run, host: &str) -> Found {
    let since = format!("TimeCreated[timediff(@SystemTime) <= {DAY_MS}]");
    let app = format!("*[System[(EventID=1000 or EventID=1001 or EventID=1002) and {since}]]");
    let sys = format!(
        "*[System[(EventID=4101 or Provider[@Name='amdkmdag' or @Name='nvlddmkm' or @Name='igfx' or @Name='igfxn']) \
         and {since}]]"
    );
    let (mut files, mut notes) = (vec![], vec![]);
    let game = |b: &str| b.to_lowercase().contains("kz1hd");
    let any = |_: &str| true;
    for (log, query, keep, what, file) in [
        ("Application", app, &game as &dyn Fn(&str) -> bool, "error reports for KZ1HD.exe", "windows-application"),
        ("System", sys, &any, "display driver events", "windows-system"),
    ] {
        let count = format!("/c:{EVENTS}");
        let argv = ["wevtutil", "qe", log, &format!("/q:{query}"), "/f:text", &count, "/rd:true"];
        let Some(text) = run(&argv, 30) else {
            notes.push(format!("Windows {log} log: could not be read"));
            continue;
        };
        let ev = event_blocks(&text, host, keep);
        notes.push(format!("Windows {log} log (last 24 h, {what}): {} events", ev.len()));
        if !ev.is_empty() {
            files.push((format!("system/{file}.txt"), ev.join("\n")));
        }
    }
    (files, notes)
}
/// amdgpu|nouveau|nvidia|i915|\bxe\b|GPU hang|ring.*timeout, in any case.
fn about_the_gpu(line: &str) -> bool {
    let l = line.to_lowercase();
    ["amdgpu", "nouveau", "nvidia", "i915", "gpu hang"].iter().any(|w| l.contains(w))
        || l.find("ring").is_some_and(|i| l[i + 4..].contains("timeout"))
        || l.match_indices("xe").any(|(i, _)| {
            !l[..i].chars().next_back().is_some_and(is_word) && !l[i + 2..].chars().next().is_some_and(is_word)
        })
}
/// A journalctl short-iso line, "<time> <host> kernel: ...", without its host field (lines from before a rename, or
/// boot lines with the distribution's default name, would keep a host name the redaction does not know).
fn without_host(line: &str) -> String {
    let mut p = line.splitn(3, ' ');
    let solid = |s: &str| !s.is_empty() && !s.contains(is_space);
    match (p.next(), p.next(), p.next()) {
        (Some(t), Some(host), Some(rest)) if solid(t) && solid(host) && rest.starts_with("kernel:") => {
            format!("{t} {rest}")
        }
        _ => line.to_string(),
    }
}
/// The kernel log's GPU lines of the last 24 hours.
fn linux_kernel(run: Run) -> Found {
    let argv = ["journalctl", "-k", "--since", "-24h", "--no-pager", "-q", "-o", "short-iso"];
    let Some(text) = run(&argv, 20) else {
        return (vec![], vec!["Linux kernel log: not readable here (skipped)".into()]);
    };
    let lines: Vec<&str> = splitlines(&text).into_iter().filter(|l| about_the_gpu(l)).collect();
    let lines: Vec<String> =
        lines[lines.len().saturating_sub(KERNEL_LINES)..].iter().map(|l| without_host(l)).collect();
    let note = vec![format!("Linux kernel log (last 24 h, GPU lines): {} lines", lines.len())];
    if lines.is_empty() {
        return (vec![], note);
    }
    (vec![("system/linux-kernel.txt".into(), lines.join("\n") + "\n")], note)
}
fn system_logs(host: &str) -> Found {
    if WINDOWS { windows_events(&run_text, host) } else { linux_kernel(&run_text) }
}

/// manifest.json of an installed package; empty when there is none (a source tree).
pub fn manifest(root: &str) -> Dict {
    std::fs::read(join!(root, "manifest.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
/// The last session that ended.
fn last_session(root: &str) -> Dict {
    sessions::read_journal(&join!(root, "work")).into_iter().rfind(|s| s.truthy("end")).unwrap_or_default()
}
/// "<key>: <value>" of a `[kz-sys] ` line.
fn sys_line(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.strip_prefix("[kz-sys] ")?.split_once(": ")?;
    (!k.is_empty() && k.chars().all(|c| c == '-' || is_word(c))).then_some((k, strip(v)))
}
/// The device's name in "using device <N>: <name>".
fn device(line: &str) -> Option<&str> {
    const MARK: &str = "using device ";
    line.match_indices(MARK).find_map(|(i, _)| {
        let r = &line[i + MARK.len()..];
        let name = r.trim_start_matches(|c: char| c.is_ascii_digit());
        name.strip_prefix(": ").filter(|n| name.len() < r.len() && !n.is_empty())
    })
}
/// The version a log's own line names: "[kz] Project Vekta 0.9.1 (patch set ...)".
fn version_line(line: &str) -> Option<&str> {
    let l = line.strip_prefix("[kz] ").unwrap_or(line);
    l.strip_prefix("Project Vekta ")?.chars().next().filter(|c| !is_space(*c)).map(|_| l)
}
/// The hash in "(patch set <8 to 64 hex digits>," or ")".
fn patchset(text: &str) -> Option<&str> {
    const MARK: &str = "(patch set ";
    text.match_indices(MARK).find_map(|(i, _)| {
        let r = &text[i + MARK.len()..];
        let n = r.bytes().take_while(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')).count();
        ((8..=64).contains(&n) && r[n..].starts_with([',', ')'])).then_some(&r[..n])
    })
}
/// What the bug form and facts.txt show: {version, system, gpu, driver, started_by, sys (the [kz-sys] lines), session
/// (the last ended one), signature}.
pub fn summary(root: &str) -> Dict {
    summary_of(root, &read_all(&join!(root, "work", "play.log")).unwrap_or_default())
}
fn summary_of(root: &str, log: &str) -> Dict {
    let man = manifest(root);
    let mut kz = Dict::new();
    for (k, v) in log.split('\n').filter_map(sys_line) {
        if let Some(l) = kz.entry(k).or_insert(json!([])).as_array_mut() {
            l.push(v.into());
        }
    }
    // the first [kz-sys] line of that name
    let first = |k: &str| kz.get(k).and_then(|l| l[0].as_str());
    let short = |k: &str, other: Option<&str>| -> String {
        let v = first(k).filter(|v| !v.is_empty()).or(other.map(strip)).unwrap_or("");
        v.chars().take(160).collect()
    };
    let driver = log.split('\n').find_map(|l| l.strip_prefix("[RSX vulkan] driver: "));
    let sess = last_session(root);
    let given = |k: &str| man.truthy(k).then(|| man[k].clone());
    let version = given("version").unwrap_or_else(|| {
        match read_all(&join!(root, "VERSION")) {
            Ok(v) => strip(&v).to_string(),
            Err(_) => log.split('\n').find_map(version_line).unwrap_or("unknown").to_string(),
        }
        .into()
    });
    // a source tree has no manifest: the game's version line names the patch set
    let patch_set = given("patchset").unwrap_or_else(|| patchset(log).unwrap_or("").into());
    let mut signature: Value = sessions::signature(log).into();
    if signature == "" {
        signature = sess.get("signature").cloned().unwrap_or(signature);
    }
    let mut d = Dict::new();
    d.set("version", version);
    d.set("commit", given("commit").unwrap_or_else(|| "".into()));
    d.set("patchset", patch_set);
    d.set("system", first("os").map_or_else(platform, String::from));
    d.set("gpu", short("gpu", log.split('\n').find_map(device)));
    d.set("driver", short("driver", driver));
    d.set("started_by", first("started-by").map_or_else(|| getenv("KZ_STARTED_BY"), String::from));
    d.set("sys", kz);
    d.set("session", sess);
    d.set("signature", signature);
    d
}
fn facts(root: &str, texts: &Texts, trimmed: &[String], notes: &[String]) -> String {
    let s = summary_of(root, texts.get("play.log").unwrap_or(""));
    let or = |k: &str, other: &str| if s.truthy(k) { py_str(&s[k]) } else { other.to_string() };
    let mut lines = vec![
        "Project Vekta support package".to_string(),
        format!("Port version: {}", py_str(&s["version"])),
        format!("Port commit: {}", or("commit", "unknown")),
        format!("Patch set: {}", or("patchset", "unknown")),
        format!("System: {}", platform()),
        format!("GPU: {}", or("gpu", "not in the logs")),
        format!("Driver: {}", or("driver", "not in the logs")),
        format!("Started by: {}", or("started_by", "unknown")),
    ];
    if let Some(sess) = s["session"].as_object().filter(|d| !d.is_empty()) {
        let of = |k: &str, other: &str| sess.get(k).map_or(other.to_string(), py_str);
        lines.push(format!(
            "Last session: exit {} ({}) after {} s, {}, ended {}",
            of("exit_text", &of("exit", "None")),
            of("meaning", ""),
            of("seconds", "?"),
            of("kind", "?"),
            of("end", "?")
        ));
    }
    if s.truthy("signature") {
        lines.push(format!("Crash signature: {}", py_str(&s["signature"])));
    }
    let record = install_record::parse(texts.get("install-record.jsonl").unwrap_or(""));
    if let Some(last) = install_record::summary(&record, 1).first() {
        lines.push(format!("Last install: {last}"));
    }
    if let Some(sys) = s["sys"].as_object().filter(|d| !d.is_empty()) {
        lines.push("What the game's log says about this PC:".into());
        for (k, all) in sys {
            lines.extend(all.as_array().into_iter().flatten().map(|v| format!("  {k}: {}", py_str(v))));
        }
    }
    lines.push("Sources included:".into());
    lines.extend(notes.iter().map(|n| format!("  {n}")));
    lines.push(if trimmed.is_empty() {
        "Nothing was shortened.".into()
    } else {
        format!("Shortened (oldest lines removed): {}", trimmed.join(", "))
    });
    lines.push(format!("Files: {}", texts.names().join(", ")));
    lines.join("\n") + "\n"
}
/// facts.txt's lines on the files read from the install and saves folders.
fn sources(texts: &Texts) -> Vec<String> {
    let n = texts.names();
    let has = |k: &str| n.contains(&k);
    let count = |start: &str| n.iter().filter(|k| k.starts_with(start)).count();
    let mut out = vec![
        if has("play.log") { "play.log (the last session)" } else { "play.log: none" }.to_string(),
        format!("earlier game logs: {}", count("logs/play-")),
        format!("first-run logs: {}", count("logs/firstrun-")),
        if has("logs/sessions.jsonl") { "sessions.jsonl" } else { "sessions.jsonl: none" }.into(),
        if has("install-record.jsonl") {
            "install-record.jsonl (the install's steps)"
        } else {
            "install-record.jsonl: none"
        }
        .into(),
        format!("crash and hang reports (work/crash): {}", count("crash/")),
    ];
    let plain = n.iter().filter(|k| !k.contains('/') && !["play.log", "install-record.jsonl"].contains(k));
    out.extend(plain.map(|k| k.to_string()));
    out
}

/// What follows name at the start of s, the case of the letters aside.
fn starts_with_name<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = s.chars();
    name.chars().all(|n| rest.next().is_some_and(|c| same_letter(c, n))).then_some(rest.as_str())
}
/// s with the PC's name as <this PC>: the whole name only, in any case and any alphabet. A name of less than four
/// letters stays: it would take ordinary words out of the logs.
fn without_name(s: String, host: &str) -> String {
    if host.chars().count() < 4 {
        return s;
    }
    let part = |c: Option<char>| c.is_some_and(|c| c == '-' || is_word(c));
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        match starts_with_name(rest, host) {
            Some(after) if !part(before) && !part(after.chars().next()) => {
                out += "<this PC>";
                before = host.chars().last();
                rest = after;
            }
            _ => {
                out.push(c);
                before = Some(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}
/// socket.gethostname()
fn host_name() -> String {
    #[cfg(unix)]
    unsafe {
        let mut b = [0u8; 256];
        if libc::gethostname(b.as_mut_ptr().cast(), b.len() - 1) != 0 {
            return String::new();
        }
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).into_owned()
    }
    #[cfg(windows)]
    crate::win::host_name()
}
/// platform.platform(): "Linux-6.18.44-x86_64-with-glibc2.39", "Windows-11-10.0.22631-SP0".
fn platform() -> String {
    #[cfg(unix)]
    let parts = unsafe {
        let mut u: libc::utsname = std::mem::zeroed();
        libc::uname(&mut u);
        let text = |f: &[std::ffi::c_char]| {
            let b: Vec<u8> = f.iter().map(|c| *c as u8).take_while(|c| *c != 0).collect();
            String::from_utf8_lossy(&b).into_owned()
        };
        #[cfg(target_env = "gnu")]
        let libc_name = format!("glibc{}", std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()).to_string_lossy());
        #[cfg(not(target_env = "gnu"))]
        let libc_name = "libc".to_string();
        [text(&u.sysname), text(&u.release), text(&u.machine), "with".into(), libc_name]
    };
    #[cfg(windows)]
    let parts = {
        let (major, minor, build, pack, client) = crate::win::os_version();
        let release = windows_release((major, minor, build), client);
        ["Windows".to_string(), release.into(), format!("{major}.{minor}.{build}"), format!("SP{pack}")]
    };
    let parts: Vec<&str> = parts.iter().map(|p| strip(p)).filter(|p| !p.is_empty()).collect();
    let s = parts.join("-").replace(' ', "_").replace(['/', '\\', ':', ';', '"', '(', ')'], "-").replace("unknown", "");
    s.split('-').enumerate().filter(|(i, p)| *i == 0 || !p.is_empty()).map(|p| p.1).collect::<Vec<_>>().join("-")
}
/// platform.win32_ver()'s name for a version of Windows, a PC's or a server's.
#[cfg(any(windows, test))]
fn windows_release(v: (u32, u32, u32), client: bool) -> &'static str {
    const CLIENT: [((u32, u32, u32), &str); 6] = [
        ((10, 1, 0), "post11"),
        ((10, 0, 22000), "11"),
        ((6, 4, 0), "10"),
        ((6, 3, 0), "8.1"),
        ((6, 2, 0), "8"),
        ((6, 1, 0), "7"),
    ];
    const SERVER: [((u32, u32, u32), &str); 7] = [
        ((10, 1, 0), "post2025Server"),
        ((10, 0, 26100), "2025Server"),
        ((10, 0, 20348), "2022Server"),
        ((10, 0, 17763), "2019Server"),
        ((6, 4, 0), "2016Server"),
        ((6, 3, 0), "2012ServerR2"),
        ((6, 2, 0), "2012Server"),
    ];
    let known = if client { &CLIENT[..] } else { &SERVER[..] };
    known.iter().find(|r| r.0 <= v).map_or("", |r| r.1)
}

/// What a test sets of build(): the default is a player's PC.
struct With<'a> {
    cap: usize,
    host: String,
    /// The build to name frames from.
    exe: String,
    system: &'a dyn Fn() -> Found,
}
/// The zip ("" when there was nothing to put in it) and what was left out. red: firstrun::redactor(). note: the
/// player's words (report.txt).
pub fn build(
    root: &str,
    data: &str,
    out_dir: &str,
    red: &dyn Fn(&str) -> String,
    stamp: &str,
    note: &str,
) -> Res<(String, Vec<String>)> {
    let host = host_name();
    let with = With { cap: CAP, exe: find_exe(root), system: &|| system_logs(&host), host: host.clone() };
    build_with(root, data, out_dir, red, stamp, note, with)
}
fn build_with(
    root: &str,
    data: &str,
    out_dir: &str,
    red: &dyn Fn(&str) -> String,
    stamp: &str,
    note: &str,
    with: With,
) -> Res<(String, Vec<String>)> {
    let clean = |s: &str| without_name(red(s), &with.host);
    let (mut texts, mut skipped) = (Texts::default(), vec![]);
    for (name, path) in candidates(root, data) {
        if !isfile(&path) {
            continue;
        }
        if refused(&name) || refused(&path) || !inside(&path, &[root, data]) {
            skipped.push(format!("refused {name}"));
            continue;
        }
        match read_all(&path) {
            Ok(t) => texts.set(&name, clean(&t)),
            Err(_) => skipped.push(format!("unreadable {name}")),
        }
    }
    if texts.0.is_empty() {
        return Ok((String::new(), skipped));
    }
    let mut notes = sources(&texts);
    let (named, named_note) = symbolized(&texts, &with.exe);
    for (name, text) in named {
        texts.set(&name, text);
    }
    if !named_note.is_empty() {
        notes.push(named_note);
    }
    let (more, more_notes) = (with.system)();
    for (name, text) in more.iter().filter(|m| !refused(&m.0)) {
        texts.set(name, clean(text));
    }
    notes.extend(more_notes);
    if !strip(note).is_empty() {
        texts.set("report.txt", clean(&format!("{}\n", strip(note))));
        notes.push("report.txt: what you typed".into());
    }
    let trimmed = trim(&mut texts, with.cap.saturating_sub(8192)); // room for facts.txt
    let facts = clean(&facts(root, &texts, &trimmed, &notes));
    makedirs(out_dir)?;
    let dest = join!(out_dir, zip_name(stamp));
    let bytes = zipped(
        std::iter::once(("facts.txt", facts.as_str()))
            .chain(texts.0.iter().filter(|t| t.0 != "facts.txt").map(|t| (t.0.as_str(), t.1.as_str()))),
    )?;
    std::fs::write(&dest, bytes).at(&dest)?;
    Ok((dest, skipped))
}
/// A zip of these texts, in this order.
fn zipped<'a>(texts: impl Iterator<Item = (&'a str, &'a str)>) -> Res<Vec<u8>> {
    use std::io::Write;
    let t = now();
    let at = zip::DateTime::from_date_and_time(
        t.year as u16,
        t.month as u8,
        t.day as u8,
        t.hour as u8,
        t.min as u8,
        t.sec.min(59) as u8,
    );
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(at.unwrap_or_default())
        .unix_permissions(0o600);
    let bad = |e: zip::result::ZipError| Error::new("OSError", e.to_string());
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, text) in texts {
        z.start_file(name, options).map_err(bad)?;
        z.write_all(text.as_bytes())?;
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}

/// The parity cases' way in (not in the release program): a JSON list of calls on stdin, each [function, arguments...];
/// one line of JSON for each answer.
#[cfg(debug_assertions)]
pub fn selftest(_argv: &[String]) -> i32 {
    use std::io::Read;
    let calls: Vec<Vec<Value>> = serde_json::from_reader(std::io::stdin()).unwrap();
    for c in &calls {
        let s = |i: usize| c.get(i).and_then(Value::as_str).unwrap_or("");
        let found = |v: &Value| -> Found {
            let files = v[0].as_object().unwrap().iter().map(|(k, t)| (k.clone(), py_str(t))).collect();
            (files, v[1].as_array().unwrap().iter().map(py_str).collect())
        };
        let answer = match s(0) {
            "refused" => json!(refused(s(1))),
            "platform" => json!(platform()),
            "host" => json!(host_name()),
            "summary" => json!(summary(s(1))),
            "manifest" => json!(manifest(s(1))),
            "last_session" => json!(last_session(s(1))),
            "event_blocks" => json!(event_blocks(s(1), "", &|b| b.contains(s(2)))),
            "linux_kernel" => json!(linux_kernel(&|_, _| c[1].as_str().map(String::from))),
            "windows_events" => {
                let run = |a: &[&str], _| c[if a[2] == "System" { 2 } else { 1 }].as_str().map(String::from);
                json!(windows_events(&run, ""))
            }
            "trim" => {
                let v = c[1].as_array().unwrap();
                let mut t = Texts(v.iter().map(|p| (py_str(&p[0]), py_str(&p[1]))).collect());
                let cut = trim(&mut t, c[2].as_u64().unwrap() as usize);
                json!([cut, t.0])
            }
            // root, data, out, note, {cap, host, exe, system: null for the PC's own}
            "build" => {
                let o = &c[5];
                let host = o["host"].as_str().map_or_else(host_name, String::from);
                let with = With {
                    cap: o["cap"].as_u64().map_or(CAP, |n| n as usize),
                    exe: o["exe"].as_str().map_or_else(|| find_exe(s(1)), String::from),
                    system: &|| if o["system"].is_null() { system_logs(&host) } else { found(&o["system"]) },
                    host: host.clone(),
                };
                let red = crate::firstrun::redactor();
                match build_with(s(1), s(2), s(3), &*red, "20261123-000000", s(4), with) {
                    Err(e) => json!([e.name, e.text]),
                    Ok((dest, skipped)) => {
                        let mut files = vec![];
                        if !dest.is_empty() {
                            let mut z = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
                            for i in 0..z.len() {
                                let mut f = z.by_index(i).unwrap();
                                let mut t = String::new();
                                f.read_to_string(&mut t).unwrap();
                                let how = f.compression() == zip::CompressionMethod::Deflated;
                                files.push(json!([f.name().unwrap(), how, t]));
                            }
                        }
                        json!([dest, skipped, files])
                    }
                }
            }
            _ => return 2,
        };
        crate::outln!("{}", dumps(&answer));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::Temp;
    use std::io::Read;

    #[test]
    fn names() {
        for n in ["EBOOT.elf.txt", "eboot.log", "PARAM.SFO", "x.psarc", "a.exe", "a", "A.RAP", "work/paths.env"] {
            assert!(refused(n), "{n}");
        }
        for n in ["play.log", "a/b.TXT", "x.jsonl", "my.eboot.txt"] {
            assert!(!refused(n), "{n}");
        }
    }
    #[test]
    fn the_pcs_name() {
        let c = |s: &str, h: &str| without_name(s.to_string(), h);
        assert_eq!(
            c("VM-Jane vm-jane.local, my-vm-jane vm-janet VM-JANE", "vm-jane"),
            "<this PC> <this PC>.local, my-vm-jane vm-janet <this PC>"
        );
        for h in ["José-PC", "Müller", "ŁUKASZ-PC", "İnci-PC", "Ζεύς"] {
            for t in [h.to_string(), h.to_lowercase(), h.to_uppercase()] {
                // İ in small letters is written as two characters: not the PC's name any more
                if t.chars().count() == h.chars().count() {
                    assert_eq!(
                        c(&format!("on {t}: \\\\{t}\\x {t}é {t}"), h),
                        format!("on <this PC>: \\\\<this PC>\\x {t}é <this PC>")
                    );
                }
            }
        }
        assert_eq!(c("a vm", "vm"), "a vm");
        assert_eq!(c("aaaaaa aaaa", "aaaa"), "aaaaaa <this PC>");
    }
    #[test]
    fn events() {
        let one = "Event[0]:\r\n  Log Name: Application\r\n  User: S-1-5-21-1-2\r\n  User Name: MY-PC\\jane\r\n  \
                   Computer: MY-PC\r\n  Description: \r\nFaulting application name: KZ1HD.exe\r\n\r\n";
        let two = "Event[1]:\r\n  Computador: my-pc\\jane\r\n  Usu\u{e1}rio: S-1-5-21-9\r\n  ID: 1000: x\r\n";
        let run = |_: &[&str], _: u64| Some(format!("{one}{two}"));
        let (files, notes) = windows_events(&run, "MY-PC");
        let first = "Event[0]:\n  Log Name: Application\n  Description: \nFaulting application name: KZ1HD.exe\n";
        assert_eq!(files[0], ("system/windows-application.txt".into(), first.into()));
        assert_eq!(files[1].1, format!("{first}\nEvent[1]:\n  ID: 1000: x\n"));
        assert_eq!(
            notes,
            [
                "Windows Application log (last 24 h, error reports for KZ1HD.exe): 1 events",
                "Windows System log (last 24 h, display driver events): 2 events"
            ]
        );
        assert_eq!(windows_events(&|_, _| None, "").1[1], "Windows System log: could not be read");
    }
    #[test]
    fn the_kernels_lines() {
        let text = "2026-11-23T08:00:01-03:00 cachyos kernel: amdgpu: ring gfx timeout\n\
                    2026-11-23T08:00:02-03:00 cachyos kernel: usb 1-1\nT h kernel: xe 0000\nT h kernel: exe xen\n";
        let (files, notes) = linux_kernel(&|_, _| Some(text.into()));
        assert_eq!(files[0].1, "2026-11-23T08:00:01-03:00 kernel: amdgpu: ring gfx timeout\nT kernel: xe 0000\n");
        assert_eq!(notes, ["Linux kernel log (last 24 h, GPU lines): 2 lines"]);
    }
    #[test]
    fn versions_of_windows() {
        let v = [(10, 0, 26200), (10, 0, 19045), (6, 1, 7601), (5, 0, 0)].map(|v| windows_release(v, true));
        assert_eq!(v, ["11", "10", "7", ""]);
        assert_eq!(windows_release((10, 0, 20348), false), "2022Server");
        assert!(!platform().is_empty() && !platform().ends_with('-') && !host_name().contains('\0'));
    }
    #[test]
    fn the_log_shortened() {
        let mut t =
            Texts(vec![("a".into(), "é\n".repeat(400)), ("b".into(), "x".into()), ("c".into(), "é\n".repeat(400))]);
        assert_eq!(trim(&mut t, 900), ["a", "c"]);
        assert!(t.0[0].1.starts_with(MARKER) && t.0.iter().map(|t| t.1.len()).sum::<usize>() <= 900);
        let mut t = Texts(vec![("a".into(), "one line".repeat(100))]);
        assert_eq!(trim(&mut t, 0), ["a"]);
        assert_eq!(t.0[0].1, MARKER);
    }
    /// Everything the report needs, and no name of the player or of the PC.
    #[test]
    fn a_package() {
        let t = Temp::new("support");
        let home = join!(&t.0, "José");
        let (root, w) = (join!(&home, "app"), join!(&home, "app", "work"));
        let data = join!(&w, "vfs");
        let put = |p: String, text: &str| {
            makedirs(&dirname(&p)).unwrap();
            std::fs::write(p, text).unwrap();
        };
        put(join!(&root, "VERSION"), "9.8.7\n");
        put(
            join!(&w, "play.log"),
            &format!(
                "[kz] Project Vekta 9.8.7 (patch set 55c305b52dd2f64e, x)\n[kz-sys] gpu: RX 6600 \n[vfs] {home}/games\n\
             [RSX vulkan] driver: Mesa 24.0\n[kz-crash] signature: KZ-1A2B-3C4D\non müller-pc\n"
            ),
        );
        for i in 0..4 {
            put(join!(&w, "logs", format!("play-2026112{i}-000000.log")), &format!("old {home}\n"));
        }
        for i in 10..22 {
            let p = join!(&w, "crash", format!("crash-202611{i}-000000.txt"));
            put(p, "begin\n#0 KZ1HD+0x1050\nend\n");
        }
        put(join!(&w, "crash", "EBOOT.elf.txt"), "x");
        put(join!(&w, "paths.env"), "KZ_GAME=secret\n");
        put(join!(&data, "kz1hd_pc.ini"), "fov=90\n");
        put(join!(&w, "build", "KZ1HD"), "");
        std::fs::write(join!(&w, "build", "KZ1HD"), symbols::tests::small_pe()).unwrap();
        let red = crate::firstrun::redactor_for(&home, WINDOWS);
        let system =
            || (vec![("system/x.txt".into(), "h MÜLLER-PC x\n".into()), ("x.elf".into(), String::new())], vec![]);
        let exe = join!(&w, "build", "KZ1HD");
        let with = With { cap: CAP, host: "Müller-PC".into(), exe, system: &system };
        let note = format!(" my files are in {home}/x ");
        let (dest, skipped) = build_with(&root, &data, &join!(&t.0, "a", "b"), &*red, "S", &note, with).unwrap();
        assert!(dest.ends_with("project-vekta-support-S.zip") && skipped.is_empty());
        let mut z = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
        let mut texts = Texts::default();
        for i in 0..z.len() {
            let mut s = String::new();
            let mut f = z.by_index(i).unwrap();
            f.read_to_string(&mut s).unwrap();
            texts.set(&f.name().unwrap(), s);
        }
        assert_eq!(texts.0[0].0, "facts.txt");
        assert_eq!(texts.0[1].0, "play.log");
        assert_eq!(texts.names().iter().filter(|n| n.ends_with("0.txt")).count(), 10);
        assert!(texts.get("crash/crash-20261121-000000.symbolized.txt").unwrap().contains("func_0037DE70+0x10"));
        assert!(texts.get("logs/play-20261120-000000.log").is_none() && texts.get("x.elf").is_none());
        assert_eq!(texts.get("system/x.txt"), Some("h <this PC> x\n"));
        assert_eq!(texts.get("report.txt"), Some("my files are in ~/x\n"));
        for (n, s) in &texts.0 {
            assert!(!s.contains("José") && !s.to_lowercase().contains("müller") && !s.contains("secret"), "{n}: {s}");
        }
        let f = texts.get("facts.txt").unwrap();
        for want in [
            "Port version: 9.8.7\n",
            "Patch set: 55c305b52dd2f64e\n",
            "GPU: RX 6600\n",
            "Driver: Mesa 24.0\n",
            "Crash signature: KZ-1A2B-3C4D\n",
            "earlier game logs: 3\n",
            "(work/crash): 10\n",
            "Frame names: 10 frames named from KZ1HD (pe, 2 symbols).\n",
            "  kz1hd_pc.ini\n",
            "Nothing was shortened.\n",
        ] {
            assert!(f.contains(want), "{want}{f}");
        }
    }
    #[test]
    fn nothing_to_pack() {
        let t = Temp::new("support-none");
        let r = build(&t.0, &t.0, &join!(&t.0, "out"), &|s| s.to_string(), "S", "words").unwrap();
        assert_eq!(r, (String::new(), vec![]));
        assert!(!exists(&join!(&t.0, "out")));
    }
}
