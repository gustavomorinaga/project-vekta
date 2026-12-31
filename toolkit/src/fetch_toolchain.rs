//! tools/release/fetch_toolchain.py: fetches the pinned toolchains and libraries (tools/release/toolchain.json) into
//! work/toolchain-cache: downloads each, checks its SHA-256 and unpacks it (zip, .tar.gz, .tar.xz).
//!
//! A tree already unpacked from the pinned hash is kept (fetched.json says which). A download whose hash is not the
//! pin is deleted and refused. Archive members with absolute paths, "..", or (in a zip) symlink modes are refused, and
//! a tar's links must stay inside the tree. Prints `<name> <folder>` for each entry. Exit 0 = ok, 1 = a check failed,
//! 2 = usage.
//!
//! After Project Pyrrhus's and Project Helghast's tools/release/fetch_toolchain.py (undecuple, MIT): the manifest's
//! TO-FILL / TO-CONFIRM rules, the refusal of a download whose hash is not the pin, and the zip member checks are
//! theirs.
use crate::args::Spec;
use crate::py::*;
use crate::{errln, https_open, join, outln, proc};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

const TO_FILL: &str = "TO-FILL";
const TO_CONFIRM: &str = "TO-CONFIRM";
const HOSTS: [&str; 5] = ["linux", "windows", "any", "native", "build"];
const ARCHIVES: [&str; 3] = ["zip", "tar.gz", "tar.xz"];
const REQUIRED: [&str; 9] = ["name", "host", "version", "pin", "release_page", "url", "sha256", "archive", "license"];
const SET_REQUIRED: [&str; 7] = ["name", "version", "pin", "release_page", "url", "license", "files"];
const SET_OS: [&str; 3] = ["any", "linux", "windows"];
const MAX_DOWNLOAD: u64 = 1 << 30;
/// Where the downloads this repository re-serves (an entry with upstream_url) or builds (an entry with build) live:
/// its own GitHub releases.
const OWN_RELEASES: &str = "https://github.com/gustavomorinaga/project-vekta/releases/download/";
const THIS_OS: &str = if WINDOWS { "windows" } else { "linux" };

fn value_error(t: impl Into<String>) -> Error {
    Error::new("ValueError", t)
}
/// load(manifest)
pub fn load(path: &str) -> Res<Value> {
    let b = fs::read(path).at_open(path)?;
    serde_json::from_slice(&b).map_err(|e| value_error(e.to_string()))
}
/// The default manifest: ROOT/tools/release/toolchain.json.
pub fn manifest() -> String {
    join!(root(), "tools", "release", "toolchain.json")
}
fn t<'a>(e: &'a Value, k: &str) -> &'a str {
    e.get(k).and_then(Value::as_str).unwrap_or("")
}
fn list<'a>(m: &'a Value, k: &str) -> &'a [Value] {
    m.get(k).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
