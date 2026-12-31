//! What the Python tools take from Python's standard library, with the same results: paths as text (os.path), JSON as
//! json.dumps writes it, line splitting, file helpers, times, OS errors as Python words them.
//!
//! Paths are `String`, as in the Python tools. A name that is not valid UTF-8 (possible on Linux) is left out of
//! folder listings here; Python kept it as surrogates.
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

pub type Dict = Map<String, Value>;
pub const WINDOWS: bool = cfg!(windows);
pub const SEP: char = if WINDOWS { '\\' } else { '/' };
pub const GIB: u64 = 1 << 30;

// ------------------------------------------------------------------------------------------------------ output
/// print(...): a closed pipe never stops a step.
#[macro_export]
macro_rules! outln {
    ($($t:tt)*) => {{ $crate::py::write_std(false, &format!($($t)*), true) }};
}
/// print(..., file=sys.stderr)
#[macro_export]
macro_rules! errln {
    ($($t:tt)*) => {{ $crate::py::write_std(true, &format!($($t)*), true) }};
}

pub fn write_std(err: bool, text: &str, newline: bool) {
    let mut s = text.to_string();
    if newline {
        s.push('\n');
    }
    if err {
        let mut e = io::stderr().lock();
        let _ = e.write_all(s.as_bytes()).and_then(|_| e.flush());
    } else {
        let mut o = io::stdout().lock();
        let _ = o.write_all(s.as_bytes()).and_then(|_| o.flush());
    }
}

/// sys.stdin is not None, and the next two: on Windows false when a program without a console started this one with
/// DETACHED_PROCESS and no handles (Project Vekta.exe; Python's pythonw.exe). Messages are then boxes and windows.
pub fn has_stdin() -> bool {
    has_std(0)
}
#[cfg(windows)]
pub fn has_stdout() -> bool {
    has_std(1)
}
pub fn has_stderr() -> bool {
    has_std(2)
}
#[cfg(windows)]
fn has_std(n: usize) -> bool {
    crate::win::has_std(n)
}
#[cfg(not(windows))]
fn has_std(_: usize) -> bool {
    true
}

// ------------------------------------------------------------------------------------------------------- paths
/// os.path.join of any number of parts.
#[macro_export]
macro_rules! join {
    ($a:expr $(, $b:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut p: String = ($a).to_string();
        $( p = $crate::py::join2(&p, $b.as_ref()); )*
        p
    }};
}

pub fn join2(a: &str, b: &str) -> String {
    if WINDOWS { nt::join(a, b) } else { posix::join(a, b) }
}
pub fn normpath(p: &str) -> String {
    if WINDOWS { nt::normpath(p) } else { posix::normpath(p) }
}
pub fn dirname(p: &str) -> String {
    if WINDOWS { nt::split(p).0 } else { posix::split(p).0 }
}
pub fn basename(p: &str) -> String {
    if WINDOWS { nt::split(p).1 } else { posix::split(p).1 }
}
pub fn isabs(p: &str) -> bool {
    if WINDOWS {
        let (d, r) = nt::splitdrive(p);
        (!d.is_empty() && r.starts_with(['\\', '/'])) || d.starts_with("\\\\") || d.starts_with("//")
    } else {
        p.starts_with('/')
    }
}
/// os.path.splitdrive ("" on Linux).
pub fn splitdrive(p: &str) -> (String, String) {
    if WINDOWS { nt::splitdrive(p) } else { (String::new(), p.to_string()) }
}
pub fn normcase(p: &str) -> String {
    if WINDOWS { p.replace('/', "\\").to_lowercase() } else { p.to_string() }
}
pub fn getcwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| ".".into())
}
pub fn abspath(p: &str) -> String {
    #[cfg(windows)]
    {
        // GetFullPathNameW, as ntpath.abspath does (a drive's own current folder, "C:foo")
        if p.is_empty() {
            return normpath(&getcwd());
        }
        if let Ok(q) = std::path::absolute(p) {
            return normpath(&q.to_string_lossy());
        }
    }
    normpath(&join2(&getcwd(), p))
}
/// The home folder as os.path.expanduser("~") finds it.
pub fn home() -> String {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if WINDOWS {
        env("USERPROFILE")
            .or_else(|| env("HOMEPATH").map(|p| env("HOMEDRIVE").unwrap_or_default() + &p))
            .unwrap_or_else(|| "~".into())
    } else {
        env("HOME").unwrap_or_else(|| {
            #[cfg(unix)]
            unsafe {
                let pw = libc::getpwuid(libc::getuid());
                if !pw.is_null() {
                    return std::ffi::CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned();
                }
            }
            "~".into()
        })
    }
}
/// os.path.expanduser for "~" and "~/..." ("~name" is left as it is).
pub fn expanduser(p: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') || (WINDOWS && rest.starts_with('\\')) => {
            let h = home();
            if WINDOWS {
                h + rest
            } else {
                h.trim_end_matches('/').to_string() + if h == "/" && rest.is_empty() { "/" } else { rest }
            }
        }
        _ => p.to_string(),
    }
}
/// os.path.realpath: every link followed as far as the path exists, never an error.
pub fn realpath(p: &str) -> String {
    let full = abspath(p);
    let mut head = full.clone();
    let mut tail: Vec<String> = vec![];
    let mut hops = 0;
    loop {
        if let Ok(c) = fs::canonicalize(&head) {
            let mut s = c.to_string_lossy().into_owned();
            if WINDOWS {
                if let Some(r) = s.strip_prefix("\\\\?\\UNC\\") {
                    s = format!("\\\\{r}");
                } else if let Some(r) = s.strip_prefix("\\\\?\\") {
                    s = r.to_string();
                }
            }
            for t in tail.iter().rev() {
                s = join2(&s, t);
            }
            return s;
        }
        // a dangling link: go on with what it names (a ring of links stops after 40, as the kernel does)
        if hops < 40
            && let Ok(to) = fs::read_link(&head)
        {
            hops += 1;
            head = normpath(&join2(&dirname(&head), &to.to_string_lossy()));
            continue;
        }
        let (d, b) = (dirname(&head), basename(&head));
        if d == head || b.is_empty() {
            return full;
        }
        tail.push(b);
        head = d;
    }
}
/// os.path.relpath (None on Windows for another drive, where Python raises ValueError).
pub fn relpath(p: &str, start: &str) -> Option<String> {
    let (a, b) = (abspath(start), abspath(p));
    let (da, ra) = splitdrive(&a);
    let (db, rb) = splitdrive(&b);
    if normcase(&da) != normcase(&db) {
        return None;
    }
    let cut = |s: &str| s.split(SEP).filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
    let (sa, sb) = (cut(&ra), cut(&rb));
    let n = sa.iter().zip(&sb).take_while(|(x, y)| normcase(x) == normcase(y)).count();
    let mut out = vec!["..".to_string(); sa.len() - n];
    out.extend(sb[n..].iter().cloned());
    Some(if out.is_empty() { ".".into() } else { out.join(&SEP.to_string()) })
}

