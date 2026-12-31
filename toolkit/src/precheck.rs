//! tools/release/precheck.py: the PC exam before an install. What would stop the build on this PC, found in seconds and
//! before any download, each problem with one sentence that says what to do.
//!
//!     vekta precheck [--root DIR] [--work DIR] [--game PATH] [--need-bytes N] [--online] [--only ITEM,...]
//!
//! Prints, for each item, `item=<id> status=ok|warn|fail`, then `detail=<what was found>` and, when not ok,
//! `fix=<one sentence>`; the last line is `result=ok|warn|fail` (the worst item). Exit 0 for ok and warn, 1 for fail, 2
//! for bad arguments. The items (check_path and the functions after it say what each is about): path, space, memory,
//! cpu, vulkan; on Windows vcruntime and unpack; github only with --online; on Linux python and sdl2.
//! Reads only; writes nothing; no network but --online's one request.
use crate::proc::{Cmd, Env, In, getenv};
use crate::py::*;
use crate::{args, check_game_files, errln, firstrun, join, kzbuild, launch, outln, rpcs3_disc};
use std::time::Duration;

/// What the build writes into work/ (measured, docs/requirements.md: Windows 1.6 GB, Linux 1.3 GB), with the
/// toolchain's unpacked cache and room to spare. ASSUMPTION: the headroom (about 1 GB) is not measured.
const BUILD_BYTES: [u64; 2] = [5 * GIB / 2, 3 * GIB]; // Linux, Windows
/// Without --need-bytes: the build and the decrypted copies of the EBOOT and the archive (3.2 GB where Windows makes no
/// links; the setup program reserves 5.8 GB for the same).
const DEFAULT_BYTES: u64 = 6 * GIB;
const SPACE_MARGIN: u64 = GIB; // less than this beyond the need: warn
/// Below this much available memory the check fails. The build always runs at least one job, and one compile job peaks
/// at 0.9 to 1.1 GB (firstrun::JOB_MEMORY's 1.5 GB is a budget with room): between this and the budget it only warns.
const MEMORY_FLOOR: u64 = GIB;
/// firstrun.JOB_RESERVE: left to the system and the desktop while the build runs.
const JOB_RESERVE: u64 = 4 * GIB;
const PYTHON_MIN: (u32, u32) = (3, 10);
const VCRUNTIME: [&str; 3] = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"];
const VCREDIST_URL: &str = "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist";
const GITHUB_URL: &str = "https://github.com/";
const GITHUB_TIMEOUT: Duration = Duration::from_secs(5);
const ITEMS: [&str; 10] =
    ["path", "space", "memory", "cpu", "vulkan", "vcruntime", "unpack", "github", "python", "sdl2"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub item: &'static str,
    /// ok, warn or fail
    pub status: &'static str,
    pub detail: String,
    pub fix: String,
    /// The space item's numbers.
    pub need: Option<u64>,
    pub free: Option<u64>,
}
fn item(name: &'static str, status: &'static str, detail: impl AsRef<str>, fix: impl AsRef<str>) -> Item {
    let fix = if status == "ok" { String::new() } else { squash(fix.as_ref()) };
    Item { item: name, status, detail: squash(detail.as_ref()), fix, ..Item::default() }
}
fn gb(n: u64) -> String {
    format!("{:.1} GB", n as f64 / GIB as f64)
}