/// "...{version}..." with the entry's own text fields filled in.
fn fill(text: &str, e: &Value) -> String {
    let mut s = text.to_string();
    for (k, v) in e.as_object().into_iter().flatten() {
        if let Some(v) = v.as_str() {
            s = s.replace(&format!("{{{k}}}"), v);
        }
    }
    s
}
/// The entry's address, with '{version}' (and any other of its text fields) filled in.
fn url_of(e: &Value) -> String {
    let u = t(e, "url");
    if u.contains(TO_CONFIRM) { u.into() } else { fill(u, e) }
}
fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}
fn good_name(s: &str) -> bool {
    let low = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    s.starts_with(low) && s.chars().all(|c| low(c) || c == '.' || c == '-')
}
fn last_part(u: &str) -> &str {
    u.rsplit('/').next().unwrap_or(u)
}
fn or_unknown(name: &str) -> &str {
    if name.is_empty() { "?" } else { name }
}
/// Problems with the manifest: none when it is sound.
fn validate(m: &Value, strict: bool, root: &str) -> Vec<String> {
    let mut out = vec![];
    let mut seen: Vec<&str> = vec![];
    if m.get("format").and_then(Value::as_i64) != Some(1) {
        out.push("format must be 1".to_string());
    }
    let missing =
        |e: &Value, need: &[&str]| need.iter().filter(|k| e.get(**k).is_none()).copied().collect::<Vec<_>>().join(", ");
    for e in list(m, "components") {
        let name = or_unknown(t(e, "name"));
        let mut say = |s: String| out.push(format!("{name}: {s}"));
        let miss = missing(e, &REQUIRED);
        if !miss.is_empty() {
            say(format!("missing {miss}"));
            continue;
        }
        if !good_name(name) || seen.contains(&name) {
            say("bad or repeated name".into());
        }
        seen.push(name);
        if !HOSTS.contains(&t(e, "host")) {
            say(format!("host must be one of {}", HOSTS.join(", ")));
        }
        if !ARCHIVES.contains(&t(e, "archive")) {
            say(format!("archive must be one of {}", ARCHIVES.join(", ")));
        }
        let (sha, raw, url) = (t(e, "sha256"), t(e, "url"), url_of(e));
        if sha != TO_FILL && !hex64(sha) {
            say(format!("sha256 is neither 64 hex digits nor {TO_FILL}"));
        }
        if !raw.contains(TO_CONFIRM) && !raw.starts_with("https://") {
            say("url must be https".into());
        }
        // a download this repository serves from its own release (tools/release/mirror_deps.py)
        if e.get("upstream_url").is_some() {
            let up = t(e, "upstream_url");
            if !up.starts_with("https://") || !url.starts_with(OWN_RELEASES) {
                say(format!("an upstream_url needs an https upstream and a url under {OWN_RELEASES}"));
            } else if last_part(&fill(up, e)) != last_part(&url) {
                say("url and upstream_url name different files".into());
            }
        }
        // a download this repository builds and serves (tools/release/build_ffmpeg.py), never an upstream file
        if e.get("build").is_some()
            && (!url.starts_with(OWN_RELEASES)
                || !isfile(&join2(root, t(e, "build")))
                || e.get("upstream_url").is_some())
        {
            say(format!(
                "a build entry needs a url under {OWN_RELEASES}, a script in the repository and no upstream_url"
            ));
        }
        if strict && sha == TO_FILL {
            say(format!("sha256 is {TO_FILL}"));
        }
        if strict && [t(e, "pin"), t(e, "version"), raw].contains(&TO_CONFIRM) {
            say(format!("pin is {TO_CONFIRM}"));
        }
    }
    for s in list(m, "file_sets") {
        let name = or_unknown(t(s, "name"));
        let mut say = |x: String| out.push(format!("{name}: {x}"));
        let miss = missing(s, &SET_REQUIRED);
        if !miss.is_empty() {
            say(format!("missing {miss}"));
            continue;
        }
        if !good_name(name) || seen.contains(&name) {
            say("bad or repeated name".into());
        }
        seen.push(name);
        if !t(s, "url").starts_with("https://") || !t(s, "url").contains("{path}") {
            say("url must be https with {path}".into());
        }
        if s.get("consent").is_some() && !t(s, "license_url").starts_with("https://") {
            say("a set that needs consent needs an https license_url".into());
        }
        let mut paths: Vec<&str> = vec![];
        for f in list(s, "files") {
            let fp = t(f, "path");
            if safe_rel(fp).as_deref() != Some(fp) || paths.contains(&fp) {
                say(format!("bad or repeated path {}", repr(fp)));
            }
            paths.push(fp);
            if !SET_OS.contains(&t(f, "os")) {
                say(format!("{fp}: os must be one of {}", SET_OS.join(", ")));
            }
            if !hex64(t(f, "sha256")) || f.get("size").and_then(Value::as_i64).unwrap_or(0) <= 0 {
                say(format!("{fp}: needs a sha256 (64 hex digits) and a size"));
            }
        }
    }
    out
}
fn entries_for<'a>(m: &'a Value, host: &str, only: Option<&BTreeSet<&str>>) -> Vec<&'a Value> {
    let hosts: &[&str] = match host {
        "linux" => &["linux", "any"],
        "windows" => &["windows", "any"],
        "native" => &["native"],
        _ => &HOSTS,
    };
    let of = |e: &&Value| match only {
        Some(o) => o.contains(t(e, "name")),
        None => hosts.contains(&t(e, "host")),
    };
    list(m, "components").iter().filter(of).collect()
}

/// dst as the file src without a second copy on disk: a hard link where the file system makes one, else (another
/// drive, exFAT) a copy, made when dst is missing or older than src. For what the build stages out of the cache and
/// only reads afterwards (FFmpeg's libraries are 120 MB, kept three times before). dst is replaced, never written in
/// place, since it may be a link to another file. With a link, any other file at dst gives way, a newer one too: what
/// is staged is the pinned file, also after a pin went back to an older build (where only a copy can be made, a newer
/// file at dst stays, as it always did). Returns "kept", "link" or "copy".
pub fn place(src: &str, dst: &str) -> Res<&'static str> {
    if samefile(src, dst) {
        return Ok("kept");
    }
    let current = exists(dst) && getmtime(dst).at(dst)? >= getmtime(src).at(src)?; // a copy that is not older
    let tmp = format!("{dst}.new");
    if lexists(&tmp) {
        fs::remove_file(&tmp).at(&tmp)?;
    }
    let mut how = "link";
    if fs::hard_link(src, &tmp).is_err() {
        if current {
            return Ok("kept");
        }
        copy2(src, &tmp).at(src)?;
        how = "copy";
    }
    if let Err(e) = replace(&tmp, dst) {
        fs::remove_file(&tmp).at(&tmp)?;
        // a current copy that is in use (the game is running) stays as it is
        return if current { Ok("kept") } else { Err(e).at(dst) };
    }
    Ok(how)
}

/// download(url, dest): written aside and renamed; its SHA-256.
pub fn download(url: &str, dest: &str) -> Res<String> {
    use sha2::{Digest, Sha256};
    let mut r = https_open::urlopen(url, &[("User-Agent", "project-vekta-fetch")], Duration::from_secs(60))?;
    let tmp = format!("{dest}.part");
    let mut f = File::create(&tmp).at_open(&tmp)?;
    let (mut n, mut h) = (0u64, Sha256::new());
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let k = match r.body.read(&mut buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // Python took what had come for the whole file, and then said that its hash is not the pin
            Err(e) => return Err(value_error(format!("{url}: the download stopped after {n} bytes ({e})"))),
            Ok(k) => k,
        };
        if k == 0 {
            break;
        }
        n += k as u64;
        if n > MAX_DOWNLOAD {
            return Err(value_error(format!("{url}: larger than {} MiB", MAX_DOWNLOAD >> 20)));
        }
        h.update(&buf[..k]);
        f.write_all(&buf[..k]).at_open(&tmp)?;
    }
    drop(f);
    replace(&tmp, dest).at(dest)?;
    Ok(hex(&h.finalize()))
}