pub mod posix {
    pub fn join(a: &str, b: &str) -> String {
        if b.starts_with('/') || a.is_empty() {
            b.to_string()
        } else if a.ends_with('/') {
            format!("{a}{b}")
        } else {
            format!("{a}/{b}")
        }
    }
    pub fn split(p: &str) -> (String, String) {
        let i = p.rfind('/').map_or(0, |i| i + 1);
        let (h, t) = p.split_at(i);
        let cut = h.trim_end_matches('/');
        (if cut.is_empty() { h } else { cut }.to_string(), t.to_string())
    }
    pub fn normpath(p: &str) -> String {
        if p.is_empty() {
            return ".".into();
        }
        let lead = if p.starts_with("//") && !p.starts_with("///") {
            "//"
        } else if p.starts_with('/') {
            "/"
        } else {
            ""
        };
        let mut out: Vec<&str> = vec![];
        for c in p.split('/') {
            match c {
                "" | "." => {}
                ".." if out.last().is_some_and(|l| *l != "..") => {
                    out.pop();
                }
                ".." if !lead.is_empty() && out.is_empty() => {}
                _ => out.push(c),
            }
        }
        let s = format!("{lead}{}", out.join("/"));
        if s.is_empty() { ".".into() } else { s }
    }
}

pub mod nt {
    const S: [char; 2] = ['\\', '/'];
    pub fn splitdrive(p: &str) -> (String, String) {
        let n = p.replace('/', "\\");
        if n.starts_with("\\\\") {
            // \\server\share or \\?\UNC\server\share
            let start = if n.to_uppercase().starts_with("\\\\?\\UNC\\") { 8 } else { 2 };
            let Some(i) = n[start..].find('\\').map(|i| i + start) else { return (p.into(), String::new()) };
            let Some(j) = n[i + 1..].find('\\').map(|j| j + i + 1) else { return (p.into(), String::new()) };
            return (p[..j].into(), p[j..].into());
        }
        if n.as_bytes().get(1) == Some(&b':') {
            return (p[..2].into(), p[2..].into());
        }
        (String::new(), p.into())
    }
    pub fn join(a: &str, b: &str) -> String {
        let (da, ra) = splitdrive(a);
        let (db, rb) = splitdrive(b);
        if rb.starts_with(S) {
            return if !db.is_empty() || da.is_empty() { b.into() } else { da + &rb };
        }
        if !db.is_empty() && db.to_lowercase() != da.to_lowercase() {
            return b.into();
        }
        let da = if db.is_empty() { da } else { db };
        let mut r = ra;
        if !r.is_empty() && !r.ends_with(S) {
            r.push('\\');
        }
        r += &rb;
        if !r.is_empty() && !r.starts_with(S) && !da.is_empty() && !da.ends_with(':') && !da.ends_with(S) {
            return format!("{da}\\{r}");
        }
        da + &r
    }
    pub fn split(p: &str) -> (String, String) {
        let (d, r) = splitdrive(p);
        let i = r.rfind(S).map_or(0, |i| i + 1);
        let (h, t) = r.split_at(i);
        let cut = h.trim_end_matches(S);
        (d + if cut.is_empty() { h } else { cut }, t.to_string())
    }
    pub fn normpath(p: &str) -> String {
        if p.is_empty() {
            return ".".into();
        }
        let p = p.replace('/', "\\");
        let (d, r) = splitdrive(&p);
        let root = r.starts_with('\\');
        let mut out: Vec<&str> = vec![];
        for c in r.split('\\') {
            match c {
                "" | "." => {}
                ".." if out.last().is_some_and(|l| *l != "..") => {
                    out.pop();
                }
                ".." if root && out.is_empty() => {}
                _ => out.push(c),
            }
        }
        let s = format!("{d}{}{}", if root { "\\" } else { "" }, out.join("\\"));
        if s.is_empty() { ".".into() } else { s }
    }
}

