//! tools/release/sessions.py: what the launcher keeps of each game session: how it ended, the logs of the last ones,
//! and the reports the game left.
//!
//! - The end of a session: one line appended to work/play.log,
//!   `[launcher] session ended: exit <code> (<meaning>) after <N> s, <kind>`, and one JSON line in
//!   work/logs/sessions.jsonl (start and end, ISO times; seconds; exit code; kind; version; started-by; the crash and
//!   hang report files the session left in work/crash; the crash signature from the log). The line is written when the
//!   game starts (start only) and completed when it ends, so a session that never ended (the PC lost power, the
//!   launcher was stopped) is the last line, with no end: the next start says so once, and marks it "interrupted".
//! - Kinds: clean (exit 0, no quit line), quit (the game's "[kz] quitting (...)" line, or the window closed: the player
//!   ended it), crash (a crash report, a Windows crash code, or a POSIX crash signal), hang-killed (a hang report with
//!   no "frames again" line after it: the game was still stuck when it was closed or killed; a hang it recovered from
//!   is not one), gpu-lost (exit 78, KZ_EXIT_GPU_LOST, or "[RSX vulkan] device lost"), killed (terminated from outside:
//!   0x40010004, Ctrl+C, SIGKILL, SIGTERM), failed (any other code). The line format and the kinds are shared with the
//!   game's crash reporter (port/kz1hd): see docs/TROUBLESHOOTING.md.
//! - The log history: before a session, the last play.log moves to work/logs/play-YYYYmmdd-HHMMSS.log (its session's
//!   start). Kept: the KEEP newest, and the KEEP_BAD newest of those whose session ended in a crash, a hang or a lost
//!   GPU (sessions.jsonl says which). play.log keeps its name: the docs and recomplauncher.json point at it.
//! - After a session play.log is rewritten through firstrun::redactor() (the home folder becomes ~), and each run of
//!   identical lines becomes the line once with ` [repeated N times]` (the logs of #129 were three quarters one
//!   repeated line).
use crate::join;
use crate::py::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

/// {name: (code, text)} from kz_exit.h.
pub type Codes = BTreeMap<String, (i32, String)>;
/// {report file: its time}
pub type Reports = BTreeMap<String, f64>;
/// What scan() saw in the log: {quit, closed, crash, hang, hang_over, gpu_lost, signature}.
pub type Seen = Dict;

pub const KEEP: usize = 5;
pub const KEEP_BAD: usize = 3;
pub const BAD: [&str; 3] = ["crash", "hang-killed", "gpu-lost"];
pub const ABNORMAL: [&str; 5] = ["crash", "hang-killed", "gpu-lost", "killed", "failed"];
/// Sessions kept in sessions.jsonl.
const JOURNAL_MAX: usize = 200;
const QUIT_MARK: &str = "[kz] quitting (";
/// port/kz1hd/kz_exit.h KZ_EXIT_GPU_LOST, when this tree's header does not have it.
const GPU_LOST_FALLBACK: i32 = 78;
/// Windows' NTSTATUS codes a process ends with: (code, meaning, kind)
const NTSTATUS: [(i64, &str, &str); 10] = [
    (0xC0000005, "access violation", "crash"),
    (0xC0000409, "stack buffer overrun: the program stopped itself (fail fast)", "crash"),
    (0xC00000FD, "stack overflow", "crash"),
    (0xC000001D, "illegal instruction", "crash"),
    (0xC0000094, "integer division by zero", "crash"),
    (0xC0000374, "heap corruption", "crash"),
    (0xC0000135, "a DLL was not found", "failed"),
    (0xC0000142, "a DLL could not start", "failed"),
    (0x40010004, "killed: the process was terminated", "killed"),
    (0xC000013A, "stopped with Ctrl+C or its console closed", "killed"),
];
/// The signals by number (signal.Signals, Linux on x86-64). A Windows program never ends with one.
const SIGNALS: [&str; 31] = [
    "SIGHUP",
    "SIGINT",
    "SIGQUIT",
    "SIGILL",
    "SIGTRAP",
    "SIGABRT",
    "SIGBUS",
    "SIGFPE",
    "SIGKILL",
    "SIGUSR1",
    "SIGSEGV",
    "SIGUSR2",
    "SIGPIPE",
    "SIGALRM",
    "SIGTERM",
    "SIGSTKFLT",
    "SIGCHLD",
    "SIGCONT",
    "SIGSTOP",
    "SIGTSTP",
    "SIGTTIN",
    "SIGTTOU",
    "SIGURG",
    "SIGXCPU",
    "SIGXFSZ",
    "SIGVTALRM",
    "SIGPROF",
    "SIGWINCH",
    "SIGIO",
    "SIGPWR",
    "SIGSYS",
];
/// (name, words, kind) of the signals that end a game.
const SIGNAL_TEXT: [(&str, &str, &str); 12] = [
    ("SIGSEGV", "segmentation fault", "crash"),
    ("SIGBUS", "bus error", "crash"),
    ("SIGILL", "illegal instruction", "crash"),
    ("SIGFPE", "arithmetic error", "crash"),
    ("SIGABRT", "aborted", "crash"),
    ("SIGTRAP", "trap", "crash"),
    ("SIGSYS", "bad system call", "crash"),
    ("SIGKILL", "killed", "killed"),
    ("SIGTERM", "terminated", "killed"),
    ("SIGINT", "interrupted", "killed"),
    ("SIGHUP", "hang-up", "killed"),
    ("SIGQUIT", "quit", "killed"),
];