// ------------------------------------------------------------------------------------------------- the PC's answers
/// The answers of the system the exam reads. Each method is one question, so that the unit tests can give their own.
trait Facts {
    fn windows(&self) -> bool;
    /// An id of the drive (volume) the path is on: two paths with the same id share their free space.
    fn drive(&self, path: &str) -> String;
    /// How the player knows the drive: C: on Windows, the mount point on Linux.
    fn drive_name(&self, path: &str) -> String;
    fn free_bytes(&self, path: &str) -> Option<u64>;
    /// fixed, removable, network or unknown.
    fn drive_kind(&self, path: &str) -> &'static str;
    /// Whether the drive is mounted so that no program on it can start (Linux's noexec).
    fn noexec(&self, path: &str) -> bool;
    fn available_ram(&self) -> Option<u64>;
    fn jobs_for(&self, avail: u64) -> usize;
    fn cpu_need(&self) -> Option<u32>;
    fn cpu_level(&self, root: &str) -> Option<u32>;
    fn vulkan(&self) -> bool;
    fn vcruntime_missing(&self) -> Vec<&'static str>;
    /// Names of the tools that would try RPCS3's .7z, in order.
    fn unpack_tools(&self) -> Vec<String>;
    fn windows_build(&self) -> u32;
    /// None when GitHub answered, else the error's name.
    fn github(&self) -> Option<String>;
    /// The version of the Python that runs the lift, None when there is none.
    fn python_version(&self) -> Option<Vec<u32>>;
    fn sdl2(&self) -> bool;
    fn place_problems(&self, root: &str, work: &str) -> Vec<String>;
}
/// The path itself, else its nearest folder that exists (a work folder not made yet).
fn existing(path: &str) -> String {
    let mut p = abspath(path);
    while !exists(&p) {
        let up = dirname(&p);
        if up == p || up.is_empty() {
            break;
        }
        p = up;
    }
    p
}
#[cfg(unix)]
fn mount_point(path: &str) -> String {
    use std::os::unix::fs::MetadataExt;
    // os.path.ismount: on another device than the folder above it, or the root itself
    let top = |p: &str| {
        let above = std::fs::symlink_metadata(realpath(&join2(p, "..")));
        match (std::fs::symlink_metadata(p), above) {
            (Ok(a), Ok(b)) => !a.is_symlink() && (a.dev() != b.dev() || a.ino() == b.ino()),
            _ => false,
        }
    };
    let mut p = abspath(path);
    while !top(&p) {
        let up = dirname(&p);
        if up == p {
            break;
        }
        p = up;
    }
    p
}
/// This PC.
struct Pc {
    env: Env,
}
impl Facts for Pc {
    fn windows(&self) -> bool {
        WINDOWS
    }
    fn drive(&self, path: &str) -> String {
        let p = existing(path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(&p).map_or(p, |m| m.dev().to_string())
        }
        #[cfg(windows)]
        self.drive_name(&p)
    }
    fn drive_name(&self, path: &str) -> String {
        let p = existing(path);
        #[cfg(unix)]
        {
            mount_point(&p)
        }
        #[cfg(windows)]
        {
            let d = splitdrive(&p).0.to_uppercase();
            if d.is_empty() { p } else { d }
        }
    }
    fn free_bytes(&self, path: &str) -> Option<u64> {
        disk_free(&existing(path)).ok()
    }
    #[cfg(windows)]
    fn drive_kind(&self, path: &str) -> &'static str {
        match crate::win::drive_type(&splitdrive(&existing(path)).0) {
            2 => "removable",
            4 => "network",
            _ => "fixed",
        }
    }
    #[cfg(unix)]
    fn drive_kind(&self, path: &str) -> &'static str {
        use std::os::unix::fs::MetadataExt;
        let p = existing(path);
        let mp = mount_point(&p);
        let mounts = crate::intake::mounts("/proc/self/mounts");
        let fs_type = mounts.iter().find(|m| m.1 == mp).map_or("", |m| &m.2);
        if ["nfs", "nfs4", "cifs", "smb3", "sshfs", "fuse.sshfs"].contains(&fs_type) {
            return "network";
        }
        if let Ok(m) = std::fs::metadata(&p) {
            let dir = realpath(&format!("/sys/dev/block/{}:{}", libc::major(m.dev() as _), libc::minor(m.dev() as _)));
            for d in [&dir, &dirname(&dir)] {
                // a partition's disk is its parent
                if read_text(&join2(d, "removable")).is_ok_and(|t| t.trim() == "1") {
                    return "removable";
                }
            }
        }
        // where desktops mount USB drives
        if mp.starts_with("/media/") || mp.starts_with("/run/media/") { "removable" } else { "fixed" }
    }
    fn noexec(&self, path: &str) -> bool {
        #[cfg(unix)]
        unsafe {
            let Ok(c) = std::ffi::CString::new(existing(path)) else { return false };
            let mut st: libc::statvfs = std::mem::zeroed();
            libc::statvfs(c.as_ptr(), &mut st) == 0 && st.f_flag & libc::ST_NOEXEC != 0
        }
        #[cfg(windows)]
        {
            let _ = path;
            false
        }
    }
    fn available_ram(&self) -> Option<u64> {
        firstrun::available_ram()
    }
    fn jobs_for(&self, avail: u64) -> usize {
        firstrun::jobs_for(Some(avail), firstrun::physical_cores())
    }
    fn cpu_need(&self) -> Option<u32> {
        kzbuild::cpu_required(&kzbuild::march(&self.env))
    }
    fn cpu_level(&self, root: &str) -> Option<u32> {
        let level = check_game_files::cpu_level(root);
        #[cfg(windows)]
        if level.is_none() {
            // PF_AVX2_INSTRUCTIONS_AVAILABLE (40): the CPUs with AVX2 have FMA and BMI2 too
            let avx2 = unsafe { windows_sys::Win32::System::Threading::IsProcessorFeaturePresent(40) } != 0;
            return Some(if avx2 { 3 } else { 2 });
        }
        level
    }
    fn vulkan(&self) -> bool {
        launch::vulkan_present()
    }
    fn vcruntime_missing(&self) -> Vec<&'static str> {
        let sys32 = join2(self.env.get("SystemRoot").unwrap_or("C:\\Windows"), "System32");
        VCRUNTIME.into_iter().filter(|n| !isfile(&join2(&sys32, n))).collect()
    }
    fn unpack_tools(&self) -> Vec<String> {
        let tools = rpcs3_disc::unpack_tools("rpcs3.7z", ".");
        tools.iter().filter(|t| isfile(&t[0])).map(|t| basename(&t[0])).collect()
    }
    fn windows_build(&self) -> u32 {
        #[cfg(windows)]
        {
            let key = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
            crate::win::reg_text(crate::win::HKLM, key, "CurrentBuildNumber", 0)
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0)
        }
        #[cfg(unix)]
        0
    }
    fn github(&self) -> Option<String> {
        let who = [("User-Agent", "project-vekta-precheck")];
        crate::https_open::urlopen(GITHUB_URL, &who, GITHUB_TIMEOUT).err().map(|e| e.name.to_string())
    }
    fn python_version(&self) -> Option<Vec<u32>> {
        let py = self.env.get("KZ_PY").filter(|p| !p.is_empty()).unwrap_or("python3");
        let (rc, out) = Cmd::new(&[py, "--version"])
            .stdin(In::Null)
            .merge()
            .session()
            .output(Some(Duration::from_secs(20)))
            .ok()?;
        (rc == 0).then(|| version_of(&String::from_utf8_lossy(&out))).flatten()
    }
    fn sdl2(&self) -> bool {
        has_library("libSDL2-2.0.so.0")
    }
    fn place_problems(&self, root: &str, work: &str) -> Vec<String> {
        check_game_files::place_problems(root, work)
    }
}
/// [3, 12, 1] of "Python 3.12.1", [3, 13, 0] of "Python 3.13.0rc1".
fn version_of(said: &str) -> Option<Vec<u32>> {
    let v = said.lines().find_map(|l| l.trim().strip_prefix("Python "))?;
    let part = |x: &str| x[..x.find(|c: char| !c.is_ascii_digit()).unwrap_or(x.len())].parse().ok();
    let v: Vec<u32> = v.trim().split('.').take(3).map_while(part).collect();
    (v.len() >= 2).then_some(v)
}
/// Whether the system has this 64-bit library for programs to open. It is looked for, not opened: the Linux program is a
/// static musl one, in which dlopen always fails. The places are ld.so's: LD_LIBRARY_PATH, its cache (what `ldconfig
/// -p` lists), then the usual library folders, for the systems that have no cache.
pub fn has_library(name: &str) -> bool {
    let path = getenv("LD_LIBRARY_PATH");
    if path.split([':', ';']).any(|d| !d.is_empty() && x86_64_library(&join2(d, name))) {
        return true;
    }
    for ldconfig in ["/sbin/ldconfig", "/usr/sbin/ldconfig", "ldconfig"] {
        let run = Cmd::new(&[ldconfig, "-p"]).stdin(In::Null).merge().output(Some(Duration::from_secs(10)));
        if let Ok((0, out)) = run {
            let list = String::from_utf8_lossy(&out);
            let ours = list.lines().filter_map(|l| l.trim().split_once(" => ").filter(|x| x.0.starts_with(name)));
            if ours.into_iter().any(|(_, p)| x86_64_library(p)) {
                return true;
            }
            break;
        }
    }
    const FOLDERS: [&str; 7] = [
        "/lib/x86_64-linux-gnu",
        "/usr/lib/x86_64-linux-gnu",
        "/lib64",
        "/usr/lib64",
        "/lib",
        "/usr/lib",
        "/usr/local/lib",
    ];
    FOLDERS.iter().any(|d| x86_64_library(&join2(d, name)))
}
/// An ELF file for x86-64: a 32-bit library of the same name does not open in the game.
fn x86_64_library(p: &str) -> bool {
    isfile(p) && head(p, 20).is_ok_and(|h| h.len() == 20 && h.starts_with(b"\x7fELF\x02") && h[18..20] == [62, 0])
}