// ------------------------------------------------------------------------------------------------- the file system
pub fn isfile(p: &str) -> bool {
    !p.is_empty() && Path::new(p).is_file()
}
pub fn isdir(p: &str) -> bool {
    !p.is_empty() && Path::new(p).is_dir()
}
pub fn exists(p: &str) -> bool {
    !p.is_empty() && Path::new(p).exists()
}
pub fn lexists(p: &str) -> bool {
    !p.is_empty() && fs::symlink_metadata(p).is_ok()
}
pub fn islink(p: &str) -> bool {
    Path::new(p).is_symlink()
}
/// The file's size, or 0 when it cannot be read (intake._size).
pub fn size_or0(p: &str) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}
pub fn getsize(p: &str) -> io::Result<u64> {
    fs::metadata(p).map(|m| m.len())
}
/// st_mtime in seconds.
pub fn getmtime(p: &str) -> io::Result<f64> {
    let t = fs::metadata(p)?.modified()?;
    Ok(epoch(t))
}
pub fn epoch(t: std::time::SystemTime) -> f64 {
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}
/// sorted(os.listdir(p)): Python sorts by code point, as Rust's String does.
pub fn listdir(p: &str) -> io::Result<Vec<String>> {
    let mut v: Vec<String> = fs::read_dir(p)?.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    v.sort();
    Ok(v)
}
/// os.walk(top), top down, links to folders not followed: (folder, its folders, its files), each list sorted (Python
/// gives the file system's order; every caller that shows or hashes the names sorts them).
pub fn walk(top: &str) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut out = vec![];
    let mut todo = vec![top.to_string()];
    while let Some(d) = todo.pop() {
        let Ok(names) = listdir(&d) else { continue };
        let (dirs, files): (Vec<_>, Vec<_>) = names.into_iter().partition(|n| isdir(&join2(&d, n)));
        for n in dirs.iter().rev() {
            let p = join2(&d, n);
            if !islink(&p) {
                todo.push(p);
            }
        }
        out.push((d, dirs, files));
    }
    out
}
/// open(p, encoding="utf-8", errors="replace").read(), with \r\n and \r read as \n.
pub fn read_text(p: &str) -> io::Result<String> {
    Ok(newlines(&String::from_utf8_lossy(&fs::read(p)?)))
}
pub fn newlines(s: &str) -> String {
    if s.contains('\r') { s.replace("\r\n", "\n").replace('\r', "\n") } else { s.to_string() }
}
/// Text written aside and renamed over p, so a reader never sees half of it.
pub fn write_replace(p: &str, text: &str) -> io::Result<()> {
    let tmp = format!("{p}.tmp");
    fs::write(&tmp, text)?;
    replace(&tmp, p)
}
/// The --out files the Windows setup reads: UTF-8 with a BOM, the system's line ends, renamed into place.
pub fn write_out(p: &str, text: &str) -> io::Result<()> {
    let t = if WINDOWS { text.replace('\n', "\r\n") } else { text.to_string() };
    write_replace(p, &format!("\u{feff}{t}"))
}
/// os.replace
pub fn replace(src: &str, dst: &str) -> io::Result<()> {
    fs::rename(src, dst)
}
/// shutil.rmtree(p, ignore_errors=True), also for a read-only file on Windows. A hard link to a file that has another
/// name (the player's own package in work/prep) keeps its attributes: they belong to the file, not to the name.
pub fn rmtree(p: &str) {
    if islink(p) || !exists(p) {
        return;
    }
    if fs::remove_dir_all(p).is_ok() {
        return;
    }
    #[cfg(windows)]
    for (d, _, files) in walk(p) {
        for f in files {
            let f = join2(&d, &f);
            not_read_only(&f);
        }
    }
    let _ = fs::remove_dir_all(p);
}
#[cfg(windows)]
fn file_information(p: &str) -> Option<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    // no access asked for, so a file in use opens too; the flag also opens a folder
    let f = File::options().access_mode(0).custom_flags(0x0200_0000).open(p).ok()?;
    // SAFETY: a plain struct of numbers, filled for an open handle
    unsafe {
        let mut i = std::mem::zeroed();
        let ok = windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle(f.as_raw_handle(), &mut i);
        (ok != 0).then_some(i)
    }
}
/// A file with one name (no link, no hard link to another's file) is no longer read-only, so that it can be deleted.
#[cfg(windows)]
fn not_read_only(f: &str) {
    if let Ok(m) = fs::symlink_metadata(f)
        && !m.is_symlink()
        && links(f) == 1
    {
        let mut perm = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        let _ = fs::set_permissions(f, perm);
    }
}
/// How many names the file has; 0 when that cannot be read.
#[cfg(windows)]
fn links(p: &str) -> u32 {
    file_information(p).map_or(0, |i| i.nNumberOfLinks)
}
/// os.path.samefile: false when one of them cannot be read.
pub fn samefile(a: &str, b: &str) -> bool {
    #[cfg(unix)]
    let id = |p: &str| {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
    };
    #[cfg(windows)]
    let id = |p: &str| file_information(p).map(|i| (i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow));
    id(a).is_some_and(|x| Some(x) == id(b))
}
/// open(p, "w", encoding="utf-8").write(text): the system's line ends.
pub fn write_text(p: &str, text: &str) -> io::Result<()> {
    if WINDOWS { fs::write(p, text.replace('\n', "\r\n")) } else { fs::write(p, text) }
}
/// shutil.copyfile: the bytes only (fs::copy also carries the mode).
pub fn copyfile(src: &str, dst: &str) -> io::Result<()> {
    if samefile(src, dst) {
        // opening dst for writing would empty src (shutil.SameFileError)
        return Err(io::Error::other(format!("{} and {} are the same file", repr(src), repr(dst))));
    }
    let mut a = File::open(src)?;
    let mut b = File::create(dst)?;
    io::copy(&mut a, &mut b).map(|_| ())
}
/// shutil.copy2: the bytes, the mode and the times.
pub fn copy2(src: &str, dst: &str) -> io::Result<()> {
    copyfile(src, dst)?;
    let m = fs::metadata(src)?;
    let f = File::options().write(true).open(dst)?;
    let mut t = fs::FileTimes::new();
    if let Ok(x) = m.modified() {
        t = t.set_modified(x);
    }
    if let Ok(x) = m.accessed() {
        t = t.set_accessed(x);
    }
    f.set_times(t)?;
    fs::set_permissions(dst, m.permissions())
}
/// Takes away an older copy's file, so that a new one takes its name: a read-only one (made from a disc's files) could
/// not be opened for writing, and one that is a link would be written through. src itself stays.
pub fn make_way(src: &str, dst: &str) -> io::Result<()> {
    if !lexists(dst) || !islink(dst) && samefile(src, dst) {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Python gave the copied folders the disc's modes: a name in a read-only one cannot be removed
        let d = dirname(dst);
        if let Ok(m) = fs::symlink_metadata(&d)
            && m.is_dir()
            && m.permissions().mode() & 0o200 == 0
        {
            fs::set_permissions(&d, fs::Permissions::from_mode(m.permissions().mode() | 0o700))?;
        }
    }
    #[cfg(windows)]
    not_read_only(dst);
    fs::remove_file(dst)
}
/// shutil.copytree(src, dst, dirs_exist_ok=True), also over a read-only copy, where Python stopped.
pub fn copytree(src: &str, dst: &str) -> io::Result<()> {
    for (d, _, files) in walk(src) {
        let rel = relpath(&d, src).unwrap_or_else(|| ".".into());
        let to = if rel == "." { dst.to_string() } else { join2(dst, &rel) };
        fs::create_dir_all(&to)?;
        for f in files {
            let (from, to) = (join2(&d, &f), join2(&to, &f));
            make_way(&from, &to)?;
            copy2(&from, &to)?;
        }
    }
    Ok(())
}
/// shutil.move(src, dst) for a dst that is not there: a rename, else (another drive) a copy, and src goes only once the
/// whole copy has its name and is on the disk. A copy that stops half way never has it, so it is not taken for the moved
/// files later; and src loses its name before anything in it is deleted, so what has the name is always whole.
/// Links stay links, and a name that is no UTF-8 is copied too.
pub fn move_path(src: &str, dst: &str) -> io::Result<()> {
    fn remove(p: &Path) -> io::Result<()> {
        if fs::symlink_metadata(p)?.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }
    }
    fn copy(a: &Path, b: &Path) -> io::Result<()> {
        let kind = fs::symlink_metadata(a)?;
        if kind.is_symlink() {
            let to = fs::read_link(a)?;
            #[cfg(unix)]
            return std::os::unix::fs::symlink(to, b);
            #[cfg(windows)]
            return if a.is_dir() {
                std::os::windows::fs::symlink_dir(to, b)
            } else {
                std::os::windows::fs::symlink_file(to, b)
            };
        }
        if kind.is_dir() {
            fs::create_dir(b)?;
            for e in fs::read_dir(a)? {
                let name = e?.file_name();
                copy(&a.join(&name), &b.join(&name))?;
            }
        } else {
            fs::copy(a, b)?;
            if let Ok(f) = File::options().write(true).open(b) {
                if let Ok(t) = kind.modified() {
                    let _ = f.set_modified(t);
                }
                f.sync_all()?;
            }
        }
        fs::set_permissions(b, kind.permissions())
    }
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    let half = format!("{dst}.moving");
    let half = Path::new(&half);
    if fs::symlink_metadata(half).is_ok() {
        remove(half)?;
    }
    if let Err(e) = copy(Path::new(src), half).and_then(|_| fs::rename(half, dst)) {
        let _ = remove(half);
        return Err(e);
    }
    let aside = (0..100).map(|i| format!("{src}.moved{}", if i > 0 { i.to_string() } else { "".into() }));
    let aside = aside.into_iter().find(|p| !lexists(p)).unwrap_or_else(|| format!("{src}.moved"));
    if let Err(e) = fs::rename(src, &aside) {
        // a file in it is in use: both would be there, and the older one would be used on
        let _ = remove(Path::new(dst));
        return Err(e);
    }
    let _ = remove(Path::new(&aside)); // what cannot be deleted only takes room
    Ok(())
}
/// shutil.disk_usage(p).free
pub fn disk_free(p: &str) -> io::Result<u64> {
    #[cfg(unix)]
    unsafe {
        let c = std::ffi::CString::new(p).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) != 0 {
            return Err(io::Error::last_os_error());
        }
        #[allow(clippy::unnecessary_cast)]
        Ok(st.f_bavail as u64 * st.f_frsize as u64)
    }
    #[cfg(windows)]
    unsafe {
        let mut free = 0u64;
        let w = crate::win::wide(p);
        if windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            w.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(free)
    }
}
/// os.makedirs(p, exist_ok=True): the error names the folder that could not be made.
pub fn makedirs(p: &str) -> Res<()> {
    if isdir(p) {
        return Ok(());
    }
    let up = dirname(p.trim_end_matches(['/', SEP]));
    if !up.is_empty() && up != p && !exists(&up) {
        makedirs(&up)?;
    }
    match fs::create_dir(p) {
        Err(_) if isdir(p) => Ok(()),
        r => r.at(p),
    }
}
/// The names in folder d that start and end so, sorted (glob of "<prefix>*<suffix>"; the case does not count on
/// Windows). Unlike glob.glob, a "[" in d itself is a plain character.
pub fn names_like(d: &str, prefix: &str, suffix: &str) -> Vec<String> {
    let mut v = listdir(d).unwrap_or_default();
    v.retain(|n| {
        let c = normcase(n);
        c.len() >= prefix.len() + suffix.len()
            && c.starts_with(prefix)
            && c.ends_with(suffix)
            && (prefix.starts_with('.') || !c.starts_with('.'))
    });
    v
}
/// The first n bytes of a file (fewer when it is shorter).
pub fn head(p: &str, n: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![];
    File::open(p)?.take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}
