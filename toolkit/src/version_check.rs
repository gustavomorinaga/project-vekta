//! tools/release/version_check.py: the new-version check, off unless the player turns it on: at most once a day, before
//! the game starts, one anonymous request to GitHub's public API for this project's latest release; when it is newer
//! than this folder's VERSION, the launcher says so, with the release page's link. Nothing is downloaded or installed,
//! and nothing about the player or the PC is sent (no cookie, no identifier; the request's User-Agent is
//! "project-vekta-version-check").
//!
//!     vekta version-check [--root DIR] [--force]       print what it would say, and why
//!     vekta version-check --enable | --disable [--root DIR]
//!
//! On: vekta-install.ini [update] check=1 (the setup program's task, or --enable), or KZ_VERSION_CHECK=1 in the
//! environment (the zip, the Linux folder, a Git clone; default 0 = off). KZ_VERSION_CHECK=0 turns it off whatever the
//! ini says. Started by RecompLauncher (RECOMPLAUNCHER=1) nothing is asked: it installs the updates itself. The day of
//! the last request and its answer are kept in work/version-check.json. A failed request (no network, a proxy, GitHub's
//! rate limit) is silent and tried again the next day. README.md's "What goes online" lists it.
//!
//! After Project Helghast's tools/release/version_check.py (undecuple, MIT): opt-in, one anonymous request a day.
use crate::args::Spec;
use crate::proc::Env;
use crate::py::*;
use crate::{errln, join, outln};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

/// The release list, not .../releases/latest: that one skips pre-releases, every version up to 0.8.2 is one, and it
/// answered 404 then (checked 2026-12-07). 30 per page, as RecompLauncher asks: the deps-* mirror releases
/// (deps-mirror.yml, also pre-releases, no version tag) share the list, and a run of them must not push the newest
/// version off the page.
const URL: &str = "https://api.github.com/repos/gustavomorinaga/project-vekta/releases?per_page=30";
const AGENT: &str = "project-vekta-version-check";
const INSTALL_INI: &str = "vekta-install.ini";
const STATE: &str = "version-check.json";
const TIMEOUT: Duration = Duration::from_secs(4);

/// "v0.5.0" / "0.5.0" -> (0, 5, 0); None when it is not three numbers.
fn version_key(v: &str) -> Option<(u64, u64, u64)> {
    let v = strip(v);
    let mut p = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut n = || p.next().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
    let key = (n()?, n()?, n()?);
    p.next().is_none().then_some(key)
}