// ---------------------------------------------------------------------------------------------------------- items
/// The port folder, its work folder and the game: [ ] or ; in the path (CMake stops on them), inside OneDrive (it locks
/// the build's files), a PC clock behind the port's files (check-game-files' place_problems, #84, #193), on Linux a
/// drive mounted noexec (fail), and a removable or network drive (warn: a drive letter that changes moves the install,
/// #193; the game on one is copied first by the install). Spaces and letters outside ASCII are fine since #84, #130,
/// #195 and #196: not checked.
fn check_path(f: &dyn Facts, root: &str, work: &str, game: Option<&str>) -> Item {
    type Said = Vec<(String, String)>; // (detail, fix)
    let (mut fails, mut warns): (Said, Said) = (vec![], vec![]);
    for line in f.place_problems(root, work) {
        let (d, fix) = if line.contains("OneDrive") {
            (
                "the port is inside OneDrive",
                "Move the port's folder out of OneDrive (for example to C:\\Games\\Project Vekta) and start it from \
                 there.",
            )
        } else if line.contains("clock") {
            (
                "the PC's clock is behind the port's files",
                "Set the PC's date and time right (on Windows: set the time automatically), then start again.",
            )
        } else {
            (
                "the port's folder path has [ ] or ;",
                "Move or unpack the port to a folder whose whole path has none of the characters [ ] ;.",
            )
        };
        fails.push((d.into(), fix.into()));
    }
    let mut no_exec = false;
    for (what, path) in [("port folder", root), ("work folder", work)] {
        if path.is_empty() {
            continue;
        }
        if !f.windows() && !no_exec && f.noexec(path) {
            // the bundled compiler and the built game both start from here (said once when both are on it)
            no_exec = true;
            fails.push((
                format!("the {what} is on a drive that does not let programs start (noexec: {})", f.drive_name(path)),
                "Unpack the port again on a drive that lets programs start, for example in your home folder, and \
                 start it from there."
                    .into(),
            ));
        }
        let kind = f.drive_kind(path);
        if kind == "removable" && !f.windows() {
            // a Steam Deck's SD card is the usual place: no drive letter to change, it only has to stay in
            warns.push((
                format!("the {what} is on a removable drive"),
                "The port is on a removable drive (an SD card or USB drive). Keep it connected while it builds and \
                 when you play."
                    .into(),
            ));
        } else if kind == "removable" || kind == "network" {
            warns.push((
                format!("the {what} is on a {kind} drive"),
                format!(
                    "Install the port on a fixed drive of this PC: a {kind} drive that is unplugged or gets another \
                     letter stops the build or moves the install."
                ),
            ));
        }
    }
    let details = |l: &[(String, String)]| l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join("; ");
    if let Some(first) = fails.first().map(|x| x.1.clone()) {
        fails.extend(warns);
        return item("path", "fail", details(&fails), first);
    }
    if let Some(first) = warns.first() {
        return item("path", "warn", details(&warns), &first.1);
    }
    match game.map(|g| f.drive_kind(g)) {
        Some(kind @ ("removable" | "network")) => item(
            "path",
            "ok",
            format!(
                "the game is on a {kind} drive: the install copies it into the port's folder first, keep the drive \
                 connected until then"
            ),
            "",
        ),
        _ => item("path", "ok", "no character the build refuses, not in OneDrive, on a fixed drive", ""),
    }
}
/// Free space on each drive against what the install writes there: the work folder's drive needs the build plus
/// need_bytes (what intake says the copy's route needs: the RPCS3 download, an extraction, the decrypted EBOOT and
/// archive); without need_bytes, DEFAULT_BYTES.
fn check_space(f: &dyn Facts, root: &str, work: &str, game: Option<&str>, need_bytes: Option<u64>) -> Item {
    struct Drive {
        id: String,
        name: String,
        need: u64,
        free: Option<u64>,
    }
    let need = need_bytes.map_or(DEFAULT_BYTES, |n| n.saturating_add(BUILD_BYTES[f.windows() as usize]));
    let mut drives: Vec<Drive> = vec![];
    for (path, need) in [(work, need), (root, 0), (game.unwrap_or(""), 0)] {
        if path.is_empty() {
            continue;
        }
        let id = f.drive(path);
        match drives.iter_mut().find(|d| d.id == id) {
            Some(d) => d.need += need,
            None => drives.push(Drive { id, name: f.drive_name(path), need, free: f.free_bytes(path) }),
        }
    }
    let (mut worst, mut details, mut fix) = ("ok", vec![], String::new());
    for d in drives.iter().filter(|d| d.need > 0) {
        let Some(free) = d.free else {
            details.push(format!("{}: free space not known, about {} needed", d.name, gb(d.need)));
            continue;
        };
        details.push(format!("{}: {} free, about {} needed", d.name, gb(free), gb(d.need)));
        if free < d.need {
            worst = "fail";
            fix = format!(
                "Free at least {} on {} (or choose a folder on another drive), then start again.",
                gb(d.need - free),
                d.name
            );
        } else if free < d.need.saturating_add(SPACE_MARGIN) && worst == "ok" {
            worst = "warn";
            fix = format!(
                "Free some more space on {}: the install needs about {} and leaves little.",
                d.name,
                gb(d.need)
            );
        }
    }
    let said = if details.is_empty() { "nothing to write".into() } else { details.join("; ") };
    let mut out = item("space", worst, said, fix);
    // the numbers the install's confirmation shows (oneq): the work folder's drive, the first one looked at
    if let Some(mine) = drives.first().filter(|_| !work.is_empty()) {
        out.need = Some(mine.need);
        out.free = mine.free;
    }
    out
}
/// Available memory per compile job (#209, #212): fail below MEMORY_FLOOR, warn when the build gets one job only.
fn check_memory(f: &dyn Facts) -> Item {
    let Some(avail) = f.available_ram() else {
        return item("memory", "ok", "available memory not known: the build runs a few jobs at a time", "");
    };
    let jobs = f.jobs_for(avail);
    let detail = format!("{} available, {jobs} compile job{}", gb(avail), if jobs == 1 { "" } else { "s" });
    if avail < MEMORY_FLOOR {
        let fix = format!(
            "Close other programs (browsers, games, launchers) to free memory, at least {}, then start again.",
            gb(MEMORY_FLOOR)
        );
        return item("memory", "fail", detail, fix);
    }
    if jobs == 1 && avail < JOB_RESERVE + firstrun::JOB_MEMORY {
        let fix = "Close other programs while the port builds: with this little free memory it builds one file at a \
                   time and takes longer.";
        return item("memory", "warn", detail, fix);
    }
    item("memory", "ok", detail, "")
}
/// The x86-64 level the build is made for (KZ_MARCH, default x86-64-v3: AVX2, FMA, BMI2; #133).
fn check_cpu(f: &dyn Facts, root: &str) -> Item {
    let Some(need) = f.cpu_need().filter(|n| *n > 0) else {
        return item("cpu", "ok", "the build is made for no particular x86-64 level (KZ_MARCH)", "");
    };
    let Some(have) = f.cpu_level(root) else {
        return item("cpu", "ok", format!("not checked here (the build needs x86-64-v{need})"), "");
    };
    if have >= need {
        return item("cpu", "ok", format!("x86-64-v{have} (the build needs x86-64-v{need})"), "");
    }
    let needs = check_game_files::CPU_NEEDS.iter().find(|n| n.0 == need).map_or("", |n| n.1);
    item(
        "cpu",
        "fail",
        format!("x86-64-v{have}, the build needs x86-64-v{need} ({needs})"),
        format!("This processor is older than the release needs ({needs}); Project Vekta cannot run on this PC."),
    )
}
/// A Vulkan loader opens (else checked only when the game starts, #131): warn, the build does not need it.
fn check_vulkan(f: &dyn Facts) -> Item {
    if f.vulkan() {
        return item("vulkan", "ok", "a Vulkan loader opens", "");
    }
    item(
        "vulkan",
        "warn",
        "no Vulkan loader (vulkan-1.dll, libvulkan.so.1): the port builds, the game will not start",
        "Install or update your graphics card's driver (on Linux, your distribution's Vulkan driver, such as Mesa's for \
         AMD and Intel) before playing.",
    )
}
/// Windows: the Visual C++ 2015-2022 runtime RPCS3 needs, in System32 (#136; it cannot ship with the port, #94).
fn check_vcruntime(f: &dyn Facts) -> Item {
    let missing = f.vcruntime_missing();
    if missing.is_empty() {
        return item("vcruntime", "ok", "the Visual C++ runtime RPCS3 needs is installed", "");
    }
    item(
        "vcruntime",
        "warn",
        format!("missing from System32: {} (RPCS3 then stops with 0xC0000135)", missing.join(", ")),
        format!("Install Microsoft's Visual C++ 2015-2022 runtime (x64) from {VCREDIST_URL}, then start again."),
    )
}
/// Windows: how the official RPCS3's .7z download would be unpacked (#202, #203). Report only, always ok.
fn check_unpack(f: &dyn Facts) -> Item {
    let how = if f.unpack_tools().iter().any(|t| t.to_lowercase() == "7z.exe") {
        "an installed 7-Zip"
    } else if f.windows_build() >= 22000 {
        "Windows' own tar (Windows 11)"
    } else {
        "7-Zip's own 7zr.exe, downloaded with RPCS3 (Windows 10 without 7-Zip, #202)"
    };
    item("unpack", "ok", format!("the RPCS3 download is unpacked with {how}"), "")
}
/// Only when the install needs a download and is about to start: GitHub answers in a few seconds (docs/PRIVACY.md "What
/// goes online").
fn check_github(f: &dyn Facts) -> Item {
    match f.github() {
        None => item("github", "ok", "GitHub answers", ""),
        Some(err) => item(
            "github",
            "warn",
            format!("GitHub did not answer ({err}); the install downloads from it"),
            "Check the internet connection (and that no firewall or antivirus blocks Python), then press Install again.",
        ),
    }
}
/// Linux: the Python the lift runs with (KZ_PY, else python3), 3.10 or newer: ps3recomp's tools need it.
fn check_python(f: &dyn Facts) -> Item {
    let (min, v) = (PYTHON_MIN, f.python_version());
    let text = v.as_ref().map(|v| v.iter().map(u32::to_string).collect::<Vec<_>>().join("."));
    if v.is_some_and(|v| (v[0], v[1]) >= min) {
        return item("python", "ok", format!("Python {}", text.unwrap_or_default()), "");
    }
    let found = text.map_or("no Python found".into(), |t| format!("Python {t}"));
    item(
        "python",
        "fail",
        format!("{found}, the build needs {}.{} or newer", min.0, min.1),
        "Install Python 3.10 or newer from your distribution's packages (Ubuntu 22.04, Debian 12, Fedora 35, SteamOS 3 \
         and later have it), then start again.",
    )
}
/// Linux: the system's SDL2, which the game opens: warn, the build does not need it.
fn check_sdl2(f: &dyn Facts) -> Item {
    if f.sdl2() {
        return item("sdl2", "ok", "the system's SDL2 opens", "");
    }
    item(
        "sdl2",
        "warn",
        "no libSDL2-2.0.so.0: the port builds, the game will not start",
        "Install SDL2 from your distribution's packages (Debian and Ubuntu: libsdl2-2.0-0, Fedora: SDL2, Arch: sdl2) \
         before playing.",
    )
}