/// The member's path inside the tree, or None when it would leave it.
fn safe_rel(name: &str) -> Option<String> {
    let p = name.replace('\\', "/");
    let parts: Vec<&str> = p.split('/').filter(|x| !x.is_empty() && *x != ".").collect();
    // a drive further on is first once strip took the top folder away
    let drive = |x: &&str| matches!(x.as_bytes(), [c, b':', ..] if c.is_ascii_alphabetic());
    (!p.starts_with('/') && !parts.contains(&"..") && !parts.iter().any(drive)).then(|| parts.join("/"))
}
fn strip(rel: &str, top: bool) -> &str {
    if top { rel.split_once('/').map_or("", |p| p.1) } else { rel }
}
fn under(out: &str, rel: &str) -> String {
    rel.split('/').fold(out.to_string(), |a, b| join2(&a, b))
}

/// Unpacks an archive on a thread of its own, so that the disk does not wait for the decompressor: a reader of what
/// that thread makes.
struct Ahead {
    rx: Receiver<io::Result<Vec<u8>>>,
    cur: Vec<u8>,
    at: usize,
}
impl Ahead {
    fn new(mut r: impl Read + Send + 'static) -> Ahead {
        let (tx, rx) = sync_channel(16);
        std::thread::spawn(move || {
            loop {
                let mut b = Vec::with_capacity(1 << 20);
                let end = r.by_ref().take(1 << 20).read_to_end(&mut b);
                let more = b.len() == 1 << 20;
                // a send fails when the other side stopped reading (a refused member): nothing left to do
                if tx.send(Ok(b)).is_err() || end.map_err(|e| tx.send(Err(e))).is_err() || !more {
                    return;
                }
            }
        });
        Ahead { rx, cur: vec![], at: 0 }
    }
}
impl Read for Ahead {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at == self.cur.len() {
            match self.rx.recv() {
                Ok(b) => (self.cur, self.at) = (b?, 0),
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.cur.len() - self.at);
        out[..n].copy_from_slice(&self.cur[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// The folders made so far, so that each is asked for once (the toolchains hold thousands of files).
#[derive(Default)]
struct Folders(std::collections::HashSet<String>);
impl Folders {
    fn make(&mut self, d: &str) -> Res<()> {
        if !self.0.contains(d) {
            fs::create_dir_all(d).at(d)?;
            self.0.insert(d.to_string());
        }
        Ok(())
    }
}
fn write_member(r: &mut dyn Read, dest: &str, mode: Option<u32>) -> Res<()> {
    #[cfg(not(unix))]
    let _ = mode;
    let mut f = File::create(dest).at_open(dest)?;
    io::copy(r, &mut f)?;
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(fs::Permissions::from_mode(m & 0o777 | 0o600)).at(dest)?;
    }
    Ok(())
}
/// Unpack into out (which must not exist yet); refuses unsafe members.
fn unpack(path: &str, kind: &str, out: &str, strip_top: bool) -> Res<()> {
    fs::create_dir_all(dirname(out)).at(out)?;
    fs::create_dir(out).at(out)?;
    let (file, file_name) = (File::open(path).at_open(path)?, basename(path));
    let bad = |e: String| value_error(format!("{file_name}: {e}"));
    let unsafe_member = |n: &str| {
        // zipfile has a name's \ as / on Windows
        let n = if WINDOWS && kind == "zip" { n.replace('\\', "/") } else { n.into() };
        bad(format!("unsafe member {}", repr(&n)))
    };
    let mut folders = Folders::default();
    if kind == "zip" {
        let mut z = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| bad(e.to_string()))?;
        for i in 0..z.len() {
            let mut m = z.by_index(i).map_err(|e| bad(e.to_string()))?;
            let name = m.name().map_err(|e| bad(e.to_string()))?.into_owned();
            let mode = m.external_attributes() >> 16;
            let rel = safe_rel(&name).filter(|_| mode & 0o170000 != 0o120000).ok_or_else(|| unsafe_member(&name))?;
            let rel = strip(&rel, strip_top);
            if rel.is_empty() {
                continue;
            }
            let dest = under(out, rel);
            if name.ends_with('/') {
                folders.make(&dest)?;
                continue;
            }
            folders.make(&dirname(&dest))?;
            write_member(&mut m, &dest, Some(mode & 0o777).filter(|m| *m != 0))
                .map_err(|e| if e.name == "OSError" { bad(e.text) } else { e })?;
        }
        return Ok(());
    }
    let file = BufReader::with_capacity(1 << 20, file);
    let mut tar = tar::Archive::new(match kind {
        "tar.gz" => Ahead::new(flate2::bufread::MultiGzDecoder::new(file)),
        _ => Ahead::new(lzma_rust2::XzReader::new(file, true)),
    });
    let mut links = vec![];
    for m in tar.entries().map_err(|e| bad(e.to_string()))? {
        let mut m = m.map_err(|e| bad(e.to_string()))?;
        let name = String::from_utf8_lossy(&m.path_bytes()).into_owned();
        let rel = safe_rel(&name).ok_or_else(|| unsafe_member(name.trim_end_matches('/')))?;
        let rel = strip(&rel, strip_top);
        if rel.is_empty() {
            continue;
        }
        let dest = under(out, rel);
        let is = m.header().entry_type();
        if is.is_dir() || (is.is_file() && name.ends_with('/')) {
            folders.make(&dest)?;
        } else if is.is_file() || is.is_contiguous() || is.is_gnu_sparse() {
            folders.make(&dirname(&dest))?;
            let mode = m.header().mode().map_err(|e| bad(e.to_string()))?;
            write_member(&mut m, &dest, Some(mode))?;
        } else if is.is_symlink() || is.is_hard_link() {
            let to = String::from_utf8_lossy(&m.link_name_bytes().unwrap_or_default()).into_owned();
            let sym = is.is_symlink();
            let to = if sym { to } else { strip(&safe_rel(&to).unwrap_or_default(), strip_top).to_string() };
            let base = if sym { posix::split(rel).0 } else { String::new() };
            let inside = safe_rel(&normpath(&join2(&base, &to)).replace(SEP, "/"));
            match inside.filter(|_| !isabs(&to)) {
                Some(inside) => links.push((dest, to, sym, inside)),
                None => return Err(bad(format!("link {} leaves the tree", repr(&name)))),
            }
        }
    }
    // after the files, so a hard link's target exists
    for (dest, to, sym, inside) in links {
        // The check above reads the names only: a link placed under another link of the archive would be elsewhere than
        // its name says, outside the tree too (a/up -> .., then a/up/x -> ../y).
        let mut at = dirname(&dest);
        while at.len() > out.len() {
            if islink(&at) {
                return Err(bad(format!("link {} is placed under a link", repr(&dest[out.len() + 1..]))));
            }
            at = dirname(&at);
        }
        folders.make(&dirname(&dest))?;
        if sym {
            symlink(&to, &dest).at(&dest)?;
        } else {
            if islink(&dest) {
                fs::remove_file(&dest).at(&dest)?; // never through it, to the file it names
            }
            let src = under(out, &inside);
            copy2(&src, &dest).at(&src)?;
        }
    }
    Ok(())
}
/// os.symlink(to, link)
pub fn symlink(to: &str, link: &str) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, link);
    #[cfg(windows)]
    if isdir(&join2(&dirname(link), to)) {
        std::os::windows::fs::symlink_dir(to, link)
    } else {
        std::os::windows::fs::symlink_file(to, link)
    }
}