/// An .ini file as configparser reads and writes it (no interpolation): the sections in their order, the keys in small
/// letters, comments dropped when it is written.
#[derive(Debug, Default, PartialEq)]
pub struct Ini(Vec<(String, Vec<(String, String)>)>);
impl Ini {
    /// The file and whether it could be read: after an error (not UTF-8, a line that is none of an .ini's, a section or
    /// a key given twice) what came before it is kept, as configparser does. No file is an empty one.
    pub fn read(path: &str) -> (Ini, bool) {
        let mut ini = Ini::default();
        let Ok(b) = std::fs::read(path) else { return (ini, true) };
        let Ok(text) = std::str::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)) else { return (ini, false) };
        let ok = ini.parse(&newlines(text));
        (ini, ok)
    }
    fn parse(&mut self, text: &str) -> bool {
        let mut ok = true;
        let mut key = false; // a key was read in this section: a line further to the right goes on with its value
        let mut indent = 0;
        for line in text.split('\n') {
            let v = strip(line);
            let comment = v.starts_with(['#', ';']);
            let section = self.0.last_mut();
            if v.is_empty() || comment {
                // an empty line inside a value is part of it; at its end it is dropped below
                if let Some((_, o)) = section.filter(|_| key && !comment)
                    && let Some((_, value)) = o.last_mut()
                {
                    value.push('\n');
                }
                continue;
            }
            let at = line.chars().take_while(|c| is_space(*c)).count();
            if let Some((_, o)) = section
                && key
                && at > indent
            {
                if let Some((_, value)) = o.last_mut() {
                    value.push('\n');
                    value.push_str(v);
                }
                continue;
            }
            indent = at;
            if let Some(end) = v.strip_prefix('[').and_then(|r| r.rfind(']')).filter(|n| *n > 0) {
                let name = &v[1..=end];
                if self.0.iter().any(|s| s.0 == name) {
                    if name != "DEFAULT" {
                        ok = false;
                        break;
                    }
                } else {
                    self.0.push((name.to_string(), vec![]));
                }
                key = false;
                continue;
            }
            let Some((_, options)) = self.0.last_mut() else {
                ok = false; // a line before the first section
                break;
            };
            let Some((name, value)) = v.split_once(['=', ':']) else {
                ok = false; // the rest is still read
                continue;
            };
            let name = strip(name).to_lowercase();
            ok &= !name.is_empty();
            if options.iter().any(|o| o.0 == name) {
                ok = false;
                break;
            }
            options.push((name, strip(value).to_string()));
            key = true;
        }
        for (_, value) in self.0.iter_mut().flat_map(|s| &mut s.1) {
            value.truncate(value.trim_end_matches(is_space).len());
        }
        ok
    }
    /// get(section, key, fallback=None); the key in small letters.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let of = |name: &str| self.0.iter().find(|s| s.0 == name)?.1.iter().find(|o| o.0 == key).map(|o| o.1.as_str());
        if !self.0.iter().any(|s| s.0 == section) {
            return None;
        }
        of(section).or_else(|| of("DEFAULT"))
    }
    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let i = self.0.iter().position(|s| s.0 == section).unwrap_or_else(|| {
            self.0.push((section.to_string(), vec![]));
            self.0.len() - 1
        });
        match self.0[i].1.iter_mut().find(|o| o.0 == key) {
            Some(o) => o.1 = value.to_string(),
            None => self.0[i].1.push((key.to_string(), value.to_string())),
        }
    }
    pub fn write(&self, path: &str) -> Res<()> {
        let mut out = String::new();
        // DEFAULT first, and only when it holds something
        let (first, rest): (Vec<_>, Vec<_>) = self.0.iter().partition(|s| s.0 == "DEFAULT");
        for (name, options) in first.into_iter().filter(|s| !s.1.is_empty()).chain(rest) {
            out += &format!("[{name}]\n");
            for (k, v) in options {
                out += &format!("{k} = {}\n", v.replace('\n', "\n\t"));
            }
            out.push('\n');
        }
        let out = if WINDOWS { out.replace('\n', "\r\n") } else { out };
        // Aside first: cut short by a full disk, the file would no longer say where the saves are (launch::portable).
        // In place only where no new file can be made beside it.
        write_replace(path, &out)
            .or_else(|e| {
                let _ = std::fs::remove_file(format!("{path}.tmp"));
                if e.kind() == std::io::ErrorKind::PermissionDenied { std::fs::write(path, &out) } else { Err(e) }
            })
            .at(path)
    }
}

fn enabled(root: &str, env: &Env) -> bool {
    if env.text("RECOMPLAUNCHER") == "1" {
        return false; // RecompLauncher brings every release itself, and its guide asks for no check of the game's own
    }
    match env.text("KZ_VERSION_CHECK") {
        "0" => false,
        "1" => true,
        _ => {
            let (ini, ok) = Ini::read(&join!(root, INSTALL_INI));
            ok && ini.get("update", "check").is_some_and(|v| v == "1")
        }
    }
}
fn set_enabled(root: &str, on: bool) -> Res<()> {
    let path = join!(root, INSTALL_INI);
    let (mut ini, _) = Ini::read(&path);
    ini.set("update", "check", if on { "1" } else { "0" });
    ini.write(&path)
}

/// (tag, link) of the highest published release (pre-releases count, drafts do not), or None on any failure.
fn fetch_latest() -> Option<(String, Value)> {
    let headers = [("User-Agent", AGENT), ("Accept", "application/vnd.github+json")];
    let r = crate::https_open::urlopen(URL, &headers, TIMEOUT).ok()?;
    let mut b = vec![];
    r.body.take(1 << 20).read_to_end(&mut b).ok()?;
    latest_of(&b)
}
fn latest_of(answer: &[u8]) -> Option<(String, Value)> {
    let list: Vec<Dict> = serde_json::from_slice(answer).ok()?;
    let mut best: Option<((u64, u64, u64), &Dict)> = None;
    for r in list.iter().filter(|r| !r.truthy("draft")) {
        if let Some(k) = version_key(r.text("tag_name"))
            && best.is_none_or(|b| k > b.0)
        {
            best = Some((k, r));
        }
    }
    let r = best?.1;
    Some((r.text("tag_name").to_string(), r.get("html_url").cloned().unwrap_or_else(|| "".into())))
}