/// Every item that applies to this system, in ITEMS' order.
pub fn check(root: &str, work: &str, game: Option<&str>, need_bytes: Option<u64>, online: bool) -> Vec<Item> {
    check_with(&Pc { env: Env::os() }, root, work, game, need_bytes, online, &[])
}
/// only: the items to run, all of them when it is empty.
fn check_with(
    f: &dyn Facts,
    root: &str,
    work: &str,
    game: Option<&str>,
    need_bytes: Option<u64>,
    online: bool,
    only: &[&str],
) -> Vec<Item> {
    let game = game.filter(|g| !g.is_empty());
    let win = f.windows();
    let run = |name: &str| match name {
        "path" => Some(check_path(f, root, work, game)),
        "space" => Some(check_space(f, root, work, game, need_bytes)),
        "memory" => Some(check_memory(f)),
        "cpu" => Some(check_cpu(f, root)),
        "vulkan" => Some(check_vulkan(f)),
        "vcruntime" if win => Some(check_vcruntime(f)),
        "unpack" if win => Some(check_unpack(f)),
        "github" if online => Some(check_github(f)),
        "python" if !win => Some(check_python(f)),
        "sdl2" if !win => Some(check_sdl2(f)),
        _ => None,
    };
    ITEMS.iter().filter(|n| only.is_empty() || only.contains(n)).filter_map(|n| run(n)).collect()
}
fn result(items: &[Item]) -> &'static str {
    ["fail", "warn"].into_iter().find(|s| items.iter().any(|i| i.status == *s)).unwrap_or("ok")
}
fn lines(items: &[Item]) -> Vec<String> {
    let mut out = vec![];
    for i in items {
        out.push(format!("item={} status={}", i.item, i.status));
        out.push(format!("detail={}", i.detail));
        if !i.fix.is_empty() {
            out.push(format!("fix={}", i.fix));
        }
    }
    out.push(format!("result={}", result(items)));
    out
}