pub fn is_bad(kind: &str) -> bool {
    BAD.contains(&kind)
}
pub fn is_abnormal(kind: &str) -> bool {
    ABNORMAL.contains(&kind)
}
pub fn gpu_lost_code(codes: &Codes) -> Option<i32> {
    Some(codes.get("GPU_LOST").map_or(GPU_LOST_FALLBACK, |c| c.0))
}
fn nt_status(rc: i64) -> Option<&'static (i64, &'static str, &'static str)> {
    NTSTATUS.iter().find(|s| s.0 == rc)
}
/// The name of the signal a negative return code stands for.
fn signal_name(rc: i64) -> String {
    let n = rc.unsigned_abs();
    match n {
        1..=31 => SIGNALS[n as usize - 1].into(),
        34 => "SIGRTMIN".into(),
        64 => "SIGRTMAX".into(),
        _ => format!("signal {n}"),
    }
}
/// (words, kind) of a signal's name.
fn signal_text(name: &str) -> Option<(&'static str, &'static str)> {
    SIGNAL_TEXT.iter().find(|s| s.0 == name).map(|s| (s.1, s.2))
}

/// The code as the line shows it: 0xC0000005 for an NTSTATUS, -11 for a POSIX signal, else the number.
pub fn exit_text(rc: i64) -> String {
    if rc >= 0x8000_0000 || nt_status(rc).is_some() { format!("0x{:08X}", rc & 0xFFFF_FFFF) } else { rc.to_string() }
}
/// A few words on what the code means. codes: kz_exit.h's.
pub fn meaning(rc: i64, codes: &Codes) -> String {
    if rc == 0 {
        return "ok".into();
    }
    if let Some(s) = nt_status(rc) {
        return s.1.into();
    }
    if rc < 0 {
        let name = signal_name(rc);
        let words = signal_text(&name).map_or(String::new(), |t| format!(": {}", t.0));
        return format!("signal {}, {name}{words}", rc.unsigned_abs());
    }
    let mut name = codes.iter().find(|c| i64::from(c.1.0) == rc).map(|c| c.0.as_str());
    if name.is_none() && rc == i64::from(GPU_LOST_FALLBACK) {
        name = Some("GPU_LOST");
    }
    if let Some(name) = name {
        let low = name.to_lowercase();
        let words: Vec<&str> = low
            .split('_')
            .map(|w| match w {
                "gpu" => "GPU",
                "cpu" => "CPU",
                "eboot" => "EBOOT",
                "rpcs3" => "RPCS3",
                "vulkan" => "Vulkan",
                w => w,
            })
            .collect();
        return words.join(" ");
    }
    if rc >= 0x8000_0000 { "a Windows error code" } else { "an error" }.into()
}
/// The first crash or hang signature a log names: `[kz-crash] signature: KZ-1A2B-3C4D`.
pub fn signature(text: &str) -> &str {
    const MARK: &str = "] signature: ";
    for (i, _) in text.match_indices(MARK) {
        let s = &text.as_bytes()[i + MARK.len()..];
        let hex = |r: std::ops::Range<usize>| s[r].iter().all(u8::is_ascii_hexdigit);
        if (text[..i].ends_with("[kz-crash") || text[..i].ends_with("[kz-hang"))
            && s.len() >= 12
            && s.starts_with(b"KZ-")
            && hex(3..7)
            && s[7] == b'-'
            && hex(8..12)
        {
            return &text[i + MARK.len()..i + MARK.len() + 12];
        }
    }
    ""
}
/// What the log says about the session's end. hang: the last hang report has no "frames again" line after it (still
/// stuck at the end); hang_over: a hang was reported and the game showed frames again after the last one.
pub fn scan(log: &str) -> Seen {
    let data = std::fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&data);
    // port/kz1hd/crash_report.c writes both: the hang ended, the game went on
    let (hang, over) = (text.rfind("[kz-hang] begin"), text.rfind("[kz] hang watch: frames again"));
    let quit = text.contains(QUIT_MARK);
    let mut d = Dict::new();
    d.set("quit", quit);
    d.set("closed", quit || text.contains("window closed") || text.contains("window disabled"));
    d.set("crash", text.contains("[kz-crash] begin"));
    d.set("hang", hang > over);
    d.set("hang_over", hang.is_some() && hang < over);
    d.set("gpu_lost", text.contains("[RSX vulkan] device lost"));
    d.set("signature", signature(&text));
    d
}
/// The session's kind (see the top). seen: scan()'s; reports: the report file names it left.
pub fn classify(rc: i64, seen: &Seen, codes: &Codes, reports: &[String]) -> String {
    // a hang report file alone (no log to read) counts; one the log shows the game recovered from does not
    let report = |start: &str| reports.iter().any(|r| r.starts_with(start));
    if seen.truthy("hang") || (!seen.truthy("hang_over") && report("hang-")) {
        return "hang-killed".into();
    }
    if gpu_lost_code(codes).map(i64::from) == Some(rc) || seen.truthy("gpu_lost") {
        return "gpu-lost".into();
    }
    let code_kind = match nt_status(rc) {
        Some(s) => s.2,
        None if rc < 0 => signal_text(&signal_name(rc)).map_or("", |t| t.1),
        None => "",
    };
    if seen.truthy("crash") || report("crash-") || code_kind == "crash" {
        "crash"
    } else if seen.truthy("closed") {
        "quit"
    } else if rc == 0 {
        "clean"
    } else if code_kind == "killed" {
        "killed"
    } else {
        "failed"
    }
    .into()
}
pub fn end_line(rc: i64, seconds: f64, kind: &str, codes: &Codes) -> String {
    format!(
        "[launcher] session ended: exit {} ({}) after {} s, {kind}",
        exit_text(rc),
        meaning(rc, codes),
        seconds as i64
    )
}