pub fn sha256_file(p: &str) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(&h.finalize()));
        }
        h.update(&buf[..n]);
    }
}
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(b))
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---------------------------------------------------------------------------------------------------------- errors
/// The name of the Python exception for an OS error (type(e).__name__).
pub fn error_name(e: &io::Error) -> &'static str {
    use io::ErrorKind::*;
    match e.kind() {
        NotFound => "FileNotFoundError",
        PermissionDenied => "PermissionError",
        AlreadyExists => "FileExistsError",
        IsADirectory => "IsADirectoryError",
        NotADirectory => "NotADirectoryError",
        BrokenPipe => "BrokenPipeError",
        ConnectionRefused => "ConnectionRefusedError",
        ConnectionReset => "ConnectionResetError",
        TimedOut => "TimeoutError",
        Interrupted => "InterruptedError",
        _ => "OSError",
    }
}
/// The system's own words for an OS error, without Rust's "(os error N)".
pub fn strerror(e: &io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") {
        Some(i) => s[..i].trim_end_matches('.').to_string(),
        None => s,
    }
}
/// str(e) of the Python OSError: "[Errno 2] No such file or directory: 'path'" ("[WinError 2] ..." on Windows).
pub fn error_text(e: &io::Error, path: Option<&str>) -> String {
    let mut s = match e.raw_os_error() {
        Some(n) => format!("[{} {n}] {}", if WINDOWS { "WinError" } else { "Errno" }, strerror(e)),
        None => e.to_string(),
    };
    if let Some(p) = path {
        s += &format!(": {}", repr(p));
    }
    s
}
/// str(e) where Python opened or wrote the file with open(): on Windows that is the C runtime's error, with its numbers
/// and texts ("[Errno 2] No such file or directory: 'path'"), not the system's that os.* calls give.
pub fn open_error_text(e: &io::Error, path: &str) -> String {
    let (n, t) = match e.raw_os_error().filter(|_| WINDOWS) {
        Some(2 | 3 | 123) => (2, "No such file or directory"),
        Some(5 | 19 | 32 | 33) => (13, "Permission denied"),
        Some(80 | 183) => (17, "File exists"),
        Some(112) => (28, "No space left on device"),
        _ => return error_text(e, Some(path)),
    };
    format!("[Errno {n}] {t}: {}", repr(path))
}
/// repr() of a str, for plain names: single quotes, or double ones when the text holds a single quote.
pub fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut o = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            '\t' => o += "\\t",
            c if c == q => {
                o.push('\\');
                o.push(c);
            }
            c if (c as u32) < 32 || c as u32 == 127 => o += &format!("\\x{:02x}", c as u32),
            c => o.push(c),
        }
    }
    o.push(q);
    o
}