/// Write the hash for one entry into the manifest, keeping the rest of the file as it is.
fn fill_hash(manifest: &str, name: &str, digest: &str) -> Res<()> {
    let text = read_text(manifest).at_open(manifest)?;
    let (start, want) = (format!("\"name\": \"{name}\","), format!("\"sha256\": \"{TO_FILL}\""));
    let at = text.match_indices(&start).find_map(|(i, _)| {
        let from = i + start.len();
        let end = text[from..].find("\"name\":").map_or(text.len(), |e| from + e);
        text[from..end].find(&want).map(|k| from + k)
    });
    let Some(at) = at else {
        return Err(value_error(format!("{name}: no {TO_FILL} sha256 to fill in {manifest}")));
    };
    let new = format!("{}\"sha256\": \"{digest}\"{}", &text[..at], &text[at + want.len()..]);
    fs::write(manifest, new).at_open(manifest)
}
fn read_fetched(cache: &str) -> Dict {
    match load(&join2(cache, "fetched.json")) {
        Ok(Value::Object(d)) => d,
        _ => Dict::new(),
    }
}
fn write_fetched(cache: &str, data: &Dict) -> Res<()> {
    fs::create_dir_all(cache).at(cache)?;
    let (p, tmp) = (join2(cache, "fetched.json"), join2(cache, "fetched.json.tmp"));
    write_text(&tmp, &dumps_indent(&sorted(&Value::Object(data.clone())), 1)).at_open(&tmp)?;
    replace(&tmp, &p).at(&p)
}