pub fn main(argv: &[String]) -> i32 {
    let spec =
        args::Spec::new("vekta precheck", "The PC exam before an install: what would stop the build on this PC.")
            .opt("--root", "the port's folder (default: this tree)")
            .opt("--work", "its work folder (default: KZ_WORK, else ROOT/work)")
            .opt("--game", "the player's copy (a folder or a file), for its drive")
            .opt("--need-bytes", "bytes the copy's route writes into the work folder (intake's need_bytes)")
            .int()
            .flag("--online", "the install needs a download and is about to start: also check that GitHub answers")
            .opt(
                "--only",
                "comma-separated items to run: path,space,memory,cpu,vulkan,vcruntime,unpack,github,python,sdl2",
            );
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let given = |k: &str| a.get(k).filter(|v| !v.is_empty());
    let only: Vec<&str> = a
        .get("--only")
        .unwrap_or("")
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .collect();
    let bad: Vec<&str> = only.iter().copied().filter(|x| !ITEMS.contains(x)).collect();
    if !bad.is_empty() {
        errln!("precheck: unknown item {}", bad.join(", "));
        return 2;
    }
    let need = a.int("--need-bytes");
    if need.is_some_and(|n| n < 0) {
        errln!("precheck: --need-bytes must be 0 or more");
        return 2;
    }
    let root = a.get("--root").map_or_else(root, abspath);
    let work = match given("--work").map(String::from).or(Some(getenv("KZ_WORK")).filter(|w| !w.is_empty())) {
        Some(w) => abspath(&w),
        None => join!(&root, "work"),
    };
    let game = given("--game").map(abspath);
    let pc = Pc { env: Env::os() };
    let items = check_with(&pc, &root, &work, game.as_deref(), need.map(|n| n as u64), a.has("--online"), &only);
    outln!("{}", lines(&items).join("\n"));
    i32::from(result(&items) == "fail")
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A healthy PC unless a case changes one answer.
    #[derive(Clone)]
    struct Fake {
        windows: bool,
        free: Option<u64>,
        kind: fn(&str) -> &'static str,
        noexec: &'static [&'static str],
        ram: Option<u64>,
        jobs: usize,
        cpu: Option<u32>,
        need: Option<u32>,
        vulkan: bool,
        missing: Vec<&'static str>,
        tools: Vec<String>,
        build: u32,
        github: Option<String>,
        py: Option<Vec<u32>>,
        sdl2: bool,
        places: Vec<String>,
    }
    fn pc() -> Fake {
        Fake {
            windows: false,
            free: Some(100 * GIB),
            kind: |_| "fixed",
            noexec: &[],
            ram: Some(16 * GIB),
            jobs: 8,
            cpu: Some(3),
            need: Some(3),
            vulkan: true,
            missing: vec![],
            tools: vec!["tar.exe".into()],
            build: 22631,
            github: None,
            py: Some(vec![3, 12, 1]),
            sdl2: true,
            places: vec![],
        }
    }
    impl Facts for Fake {
        fn windows(&self) -> bool {
            self.windows
        }
        fn drive(&self, path: &str) -> String {
            path.chars().take(2).collect()
        }
        fn drive_name(&self, path: &str) -> String {
            if self.windows { "C:".into() } else { self.drive(path) }
        }
        fn free_bytes(&self, _: &str) -> Option<u64> {
            self.free
        }
        fn drive_kind(&self, path: &str) -> &'static str {
            (self.kind)(path)
        }
        fn noexec(&self, path: &str) -> bool {
            self.noexec.contains(&path)
        }
        fn available_ram(&self) -> Option<u64> {
            self.ram
        }
        fn jobs_for(&self, _: u64) -> usize {
            self.jobs
        }
        fn cpu_need(&self) -> Option<u32> {
            self.need
        }
        fn cpu_level(&self, _: &str) -> Option<u32> {
            self.cpu
        }
        fn vulkan(&self) -> bool {
            self.vulkan
        }
        fn vcruntime_missing(&self) -> Vec<&'static str> {
            self.missing.clone()
        }
        fn unpack_tools(&self) -> Vec<String> {
            self.tools.clone()
        }
        fn windows_build(&self) -> u32 {
            self.build
        }
        fn github(&self) -> Option<String> {
            self.github.clone()
        }
        fn python_version(&self) -> Option<Vec<u32>> {
            self.py.clone()
        }
        fn sdl2(&self) -> bool {
            self.sdl2
        }
        fn place_problems(&self, _: &str, _: &str) -> Vec<String> {
            self.places.clone()
        }
    }
    fn run(f: &Fake) -> Vec<Item> {
        check_with(f, "/g/Vekta", "/g/Vekta/work", None, None, false, &[])
    }
    fn one(f: &Fake, name: &'static str) -> Item {
        let i = run(f).into_iter().find(|i| i.item == name).unwrap();
        assert!((i.status == "ok") == i.fix.is_empty(), "{i:?}");
        assert!(
            i.fix.is_empty() || (i.fix.ends_with('.') && i.fix.len() > 20),
            "a sentence that says what to do: {i:?}"
        );
        i
    }
    #[test]
    fn healthy() {
        let l = run(&pc());
        assert_eq!(
            l.iter().map(|i| i.item).collect::<Vec<_>>(),
            ["path", "space", "memory", "cpu", "vulkan", "python", "sdl2"]
        );
        assert_eq!(result(&l), "ok", "{l:?}");
        let l = run(&Fake { windows: true, ..pc() });
        assert_eq!(l.iter().map(|i| i.item).collect::<Vec<_>>()[5..], ["vcruntime", "unpack"]);
        let l = check_with(&pc(), "/r", "/w", None, None, true, &["github", "space"]);
        assert_eq!(l.iter().map(|i| i.item).collect::<Vec<_>>(), ["space", "github"], "GitHub only when online");
        assert_eq!(
            lines(&[item("cpu", "fail", "x\n y", "Do this.")]),
            ["item=cpu status=fail", "detail=x y", "fix=Do this.", "result=fail"]
        );
    }
    #[test]
    fn places() {
        let usb = Fake { kind: |_| "removable", ..pc() };
        let i = one(&usb, "path");
        assert_eq!((i.status, i.fix.contains("letter")), ("warn", false), "a Steam Deck's SD card: keep it connected");
        let i = one(&Fake { windows: true, ..usb.clone() }, "path");
        assert!(i.status == "warn" && i.fix.starts_with("Install the port on a fixed drive"), "{i:?}");
        for (line, fix) in
            [("FAIL the path has [ ]", "[ ] ;"), ("FAIL in OneDrive", "OneDrive"), ("FAIL clock", "date and time")]
        {
            let i = one(&Fake { places: vec![line.into()], ..usb.clone() }, "path");
            assert!(i.status == "fail" && i.fix.contains(fix) && i.detail.contains("; the port folder is on"), "{i:?}");
        }
        let i = one(&Fake { noexec: &["/g/Vekta", "/g/Vekta/work"], ..pc() }, "path");
        assert_eq!((i.status, i.detail.matches("noexec").count()), ("fail", 1), "said once");
        assert!(i.detail.contains("port folder") && i.fix.contains("home folder"));
        assert!(one(&Fake { noexec: &["/g/Vekta/work"], ..pc() }, "path").detail.contains("work folder"));
        assert_eq!(one(&Fake { windows: true, noexec: &["/g/Vekta"], ..pc() }, "path").status, "ok");
        let f = Fake { kind: |p| if p.starts_with("/m") { "removable" } else { "fixed" }, ..pc() };
        let i = check_path(&f, "/r", "/w", Some("/media/usb"));
        assert!(i.status == "ok" && i.detail.contains("copies it"), "{i:?}");
    }
    #[test]
    fn room() {
        let space = |free, need| check_space(&Fake { free, ..pc() }, "/r", "/w", Some("/g"), need);
        let i = space(Some(4 * GIB), None);
        assert_eq!((i.status, i.need, i.free), ("fail", Some(6 * GIB), Some(4 * GIB)));
        assert_eq!(i.fix, "Free at least 2.0 GB on /w (or choose a folder on another drive), then start again.");
        assert_eq!(space(Some(7 * GIB / 2), Some(GIB / 2)).status, "warn", "less than 1 GB spare");
        let i = space(Some(20 * GIB), Some(7 * GIB));
        assert_eq!((i.status, i.detail.as_str()), ("ok", "/w: 20.0 GB free, about 9.5 GB needed"));
        assert_eq!((space(None, None).status, space(Some(0), Some(u64::MAX)).status), ("ok", "fail"));
    }
    #[test]
    fn the_rest() {
        assert_eq!(one(&Fake { ram: Some(GIB * 9 / 10), jobs: 1, ..pc() }, "memory").status, "fail");
        let i = one(&Fake { ram: Some(5 * GIB), jobs: 1, ..pc() }, "memory");
        assert_eq!((i.status, i.detail.as_str()), ("warn", "5.0 GB available, 1 compile job"));
        assert_eq!(one(&Fake { ram: None, ..pc() }, "memory").status, "ok");
        assert_eq!(one(&Fake { cpu: Some(2), ..pc() }, "cpu").status, "fail");
        assert!(one(&Fake { cpu: None, ..pc() }, "cpu").detail.starts_with("not checked here"));
        assert!(one(&Fake { need: Some(0), ..pc() }, "cpu").detail.contains("no particular"));
        assert_eq!(one(&Fake { vulkan: false, ..pc() }, "vulkan").status, "warn");
        assert_eq!(one(&Fake { sdl2: false, ..pc() }, "sdl2").status, "warn");
        assert_eq!(
            one(&Fake { py: Some(vec![3, 9, 18]), ..pc() }, "python").detail,
            "Python 3.9.18, the build needs 3.10 or newer"
        );
        assert_eq!(one(&Fake { py: None, ..pc() }, "python").status, "fail");
        let i = check_github(&Fake { github: Some("URLError".into()), ..pc() });
        assert_eq!((i.status, i.detail.contains("(URLError)")), ("warn", true));
        let win = Fake { windows: true, build: 19045, missing: vec!["msvcp140.dll"], ..pc() };
        assert!(one(&win, "vcruntime").fix.contains(VCREDIST_URL));
        assert!(one(&win, "unpack").detail.contains("7zr.exe"));
        assert!(
            one(&Fake { tools: vec!["7Z.exe".into()], ..win.clone() }, "unpack").detail.contains("an installed 7-Zip")
        );
        assert!(one(&Fake { build: 22000, ..win }, "unpack").detail.contains("Windows 11"));
    }
    #[test]
    fn this_pc() {
        assert_eq!(version_of("Python 3.13.0rc1\n"), Some(vec![3, 13, 0]));
        assert_eq!(version_of("warning\nPython 3.12.1+"), Some(vec![3, 12, 1]));
        assert_eq!((version_of("Python"), version_of("Python x.y")), (None, None));
        let t = crate::rpcs3_disc::tests::Tmp::new();
        let f = Pc { env: Env::default() };
        assert_eq!(f.drive(&t.0), f.drive(&t.p("not/made/yet")));
        assert!(f.free_bytes(&t.p("not/made/yet")).is_some() && !exists(&t.p("not")));
        assert!(!x86_64_library(&t.write("libSDL2-2.0.so.0", "INPUT(x)")));
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert!(x86_64_library(&std::env::current_exe().unwrap().to_string_lossy()));
            assert_eq!(f.drive_name("/proc/self"), "/proc");
        }
    }
}