/// The message for the player, or "" (off, checked today already with nothing new, the request failed, up to date).
/// work: "" for the port's own. force: ask even when off or done today (the command line's --force).
pub fn check(root: &str, work: &str, force: bool) -> String {
    check_with(root, work, force, &Env::os(), &now().date(), &fetch_latest)
}
type Fetch<'a> = &'a dyn Fn() -> Option<(String, Value)>;
fn check_with(root: &str, work: &str, force: bool, env: &Env, today: &str, fetch: Fetch) -> String {
    if !force && !enabled(root, env) {
        return String::new();
    }
    let work = if work.is_empty() { join!(root, "work") } else { work.to_string() };
    let path = join!(&work, STATE);
    let mut state: Dict = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if force || state.text("day") != today {
        // a failed request is tried again tomorrow (the day is not recorded)
        let Some((tag, url)) = fetch() else { return String::new() };
        state = Dict::new();
        state.set("day", today);
        state.set("tag", tag);
        state.set("url", url);
        if makedirs(&work).is_ok() {
            let _ = std::fs::write(&path, dumps(&Value::Object(state.clone())));
        }
    }
    let Ok(mine) = read_text(&join!(root, "VERSION")) else { return String::new() };
    let mine = strip(&mine);
    match (version_key(state.text("tag")), version_key(mine)) {
        (Some(new), Some(have)) if new > have => format!(
            "Project Vekta {} is out (this is {mine}): {}",
            state.text("tag").trim_start_matches('v'),
            state.get("url").map_or(String::new(), py_str)
        ),
        _ => String::new(),
    }
}
pub fn main(argv: &[String]) -> i32 {
    let spec = Spec::new(
        "vekta version-check",
        "The new-version check, off unless the player turns it on: at most once a day, before the game starts, one \
         anonymous request to GitHub's public API for this project's latest release; when it is newer than this \
         folder's VERSION, the launcher says so, with the release page's link.",
    )
    .opt("--root", "the port's folder")
    .flag("--force", "ask now, even when off or done today")
    .flag("--enable", "turn the daily check on (vekta-install.ini)")
    .flag("--disable", "turn it off")
    .exclusive(2, false);
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let root = a.get("--root").map_or_else(root, abspath);
    if a.has("--enable") || a.has("--disable") {
        let on = a.has("--enable");
        if let Err(e) = set_enabled(&root, on) {
            errln!("version check: {e}");
            return 1;
        }
        outln!("version check: {} ({})", if on { "on" } else { "off" }, join!(&root, INSTALL_INI));
        return 0;
    }
    if !a.has("--force") && !enabled(&root, &Env::os()) {
        outln!("version check: off (KZ_VERSION_CHECK=1 or --enable turns it on)");
        return 0;
    }
    let said = check(&root, "", a.has("--force"));
    outln!("{}", if said.is_empty() { "version check: nothing new" } else { &said });
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::Temp;
    use std::cell::Cell;

    fn env(vars: &[(&str, &str)]) -> Env {
        let mut e = Env::default();
        vars.iter().for_each(|(k, v)| e.set(k, *v));
        e
    }
    #[test]
    fn versions() {
        assert!(version_key("v0.10.0") > version_key("0.9.9"));
        assert_eq!(version_key(" v1.2.3\n"), Some((1, 2, 3)));
        for bad in ["v1.2", "", "1.2.3.4", "1.2.x", "vv1.2.3", "1..3", "+1.2.3", "99999999999999999999.0.0"] {
            assert_eq!(version_key(bad), None, "{bad}");
        }
    }
    /// The setup's file is whole or as it was: launch::portable reads from it where the saves are.
    #[test]
    fn the_ini_is_never_half() {
        let t = Temp::new("ini");
        let p = join!(&t.0, INSTALL_INI);
        std::fs::write(&p, "[install]\nportable = 0\n").unwrap();
        let set = |v: &str| {
            let (mut ini, _) = Ini::read(&p);
            ini.set("update", "check", v);
            ini.write(&p)
        };
        // no room for the new text: a folder of that name stands for the full disk
        std::fs::create_dir(format!("{p}.tmp")).unwrap();
        let _ = set("1");
        assert_eq!(Ini::read(&p).0.get("install", "portable"), Some("0"));
        std::fs::remove_dir(format!("{p}.tmp")).unwrap();
        set("0").unwrap();
        let (ini, _) = Ini::read(&p);
        assert_eq!((ini.get("install", "portable"), ini.get("update", "check")), (Some("0"), Some("0")));
        assert_eq!(listdir(&t.0).unwrap(), [INSTALL_INI]);
    }
    #[test]
    fn once_a_day() {
        let t = Temp::new("version");
        let (root, work) = (&t.0, join!(&t.0, "work"));
        std::fs::write(join!(root, "VERSION"), "0.5.0\n").unwrap();
        let calls = Cell::new(0);
        let go = |vars: &[(&str, &str)], day: &str, tag: Option<&str>| {
            let fetch = || {
                calls.set(calls.get() + 1);
                tag.map(|t| (t.to_string(), "https://example.invalid/x".into()))
            };
            (check_with(root, &work, false, &env(vars), day, &fetch), calls.get())
        };
        let on = [("KZ_VERSION_CHECK", "1")];
        let news = "Project Vekta 0.6.0 is out (this is 0.5.0): https://example.invalid/x".to_string();
        assert_eq!(go(&[], "2026-11-15", Some("v0.6.0")), (String::new(), 0), "off by default");
        assert_eq!(go(&on, "2026-11-15", Some("v0.6.0")), (news.clone(), 1));
        assert_eq!(go(&on, "2026-11-15", None), (news, 1), "the same day: the answer kept");
        assert_eq!(go(&on, "2026-11-16", Some("v0.5.0")), (String::new(), 2));
        assert_eq!(go(&on, "2026-11-17", None), (String::new(), 3), "a failed request is silent");
        assert_eq!(go(&on, "2026-11-17", None), (String::new(), 4), "and tried again");
        let launcher = [("KZ_VERSION_CHECK", "1"), ("RECOMPLAUNCHER", "1")];
        assert_eq!(go(&launcher, "2026-11-18", Some("v0.6.0")), (String::new(), 4));
        std::fs::write(join!(&work, STATE), "[1]").unwrap();
        assert_eq!(go(&on, "2026-11-19", Some("v0.5.0")).1, 5, "a state file that is no state is asked for again");
    }
    #[test]
    fn on_and_off() {
        let t = Temp::new("version-ini");
        let path = join!(&t.0, INSTALL_INI);
        set_enabled(&t.0, true).unwrap();
        assert!(enabled(&t.0, &env(&[])) && !enabled(&t.0, &env(&[("KZ_VERSION_CHECK", "0")])));
        std::fs::write(&path, "\u{feff}; made by the setup\r\n[install]\r\nPortable=0\r\n").unwrap();
        set_enabled(&t.0, false).unwrap();
        assert_eq!(read_text(&path).unwrap(), "[install]\nportable = 0\n\n[update]\ncheck = 0\n\n");
        assert!(!enabled(&t.0, &env(&[])));
        std::fs::write(&path, "[update]\ncheck=1\ncheck=1\n").unwrap();
        assert!(!enabled(&t.0, &env(&[])), "an .ini with an error turns nothing on");
    }
    #[test]
    fn the_answer() {
        let list = br#"[{"tag_name": "deps-ffmpeg-n8", "html_url": "f"}, {"tag_name": null},
            {"tag_name": "v0.5.1", "html_url": "https://github.com/a", "prerelease": true},
            {"tag_name": "v0.7.0", "html_url": "https://github.com/d", "draft": true},
            {"tag_name": "v0.6.0", "html_url": "https://github.com/x", "prerelease": true}]"#;
        assert_eq!(latest_of(list), Some(("v0.6.0".into(), "https://github.com/x".into())));
        for bad in [&b"not json"[..], b"[]", b"{\"message\": \"rate limit\"}", b"[1]", b""] {
            assert_eq!(latest_of(bad), None);
        }
        assert!(URL.contains("/repos/gustavomorinaga/project-vekta/releases?per_page=30"));
    }
}