struct How<'a> {
    cache: &'a str,
    offline: bool,
    fill: bool,
    manifest: &'a str,
    root: &'a str,
    get: &'a dyn Fn(&str, &str) -> Res<String>,
}
/// Fetch, check and unpack one entry; returns its folder.
fn fetch_one(e: &Value, h: &How) -> Res<String> {
    let (name, want, url) = (t(e, "name"), t(e, "sha256"), url_of(e));
    let page = t(e, "release_page");
    if url == TO_CONFIRM || t(e, "version") == TO_CONFIRM {
        return Err(value_error(format!("{name}: its version or url is still {TO_CONFIRM} (see {page})")));
    }
    if want == TO_FILL && !h.fill {
        return Err(value_error(format!("{name}: sha256 is {TO_FILL}; fetch it once with --fill and check the hash")));
    }
    let tree = join2(h.cache, name);
    let mut done = read_fetched(h.cache);
    if want != TO_FILL && done.text(name) == want && isdir(&tree) {
        return Ok(tree);
    }
    let folder = join2(h.cache, "downloads");
    fs::create_dir_all(&folder).at(&folder)?;
    let dl = join2(&folder, last_part(url.split('?').next().unwrap_or("")));
    let mut got = if isfile(&dl) && want != TO_FILL { sha256_file(&dl).at_open(&dl)? } else { String::new() };
    if got != want {
        if h.offline {
            return Err(value_error(format!("{name}: --offline and no download with the pinned hash at {dl}")));
        }
        outln!("{name}: downloading {url}");
        got = (h.get)(&url, &dl)?;
    }
    if want == TO_FILL {
        fill_hash(h.manifest, name, &got)?;
        let shown = relpath(h.manifest, h.root).unwrap_or_else(|| h.manifest.into());
        outln!("{name}: sha256 {got} written to {shown} (check it against {page})");
    } else if got != want {
        fs::remove_file(&dl).at(&dl)?;
        return Err(value_error(format!("{name}: the download's sha256 is {got}, the pin is {want}; deleted it")));
    }
    if islink(&tree) {
        return Err(Error::new("OSError", "Cannot call rmtree on a symbolic link"));
    }
    rmtree(&tree);
    unpack(&dl, t(e, "archive"), &tree, e.get("strip_top") == Some(&Value::Bool(true)))?;
    done.set(name, got);
    write_fetched(h.cache, &done)?;
    Ok(tree)
}
/// Fetch and check the files of one file set into <cache>/<name>/; returns that folder (with license_only, the licence
/// file's path). A file already there with the pinned size and hash is kept; a download that is not the pin is deleted
/// and refused.
fn fetch_set(s: &Value, h: &How, os: &str, accepted: bool, license_only: bool) -> Res<String> {
    let name = t(s, "name");
    let tree = join2(h.cache, name);
    let files: Vec<&Value> = list(s, "files")
        .iter()
        .filter(|f| {
            if license_only {
                s.get("license_file").is_some() && t(f, "path") == t(s, "license_file")
            } else {
                ["any", os].contains(&t(f, "os"))
            }
        })
        .collect();
    if license_only && files.is_empty() {
        return Err(value_error(format!("{name}: no license_file among its files")));
    }
    if !license_only && s.get("consent").is_some() && !accepted {
        let lic = t(s, "license_url").replace("{version}", t(s, "version"));
        return Err(value_error(format!("{name}: its licence must be accepted first ({lic}): --accept-license")));
    }
    for f in &files {
        let (path, want) = (t(f, "path"), t(f, "sha256"));
        let size = f.get("size").and_then(Value::as_u64).unwrap_or(0);
        let dest = under(&tree, path);
        if isfile(&dest) && size_or0(&dest) == size && sha256_file(&dest).at_open(&dest)? == want {
            continue;
        }
        if h.offline {
            return Err(value_error(format!("{name}: --offline and no {path} with the pinned hash at {dest}")));
        }
        let folder = dirname(&dest);
        fs::create_dir_all(&folder).at(&folder)?;
        let url = t(s, "url").replace("{version}", t(s, "version")).replace("{path}", path);
        outln!("{name}: downloading {url}");
        let got = (h.get)(&url, &dest)?;
        let n = getsize(&dest).at(&dest)?;
        if (n, got.as_str()) != (size, want) {
            fs::remove_file(&dest).at(&dest)?;
            return Err(value_error(format!(
                "{name}: {path} is {n} bytes, sha256 {got}; the pin is {size} bytes, {want}; deleted it"
            )));
        }
    }
    Ok(if license_only { under(&tree, t(files[0], "path")) } else { tree })
}
/// KZ_WORK, else ROOT/work.
pub fn work_dir(root: &str) -> String {
    Some(proc::getenv("KZ_WORK")).filter(|w| !w.is_empty()).unwrap_or_else(|| join2(root, "work"))
}

