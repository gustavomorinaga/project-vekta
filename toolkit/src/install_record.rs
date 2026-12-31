//! tools/release/install_record.py: the local install record, one JSON line per step of each install in
//! work/install-record.jsonl, so that a support package says at which step an install stopped, even one the player gave
//! up on.
//!
//!     vekta install-record [--work DIR] [--all]     the last install (--all: every one kept), in words
//!
//! What a line holds, and nothing else: the time (UTC, to the second), a random id per run, the event (start: a step
//! began; done: it ended, with its seconds; fail: its command failed, with its exit code; end: the run ended, ok or
//! not, with the step it stopped at, its seconds and the exit code), the step's name, the entry door (KZ_STARTED_BY,
//! else how the folder was installed: setup, zip, recomplauncher, quiver, source), the copy kind, the edition, the
//! port's version and the system (windows or linux). Every text value must be a short word (word() below), so a path, a
//! user name or a PC name can never be written: anything else is written as "other". The file keeps the newest KEEP
//! lines. Nothing is sent anywhere: support.rs puts it in the support package, which the player attaches if they want,
//! and tools/triage.py reads it there.
//!
//! firstrun's Runner calls note() where a step starts and ends. The copy kind comes from context() when the caller set
//! it (intake's kind), else from firstrun's options: --copy (copy), --disc (disc), --rpcs3 (installed),
//! --game/--eboot/--psarc (decrypted), none (saved: the last run's paths). The edition is the game folder's PARAM.SFO
//! title. note() never fails: a record that cannot be written never stops an install.
use crate::args::Spec;
use crate::proc::{Env, getenv};
use crate::py::*;
use crate::{edition, join, outln};
use serde_json::Value;
use std::hash::{BuildHasher, Hasher};
use std::sync::{Mutex, OnceLock, PoisonError};

pub const NAME: &str = "install-record.jsonl";
const KEEP: usize = 400;
const TEXT_KEYS: [&str; 9] = ["event", "step", "door", "copy", "edition", "version", "os", "run", "code"];

/// v when it is a short word, else "other" (a path or a name never passes: no / \ : or space).
fn word(v: &Value) -> String {
    let v = py_str(v);
    let good = v.len() <= 40
        && v.starts_with(|c: char| c.is_ascii_alphanumeric())
        && v.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
    if good { v } else { "other".into() }
}
/// Only the known keys, each text a word, each number a number.
fn clean(fields: &Dict) -> Dict {
    let mut out = Dict::new();
    for k in TEXT_KEYS {
        if let Some(v) = fields.get(k).filter(|v| !v.is_null()) {
            out.set(k, word(v));
        }
    }
    if let Some(Value::Number(n)) = fields.get("secs") {
        let tenths: f64 = format!("{:.1}", n.as_f64().unwrap_or(0.0)).parse().unwrap_or(0.0);
        out.set("secs", tenths);
    }
    if let Some(Value::Number(n)) = fields.get("exit") {
        out.set("exit", n.as_i64().or(n.as_f64().map(|f| f as i64)).unwrap_or(0));
    }
    if fields.get("ok").is_some_and(|v| !v.is_null()) {
        out.set("ok", fields.truthy("ok"));
    }
    out
}