/// An error with the name of the Python exception it stands for: tools that printed type(e).__name__ still do.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub name: &'static str,
    pub text: String,
}
pub type Res<T> = Result<T, Error>;
impl Error {
    pub fn new(name: &'static str, text: impl Into<String>) -> Error {
        Error { name, text: text.into() }
    }
    /// kzbuild.Fail: a step's own reason.
    pub fn fail(text: impl Into<String>) -> Error {
        Error::new("Fail", text)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::new(error_name(&e), error_text(&e, None))
    }
}
/// `fs::read(p).at(p)?`: the error names the file, as Python's does.
pub trait At<T> {
    fn at(self, path: &str) -> Res<T>;
    /// The same for what Python did with open() (`open_error_text`).
    fn at_open(self, path: &str) -> Res<T>;
}
impl<T> At<T> for io::Result<T> {
    fn at(self, path: &str) -> Res<T> {
        self.map_err(|e| Error::new(error_name(&e), error_text(&e, Some(path))))
    }
    fn at_open(self, path: &str) -> Res<T> {
        self.map_err(|e| Error::new(error_name(&e), open_error_text(&e, path)))
    }
}
/// What a long step says (log=, say=) and how far it is (step=: part, of how many, what). `&mut |_| {}` for none.
pub type Log<'a> = &'a mut dyn FnMut(&str);
pub type Step<'a> = &'a mut dyn FnMut(usize, usize, &str);