// ------------------------------------------------------------------------------------------------------------ times
/// The local time with its distance from UTC (datetime.now().astimezone().isoformat(timespec="seconds")).
fn iso(t: i64) -> String {
    let here = local(t);
    let off = here.as_utc() - t;
    let a = off.unsigned_abs();
    let mut s = format!("{}{}{:02}:{:02}", here.iso(), if off < 0 { '-' } else { '+' }, a / 3600, a / 60 % 60);
    if !a.is_multiple_of(60) {
        s += &format!(":{:02}", a % 60);
    }
    s
}
/// datetime.fromisoformat(s).timestamp() for what iso() writes, also without the distance (then it is local time).
fn from_iso(s: &str) -> Option<f64> {
    let num = |b: &str, max: u32| -> Option<u32> {
        (b.len() == 2 && b.bytes().all(|c| c.is_ascii_digit())).then(|| b.parse().ok())?.filter(|n| *n <= max)
    };
    let (day, rest) = s.split_at_checked(10)?;
    let d: Vec<&str> = day.split('-').collect();
    if d.len() != 3 || d[0].len() != 4 || !d[0].bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut t =
        DateTime { year: d[0].parse().ok()?, month: num(d[1], 12)?, day: num(d[2], 31)?, hour: 0, min: 0, sec: 0 };
    let mut rest = rest.chars();
    rest.next(); // any one character between the day and the hour
    let clock = rest.as_str();
    let (clock, zone) = match clock.find(['+', '-', 'Z']) {
        Some(i) => (&clock[..i], &clock[i..]),
        None => (clock, ""),
    };
    // HH[:MM[:SS]], and the part of a second
    let hms = |s: &str| -> Option<(u32, u32, u32, f64)> {
        let (s, part) = s.split_once('.').unwrap_or((s, ""));
        let p: Vec<&str> = s.split(':').collect();
        let at = |i: usize, max: u32| p.get(i).map_or(Some(0), |b| num(b, max));
        if p.len() > 3 || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let part = if part.is_empty() { 0.0 } else { format!("0.{part}").parse().ok()? };
        Some((at(0, 23)?, at(1, 59)?, at(2, 59)?, part))
    };
    let mut part = 0.0;
    if !clock.is_empty() {
        (t.hour, t.min, t.sec, part) = hms(clock)?;
    }
    let naive = t.as_utc();
    if t.year < 1 || utc(naive) != t {
        return None; // no such day
    }
    let at = match zone.chars().next() {
        None => {
            // the local time's distance from UTC, looked up twice for the hours around a change of the clock
            let first = naive - (local(naive).as_utc() - naive);
            naive - (local(first).as_utc() - first)
        }
        Some('Z') if zone.len() == 1 => naive,
        Some('Z') => return None,
        Some(sign) => {
            let (h, m, s, _) = hms(&zone[1..])?;
            let off = i64::from(h * 3600 + m * 60 + s);
            if sign == '-' { naive + off } else { naive - off }
        }
    };
    Some(at as f64 + part)
}
fn history_name(t: DateTime) -> String {
    format!("play-{}.log", t.stamp())
}