pub fn main(argv: &[String]) -> i32 {
    let root = root();
    let spec = Spec::new(
        "vekta fetch-toolchain",
        "Fetch the pinned toolchains and libraries (tools/release/toolchain.json) into work/toolchain-cache:\ndownload, \
         check SHA-256, unpack.",
    )
    .opt("--manifest", "default: tools/release/toolchain.json")
    .opt("--cache", "default: work/toolchain-cache")
    .opt("--host", "whose entries (default: this system's)")
    .choices(&["linux", "windows", "native", "all"])
    .opt("--only", "comma-separated entry names (any host)")
    .flag("--fill", "fetch TO-FILL entries and write their hash")
    .flag("--offline", "never the network")
    .exclusive(2, false)
    .flag("--check", "validate the manifest only")
    .flag("--strict", "with --check: refuse TO-FILL and TO-CONFIRM")
    .opt("--set", "fetch one of the manifest's file_sets instead of components")
    .opt("--os", "with --set: the OS whose files to fetch")
    .choices(&["linux", "windows"])
    .flag("--accept-license", "with --set: the player accepted the set's licence (needed for a set with consent)")
    .flag("--license-only", "with --set: fetch only the set's licence text");
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let path = a.get("--manifest").map_or_else(manifest, String::from);
    let cache = a.get("--cache").map_or_else(|| join2(&work_dir(&root), "toolchain-cache"), String::from);
    let m = match load(&path) {
        Ok(m) => m,
        Err(e) => {
            errln!("fetch_toolchain: {path}: {e}");
            return 2;
        }
    };
    let problems = validate(&m, a.has("--strict"), &root);
    if a.has("--check") {
        for p in &problems {
            outln!("fetch_toolchain: {p}");
        }
        outln!("fetch_toolchain: manifest {}", if problems.is_empty() { "ok" } else { "has problems" });
        return i32::from(!problems.is_empty());
    }
    if !problems.is_empty() {
        for p in &problems {
            errln!("fetch_toolchain: {p}");
        }
        return 1;
    }
    let how = How {
        cache: &cache,
        offline: a.has("--offline"),
        fill: a.has("--fill"),
        manifest: &path,
        root: &root,
        get: &download,
    };
    if let Some(set) = a.get("--set").filter(|s| !s.is_empty()) {
        let Some(s) = list(&m, "file_sets").iter().find(|s| t(s, "name") == set) else {
            errln!("fetch_toolchain: no file set named {set}");
            return 2;
        };
        let os = a.get("--os").unwrap_or(THIS_OS);
        return match fetch_set(s, &how, os, a.has("--accept-license"), a.has("--license-only")) {
            Ok(p) => {
                outln!("{set} {p}");
                0
            }
            Err(e) => {
                errln!("fetch_toolchain: {e}");
                1
            }
        };
    }
    let only: Option<BTreeSet<&str>> = a.get("--only").filter(|o| !o.is_empty()).map(|o| o.split(',').collect());
    let es = entries_for(&m, a.get("--host").unwrap_or(THIS_OS), only.as_ref());
    if let Some(o) = only.filter(|o| o.len() != es.len()) {
        let none: Vec<&str> = o.iter().filter(|n| !es.iter().any(|e| t(e, "name") == **n)).copied().collect();
        errln!("fetch_toolchain: no entry named {}", none.join(", "));
        return 2;
    }
    let mut bad = 0;
    for e in es {
        match fetch_one(e, &how) {
            Ok(p) => outln!("{} {p}", t(e, "name")),
            Err(err) => {
                errln!("fetch_toolchain: {err}");
                bad = 1;
            }
        }
    }
    bad
}
/// {name: sha256} of the entries in `parts`, in the manifest's order (the prefixes' stamps).
pub fn pins(m: &Value, parts: &[&str]) -> Value {
    let of = list(m, "components").iter().filter(|e| parts.contains(&t(e, "name")));
    json!(of.map(|e| (t(e, "name").to_string(), json!(t(e, "sha256")))).collect::<Dict>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    pub struct Tmp(pub String);
    impl Tmp {
        fn new(n: &str) -> Tmp {
            let d = join2(&std::env::temp_dir().to_string_lossy(), &format!("vekta-{n}-{}", std::process::id()));
            rmtree(&d);
            fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            rmtree(&self.0);
        }
    }
    fn zipped(members: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(io::Cursor::new(vec![]));
        for (n, b, mode) in members {
            z.start_file(*n, zip::write::SimpleFileOptions::default().unix_permissions(*mode)).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    enum M<'a> {
        File(&'a str, &'a [u8], u32),
        Sym(&'a str, &'a str),
        Hard(&'a str, &'a str),
    }
    fn tarred(members: &[M]) -> Vec<u8> {
        let mut b = tar::Builder::new(vec![]);
        for m in members {
            let mut h = tar::Header::new_ustar();
            // the raw name field: tar's own setter refuses the unsafe names these tests need
            let name = |h: &mut tar::Header, n: &str| {
                h.as_mut_bytes()[..n.len()].copy_from_slice(n.as_bytes());
            };
            match m {
                M::File(n, body, mode) => {
                    name(&mut h, n);
                    h.set_size(body.len() as u64);
                    h.set_mode(*mode);
                    h.set_cksum();
                    b.append(&h, *body).unwrap();
                }
                M::Sym(n, to) | M::Hard(n, to) => {
                    name(&mut h, n);
                    let sym = matches!(m, M::Sym(..));
                    h.set_entry_type(if sym { tar::EntryType::Symlink } else { tar::EntryType::Link });
                    h.as_mut_bytes()[157..157 + to.len()].copy_from_slice(to.as_bytes());
                    h.set_size(0);
                    h.set_cksum();
                    b.append(&h, io::empty()).unwrap();
                }
            }
        }
        b.into_inner().unwrap()
    }
    fn gz(b: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        e.write_all(b).unwrap();
        e.finish().unwrap()
    }
    fn xz(b: &[u8]) -> Vec<u8> {
        let mut w = lzma_rust2::XzWriter::new(vec![], lzma_rust2::XzOptions::with_preset(1)).unwrap();
        w.write_all(b).unwrap();
        w.finish().unwrap()
    }
    fn entry(name: &str, url: &str, sha: &str, archive: &str) -> Value {
        json!({"name": name, "host": "any", "version": "1.0", "pin": "confirmed", "release_page": "https://x.org/",
               "url": url, "sha256": sha, "archive": archive, "strip_top": true, "license": "MIT"})
    }
    fn repo() -> String {
        normpath(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    #[test]
    fn the_real_manifest() {
        let mut m = load(&join!(repo(), "tools", "release", "toolchain.json")).unwrap();
        assert_eq!(validate(&m, false, &repo()), Vec::<String>::new());
        let names = |h| entries_for(&m, h, None).iter().map(|e| t(e, "name")).collect::<Vec<_>>();
        assert!(names("linux").contains(&"llvm-mingw-linux") && !names("linux").contains(&"llvm-mingw"));
        assert!(names("windows").contains(&"python") && names("windows").contains(&"zlib"));
        let zlib = list(&m, "components").iter().find(|e| t(e, "name") == "zlib").unwrap();
        assert!(url_of(zlib).ends_with("/v1.3.1/zlib-1.3.1.tar.gz"));
        // every archive of the manifest is a kind unpack knows
        assert!(list(&m, "components").iter().all(|e| ARCHIVES.contains(&t(e, "archive"))));
        for (i, k, v) in [(0, "url", "http://x.org/a.zip"), (1, "sha256", "abc"), (2, "host", "mac")] {
            m["components"][i][k] = json!(v);
        }
        assert_eq!(validate(&m, false, &repo()).len(), 3);
    }
    #[test]
    fn served_from_our_releases() {
        let own = format!("{OWN_RELEASES}deps-pkg-{{version}}/pkg-{{version}}.zip");
        let mut e = entry("pkg", &own, &"0".repeat(64), "zip");
        e["upstream_url"] = json!("https://example.org/up/pkg-{version}.zip");
        let of = |e: &Value| validate(&json!({"format": 1, "components": [e]}), false, &repo());
        assert_eq!(of(&e), Vec::<String>::new());
        let mut x = e.clone();
        x["url"] = json!("https://example.org/pkg-{version}.zip");
        assert!(of(&x)[0].contains("upstream_url needs"));
        let mut x = e.clone();
        x["upstream_url"] = json!("https://example.org/other.zip");
        assert!(of(&x)[0].contains("different files"));
        e["build"] = json!("tools/release/build_ffmpeg.py");
        assert!(of(&e)[0].contains("build entry"));
    }
    #[test]
    fn fetching() {
        let d = Tmp::new("fetch");
        let cache = join2(&d.0, "cache");
        let z = zipped(&[("pkg-1.0/bin/tool.exe", b"exe", 0o755), ("pkg-1.0/LICENSE", b"MIT", 0o644)]);
        let tg = gz(&tarred(&[
            M::File("pkg-1.0/include/a.h", b"h", 0o644),
            M::Hard("pkg-1.0/hard.h", "pkg-1.0/include/a.h"),
            M::File("pkg-1.0/run.sh", b"#!/bin/sh", 0o755),
            M::Sym("pkg-1.0/include/b.h", "a.h"),
        ]));
        let big = vec![7u8; 5 << 20]; // more than one block of Ahead
        let tx = xz(&tarred(&[M::File("pkg-1.0/lib/x.a", &big, 0o644)]));
        let mut files: HashMap<&str, &[u8]> = HashMap::new();
        files.insert("https://x.org/z.zip", &z);
        files.insert("https://x.org/t.tar.gz", &tg);
        files.insert("https://x.org/x.tar.xz", &tx);
        files.insert("https://x.org/bad.zip", &z);
        let calls = RefCell::new(0);
        let get = |url: &str, dest: &str| {
            *calls.borrow_mut() += 1;
            fs::write(dest, files[url]).unwrap();
            Ok(sha256_hex(files[url]))
        };
        let man = join2(&d.0, "toolchain.json");
        let how = |offline, fill| How { cache: &cache, offline, fill, manifest: &man, root: &d.0, get: &get };
        let zz = entry("zz", "https://x.org/z.zip", &sha256_hex(&z), "zip");
        let p = fetch_one(&zz, &how(false, false)).unwrap();
        assert_eq!(fs::read(join!(&p, "bin", "tool.exe")).unwrap(), b"exe");
        let p =
            fetch_one(&entry("tt", "https://x.org/t.tar.gz", &sha256_hex(&tg), "tar.gz"), &how(false, false)).unwrap();
        assert_eq!(fs::read(join2(&p, "hard.h")).unwrap(), b"h");
        #[cfg(unix)]
        {
            assert_eq!(fs::read_link(join!(&p, "include", "b.h")).unwrap().to_str(), Some("a.h"));
            assert!(proc::executable(&join2(&p, "run.sh")) && !proc::executable(&join2(&p, "hard.h")));
        }
        let mut xx = entry("xx", "https://x.org/x.tar.xz", &sha256_hex(&tx), "tar.xz");
        xx["strip_top"] = json!(false);
        let p = fetch_one(&xx, &how(false, false)).unwrap();
        assert_eq!(fs::read(join!(&p, "pkg-1.0", "lib", "x.a")).unwrap(), big);
        let n = *calls.borrow();
        fetch_one(&zz, &how(false, false)).unwrap();
        assert_eq!(*calls.borrow(), n, "an entry already unpacked from its pin is not fetched again");
        // a wrong hash: refused, deleted, nothing unpacked
        let e =
            fetch_one(&entry("bad", "https://x.org/bad.zip", &"0".repeat(64), "zip"), &how(false, false)).unwrap_err();
        assert!(e.text.contains("the pin is"), "{e}");
        assert!(!exists(&join!(&cache, "downloads", "bad.zip")) && !exists(&join2(&cache, "bad")));
        // TO-FILL: refused, then --fill writes that entry's hash only
        let f = entry("fillme", "https://x.org/t.tar.gz", TO_FILL, "tar.gz");
        let m = json!({"format": 1, "components": [entry("other", "https://x.org/z.zip", TO_FILL, "zip"), &f]});
        fs::write(&man, dumps_indent(&m, 1)).unwrap();
        assert!(fetch_one(&f, &how(false, false)).is_err());
        fetch_one(&f, &how(false, true)).unwrap();
        let m = load(&man).unwrap();
        assert_eq!((t(&m["components"][0], "sha256"), t(&m["components"][1], "sha256")), (TO_FILL, &*sha256_hex(&tg)));
        // --offline: the cached download with the pinned hash, never the network
        rmtree(&join2(&cache, "zz"));
        let n = *calls.borrow();
        fetch_one(&zz, &how(true, false)).unwrap();
        assert!(
            fetch_one(&entry("nope", "https://x.org/none.zip", &"0".repeat(64), "zip"), &how(true, false)).is_err()
        );
        assert_eq!(*calls.borrow(), n);
    }
    #[test]
    fn unsafe_members() {
        let d = Tmp::new("unsafe");
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("zip", zipped(&[("/abs/x", b"x", 0o644)]), "unsafe member '/abs/x'"),
            ("zip", zipped(&[("../../evil", b"x", 0o644)]), "unsafe member '../../evil'"),
            ("zip", zipped(&[("C:/evil", b"x", 0o644)]), "unsafe member 'C:/evil'"),
            ("zip", zipped(&[("p/C:/evil", b"x", 0o644)]), "unsafe member 'p/C:/evil'"),
            ("tar.gz", gz(&tarred(&[M::File("p/../../x", b"x", 0o644)])), "unsafe member 'p/../../x'"),
            ("tar.gz", gz(&tarred(&[M::Sym("p/l", "../../../etc/passwd")])), "link 'p/l' leaves the tree"),
            ("tar.gz", gz(&tarred(&[M::Sym("p/l", "/etc/passwd")])), "link 'p/l' leaves the tree"),
            ("tar.xz", xz(&tarred(&[M::Sym("p/a/l", "../../x")])), "link 'p/a/l' leaves the tree"),
        ];
        for (i, (kind, b, want)) in cases.iter().enumerate() {
            let p = join2(&d.0, &format!("u{i}"));
            fs::write(&p, b).unwrap();
            let e = unpack(&p, kind, &join2(&d.0, &format!("o{i}")), true).unwrap_err();
            assert_eq!(e.text, format!("u{i}: {want}"));
        }
        // a zip's symbolic link
        let mut z = zip::ZipWriter::new(io::Cursor::new(vec![]));
        z.add_symlink("pkg/link", "target", zip::write::SimpleFileOptions::default()).unwrap();
        let p = join2(&d.0, "s.zip");
        fs::write(&p, z.finish().unwrap().into_inner()).unwrap();
        assert_eq!(unpack(&p, "zip", &join2(&d.0, "s"), true).unwrap_err().text, "s.zip: unsafe member 'pkg/link'");
        // a link under a link: its name is inside, its place would not be
        #[cfg(unix)]
        {
            fs::create_dir(join2(&d.0, "victim")).unwrap();
            let t = [M::File("evil", b"x", 0o644), M::Sym("a/up", ".."), M::Sym("a/up/x", "../victim")];
            fs::write(&p, gz(&tarred(&t))).unwrap();
            let e = unpack(&p, "tar.gz", &join2(&d.0, "under"), false).unwrap_err();
            assert_eq!(e.text, "s.zip: link 'a/up/x' is placed under a link");
            let t =
                [M::File("evil", b"x", 0o644), M::File("a", b"kept", 0o644), M::Sym("l", "a"), M::Hard("l", "evil")];
            fs::write(&p, gz(&tarred(&t))).unwrap();
            unpack(&p, "tar.gz", &join2(&d.0, "over"), false).unwrap();
            assert_eq!(read_text(&join!(&d.0, "over", "a")).unwrap(), "kept");
            assert_eq!(read_text(&join!(&d.0, "over", "l")).unwrap(), "x");
        }
        // cut short: an error, not a panic
        let whole = xz(&tarred(&[M::File("p/x", &vec![1u8; 4 << 20], 0o644)]));
        fs::write(&p, &whole[..whole.len() / 2]).unwrap();
        assert!(unpack(&p, "tar.xz", &join2(&d.0, "cut"), true).is_err());
    }
    #[test]
    fn placing() {
        let d = Tmp::new("place");
        let (a, b) = (join2(&d.0, "a"), join2(&d.0, "b"));
        fs::write(&a, "1").unwrap();
        assert_eq!(place(&a, &b), Ok("link"));
        assert_eq!(place(&a, &b), Ok("kept"));
        assert!(samefile(&a, &b) && copyfile(&a, &b).is_err() && read_text(&a).unwrap() == "1");
        fs::remove_file(&b).unwrap();
        fs::write(&b, "newer").unwrap();
        assert_eq!(place(&a, &b), Ok("link"));
        assert_eq!(read_text(&b).unwrap(), "1");
    }
}