/// What every line of this run says: what note() found once, and over it what context() set.
#[derive(Default)]
struct Run {
    base: Option<Dict>,
    set: Vec<(&'static str, String)>,
}
static RUN: Mutex<Run> = Mutex::new(Run { base: None, set: vec![] });
/// The random id of this run (secrets.token_hex(4)).
fn run_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| format!("{:08x}", std::hash::RandomState::new().build_hasher().finish() as u32))
}
/// Sets what the record cannot find itself for the rest of this run.
pub fn context(copy: Option<&str>, edition: Option<&str>) {
    let mut run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    for (k, v) in [("copy", copy), ("edition", edition)] {
        if let Some(v) = v {
            run.set.push((k, v.to_string()));
        }
    }
}
/// The copy kind from firstrun's options.
fn copy_kind(argv: &[String]) -> &'static str {
    let has = |o: &str| argv.iter().any(|a| a.split('=').next() == Some(o));
    for (opt, kind) in [("--copy", "copy"), ("--disc", "disc"), ("--rpcs3", "installed")] {
        if has(opt) {
            return kind;
        }
    }
    if ["--game", "--eboot", "--psarc"].into_iter().any(has) { "decrypted" } else { "saved" }
}
fn door(root: &str) -> String {
    match getenv("KZ_STARTED_BY") {
        d if !d.is_empty() => d,
        _ => crate::launch::started_by(root, &Env::os()),
    }
}
fn edition_word(game: &str) -> String {
    let title = if game.is_empty() { None } else { edition::sfo_title(&join!(game, "PARAM.SFO")) };
    title.and_then(|t| edition::edition_of(&t).ok()).map_or("unknown".into(), |e| e.name.to_lowercase())
}
fn version(root: &str) -> String {
    read_text(&join!(root, "VERSION")).map_or("unknown".into(), |v| strip(&v).to_string())
}
/// Writes one line (cleaned) to work/install-record.jsonl, keeping the newest `keep` lines.
fn append(work: &str, fields: &Dict, keep: usize) -> Res<()> {
    let path = join!(work, NAME);
    makedirs(work)?;
    let mut line = Dict::new();
    line.set("t", format!("{}Z", utc(time()).iso()));
    line.extend(clean(fields));
    let line = dumps_compact(&Value::Object(line));
    let old = read_text(&path).unwrap_or_default();
    let mut lines = splitlines(&old);
    lines.push(&line);
    write_replace(&path, &(lines[lines.len().saturating_sub(keep)..].join("\n") + "\n")).at(&path)
}
/// One line for firstrun's Runner; never fails. game: the game's folder or "". argv: the tool's own arguments (for
/// copy_kind).
pub fn note(root: &str, work: &str, game: &str, argv: &[String], event: &str, fields: Dict) {
    let mut run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    let base = run.base.get_or_insert_with(|| {
        let mut d = Dict::new();
        d.set("door", door(root));
        d.set("copy", copy_kind(argv));
        d.set("edition", edition_word(game));
        d.set("version", version(root));
        d.set("os", if WINDOWS { "windows" } else { "linux" });
        d
    });
    let mut line = base.clone();
    run.set.iter().for_each(|(k, v)| line.set(k, v.as_str()));
    line.set("run", run_id());
    line.set("event", event);
    line.extend(fields);
    let _ = append(work, &line, KEEP);
}