/// The port's folder (ROOT in the Python tools): VEKTA_ROOT when set (tests, a build out of the tree), else the first
/// folder above this program that has VERSION and tools/release/toolchain.json.
pub fn root() -> String {
    if let Ok(r) = std::env::var("VEKTA_ROOT")
        && !r.is_empty()
    {
        return abspath(&r);
    }
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut d = dirname(&realpath(&exe));
    loop {
        if isfile(&join2(&d, "VERSION")) && isfile(&crate::join!(&d, "tools", "release", "toolchain.json")) {
            return d;
        }
        let up = dirname(&d);
        if up == d || up.is_empty() {
            return dirname(&exe);
        }
        d = up;
    }
}

// ------------------------------------------------------------------------------------------------------------ text
/// str.splitlines()
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let end = i + c.len_utf8();
        match c {
            '\r' => {
                out.push(&s[start..i]);
                start = if it.peek().is_some_and(|x| x.1 == '\n') { it.next().unwrap().0 + 1 } else { end };
            }
            '\n' | '\x0b' | '\x0c' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                out.push(&s[start..i]);
                start = end;
            }
            _ => {}
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}
/// str.isspace(), for one character.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}
/// str.strip()
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}
/// The regular expressions' \w on text, any alphabet (regex-lite's is ASCII only). Vowel signs (Hindi, Thai) count
/// too, unlike in Python: a name with one more of them is another name.
pub fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}
/// Two characters that differ in case only, any alphabet (re.I; regex-lite's (?i) is ASCII only): also the Turkish i
/// with and without its dot, the long s and the final sigma.
pub fn same_letter(a: char, b: char) -> bool {
    let small = |c: char| {
        let mut up = c.to_uppercase();
        // a letter that is two in capitals (ß) keeps its own small one
        let one = up.next().filter(|_| up.next().is_none()).unwrap_or(c);
        one.to_lowercase().next()
    };
    a == b || small(a) == small(b) || a.to_uppercase().eq(b.to_uppercase())
}
/// " ".join(s.split())
pub fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------------------------------------------------ JSON
/// json.dumps(v): ", " and ": " between items, everything outside ASCII escaped.
pub fn dumps(v: &Value) -> String {
    let mut o = String::new();
    dump(v, None, 0, (", ", ": "), &mut o);
    o
}
/// json.dumps(v, separators=(",", ":"))
pub fn dumps_compact(v: &Value) -> String {
    let mut o = String::new();
    dump(v, None, 0, (",", ":"), &mut o);
    o
}
/// json.dumps(v, indent=n)
pub fn dumps_indent(v: &Value, n: usize) -> String {
    let mut o = String::new();
    dump(v, Some(n), 0, (",", ": "), &mut o);
    o
}
/// v with every object's keys in order (sort_keys=True), for any of the three above.
pub fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut k: Vec<_> = m.iter().collect();
            k.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(k.into_iter().map(|(a, b)| (a.clone(), sorted(b))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        _ => v.clone(),
    }
}
fn dump_str(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => *o += "\\\"",
            '\\' => *o += "\\\\",
            '\n' => *o += "\\n",
            '\r' => *o += "\\r",
            '\t' => *o += "\\t",
            '\x08' => *o += "\\b",
            '\x0c' => *o += "\\f",
            ' '..='~' => o.push(c),
            _ => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    *o += &format!("\\u{u:04x}");
                }
            }
        }
    }
    o.push('"');
}
fn dump(v: &Value, ind: Option<usize>, lvl: usize, sep: (&str, &str), o: &mut String) {
    let nl = |o: &mut String, l: usize| {
        if let Some(n) = ind {
            o.push('\n');
            o.extend(std::iter::repeat_n(' ', n * l));
        }
    };
    match v {
        Value::String(s) => dump_str(s, o),
        Value::Number(n) => {
            let s = n.to_string();
            *o += &s;
        }
        Value::Array(a) if a.is_empty() => *o += "[]",
        Value::Object(m) if m.is_empty() => *o += "{}",
        Value::Array(a) => {
            o.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    *o += sep.0;
                }
                nl(o, lvl + 1);
                dump(x, ind, lvl + 1, sep, o);
            }
            nl(o, lvl);
            o.push(']');
        }
        Value::Object(m) => {
            o.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    *o += sep.0;
                }
                nl(o, lvl + 1);
                dump_str(k, o);
                *o += sep.1;
                dump(x, ind, lvl + 1, sep, o);
            }
            nl(o, lvl);
            o.push('}');
        }
        _ => *o += &v.to_string(),
    }
}
/// Reading a dict the way the Python tools do (d.get(k) with a default), for the answers that are dicts there.
pub trait DictExt {
    /// The text under k, "" when it is missing or not text.
    fn text(&self, k: &str) -> &str;
    /// The whole number under k (a bool counts as 0 or 1), 0 when it is missing.
    fn int(&self, k: &str) -> i64;
    /// Python's truth of d.get(k): False for a missing key, None, "", 0, false and an empty list or dict.
    fn truthy(&self, k: &str) -> bool;
    fn set(&mut self, k: &str, v: impl Into<Value>);
}
impl DictExt for Dict {
    fn text(&self, k: &str) -> &str {
        self.get(k).and_then(Value::as_str).unwrap_or("")
    }
    fn int(&self, k: &str) -> i64 {
        match self.get(k) {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
            Some(Value::Bool(b)) => *b as i64,
            _ => 0,
        }
    }
    fn truthy(&self, k: &str) -> bool {
        match self.get(k) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(m)) => !m.is_empty(),
        }
    }
    fn set(&mut self, k: &str, v: impl Into<Value>) {
        self.insert(k.to_string(), v.into());
    }
}
/// str(v) for a value of an answer: text as it is, True and False as Python writes them.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Null => "None".into(),
        _ => dumps(v),
    }
}