// ---------------------------------------------------------------------------------------------------------- journal
fn journal_path(work: &str) -> String {
    join!(work, "logs", "sessions.jsonl")
}
/// The sessions, oldest first; lines that are not JSON objects are skipped.
pub fn read_journal(work: &str) -> Vec<Dict> {
    json_lines(&read_text(&journal_path(work)).unwrap_or_default())
}
/// The JSON objects of a text with one on each line.
pub fn json_lines(text: &str) -> Vec<Dict> {
    text.split('\n').filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn write_journal(work: &str, sessions: &[Dict]) -> Res<()> {
    let path = journal_path(work);
    makedirs(&dirname(&path))?;
    let mut text = String::new();
    for s in &sessions[sessions.len().saturating_sub(JOURNAL_MAX)..] {
        text += &dumps(&sorted(&Value::Object(s.clone())));
        text.push('\n');
    }
    write_replace(&path, &text).at(&path)
}
/// The last session when it started and never ended (and was not already marked), else None.
pub fn unfinished(work: &str) -> Option<Dict> {
    read_journal(work).pop().filter(|s| s.truthy("start") && !s.truthy("end") && s.text("kind") != "interrupted")
}
/// The unfinished last session: marked in sessions.jsonl, and a line saying so appended to its play.log.
pub fn mark_interrupted(work: &str, log: &str) -> Res<()> {
    let mut s = read_journal(work);
    let Some(last) = s.last_mut() else { return Ok(()) };
    last.set("kind", "interrupted");
    write_journal(work, &s)?;
    if isfile(log) {
        let line = "[launcher] session ended: not seen (the PC or the launcher stopped first), interrupted\n";
        std::fs::File::options().append(true).open(log).and_then(|mut f| f.write_all(line.as_bytes())).at(log)?;
    }
    Ok(())
}
/// Moves the last play.log into work/logs as play-<its session's start>.log.
pub fn rotate(work: &str, log: &str) -> Res<()> {
    let (Ok(1..), Ok(mtime)) = (getsize(log), getmtime(log)) else { return Ok(()) };
    let mut name = history_name(local(mtime.floor() as i64));
    if let Some(s) = read_journal(work).last()
        && !s.text("log").is_empty()
        && from_iso(s.text("start")).is_some_and(|started| started <= mtime + 2.0)
    {
        name = s.text("log").to_string();
    }
    let logs = join!(work, "logs");
    makedirs(&logs)?;
    let mut dest = join!(&logs, &name);
    let mut n = 1;
    while exists(&dest) {
        n += 1;
        let stem = name.char_indices().rev().nth(3).map_or("", |(i, _)| &name[..i]);
        dest = join!(&logs, format!("{stem}-{n}.log"));
    }
    replace(log, &dest).at(log)
}
/// The history logs, newest first.
pub fn history(work: &str) -> Vec<String> {
    let mut v = names_like(&join!(work, "logs"), "play-", ".log");
    v.reverse();
    v
}
/// Keeps the KEEP newest history logs and the KEEP_BAD newest of a crash, hang or lost GPU.
pub fn prune(work: &str) {
    let journal = read_journal(work);
    let ended_badly = |n: &str| journal.iter().rfind(|s| s.text("log") == n).is_some_and(|s| is_bad(s.text("kind")));
    let mut bad = 0;
    for (i, n) in history(work).iter().enumerate() {
        let is_bad = ended_badly(n);
        bad += usize::from(is_bad);
        if i >= KEEP && !(is_bad && bad <= KEEP_BAD) {
            let _ = std::fs::remove_file(join!(work, "logs", n));
        }
    }
}
/// The session's start: its line in sessions.jsonl (completed by finish()); returns the session.
pub fn begin(work: &str, version: &str, started_by: &str) -> Res<Dict> {
    let t = time();
    let mut sess = Dict::new();
    sess.set("start", iso(t));
    sess.set("log", history_name(local(t)));
    sess.set("version", version);
    sess.set("started_by", started_by);
    let mut s = read_journal(work);
    s.push(sess.clone());
    write_journal(work, &s)?;
    Ok(sess)
}
/// {name: time} of the crash and hang reports in work/crash.
pub fn report_files(work: &str) -> Reports {
    let d = join!(work, "crash");
    names_like(&d, "", ".txt")
        .into_iter()
        .filter(|n| n.starts_with("crash-") || n.starts_with("hang-"))
        .filter_map(|n| Some((n.clone(), getmtime(&join!(&d, n)).ok()?)))
        .collect()
}
/// The crash and hang reports the session left: the names report_files() did not list before it (or listed with an
/// older time: a report written again in the same second), oldest first.
pub fn reports_since(work: &str, before: &Reports) -> Vec<String> {
    report_files(work).into_iter().filter(|(n, t)| before.get(n).is_none_or(|b| t > b)).map(|r| r.0).collect()
}
/// Completes the session's line in sessions.jsonl (the last one with its start).
#[allow(clippy::too_many_arguments)]
pub fn finish(
    work: &str,
    mut sess: Dict,
    rc: i64,
    seconds: f64,
    kind: &str,
    reports: &[String],
    signature: &str,
    codes: &Codes,
) -> Res<Dict> {
    sess.set("end", iso(time()));
    sess.set("seconds", seconds as i64);
    sess.set("exit", rc);
    sess.set("exit_text", exit_text(rc));
    sess.set("meaning", meaning(rc, codes));
    sess.set("kind", kind);
    sess.set("reports", reports);
    if !signature.is_empty() {
        sess.set("signature", signature);
    }
    let mut s = read_journal(work);
    match s.iter_mut().rfind(|s| s.get("start") == sess.get("start")) {
        Some(line) => *line = sess.clone(),
        None => s.push(sess.clone()),
    }
    write_journal(work, &s)?;
    Ok(sess)
}
/// Rewrites the log through redact, each run of identical lines as one line with ` [repeated N times]`, then appends
/// extra (a line); returns (lines in, lines out).
pub fn tidy(log: &str, redact: &dyn Fn(&str) -> String, extra: &str) -> Res<(usize, usize)> {
    if !isfile(log) {
        if !extra.is_empty() {
            std::fs::write(log, format!("{extra}\n")).at(log)?;
        }
        return Ok((0, 0));
    }
    let tmp = format!("{log}.tidy");
    let mut src = std::io::BufReader::with_capacity(1 << 16, std::fs::File::open(log).at(log)?);
    let mut dst = std::io::BufWriter::with_capacity(1 << 16, std::fs::File::create(&tmp).at(&tmp)?);
    let (mut n_in, mut n_out) = (0, 0);
    let mut run: Option<(String, usize)> = None;
    let mut put = |run: &Option<(String, usize)>| -> Res<()> {
        let Some((line, count)) = run else { return Ok(()) };
        n_out += 1;
        if *count > 1 { writeln!(dst, "{line} [repeated {count} times]") } else { writeln!(dst, "{line}") }.at(&tmp)
    };
    let mut raw = vec![];
    while src.read_until(b'\n', &mut raw).at(log)? > 0 {
        n_in += 1;
        let line = redact(String::from_utf8_lossy(&raw).trim_end_matches(['\r', '\n']));
        raw.clear();
        match &mut run {
            Some((prev, count)) if *prev == line => *count += 1,
            _ => {
                put(&run)?;
                run = Some((line, 1));
            }
        }
    }
    put(&run)?;
    if !extra.is_empty() {
        writeln!(dst, "{extra}").at(&tmp)?;
    }
    dst.flush().at(&tmp)?;
    // closed before the renames: Windows refuses them on an open file
    drop((src, dst));
    replace(&tmp, log).at(log)?;
    Ok((n_in, n_out))
}

/// The parity cases' way in (not in the release program): a JSON list of calls on stdin, each [function, arguments...];
/// one line of JSON for each answer.
#[cfg(debug_assertions)]
pub fn selftest(_argv: &[String]) -> i32 {
    use serde_json::json;
    let calls: Vec<Vec<Value>> = serde_json::from_reader(std::io::stdin()).unwrap();
    let mut codes = Codes::new();
    let mut sess = Dict::new();
    let mut before = Reports::new();
    for c in &calls {
        let s = |i: usize| c.get(i).and_then(Value::as_str).unwrap_or("");
        let n = |i: usize| c[i].as_i64().unwrap();
        let names = |i: usize| c[i].as_array().unwrap().iter().map(py_str).collect::<Vec<_>>();
        let done = |r: Res<()>| r.map_or_else(|e| json!([e.name, e.text]), |_| Value::Null);
        let answer = match s(0) {
            "codes" => {
                codes = serde_json::from_value(c[1].clone()).unwrap();
                json!(gpu_lost_code(&codes))
            }
            "exit_text" => json!(exit_text(n(1))),
            "meaning" => json!(meaning(n(1), &codes)),
            "scan" => json!(scan(s(1))),
            "classify" => json!(classify(n(1), c[2].as_object().unwrap(), &codes, &names(3))),
            "end_line" => json!(end_line(n(1), c[2].as_f64().unwrap(), s(3), &codes)),
            "unfinished" => json!(unfinished(s(1))),
            "mark_interrupted" => done(mark_interrupted(s(1), s(2))),
            "rotate" => done(rotate(s(1), s(2))),
            "prune" => done({
                prune(s(1));
                Ok(())
            }),
            "begin" => done(begin(s(1), s(2), s(3)).map(|d| sess = d)),
            "report_files" => done({
                before = report_files(s(1));
                Ok(())
            }),
            "reports_since" => json!(reports_since(s(1), &before)),
            "finish" => {
                let r = finish(s(1), sess.clone(), n(2), c[3].as_f64().unwrap(), s(4), &names(5), s(6), &codes);
                r.map_or_else(|e| json!([e.name, e.text]), Value::Object)
            }
            "tidy" => match tidy(s(1), &*crate::firstrun::redactor(), s(2)) {
                Ok(n) => json!([n.0, n.1]),
                Err(e) => json!([e.name, e.text]),
            },
            "redact" => json!(crate::firstrun::redactor_for(s(1), c[2] == json!(true))(s(3))),
            _ => return 2,
        };
        crate::outln!("{}", dumps(&answer));
    }
    0
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// A folder of its own for a test, removed at the end.
    pub struct Temp(pub String);
    impl Temp {
        pub fn new(name: &str) -> Temp {
            let d = join!(std::env::temp_dir().to_string_lossy(), format!("vekta-{name}-{}", std::process::id()));
            rmtree(&d);
            makedirs(&d).unwrap();
            Temp(d)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            rmtree(&self.0);
        }
    }
    fn codes() -> Codes {
        let c = [("CPU", 75), ("GPU_LOST", 78), ("NO_RPCS3", 73), ("NO_VULKAN", 77)];
        c.iter().map(|(n, c)| (n.to_string(), (*c, String::new()))).collect()
    }
    fn dict(v: Value) -> Dict {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn the_codes() {
        let e = codes();
        assert_eq!(
            end_line(0xC0000005, 72.4, "crash", &e),
            "[launcher] session ended: exit 0xC0000005 (access violation) after 72 s, crash"
        );
        for (rc, text, what, kind) in [
            (0, "0", "ok", "clean"),
            (-11, "-11", "signal 11, SIGSEGV: segmentation fault", "crash"),
            (-9, "-9", "signal 9, SIGKILL: killed", "killed"),
            (-10, "-10", "signal 10, SIGUSR1", "failed"),
            (-40, "-40", "signal 40, signal 40", "failed"),
            (0x40010004, "0x40010004", "killed: the process was terminated", "killed"),
            (0xC0000135, "0xC0000135", "a DLL was not found", "failed"),
            (0xC0000001, "0xC0000001", "a Windows error code", "failed"),
            (73, "73", "no RPCS3", "failed"),
            (77, "77", "no Vulkan", "failed"),
            (3, "3", "an error", "failed"),
            (i64::MIN, "-9223372036854775808", "signal 9223372036854775808, signal 9223372036854775808", "failed"),
        ] {
            assert_eq!((exit_text(rc).as_str(), meaning(rc, &e).as_str()), (text, what));
            assert_eq!(classify(rc, &Dict::new(), &e, &[]), kind, "{rc}");
        }
        assert_eq!((meaning(78, &Codes::new()).as_str(), gpu_lost_code(&Codes::new())), ("GPU lost", Some(78)));
        assert_eq!(classify(78, &Dict::new(), &Codes::new(), &[]), "gpu-lost");
    }
    #[test]
    fn the_kinds() {
        let hang = ["hang-20261123-101011.txt".to_string()];
        for (seen, rc, reports, want) in [
            (json!({"closed": true}), -9, &[][..], "quit"),
            (json!({"closed": true, "crash": true}), 0, &[], "crash"),
            (json!({}), 0, &hang, "hang-killed"),
            (json!({"hang_over": true, "closed": true}), 0, &hang, "quit"),
            (json!({"gpu_lost": true, "crash": true}), 1, &[], "gpu-lost"),
        ] {
            assert_eq!(classify(rc, &dict(seen), &codes(), reports), want);
        }
    }
    #[test]
    fn what_a_log_says() {
        let t = Temp::new("scan");
        let log = join!(&t.0, "play.log");
        let hang = "[kz-hang] begin\n[kz-hang] signature: KZ-12\n[kz-hang] signature: KZ-1A2b-3C4D9\n";
        std::fs::write(&log, format!("{hang}[kz] hang watch: frames again after 6 s\n\u{e9}window closed")).unwrap();
        let s = scan(&log);
        assert!(!s.truthy("hang") && s.truthy("hang_over") && s.truthy("closed") && !s.truthy("quit"));
        assert_eq!(s.text("signature"), "KZ-1A2b-3C4D");
        std::fs::write(&log, format!("[kz] hang watch: frames again\n{hang}[kz] quitting (x)")).unwrap();
        let s = scan(&log);
        assert!(s.truthy("hang") && !s.truthy("hang_over") && s.truthy("closed") && s.truthy("quit"));
        assert_eq!(scan("no such log").text("signature"), "");
    }
    #[test]
    fn iso_times() {
        assert_eq!(from_iso("2026-11-23T10:00:00-03:00"), Some(1_795_438_800.0));
        assert_eq!(from_iso("2026-11-23 13:00Z"), Some(1_795_438_800.0));
        assert_eq!(from_iso("2026-11-23T13:00:00.500000+00:00"), Some(1_795_438_800.5));
        for t in [0, 1_798_750_712, 1_782_000_000] {
            assert_eq!(from_iso(&iso(t)), Some(t as f64));
            assert_eq!(from_iso(&local(t).iso()), Some(t as f64));
        }
        for bad in ["", "x", "2026-13-01", "2026-02-30T10:00:00", "2026-11-23T25:00", "2026-11-23T10:00:00+3", "ééééé"]
        {
            assert_eq!(from_iso(bad), None, "{bad}");
        }
    }
    /// The five newest logs, and the three newest of a crash, a hang or a lost GPU.
    #[test]
    fn the_history() {
        let t = Temp::new("prune [x]"); // Python's glob found nothing in a folder with brackets
        let w = &t.0;
        makedirs(&join!(w, "logs")).unwrap();
        let mut journal = vec![];
        for d in 1..=15 {
            let kind = match d {
                2 | 8 | 13 => "crash",
                4 => "hang-killed",
                6 => "gpu-lost",
                _ => "quit",
            };
            let log = format!("play-202611{d:02}-120000.log");
            std::fs::write(join!(w, "logs", &log), &log).unwrap();
            journal.push(dict(json!({"start": "x", "end": "x", "log": log, "kind": kind})));
        }
        write_journal(w, &journal).unwrap();
        prune(w);
        let days: Vec<String> = history(w).iter().map(|n| n[11..13].to_string()).collect();
        assert_eq!(days, ["15", "14", "13", "12", "11", "08", "06"]);
    }
    #[test]
    fn one_session() {
        let t = Temp::new("session");
        let w = &t.0;
        let log = join!(w, "play.log");
        let before = report_files(w);
        let s = begin(w, "9.8.7", "zip").unwrap();
        assert_eq!(unfinished(w).as_ref(), Some(&s));
        makedirs(&join!(w, "crash")).unwrap();
        for n in ["hang-2.txt", "crash-1.txt", "other.txt"] {
            std::fs::write(join!(w, "crash", n), "x").unwrap();
        }
        let r = reports_since(w, &before);
        assert_eq!(r, ["crash-1.txt", "hang-2.txt"]);
        assert!(reports_since(w, &report_files(w)).is_empty());
        let d = finish(w, s.clone(), -11, 3.9, "crash", &r, "KZ-1", &codes()).unwrap();
        assert_eq!((d.int("seconds"), d.int("exit"), d.text("signature")), (3, -11, "KZ-1"));
        assert_eq!((read_journal(w), unfinished(w)), (vec![d], None));
        std::fs::write(&log, "x\n").unwrap();
        rotate(w, &log).unwrap();
        assert!(!exists(&log) && isfile(&join!(w, "logs", s.text("log"))));
        std::fs::write(&log, "").unwrap();
        rotate(w, &log).unwrap();
        assert!(exists(&log), "an empty log stays");
        begin(w, "9.8.7", "zip").unwrap();
        mark_interrupted(w, &log).unwrap();
        assert_eq!(unfinished(w), None);
        assert!(read_text(&log).unwrap().ends_with("stopped first), interrupted\n"));
    }
    #[test]
    fn a_tidy_log() {
        let t = Temp::new("tidy");
        let log = join!(&t.0, "play.log");
        let spurs = "[cellSpurs] x\r\n".repeat(120);
        std::fs::write(&log, format!("[vfs] /home/josé/x\n{spurs}[rsx] a\n[rsx] a\n\n[rsx] b")).unwrap();
        let red = crate::firstrun::redactor_for("/home/josé", false);
        assert_eq!(tidy(&log, &red, "[launcher] end").unwrap(), (125, 5));
        assert_eq!(
            read_text(&log).unwrap(),
            "[vfs] ~/x\n[cellSpurs] x [repeated 120 times]\n[rsx] a [repeated 2 times]\n\n[rsx] b\n[launcher] end\n"
        );
        let none = join!(&t.0, "none.log");
        assert_eq!(tidy(&none, &red, "").unwrap(), (0, 0));
        assert!(!exists(&none));
    }
}