// ---------------------------------------------------------------------------------------------------------- reading
/// The lines of a record as dicts (a broken line is skipped).
pub fn parse(text: &str) -> Vec<Dict> {
    splitlines(text).into_iter().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn read(work: &str) -> Vec<Dict> {
    parse(&read_text(&join!(work, NAME)).unwrap_or_default())
}
/// One install, from its lines.
#[derive(Default)]
struct Install {
    run: Value,
    t: Value,
    /// door, copy, edition, version, os
    about: Dict,
    /// (name, seconds)
    steps: Vec<(Value, Value)>,
    last_step: Value,
    ended: bool,
    ok: bool,
    exit: Value,
    stopped_at: Value,
    secs: Value,
    /// The exit code of the step's own command.
    fail_exit: Value,
}
/// The installs in the order they began.
fn runs(entries: &[Dict]) -> Vec<Install> {
    let mut all: Vec<Install> = vec![];
    for e in entries {
        let of = |k: &str, other: &str| e.get(k).cloned().unwrap_or_else(|| other.into());
        let any = |k: &str| e.get(k).cloned().unwrap_or(Value::Null);
        let id = of("run", "?");
        let i = all.iter().position(|r| r.run == id).unwrap_or_else(|| {
            all.push(Install {
                run: id,
                t: of("t", ""),
                last_step: "".into(),
                stopped_at: "".into(),
                ..Install::default()
            });
            all.len() - 1
        });
        let r = &mut all[i];
        for k in ["door", "copy", "edition", "version", "os"] {
            if e.truthy(k) && !r.about.truthy(k) {
                r.about.set(k, e[k].clone());
            }
        }
        match e.text("event") {
            "start" => r.last_step = of("step", ""),
            "done" => r.steps.push((of("step", ""), any("secs"))),
            "fail" => {
                r.fail_exit = any("exit");
                if let Some(s) = e.get("step") {
                    r.last_step = s.clone();
                }
            }
            "end" => {
                (r.ended, r.ok, r.exit, r.secs) = (true, e.truthy("ok"), any("exit"), any("secs"));
                if !r.ok {
                    r.stopped_at = if e.truthy("step") { e["step"].clone() } else { r.last_step.clone() };
                }
            }
            _ => {}
        }
    }
    for r in all.iter_mut().filter(|r| !r.ended) {
        r.stopped_at = if r.last_step == "" { "start".into() } else { r.last_step.clone() };
    }
    all
}
/// One line about an install, for facts.txt.
fn describe(r: &Install) -> String {
    let about = |k: &str| if r.about.truthy(k) { py_str(&r.about[k]) } else { "?".into() };
    let steps: Vec<String> = r
        .steps
        .iter()
        .map(|(n, s)| match s.as_f64() {
            Some(s) => format!("{} {s:.0} s", py_str(n)),
            None => py_str(n),
        })
        .collect();
    let tail = if r.ok {
        r.secs.as_f64().map_or("built".into(), |s| format!("built in {s:.0} s"))
    } else if r.ended {
        let code = if r.exit.is_null() { "?".into() } else { py_str(&r.exit) };
        let own = if r.fail_exit.is_null() {
            String::new()
        } else {
            format!(", the step's command exit {}", py_str(&r.fail_exit))
        };
        format!("stopped at step {} (exit {code}{own})", py_str(&r.stopped_at))
    } else {
        format!("never ended: last step {} (the window was closed, or the PC stopped)", py_str(&r.stopped_at))
    };
    let mut line = format!(
        "{} {} door, copy {}, edition {}, version {} ({}): {tail}",
        py_str(&r.t),
        about("door"),
        about("copy"),
        about("edition"),
        about("version"),
        about("os")
    );
    if !steps.is_empty() {
        line += &format!("; steps done: {}", steps.join(", "));
    }
    line
}
/// The newest n installs, described (newest last).
pub fn summary(entries: &[Dict], n: usize) -> Vec<String> {
    let all = runs(entries);
    all[all.len().saturating_sub(n)..].iter().map(describe).collect()
}
pub fn main(argv: &[String]) -> i32 {
    let spec = Spec::new(
        "vekta install-record",
        "The local install record: one JSON line per step of each install in work/install-record.jsonl, so that a \
         support package says at which step an install stopped, even one the player gave up on.",
    )
    .opt("--work", "the work folder (default: KZ_WORK, else the port's own)")
    .flag("--all", "every install kept, not only the last");
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let work = a.get("--work").map(String::from).unwrap_or_else(|| match getenv("KZ_WORK") {
        w if !w.is_empty() => w,
        _ => join!(root(), "work"),
    });
    let entries = read(&work);
    if entries.is_empty() {
        outln!("no install record in {work}");
        return 0;
    }
    for line in summary(&entries, if a.has("--all") { entries.len() } else { 1 }) {
        outln!("{line}");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::Temp;
    use serde_json::json;

    fn dict(v: Value) -> Dict {
        v.as_object().unwrap().clone()
    }
    /// Only known keys, only short words: no path, user name or PC name reaches the file.
    #[test]
    fn a_clean_line() {
        let c = clean(&dict(json!({
            "step": "compile", "door": "C:\\Users\\jane\\Desktop", "copy": "/home/jane/kz.pkg", "edition": "us eu",
            "version": "0.9.0-rc1", "secs": 12.345, "exit": 3, "ok": 1, "path": "/x", "user": "jane", "event": "start",
            "run": null, "code": 5
        })));
        let want = json!({"event": "start", "step": "compile", "door": "other", "copy": "other", "edition": "other",
            "version": "0.9.0-rc1", "code": "5", "secs": 12.3, "exit": 3, "ok": true});
        assert_eq!(dumps(&Value::Object(c)), dumps(&want));
        for bad in ["a".repeat(41).as_str(), "-x", "", "a b", "José", "a/b", "a\n", "C:"] {
            assert_eq!(word(&bad.into()), "other", "{bad}");
        }
        let round = |x: f64| clean(&dict(json!({ "secs": x })))["secs"].clone();
        assert_eq!((round(0.25), round(0.75), round(12.0)), (json!(0.2), json!(0.8), json!(12.0)));
        assert!(clean(&dict(json!({"secs": true, "exit": "3", "ok": null}))).is_empty());
    }
    #[test]
    fn the_copy_kind() {
        for (line, want) in [
            ("--disc D:\\x", "disc"),
            ("--rpcs3", "installed"),
            ("--copy=/x --rap y", "copy"),
            ("--eboot e", "decrypted"),
            ("--game=/x --rpcs3=y", "installed"),
            ("", "saved"),
        ] {
            assert_eq!(copy_kind(&line.split(' ').map(String::from).collect::<Vec<_>>()), want, "{line}");
        }
    }
    #[test]
    fn the_file() {
        let t = Temp::new("record");
        let work = join!(&t.0, "Jane Vekta A\u{e7}\u{e3}o", "work");
        for i in 0..12 {
            append(&work, &dict(json!({"event": "start", "step": format!("s{i}")})), 10).unwrap();
        }
        let kept = read(&work);
        assert_eq!((kept.len(), kept[9].text("step")), (10, "s11"));
        let text = read_text(&join!(&work, NAME)).unwrap();
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with("{\"t\":\"20") && first.ends_with("Z\",\"event\":\"start\",\"step\":\"s2\"}"),
            "{first}"
        );
        // note(): what it finds, what context() set over it, and no failure where nothing can be written
        *RUN.lock().unwrap() = Run {
            base: Some(dict(json!({"door": "/home/jane/launcher", "copy": "saved", "edition": "unknown"}))),
            set: vec![],
        };
        context(Some("disc"), None);
        note(&t.0, &work, "", &[], "end", dict(json!({"ok": false, "step": "lift", "exit": 1, "secs": 2.0})));
        let last = read(&work).pop().unwrap();
        assert_eq!((last.text("door"), last.text("copy"), last.text("edition")), ("other", "disc", "unknown"));
        assert_eq!((last.text("run"), run_id().len(), last.text("step")), (run_id(), 8, "lift"));
        note(&t.0, &join!(&work, NAME, "work"), "", &[], "start", Dict::new());
        std::fs::write(join!(&t.0, "VERSION"), " 0.9.1\n").unwrap();
        assert_eq!((version(&t.0), version(&work)), ("0.9.1".into(), "unknown".into()));
        assert_eq!((edition_word(""), edition_word(&t.0)), ("unknown".into(), "unknown".into()));
    }
    #[test]
    fn in_words() {
        let text = "{\"t\":\"T1\",\"run\":\"a\",\"event\":\"start\",\"step\":\"check\",\"door\":\"zip\",\"os\":\"linux\"}\n\
                    not json\n[1]\n\
                    {\"run\":\"a\",\"event\":\"done\",\"step\":\"check\",\"secs\":2.5}\n\
                    {\"run\":\"a\",\"event\":\"fail\",\"step\":\"lift\",\"exit\":3}\n\
                    {\"run\":\"a\",\"event\":\"end\",\"ok\":false,\"exit\":1}\n\
                    {\"t\":\"T2\",\"run\":\"b\",\"event\":\"start\",\"step\":\"lift\"}\n\
                    {\"t\":\"T3\",\"run\":\"c\",\"event\":\"end\",\"ok\":true,\"secs\":61.7}\n";
        let e = parse(text);
        assert_eq!(e.len(), 6);
        assert_eq!(
            summary(&e, 9),
            [
                "T1 zip door, copy ?, edition ?, version ? (linux): stopped at step lift (exit 1, the step's command \
                 exit 3); steps done: check 2 s",
                "T2 ? door, copy ?, edition ?, version ? (?): never ended: last step lift (the window was closed, or \
                 the PC stopped)",
                "T3 ? door, copy ?, edition ?, version ? (?): built in 62 s",
            ]
        );
        assert_eq!(summary(&e, 1).len(), 1);
        assert!(summary(&[], 1).is_empty());
    }
}