// ------------------------------------------------------------------------------------------------------------ time
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}
impl DateTime {
    /// isoformat(timespec="seconds")
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", self.year, self.month, self.day, self.hour, self.min, self.sec)
    }
    /// The seconds since 1970 when this date and time are UTC: the other way round of `utc`.
    pub fn as_utc(&self) -> i64 {
        let (y, m) = (i64::from(self.year) - i64::from(self.month <= 2), i64::from(self.month));
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
        days * 86400 + i64::from(self.hour * 3600 + self.min * 60 + self.sec)
    }
    /// %Y%m%d-%H%M%S
    pub fn stamp(&self) -> String {
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", self.year, self.month, self.day, self.hour, self.min, self.sec)
    }
    /// %Y-%m-%d
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}
/// Seconds since 1970 as a UTC date and time.
pub fn utc(t: i64) -> DateTime {
    let (days, s) = (t.div_euclid(86400), t.rem_euclid(86400) as u32);
    let z = days + 719468; // civil_from_days (Howard Hinnant's algorithm, public domain)
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    DateTime {
        year: (yoe + era * 400 + i64::from(month <= 2)) as i32,
        month,
        day: (doy - (153 * mp + 2) / 5 + 1) as u32,
        hour: s / 3600,
        min: s / 60 % 60,
        sec: s % 60,
    }
}
/// Seconds since 1970 in the PC's own time zone (datetime.fromtimestamp).
pub fn local(t: i64) -> DateTime {
    #[cfg(unix)]
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let tt = t as libc::time_t;
        if !libc::localtime_r(&tt, &mut tm).is_null() {
            return DateTime {
                year: tm.tm_year + 1900,
                month: tm.tm_mon as u32 + 1,
                day: tm.tm_mday as u32,
                hour: tm.tm_hour as u32,
                min: tm.tm_min as u32,
                sec: tm.tm_sec as u32,
            };
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        let ft = ((t + 11_644_473_600) as u64).wrapping_mul(10_000_000);
        let ft = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let (mut a, mut b): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed();
        if FileTimeToSystemTime(&ft, &mut a) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &a, &mut b) != 0
        {
            return DateTime {
                year: b.wYear as i32,
                month: b.wMonth as u32,
                day: b.wDay as u32,
                hour: b.wHour as u32,
                min: b.wMinute as u32,
                sec: b.wSecond as u32,
            };
        }
    }
    utc(t)
}
pub fn time() -> i64 {
    epoch(std::time::SystemTime::now()) as i64
}
/// datetime.datetime.now()
pub fn now() -> DateTime {
    local(time())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Clearing a work folder never changes the player's file that has a second name there (a read-only package).
    #[test]
    fn a_hard_link_keeps_its_attributes() {
        let d = join2(&std::env::temp_dir().to_string_lossy(), &format!("py-rmtree-{}", std::process::id()));
        let (mine, work) = (join2(&d, "mine.pkg"), join2(&d, "work"));
        fs::create_dir_all(&work).unwrap();
        fs::write(&mine, "pkg").unwrap();
        let mode = |ro: bool| {
            let mut m = fs::metadata(&mine).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            m.set_readonly(ro);
            fs::set_permissions(&mine, m).unwrap();
        };
        mode(true);
        fs::hard_link(&mine, join2(&work, "game.pkg")).unwrap();
        rmtree(&work);
        assert!(fs::metadata(&mine).unwrap().permissions().readonly() && read_text(&mine).unwrap() == "pkg");
        mode(false);
        rmtree(&d);
        assert!(!exists(&d));
    }
    #[test]
    fn posix_paths() {
        for (p, want) in
            [("/a/../b//c/.", "/b/c"), ("", "."), ("../x/..", ".."), ("//a", "//a"), ("///a", "/a"), ("/..", "/")]
        {
            assert_eq!(posix::normpath(p), want, "{p}");
        }
        assert_eq!(posix::join("/a", "/b"), "/b");
        assert_eq!(posix::join("a/", "b"), "a/b");
        assert_eq!(posix::split("/a"), ("/".into(), "a".into()));
        assert_eq!(posix::split("/a/b/"), ("/a/b".into(), "".into()));
    }
    #[test]
    fn nt_paths() {
        for (p, want) in
            [("C:/a/../b", "C:\\b"), ("C:\\..\\x", "C:\\x"), ("\\\\s\\h\\a\\..", "\\\\s\\h\\"), ("a/b", "a\\b")]
        {
            assert_eq!(nt::normpath(p), want, "{p}");
        }
        assert_eq!(nt::join("C:\\a", "b"), "C:\\a\\b");
        assert_eq!(nt::join("C:\\a", "\\b"), "C:\\b");
        assert_eq!(nt::join("C:\\a", "D:x"), "D:x");
        assert_eq!(nt::join("C:", "x"), "C:x");
        assert_eq!(nt::split("C:\\a"), ("C:\\".into(), "a".into()));
        assert_eq!(nt::splitdrive("\\\\srv\\share\\x"), ("\\\\srv\\share".into(), "\\x".into()));
    }
    #[test]
    fn json_as_python() {
        let v = json!({"b": [1, 2.5, true, null], "a": "\u{e9}\u{1f600}\"", "e": {}, "f": []});
        assert_eq!(
            dumps(&v),
            "{\"b\": [1, 2.5, true, null], \"a\": \"\\u00e9\\ud83d\\ude00\\\"\", \"e\": {}, \"f\": []}"
        );
        assert_eq!(dumps_indent(&json!({"a": [1], "b": {}}), 2), "{\n  \"a\": [\n    1\n  ],\n  \"b\": {}\n}");
        assert_eq!(dumps(&sorted(&v)).find("\"a\""), Some(1));
    }
    #[test]
    fn text_and_time() {
        assert_eq!(splitlines("a\r\nb\n\nc\x0cd"), ["a", "b", "", "c", "d"]);
        assert_eq!(splitlines("a\n"), ["a"]);
        assert_eq!(utc(1_798_750_712).iso(), "2026-12-31T20:58:32");
        assert_eq!(utc(-1).iso(), "1969-12-31T23:59:59");
        for t in [0, -1, 951_782_400, 1_798_750_712, 4_107_542_399] {
            assert_eq!(utc(t).as_utc(), t);
        }
        assert_eq!(strip(" \x1f a b\u{a0}\n"), "a b");
        assert!(
            same_letter('É', 'é')
                && same_letter('İ', 'i')
                && same_letter('İ', 'ı')
                && same_letter('ẞ', 'ß')
                && !same_letter('ß', 's')
                && same_letter('Ü', 'ü')
                && !same_letter('e', 'é')
        );
        assert_eq!(repr("it's"), "\"it's\"");
    }
}
