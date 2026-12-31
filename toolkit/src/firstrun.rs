//! tools/release/firstrun.py: the first run. Checks the player's own files, then lifts and builds the port on their
//! machine, as one command with one progress bar, and remembers where the files are.
//!
//!     vekta firstrun [--game DIR] [--eboot FILE] [--psarc FILE] [--dlss accept|decline] [--jobs N] [--root DIR]
//!                    [--status-file FILE] [--stop-file FILE] [--bar] [--dry-run]
//!     vekta firstrun --rpcs3 [DIR] [other options]              the game from the player's RPCS3
//!     vekta firstrun --disc PATH [other options]                the game from the disc, no RPCS3 installed
//!     vekta firstrun --copy PATH [--rap FILE] [other options]   any copy: intake says what it is
//!     vekta firstrun --interactive [--rpcs3 DIR] [other options]   one question: "Where is your game?" (`vekta run`)
//!     vekta firstrun --remove-desktop
//!     vekta firstrun --save-paths [--game DIR] [--eboot FILE] ...  (the Windows setup program)
//!
//! After Project Pyrrhus's and Project Helghast's tools/release/firstrun.py (undecuple, MIT): the table of steps with
//! weights and done-markers, the PROGRESS / RESULT / REASON lines, the status and stop files, the job count from free
//! memory and the log with the home folder taken out are theirs. The steps are ours.
//!
//! The paths: each one from its option, else the environment (the KZ_* variables of tools/env.sh), else the last run's
//! work/paths.env, else the defaults under Game/. Once the check passes they are written to work/paths.env, which
//! kzbuild and tools/env.sh read.
//!
//! --copy, --disc and --rpcs3 make the decrypted files in work/prep first (intake, rpcs3_disc, rpcs3_import) and save
//! their paths. Before them the PC check runs (precheck): a failed item stops the run there with its fix as the REASON
//! (RESULT ok=0 step=precheck), a warning goes to the log. Its GitHub item runs only when this run downloads the
//! official RPCS3 (docs/PRIVACY.md).
//!
//! The steps, each a child process of this program (or of a source clone's Python), each skipped when its marker in
//! work/.firstrun says its inputs have not changed and that what it made is still there as it left it (the sources'
//! count and size; since 0.8.2):
//!   check     check-game-files (every run; a missing or different required file stops here, and so does a CPU below the
//!             x86-64 level the build is made for, which ends --interactive without asking again). See before_check
//!   venv      work/venv with CMake, Ninja and ps3recomp's Python packages (a source clone on Linux with the system's
//!             compilers only: not on Windows nor with KZ_LINUX_TOOLCHAIN=pinned)
//!   patch     work/ps3recomp-patched: ps3recomp at its pinned commit with port/patches, by a source clone's
//!             tools/kzbuild.py (a release folder ships the patched tree)
//!   lift      work/lift: the game's code as C++ (kzbuild lift)
//!   vfs       work/vfs: the folder the game runs from (kzbuild vfs; saves and settings there are kept)
//!   dlss      only when the player accepted NVIDIA's DLSS SDK licence (--dlss accept, or a yes to --interactive's
//!             question; the choice is kept in work/dlss-choice): fetch-toolchain --set dlss-sdk. Declined or never
//!             answered: no download, no DLSS
//!   compile   work/build/KZ1HD, on Windows work/build-win/KZ1HD.exe (kzbuild build; every run: Ninja itself skips what
//!             is up to date). See before_compile
//!   data      kzbuild data (every run). With the decrypted data_ps3.psarc already there: nothing
//!   stamp     work/build-stamp.json: the version, the patch set and the inputs this build was made from
//!
//! The markers, the fingerprints in them, the stamp, paths.env and dlss-choice are the Python tool's to the byte, so an
//! install goes on with either of the two (TOOL_IDS says what a fingerprint holds in a package without the .py files).
//!
//! Output: the steps' own lines, and PROGRESS step=i/n name=.. done=.. total=.. elapsed=s pct=..; at the end
//! RESULT ok=1|0 step=<the step that stopped it, or -> elapsed=s, with REASON <text> lines before a RESULT ok=0. --bar
//! prints one console progress bar instead (the lines still go to the log). The log is work/logs/firstrun-<time>.log
//! (the last five are kept), with the home folder written as ~. Exit 0 = built, 1 = a step failed, 2 = bad arguments,
//! 130 = stopped (Ctrl+C or the stop file): the next run resumes at that step.
use crate::args::{Args, Spec};
use crate::oneq::{self, Choice, ChoiceKind, Ui};
use crate::proc::{Cmd, Env, Out, code_text, getenv, myself, quote, which};
use crate::py::*;
use crate::py::{Log as Say, Step as Files};
use crate::{edition, errln, install_record, intake, join, outln, precheck, rpcs3_disc, rpcs3_import, stop};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

const MARKER_DIR: &str = ".firstrun";
const PATHS_FILE: &str = "paths.env";
/// work/paths.env's record of the port folder it was written in (read_paths_root).
const ROOT_LINE: &str = "# root: ";
const KEEP_LOGS: usize = 5;
const REASON_MAX: usize = 900;
/// How long Runner::status retries the RESULT line (Windows sharing violations), and any other line.
const STATUS_RESULT_WAIT: Duration = Duration::from_secs(10);
const STATUS_WAIT: Duration = Duration::from_millis(500);
/// How long a stopped step has to end by itself.
const STOP_GRACE: Duration = Duration::from_secs(10);
const DLSS_CHOICE: &str = "dlss-choice";
const DLSS_SET: &str = "dlss-sdk";
pub const DLSS_LICENSE_URL: &str = "https://github.com/NVIDIA/DLSS/blob/v310.9.16/LICENSE.txt";
/// The player's files: (option, variable, default under the root); tools/env.sh has the same defaults.
const INPUTS: [(&str, &str, [&str; 2]); 3] = [
    ("game", "KZ_GAME", ["Game", "NPUA80856"]),
    ("eboot", "KZ_EBOOT", ["Game", "EBOOT.elf"]),
    ("psarc", "KZ_PSARC", ["Game", "data_ps3.psarc"]),
];

fn h16(b: impl AsRef<[u8]>) -> String {
    sha256_hex(b.as_ref())[..16].to_string()
}
/// FNV-1a, as a constant: the sources below are hashed when this program is compiled and are not in it.
#[allow(long_running_const_eval)]
const fn source_id(b: &[u8]) -> u64 {
    let (mut h, mut i) = (0xcbf2_9ce4_8422_2325u64, 0);
    while i < b.len() {
        h = (h ^ b[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    h
}
/// The Python tools whose own bytes are in a step's fingerprint, so that a changed tool redoes its step, each with the
/// module that does its work here.
///
/// While the .py file is in the tree its bytes are what counts, as in Python: an install changes hands with every step
/// still done, and the two sides must change together anyway (toolkit/PORTING.md). In a package without it, the
/// module's own source stands there: its hash changes when the module does, and only the steps that module does are done
/// again. This program's version would miss a fix between two releases, and a hash of the whole program would lift and
/// link the game folder again after a new sentence in the launcher.
#[allow(long_running_const_eval)]
const TOOL_IDS: [(&str, u64); 3] = [
    ("tools/kzbuild.py", source_id(include_bytes!("kzbuild.rs"))),
    ("tools/psarc_ls.py", source_id(include_bytes!("psarc.rs"))),
    ("tools/edition_map.py", source_id(include_bytes!("edition.rs"))),
];
/// One hash of the named files and folders under root (relative path and content), in a fixed order; a missing one
/// counts as missing, so adding it changes the hash.
fn tree_hash(root: &str, rels: &[&str]) -> Res<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for rel in rels {
        let p = join!(root, rel);
        let mut files = vec![];
        if isfile(&p) {
            files.push(p);
        } else if isdir(&p) {
            files = walk(&p).iter().flat_map(|(d, _, fs)| fs.iter().map(move |f| join2(d, f))).collect();
            files.sort();
        }
        if files.is_empty() {
            match TOOL_IDS.iter().find(|t| t.0 == *rel) {
                Some((_, id)) => h.update(format!("vekta {rel} {id:016x}\n")),
                None => h.update(format!("missing {rel}\n")),
            }
        }
        for f in files {
            let name = relpath(&f, root).unwrap_or_else(|| f.clone());
            h.update(name.replace(SEP, "/") + "\0");
            h.update(Sha256::digest(fs::read(&f).at_open(&f)?));
        }
    }
    Ok(hex(&h.finalize())[..16].to_string())
}
/// A file's identity without reading it: its real path, size and mtime ("" when it is not there). The check step hashes
/// the files; this only notices that the player pointed at another one, or replaced it. A folder (the game's) is its
/// real path alone: its size and mtime change with any file added beside the game (#213), and what in it the steps read
/// is named on its own (PARAM.SFO).
fn file_id(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    match (getsize(path), getmtime(path)) {
        _ if isdir(path) => realpath(path),
        (Ok(size), Ok(mtime)) => format!("{}:{size}:{}", realpath(path), mtime as i64),
        _ => String::new(),
    }
}

// -------------------------------------------------------------------------------------------------------- context
struct Ctx {
    root: String,
    /// option name -> path (INPUTS)
    paths: Dict,
    jobs: usize,
    work: String,
    /// "accept" or "decline"; None: never answered, no DLSS.
    dlss: Option<String>,
    /// This run's options, for the install record's copy kind.
    argv: Vec<String>,
    /// `part`'s answers, one for each run.
    cache: BTreeMap<&'static str, String>,
    /// The steps that run the tree's Python tools (kzbuild, check-game-files, fetch-toolchain): only for the tests, which
    /// have stand-ins there. No made-up file passes the real check.
    tree_tools: Vec<String>,
}
impl Ctx {
    fn new(root: &str, work: &str, paths: Dict) -> Ctx {
        let (root, work) = (root.to_string(), work.to_string());
        Ctx { root, paths, jobs: 1, work, dlss: None, argv: vec![], cache: BTreeMap::new(), tree_tools: vec![] }
    }
    /// DLSS is built in only when the player accepted its licence, and never with the pinned Linux toolchain.
    fn dlss_on(&self) -> bool {
        self.dlss.as_deref() == Some("accept") && dlss_unavailable(&Env::os()).is_none()
    }
    fn w(&self, rel: &str) -> String {
        rel.split('/').fold(self.work.clone(), |p, n| join2(&p, n))
    }
    fn env(&self) -> Env {
        let mut e = Env::os();
        for (name, var, _) in INPUTS {
            if self.paths.truthy(name) {
                e.set(var, self.paths.text(name));
            }
        }
        e.set("KZ_WORK", self.work.as_str());
        if self.dlss_on() {
            e.set("KZ_DLSS_SDK", join!(self.w("toolchain-cache"), DLSS_SET));
        } else {
            e.remove("KZ_DLSS_SDK");
        }
        e.set("KZ_JOBS", self.jobs.to_string());
        e.set("PYTHONUNBUFFERED", "1");
        // the steps work on this tree: Python ran the tools that are in it
        e.set("VEKTA_ROOT", self.root.as_str());
        e
    }
    /// The Python that stands where firstrun.py had its own (sys.executable): KZ_PY when it is set, else the package's
    /// (Windows), else python3 on PATH.
    fn python(&self) -> String {
        let given = getenv("KZ_PY");
        if !given.is_empty() {
            return given;
        }
        let own = join!(self.w("toolchain-cache"), "python", "python.exe");
        if WINDOWS && isfile(&own) {
            return own;
        }
        which("python3").or_else(|| if WINDOWS { which("python") } else { None }).unwrap_or("python3".into())
    }
    /// sys.version's first word of that Python, "" with none.
    fn python_version(&self) -> String {
        let c = Cmd::new(&[self.python().as_str(), "--version"]).no_window().merge();
        let out = c.output(Some(Duration::from_secs(30))).map(|r| r.1).unwrap_or_default();
        let text = String::from_utf8_lossy(&out).into_owned();
        text.strip_prefix("Python ").and_then(|v| v.split_whitespace().next()).unwrap_or("").to_string()
    }
    /// The inputs a step's marker depends on, as one hash per kind, computed once a run.
    fn part(&mut self, key: &'static str) -> Res<String> {
        if let Some(v) = self.cache.get(key) {
            return Ok(v.clone());
        }
        let r = &self.root;
        let ids = |names: &[&str]| {
            let mut d = Dict::new();
            for n in names {
                d.set(n, file_id(self.paths.text(n)));
            }
            d.set("sfo", file_id(&join!(self.paths.text("game"), "PARAM.SFO")));
            h16(dumps(&sorted(&Value::Object(d))))
        };
        let v = match key {
            "files" => ids(&["game", "eboot", "psarc"]),
            // "files" without the archive, which the data step makes after the lift
            "game" => ids(&["game", "eboot"]),
            "venv" => tree_hash(r, &["third_party/ps3recomp/requirements.txt"])? + &self.python_version(),
            "patch" => tree_hash(r, &["port/patches", "third_party/ps3recomp.pin", "tools/kzbuild.py"])? + &self.pin(),
            "lift" => tree_hash(
                r,
                &[
                    "tools/kzbuild.py",
                    "tools/extract_spu_modules.py",
                    "re/function_seeds.txt",
                    "re/eu",
                    "tools/edition_map.py",
                    "port/kz1hd/native",
                    "port/kz1hd/native_ppu",
                ],
            )?,
            "vfs" => tree_hash(r, &["tools/kzbuild.py", "tools/psarc_ls.py"])?,
            "dlss" => {
                h16(if self.dlss_on() { "True" } else { "False" }) + &tree_hash(r, &["tools/release/toolchain.json"])?
            }
            _ => return Err(Error::new("KeyError", repr(key))),
        };
        self.cache.insert(key, v.clone());
        Ok(v)
    }
    /// ps3recomp's commit: the source archive's third_party/ps3recomp.pin, else the submodule's HEAD.
    fn pin(&self) -> String {
        if let Ok(t) = read_text(&join!(&self.root, "third_party", "ps3recomp.pin")) {
            return strip(&t).to_string();
        }
        let sub = join!(&self.root, "third_party", "ps3recomp");
        let c = Cmd::new(&["git", "-C", &sub, "rev-parse", "HEAD"]).no_window().stderr(Out::Null);
        if let Ok((0, out)) = c.output(None) {
            return strip(&String::from_utf8_lossy(&out)).to_string();
        }
        // a release folder ships the patched tree, not the pin: its .patchset names both (issue #193's "unknown")
        read_patchset(&self.work).filter(|p| !p.is_empty()).unwrap_or("unknown".into())
    }
    fn fingerprint(&mut self, keys: &[&'static str]) -> Res<String> {
        let parts: Res<Vec<String>> = keys.iter().map(|k| self.part(k)).collect();
        Ok(h16(parts?.join("|")))
    }
    /// One of this program's tools as a step's command.
    fn tool(&self, name: &str, args: &[&str]) -> Vec<String> {
        let mut argv = myself(name);
        if self.tree_tools.iter().any(|t| t == name) {
            let rel = match name {
                "fetch-toolchain" => join!("release", "fetch_toolchain.py"),
                _ => format!("{name}.py"),
            };
            argv = vec![self.python(), join!(&self.root, "tools", rel)];
        }
        argv.extend(args.iter().map(|a| a.to_string()));
        argv
    }
}

/// Work a step does in this process: what it did, to say.
type Inside = fn(&mut Ctx) -> Res<Option<String>>;
struct Step {
    /// Short id, also the marker file's name.
    name: &'static str,
    /// What the bar shows.
    label: &'static str,
    /// Share of the whole bar.
    weight: f64,
    /// The command lines, run in order.
    commands: fn(&Ctx) -> Vec<Vec<String>>,
    /// The Ctx::part kinds its marker depends on.
    keys: &'static [&'static str],
    /// Run even when its marker says done.
    always: bool,
    /// "[x/y]" lines are its progress.
    ninja: bool,
    /// Before the commands.
    before: Option<Inside>,
    after: Option<fn(&mut Ctx) -> Res<()>>,
    /// What it makes; gone or changed, the step runs again.
    outputs: Option<fn(&Ctx) -> Vec<String>>,
}
const PLAIN: Step = Step {
    name: "",
    label: "",
    weight: 0.0,
    commands: |_| vec![],
    keys: &[],
    always: false,
    ninja: false,
    before: None,
    after: None,
    outputs: None,
};
/// Weights from the maintainer's run of a fresh v0.1.0 folder (2026-10-31, 16 threads): check 3 s, patch ~10 s, lift
/// 37 s, vfs 30 s, compile 109 s; the venv's pip about 15 s.
const TABLE: [Step; 9] = [
    Step {
        name: "check",
        label: "Checking your game files",
        weight: 2.0,
        commands: |c| vec![c.tool("check-game-files", &["--root", &c.root, "--work", &c.work])],
        always: true,
        before: Some(before_check),
        ..PLAIN
    },
    Step {
        name: "venv",
        label: "Installing the build tools",
        weight: 6.0,
        commands: cmd_venv,
        keys: &["venv"],
        ..PLAIN
    },
    Step {
        name: "patch",
        label: "Patching ps3recomp",
        weight: 5.0,
        commands: cmd_patch,
        keys: &["patch"],
        outputs: Some(|c| vec![c.w("ps3recomp-patched/.patchset"), c.w("ps3recomp-patched/libs")]),
        ..PLAIN
    },
    Step {
        name: "lift",
        label: "Translating the game's code",
        weight: 20.0,
        commands: |c| vec![c.tool("kzbuild", &["lift"])],
        keys: &["game", "patch", "lift"],
        outputs: Some(|c| {
            vec![c.w("lift/gen/eboot_id.h"), c.w("lift/gen"), c.w("lift/spu/spu_workloads.c"), c.w("lift/spu")]
        }),
        ..PLAIN
    },
    Step {
        name: "vfs",
        label: "Preparing the game folder",
        weight: 15.0,
        commands: |c| vec![c.tool("kzbuild", &["vfs"])],
        keys: &["files", "vfs"],
        // The EBOOT.elf the game is started with (a link to a file that is gone counts as missing). Without it the data
        // step has nothing to start and ended with "no game folder at work/vfs yet".
        outputs: Some(|c| vec![c.w("vfs/PS3_GAME/USRDIR/EBOOT.elf")]),
        ..PLAIN
    },
    Step {
        name: "dlss",
        label: "Downloading NVIDIA DLSS",
        weight: 3.0,
        commands: cmd_dlss,
        keys: &["dlss"],
        always: true,
        ..PLAIN
    },
    Step {
        name: "compile",
        label: "Compiling",
        weight: 51.0,
        commands: |c| vec![c.tool("kzbuild", &["build"])],
        always: true,
        ninja: true,
        before: Some(before_compile),
        ..PLAIN
    },
    // Nothing when the archive came decrypted; for the disc package's, the game's key and RPCS3 (kzbuild data). The
    // archive it makes changes the files' identity: the stamp takes the new one.
    Step {
        name: "data",
        label: "Preparing the game's data",
        weight: 8.0,
        commands: |c| vec![c.tool("kzbuild", &["data"])],
        always: true,
        after: Some(|c| {
            c.cache.remove("files");
            Ok(())
        }),
        ..PLAIN
    },
    Step { name: "stamp", label: "Finishing", weight: 1.0, always: true, after: Some(after_stamp), ..PLAIN },
];
/// STEPS: (name, label) in order.
pub const STEPS: [(&str, &str); 9] = {
    let (mut out, mut i) = ([("", ""); 9], 0);
    while i < out.len() {
        out[i] = (TABLE[i].name, TABLE[i].label);
        i += 1;
    }
    out
};

/// A step's output as its marker records it: [files, bytes] for a folder (its sources), [1, size] for a file, null when
/// it is missing or holds none. In a folder only the sources count (.c, .cpp, .h: the build reads only those, and a
/// Python cache or a log written later does not count).
///
/// Before 0.8.2 a marker named only the inputs, so a lift deleted, cut short or emptied by hand (#209: a build stopped
/// for memory, then the folder tidied) was skipped as done and the compile failed with nothing to build.
fn output_id(path: &str) -> Value {
    if isfile(path) {
        return json!([1, size_or0(path)]);
    }
    let source = |f: &String| [".c", ".cpp", ".h"].iter().any(|e| f.ends_with(e));
    let (mut n, mut size) = (0u64, 0u64);
    for (d, _, files) in walk(path) {
        for s in files.iter().filter(|f| source(f)).filter_map(|f| getsize(&join2(&d, f)).ok()) {
            n += 1;
            size += s;
        }
    }
    if n > 0 { json!([n, size]) } else { Value::Null }
}
/// {path relative to work: output_id} for the step's outputs; {} for a step with none.
fn outputs_of(c: &Ctx, step: &Step) -> Dict {
    let mut out = Dict::new();
    for p in step.outputs.map(|f| f(c)).unwrap_or_default() {
        out.set(&relpath(&p, &c.work).unwrap_or_else(|| p.clone()).replace(SEP, "/"), output_id(&p));
    }
    out
}

// ------------------------------------------------------------------------------------------- the steps' commands
/// A release folder: no ps3recomp submodule, the patched tree shipped (tools/release/assemble_payload.py).
fn prepatched(c: &Ctx) -> bool {
    !isfile(&join!(&c.root, "third_party", "ps3recomp", "CMakeLists.txt"))
        && isfile(&c.w("ps3recomp-patched/.patchset"))
}
fn cmd_patch(c: &Ctx) -> Vec<Vec<String>> {
    if prepatched(c) {
        return vec![];
    }
    vec![vec![c.python(), join!(&c.root, "tools", "kzbuild.py"), "patch".into()]]
}
/// Windows and the pinned Linux toolchain bring CMake and Ninja; the lifters need only the standard library.
fn cmd_venv(c: &Ctx) -> Vec<Vec<String>> {
    if WINDOWS || getenv("KZ_LINUX_TOOLCHAIN") == "pinned" {
        return vec![];
    }
    let venv = c.w("venv");
    let mut out = vec![];
    if !isfile(&join!(&venv, "bin", "python")) {
        out.push(vec![c.python(), "-m".into(), "venv".into(), venv.clone()]);
    }
    let mut pip = vec![join!(&venv, "bin", "pip")];
    pip.extend(["install", "--disable-pip-version-check", "-q", "cmake", "ninja", "-r"].map(String::from));
    pip.push(join!(&c.root, "third_party", "ps3recomp", "requirements.txt"));
    out.push(pip);
    out
}
/// Why a step that a source clone's own tools do cannot run in this tree.
fn not_a_clone(c: &Ctx, step: &Step) -> Option<String> {
    let need = match step.name {
        "patch" => join!(&c.root, "tools", "kzbuild.py"),
        "venv" => join!(&c.root, "third_party", "ps3recomp", "requirements.txt"),
        _ => return None,
    };
    (!isfile(&need)).then(|| format!("the step \"{}\" needs a source clone's tools: there is no {need}", step.label))
}
fn cmd_dlss(c: &Ctx) -> Vec<Vec<String>> {
    if !c.dlss_on() {
        return vec![];
    }
    vec![c.tool("fetch-toolchain", &["--set", DLSS_SET, "--accept-license", "--cache", &c.w("toolchain-cache")])]
}

// --------------------------------------------------------------------------------------------- what a build left
pub fn read_version(root: &str) -> String {
    read_text(&join!(root, "VERSION")).map_or("unknown".into(), |v| strip(&v).to_string())
}
/// The patch set of work/ps3recomp-patched.
pub fn read_patchset(work: &str) -> Option<String> {
    read_text(&join!(work, "ps3recomp-patched", ".patchset")).ok().map(|v| strip(&v).to_string())
}
/// work/build-stamp.json: the version, the patch set and the inputs the build was made from.
pub fn read_stamp(work: &str) -> Option<Dict> {
    match serde_json::from_str(&read_text(&join!(work, "build-stamp.json")).ok()?) {
        Ok(serde_json::Value::Object(d)) => Some(d),
        _ => None,
    }
}
/// "accept" or "decline"; None when the question was never answered.
pub fn read_dlss(work: &str) -> Option<String> {
    let v = strip(&read_text(&join!(work, DLSS_CHOICE)).ok()?).to_string();
    ["accept", "decline"].contains(&v.as_str()).then_some(v)
}
pub fn write_dlss(work: &str, choice: &str) -> Res<()> {
    makedirs(work)?;
    let p = join!(work, DLSS_CHOICE);
    fs::write(&p, format!("{choice}\n")).at_open(&p)
}

const DLSS_LINUX_FOLDER: &str = "NVIDIA DLSS is not available in the Linux release folder (NVIDIA's Linux library is \
     built for GCC's C++ library, the folder's pinned toolchain uses LLVM's): this build uses AMD FSR 3.1. For DLSS on \
     Linux, build with your system's compilers (tools/install.sh, docs/BUILDING.md).";
/// Why this build cannot have DLSS, for the Linux release folder's pinned toolchain (KZ_LINUX_TOOLCHAIN=pinned): Zig
/// links libc++, and libnvsdk_ngx.a needs libstdc++, so KZ1HD would not link. Windows and the system's compilers are
/// fine: None.
pub fn dlss_unavailable(env: &Env) -> Option<String> {
    (!WINDOWS && env.get("KZ_LINUX_TOOLCHAIN") == Some("pinned")).then(|| DLSS_LINUX_FOLDER.into())
}

// ---------------------------------------------------------------------------------------------------------- jobs
/// JOB_MEMORY: one compile job's budget (`jobs_for`).
pub const JOB_MEMORY: u64 = 3 * GIB / 2;
/// JOB_RESERVE: left to the system and the desktop while the build runs.
pub const JOB_RESERVE: u64 = 4 * GIB;
/// Available memory in bytes (/proc/meminfo; GlobalMemoryStatusEx on Windows), or None.
pub fn available_ram() -> Option<u64> {
    #[cfg(windows)]
    return crate::win::available_memory();
    #[cfg(not(windows))]
    read_text("/proc/meminfo").ok()?.lines().find_map(|l| {
        let kb: u64 = l.strip_prefix("MemAvailable:")?.split_whitespace().next()?.parse().ok()?;
        kb.checked_mul(1024)
    })
}
/// The CPU's physical cores (SMT siblings counted once), or None when the system does not say.
pub fn physical_cores() -> Option<usize> {
    #[cfg(windows)]
    return crate::win::physical_cores();
    #[cfg(not(windows))]
    {
        let base = "/sys/devices/system/cpu";
        let mut cores = std::collections::BTreeSet::new();
        for d in listdir(base).ok()? {
            let Some(n) = d.strip_prefix("cpu") else { continue };
            if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let id = |f: &str| read_text(&join!(base, &d, "topology", f)).map(|v| v.trim().to_string());
            if let (Ok(core), Ok(package)) = (id("core_id"), id("physical_package_id")) {
                cores.insert((package, core));
            }
        }
        (!cores.is_empty()).then_some(cores.len())
    }
}
/// os.cpu_count(): the logical processors.
fn logical_cores() -> Option<usize> {
    #[cfg(unix)]
    {
        // SAFETY: a plain question to the system
        let n = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
        usize::try_from(n).ok().filter(|n| *n > 0)
    }
    #[cfg(windows)]
    std::thread::available_parallelism().ok().map(|n| n.get())
}
/// Compile and lift jobs: (available - JOB_RESERVE) / JOB_MEMORY, 1..min(physical cores, 16). cores: the physical core
/// count (None: asked here, else the logical count).
///
/// The budget is measured, not guessed (VADER, 2026-12-05, one file at a time): the lifted ppu_recomp_*.cpp peak at
/// 0.9-1.1 GiB each with every compiler the port ships (llvm-mingw, the pinned Zig with -g0) or the system clang;
/// 1.5 GiB leaves headroom. The old rule, (available - 3 GiB) / 1 GiB up to every logical thread, gave a Steam Deck six
/// jobs, and at 3 GiB each (Zig's debug info, before -g0) it ran out of memory and nearly froze (#209). Physical cores
/// only: SMT threads add little to a compile and the PC stays usable.
pub fn jobs_for(avail: Option<u64>, cores: Option<usize>) -> usize {
    let known = |n: Option<usize>| n.filter(|n| *n > 0);
    let cores = known(cores).or_else(|| known(physical_cores())).or_else(logical_cores).unwrap_or(1);
    match avail.filter(|a| *a > 0) {
        None => cores.min(4),
        Some(a) => ((a.saturating_sub(JOB_RESERVE) / JOB_MEMORY) as usize).min(cores).min(16),
    }
    .max(1)
}
/// KZ_JOBS from the environment (a whole number, 1 or more), else None: a player whose PC cannot take every core
/// compiling (heat, power supply) caps the jobs for any way the build is started, a launcher's included.
pub fn env_jobs(env: &Env) -> Option<usize> {
    let v = strip(env.text("KZ_JOBS"));
    if !v.bytes().all(|c| c.is_ascii_digit()) {
        return None; // "+4" is no number here
    }
    v.parse().ok().filter(|n| *n >= 1)
}

// ------------------------------------------------------------------------------------------------ the menu entry
const DESKTOP_NAME: &str = "project-vekta.desktop";

/// What starts the game from this tree: the release folder's launcher (Project Vekta.exe, project-vekta), else
/// tools/release/launch.py on Windows and tools/play.sh elsewhere.
fn play_command(root: &str) -> String {
    let entry = join!(root, if WINDOWS { "Project Vekta.exe" } else { "project-vekta" });
    if isfile(&entry) {
        entry
    } else if WINDOWS {
        format!("python {}", join!(root, "tools", "release", "launch.py"))
    } else {
        join!(root, "tools", "play.sh")
    }
}
/// The applications-menu entry: $XDG_DATA_HOME/applications (default ~/.local/share/applications).
pub fn desktop_path() -> String {
    let data = match getenv("XDG_DATA_HOME") {
        d if !d.is_empty() => d,
        _ => join!(expanduser("~"), ".local", "share"),
    };
    join!(data, "applications", DESKTOP_NAME)
}
/// A freedesktop.org entry that starts the game from this tree (play_command), with assets/icon.svg as its icon.
pub fn desktop_entry(root: &str) -> String {
    // Exec quoting, then the escape layer of the file's own strings
    let mut exec = String::new();
    for c in play_command(root).chars() {
        if "\\\"`$".contains(c) {
            exec += "\\\\";
        }
        exec.push(c);
    }
    [
        "[Desktop Entry]",
        "Type=Application",
        "Version=1.5",
        "Name=Project Vekta",
        "GenericName=Killzone HD (PC port)",
        "Comment=Plays the PC port of Killzone HD built from your own game",
        &format!("Exec=\"{exec}\""),
        &format!("Path={root}"),
        &format!("Icon={}", join!(root, "assets", "icon.svg")),
        "Terminal=false",
        "Categories=Game;ActionGame;",
        "StartupNotify=true",
        "StartupWMClass=project-vekta", // the game window's class / app id (main.cpp, ps3recomp patch 2081)
        "",
    ]
    .join("\n")
}
/// Writes it; its place is desktop_path().
pub fn install_desktop(root: &str) -> Res<()> {
    let p = desktop_path();
    makedirs(&dirname(&p))?;
    fs::write(&p, desktop_entry(root)).at_open(&p)
}
fn remove_desktop() -> Res<Option<String>> {
    let p = desktop_path();
    if !exists(&p) {
        return Ok(None);
    }
    fs::remove_file(&p).at(&p)?;
    Ok(Some(p))
}

// ------------------------------------------------------------------------------------------------ a moved folder
/// The compile step's CMake folder, as kzbuild picks it (KZ_BUILD wins).
fn build_dir(c: &Ctx) -> String {
    match getenv("KZ_BUILD") {
        d if !d.is_empty() => d,
        _ => c.w(if WINDOWS { "build-win" } else { "build" }),
    }
}
/// path relative to folder when it is inside it, else None: outside it, not absolute, or on another drive (issue #193:
/// the saved game folder in RPCS3's folder on D:, the port moved from C:).
fn under(path: &str, folder: &str) -> Option<String> {
    if !(isabs(path) && isabs(folder)) {
        return None;
    }
    let rel = relpath(path, folder)?;
    (rel != "." && rel != ".." && !rel.starts_with(&format!("..{SEP}")) && !isabs(&rel)).then_some(rel)
}
fn same_dir(a: &str, b: &str) -> bool {
    normcase(&abspath(a)) == normcase(&abspath(b))
}
/// The port folder this one was moved or renamed from, else "": the folder the build folder's CMake cache was made in
/// (CMake refuses such a cache, and Ninja would make the old folders again), else the folder work/paths.env was written
/// in (# root, from 0.8.1; it is there when the build folder is not). After Project Helghast's root_moved (undecuple,
/// MIT); written here.
fn moved_from(c: &Ctx) -> String {
    let cache = read_text(&join!(build_dir(c), "CMakeCache.txt")).unwrap_or_default();
    let home = cache.split('\n').find(|l| l.starts_with("CMAKE_HOME_DIRECTORY:")).and_then(|l| l.split_once('='));
    let home = home.map_or("", |h| strip(h.1));
    if !home.is_empty() {
        if same_dir(home, &join!(&c.root, "port", "kz1hd")) {
            return String::new();
        }
        let norm = normpath(home);
        return if normcase(&norm).replace('\\', "/").ends_with("/port/kz1hd") {
            dirname(&dirname(&norm))
        } else {
            home.to_string()
        };
    }
    let saved = read_paths_root(&c.work);
    if !saved.is_empty() && !same_dir(&saved, &c.root) { saved } else { String::new() }
}
/// The part of path from its last Game or work folder on (case ignored on Windows), else None. These are where the
/// saved paths point inside the port folder: the defaults (INPUTS, under Game/) and the RPCS3 and disc routes' copies
/// (work/prep). A saved path that is gone and ends in one of them is looked for at the same place in this folder, also
/// with no record of the old one (paths.env of 0.8.0 and earlier, build folder deleted).
fn own_tail(path: &str) -> Option<String> {
    let parts: Vec<&str> = split_any(path);
    let own = |p: &str| ["Game", "work"].iter().any(|f| normcase(f) == normcase(p));
    let i = (1..parts.len().saturating_sub(1)).rev().find(|i| own(parts[*i]))?;
    Some(parts[i + 1..].iter().fold(parts[i].to_string(), |p, n| join2(&p, n)))
}
/// re.split(r"[\\/]+", path)
fn split_any(path: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = path;
    while let Some(i) = rest.find(['\\', '/']) {
        out.push(&rest[..i]);
        rest = rest[i..].trim_start_matches(['\\', '/']);
    }
    out.push(rest);
    out
}
/// After a move, the saved paths that are gone and pointed inside the old port folder (or at its Game/ or work/, see
/// own_tail) are pointed at the same place in this one, when that is there. A path given as an option or in the
/// environment is the player's and stays. Never fails: it runs before the first status line. Returns the old folder (or
/// "moved" when only the tails gave it away), else "".
fn heal_moved_paths(c: &mut Ctx) -> String {
    let old = moved_from(c);
    if old.ends_with(&join!("port", "kz1hd")) {
        return String::new();
    }
    let mut saved = read_paths(&c.work);
    let mut changed = false;
    for (name, p) in saved.iter_mut() {
        let gone = py_str(p);
        if exists(&gone) {
            continue;
        }
        let Some(rel) = under(&gone, &old).or_else(|| own_tail(&gone)) else { continue };
        let new = join!(&c.root, rel);
        if !exists(&new) {
            continue;
        }
        if same_dir(c.paths.text(name), &gone) {
            c.paths.set(name, new.as_str()); // the run was going to use the stale saved path
        }
        *p = new.into();
        changed = true;
    }
    if !changed {
        return old;
    }
    match write_paths(&c.work, &saved, &c.root) {
        Ok(()) if old.is_empty() => "moved".into(),
        Ok(()) => old,
        Err(e) => {
            errln!("firstrun: the saved paths were not checked for a moved folder ({}: {e})", e.name);
            String::new()
        }
    }
}
fn say_moved(old: &str, say: &mut dyn FnMut(&str)) {
    if !old.is_empty() {
        let was = if old == "moved" { String::new() } else { format!(" (it was {old})") };
        say(&format!(
            "The port folder was moved{was}: the saved paths inside it now point here, and the build is made again"
        ));
    }
}

// --------------------------------------------------------------------------------- before and after some steps
type Tested = (u64, &'static str);
/// The edition of the game folder's PARAM.SFO (US without one); None for a title the port does not know.
fn edition_here(c: &Ctx) -> Option<&'static edition::Edition> {
    match edition::sfo_title(&join!(c.paths.text("game"), "PARAM.SFO")).filter(|t| !t.is_empty()) {
        Some(t) => edition::edition_of(&t).ok(),
        None => Some(&edition::US),
    }
}
/// What is made ready for the check, and what was done, to say: legacy_archive and resigned_eboot.
fn before_check(c: &mut Ctx) -> Res<Option<String>> {
    let ed = edition_here(c);
    let said: Vec<String> = ed
        .and_then(|e| legacy_archive(c, e.psarc))
        .into_iter()
        .chain(ed.and_then(|e| resigned_eboot(c, e.eboot)))
        .collect();
    Ok((!said.is_empty()).then(|| said.join(". ")))
}
/// Up to 0.8.x the port decrypted the game's data_ps3.psarc.edat itself into work/edat-cache, checked it by SHA-256 and
/// named the result in work/edat-cache/data_ps3.psarc.ok (the `data` step). Since 0.9.0 the port opens no encrypted file
/// (patch 4023): when no data_ps3.psarc is given, that plaintext, checked again by size and SHA-256 against the game's
/// edition, is moved to work/prep/data_ps3.psarc and used, so an upgrade decrypts nothing again. Anything else is left
/// for the check to name. One outside this work folder (PS3_EDAT_CACHE, or this folder is a copy of another install) is
/// used where it is: Python took it away from the other install.
fn legacy_archive(c: &mut Ctx, tested: Tested) -> Option<String> {
    if isfile(c.paths.text("psarc")) {
        return None;
    }
    let dec = strip(&read_text(&c.w("edat-cache/data_ps3.psarc.ok")).ok()?).to_string();
    if !isfile(&dec) || getsize(&dec).ok()? != tested.0 || sha256_file(&dec).ok()? != tested.1 {
        return None;
    }
    let inside =
        |p: &str| relpath(&realpath(p), &realpath(&c.work)).is_some_and(|r| !isabs(&r) && !r.starts_with(".."));
    if !inside(&dec) {
        c.paths.set("psarc", dec.as_str());
        c.cache.remove("files");
        return Some(format!(
            "data_ps3.psarc: the archive an earlier version prepared ({dec}) was checked and is used"
        ));
    }
    let dst = c.w("prep/data_ps3.psarc");
    makedirs(&dirname(&dst)).ok()?;
    replace(&dec, &dst).ok()?;
    c.paths.set("psarc", dst.as_str());
    c.cache.remove("files");
    Some(format!("data_ps3.psarc: the archive an earlier version prepared ({dec}) was checked and moved to {dst}"))
}
/// An EBOOT.elf the player gave that is the tested one but for the SDK version word of a copy signed again for an older
/// system software (edition::resigned_eboot): the tested file is made from it in work/prep/EBOOT.elf and used instead,
/// so the check, the lift and the game all get the file the port was made from. The player's file is only read. The
/// RPCS3 and disc routes do the same when RPCS3 has made the file (rpcs3_import::decrypt).
fn resigned_eboot(c: &mut Ctx, tested: Tested) -> Option<String> {
    let src = c.paths.text("eboot").to_string();
    if !isfile(&src) {
        return None;
    }
    let dst = c.w("prep/EBOOT.elf");
    let word = edition::resigned_eboot(&src, tested, Some(&dst)).ok()??;
    c.paths.set("eboot", dst.as_str());
    c.cache.remove("files"); // the steps' markers follow the file that is used
    c.cache.remove("game");
    Some(format!(
        "EBOOT.elf: {src} is {}. The tested file was made from it in {dst} and is used instead",
        edition::resigned_note(word)
    ))
}
/// A CMake folder left by another version or patch set (an install over an earlier release, the stamp of the build it
/// holds says which) is emptied, so nothing that version compiled, configured or cached carries over. A folder without a
/// stamp is treated the same. Removing only the cache is not enough: the setup program and the release archives give
/// every source file the same fixed date (2026-01-01, for the same bytes from the same commit), older than any object a
/// build made, so Ninja kept the earlier version's objects and the link failed on functions the new sources call (0.3.1
/// to 0.4.0, issue #18). A build folder outside work/ (KZ_BUILD set by hand) only loses its cache.
fn before_compile(c: &mut Ctx) -> Res<Option<String>> {
    let bdir = build_dir(c);
    let cache = join!(&bdir, "CMakeCache.txt");
    if !isfile(&cache) {
        return Ok(None);
    }
    let inside = normcase(&abspath(&bdir)).starts_with(&(normcase(&abspath(&c.work)) + &SEP.to_string()));
    let empty = || if inside { remove_folder(&bdir) } else { fs::remove_file(&cache).at(&cache) };
    let old_root = moved_from(c);
    if !old_root.is_empty() {
        empty()?;
        return Ok(Some(format!("a fresh build: the port folder was moved or renamed (it was {old_root})")));
    }
    let stamp = read_stamp(&c.work).unwrap_or_default();
    let want = [Value::from(read_version(&c.root)), read_patchset(&c.work).into()];
    let old = ["version", "patchset"].map(|k| stamp.get(k).cloned().unwrap_or(Value::Null));
    if old == want {
        return Ok(None);
    }
    empty()?;
    let shown = |v: &[Value; 2]| {
        let [a, b] = [0, 1].map(|i| v[i].as_str().map_or_else(|| py_str(&v[i]), repr));
        format!("{{'version': {a}, 'patchset': {b}}}")
    };
    let what = if inside { "clean build" } else { "fresh CMake configuration" };
    Ok(Some(format!("a {what}: the build folder was made from {}, this tree is {}", shown(&old), shown(&want))))
}
/// shutil.rmtree(p): the error when something of it stays.
fn remove_folder(p: &str) -> Res<()> {
    if islink(p) {
        return Err(Error::new("OSError", "Cannot call rmtree on a symbolic link"));
    }
    rmtree(p);
    if exists(p) { fs::remove_dir_all(p).at(p) } else { Ok(()) }
}
fn after_stamp(c: &mut Ctx) -> Res<()> {
    let mut inputs = Dict::new();
    for k in ["files", "patch", "lift", "vfs"] {
        inputs.set(k, c.part(k)?);
    }
    let mut stamp = Dict::new();
    stamp.set("version", read_version(&c.root));
    stamp.set("built", now().iso());
    stamp.set("inputs", inputs);
    stamp.set("dlss", c.dlss_on());
    if let Some(p) = read_patchset(&c.work) {
        stamp.set("patchset", p);
    }
    let p = c.w("build-stamp.json");
    write_text(&p, &(dumps_indent(&stamp.into(), 2) + "\n")).at_open(&p)
}

/// Left in work/ after a build and never read again by a later one: the toolchain's downloaded archives (each unpacked
/// tree is kept, and fetch_toolchain only downloads again when the tree is gone) and the Windows libraries' build folder
/// (build_win_deps keeps what it installs in work/win-deps).
const CLEANUP: [&[&str]; 2] = [&["toolchain-cache", "downloads"], &["win-deps-build"]];
/// --cleanup: removes CLEANUP's folders under work; returns the bytes freed.
fn cleanup(work: &str) -> u64 {
    let mut freed = 0;
    for rel in CLEANUP {
        let p = rel.iter().fold(work.to_string(), |p, n| join2(&p, n));
        freed += walk(&p).iter().flat_map(|(d, _, fs)| fs.iter().map(move |f| size_or0(&join2(d, f)))).sum::<u64>();
        rmtree(&p);
    }
    freed
}
fn freed_text(work: &str) -> String {
    format!("cleanup: {:.2} GB freed", cleanup(work) as f64 / GIB as f64)
}

/// The home folder becomes ~ in the log (a log is meant to be attached to an issue), and so does the user's name in the
/// other paths the system makes with it (Python let those through): a removable drive's (/run/media/jane/DISC,
/// /media/jane/DISC), the home's other name on an image-based Linux (/var/home/jane) and the short one of Windows
/// (C:\Users\JANEDO~1, which %TEMP% often has).
pub fn redactor() -> Box<dyn Fn(&str) -> String> {
    let home = expanduser("~");
    #[cfg(windows)]
    let more = crate::win::short_path(&home).into_iter().map(|p| (p, "~".to_string())).collect();
    #[cfg(not(windows))]
    let more = [basename(&home), getenv("USER"), getenv("LOGNAME")].iter().flat_map(|u| of_user(u)).collect();
    redactor_with(&home, more, WINDOWS)
}
/// (a path with the user's name in it, what stands for it)
#[cfg_attr(windows, allow(dead_code))]
fn of_user(name: &str) -> Vec<(String, String)> {
    if name.is_empty() {
        return vec![];
    }
    // "/media/" is also the end of "/run/media/"
    [("/var/home/", "~"), ("/home/", "~"), ("/media/", "/media/~")]
        .map(|(d, s)| (format!("{d}{name}"), s.into()))
        .into()
}
fn redactor_with(home: &str, more: Vec<(String, String)>, windows: bool) -> Box<dyn Fn(&str) -> String> {
    let mut all = vec![(home.to_string(), "~".to_string())];
    all.extend(more);
    all.sort_by_key(|(path, _)| std::cmp::Reverse(path.len())); // /var/home/jane before the /home/jane in it
    all.dedup();
    let all: Vec<_> = all.iter().map(|(path, with)| hide(path, with, windows)).collect();
    Box::new(move |s| all.iter().fold(s.to_string(), |s, red| red(&s)))
}
/// The home folder alone.
#[cfg_attr(not(any(test, debug_assertions)), allow(dead_code))]
pub fn redactor_for(home: &str, windows: bool) -> Box<dyn Fn(&str) -> String> {
    hide(home, "~", windows)
}
/// Either slash counts as a separator (CMake, Ninja and the game write C:/Users/<name> on Windows too), any number of
/// them, and on Windows the drive also matches CMake's mangled form (C_/Users/<name>) and the case is ignored, in any
/// alphabet. A longer name (/home/janet for /home/jane) is another user's and stays.
///
/// A scan by hand: regex-lite has neither look-ahead nor \b or (?i) outside ASCII, and José and Müller have homes too.
fn hide(home: &str, with: &str, windows: bool) -> Box<dyn Fn(&str) -> String> {
    let with = with.to_string();
    const SLASH: [char; 2] = ['/', '\\'];
    let home = home.trim_end_matches(SLASH);
    if home.chars().count() <= 1 {
        return Box::new(|s| s.to_string());
    }
    // the names between the separators; the first is empty when the home starts with one
    let mut parts: Vec<String> = vec![];
    for (i, p) in home.split(SLASH).enumerate() {
        if i == 0 || !p.is_empty() {
            parts.push(p.to_string());
        }
    }
    let b = parts[0].as_bytes();
    let drive = windows && b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let last_is_word = home.chars().last().is_some_and(is_word);
    let same = move |a: char, b: char| a == b || windows && same_letter(a, b);
    // the length of the home folder's path at the start of s
    let at_start = move |s: &str| -> Option<usize> {
        let mut rest = s;
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                let next = rest.trim_start_matches(SLASH);
                if next.len() == rest.len() {
                    return None;
                }
                rest = next;
            }
            for (k, want) in part.chars().enumerate() {
                let c = rest.chars().next()?;
                if !(same(c, want) || drive && i == 0 && k == 1 && c == '_') {
                    return None;
                }
                rest = &rest[c.len_utf8()..];
            }
        }
        // "jane" goes on in "janet", not in "jane/", "jane:" or "jané"'s end. After a name that ends in a sign
        // ("Jane (PC)", "j.") nothing can go on: Python's \b missed the home there before a quote or a space.
        if last_is_word && rest.chars().next().is_some_and(is_word) {
            return None;
        }
        Some(s.len() - rest.len())
    };
    Box::new(move |s| {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            let n = match at_start(rest) {
                Some(n) => {
                    out.push_str(&with);
                    n
                }
                None => {
                    out.push(c);
                    c.len_utf8()
                }
            };
            rest = &rest[n..];
        }
        out
    })
}

struct Log {
    path: String,
    file: fs::File,
    redact: Box<dyn Fn(&str) -> String>,
}
impl Log {
    /// A new one in work/logs, with the last KEEP_LOGS - 1 before it kept.
    fn new(c: &Ctx, redact: Box<dyn Fn(&str) -> String>) -> Res<Log> {
        let d = c.w("logs");
        makedirs(&d)?;
        let mut old = listdir(&d).at(&d)?;
        old.retain(|n| n.starts_with("firstrun-") && n.ends_with(".log"));
        for n in &old[..old.len().saturating_sub(KEEP_LOGS - 1)] {
            let _ = fs::remove_file(join2(&d, n)); // one that is open in an editor must not stop the first run
        }
        let path = join2(&d, &format!("firstrun-{}.log", now().stamp()));
        let mut log = Log { file: fs::File::create(&path).at_open(&path)?, path, redact };
        log.write(&format!("# started {}", now().iso()));
        Ok(log)
    }
    /// One line. A full disk does not stop the run here: the step that needs the room does, with its own reason.
    fn write(&mut self, line: &str) {
        let line = (self.redact)(line.trim_end_matches(['\r', '\n'])) + "\n";
        let _ = self.file.write_all(line.as_bytes());
    }
}

// ----------------------------------------------------------------------------------------------------- the markers
fn marker_path(c: &Ctx, i: usize, step: &Step) -> String {
    join!(&c.work, MARKER_DIR, format!("{:02}-{}.done", i + 1, step.name))
}
/// The marker names these inputs, and the step's outputs are all there as the marker recorded them (a marker from
/// before 0.8.2 records none: then they need only be there).
fn is_done(c: &mut Ctx, i: usize, step: &Step) -> Res<bool> {
    let text = read_text(&marker_path(c, i, step)).unwrap_or_default();
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&text) else { return Ok(false) };
    if m.get("inputs") != Some(&c.fingerprint(step.keys)?.into()) {
        return Ok(false);
    }
    let now = outputs_of(c, step);
    if now.values().any(Value::is_null) {
        return Ok(false);
    }
    Ok(m.get("outputs").is_none_or(|was| was.is_null() || *was == Value::Object(now)))
}
/// round(secs, 1)
fn tenths(secs: f64) -> f64 {
    format!("{secs:.1}").parse().unwrap_or(0.0)
}
fn mark_done(c: &mut Ctx, i: usize, step: &Step, secs: f64) -> Res<()> {
    let p = marker_path(c, i, step);
    makedirs(&dirname(&p))?;
    let mut done = Dict::new();
    done.set("inputs", c.fingerprint(step.keys)?);
    done.set("seconds", tenths(secs));
    if step.outputs.is_some() {
        done.set("outputs", outputs_of(c, step));
    }
    fs::write(&p, dumps(&done.into())).at_open(&p)
}

// ------------------------------------------------------------------------------------------------ the saved paths
/// The last run's work/paths.env as {option: path}; {} when there is none.
fn read_paths(work: &str) -> Dict {
    let mut out = Dict::new();
    for line in read_text(&join!(work, PATHS_FILE)).unwrap_or_default().split('\n') {
        let line = strip(line).strip_prefix(": \"${").and_then(|l| l.strip_suffix("}\""));
        let Some((var, value)) = line.and_then(|l| l.split_once(":=")) else { continue };
        if let Some((name, ..)) = INPUTS.iter().find(|i| i.1 == var) {
            let value = value.replace("\\\"", "\"").replace("\\$", "$").replace("\\`", "`").replace("\\\\", "\\");
            out.set(name, value);
        }
    }
    out
}
/// The port folder work/paths.env was written in (its # root line, from 0.8.1), else "".
fn read_paths_root(work: &str) -> String {
    let text = read_text(&join!(work, PATHS_FILE)).unwrap_or_default();
    text.split('\n').find_map(|l| l.strip_prefix(ROOT_LINE)).map_or(String::new(), |r| strip(r).to_string())
}
/// work/paths.env for tools/env.sh: `: "${KZ_GAME:=...}"` keeps a value already set in the environment. root (the port
/// folder) is kept as a comment: after a move, heal_moved_paths finds the saved paths that pointed inside it.
fn write_paths(work: &str, paths: &Dict, root: &str) -> Res<()> {
    let mut text =
        "# Written by tools/release/firstrun.py: where your files are. tools/env.sh reads it; a variable set\n\
                    # in the environment wins. Run tools/install.sh again to change them, or edit this file.\n"
            .to_string();
    let root = if root.is_empty() { read_paths_root(work) } else { root.to_string() };
    if !root.is_empty() {
        text += &format!("{ROOT_LINE}{}\n", abspath(&root));
    }
    for (name, var, _) in INPUTS {
        if !paths.truthy(name) {
            continue;
        }
        let mut p = String::new();
        for c in paths.text(name).chars() {
            if "\\\"$`".contains(c) {
                p.push('\\');
            }
            p.push(c);
        }
        text += &format!(": \"${{{var}:={p}}}\"\n");
    }
    makedirs(work)?;
    let p = join!(work, PATHS_FILE);
    write_replace(&p, &text).at_open(&p)
}
/// {option: path}: the option, else the environment, else work/paths.env, else the default.
fn resolve_paths(root: &str, work: &str, given: &Dict) -> Dict {
    let saved = read_paths(work);
    let mut out = Dict::new();
    for (name, var, default) in INPUTS {
        let env = getenv(var);
        let from = [given.text(name), &env, saved.text(name)].into_iter().find(|p| !p.is_empty());
        let p = from.map_or_else(|| join!(root, default[0], default[1]), String::from);
        out.set(name, abspath(&expanduser(&p)));
    }
    out
}

// ------------------------------------------------------------------------------------------------------- the run
/// --bar: one console line that redraws, the step's label and the whole build's percentage. After the copy was made
/// ready (make_ready) the steps' 0-100 % are drawn on the rest of the same bar, from `from`.
struct Bar {
    last: String,
    from: f64,
}
impl Bar {
    fn show(&mut self, out: &mut dyn FnMut(&str), pct: f64, label: &str) {
        let pct = if self.from > 0.0 { self.from + pct * (100.0 - self.from) / 100.0 } else { pct };
        let n = ((pct / 100.0 * 30.0) as usize).min(30);
        let label: String = label.chars().take(40).collect();
        let line = format!("\r[{}{}] {pct:5.1}%  {label:<40}", "#".repeat(n), ".".repeat(30 - n));
        if line != self.last {
            out(&line);
            self.last = line;
        }
    }
    fn end(&mut self, out: &mut dyn FnMut(&str)) {
        if !self.last.is_empty() {
            out("\n");
        }
    }
}
/// This program's own output, as it is.
fn console(text: &str) {
    write_std(false, text, false);
}
fn note(c: &Ctx, event: &str, fields: Value) {
    if let Value::Object(f) = fields {
        install_record::note(&c.root, &c.work, c.paths.text("game"), &c.argv, event, f);
    }
}

struct Runner<'a> {
    steps: &'a [Step],
    log: Log,
    out: Box<dyn FnMut(&str) + 'a>,
    status_file: Option<String>,
    status_head: String,
    bar: Option<Bar>,
    reasons: Vec<String>,
    /// The step that stopped it (the first run asks the question again after the check).
    failed_step: String,
    /// The check's CPU line failed: no file the player gives fixes it.
    cpu_failed: bool,
    t0: Instant,
    stop_file: Option<String>,
}
impl<'a> Runner<'a> {
    fn new(steps: &'a [Step], log: Log, status_file: Option<&str>, bar: bool) -> Runner<'a> {
        Runner {
            steps,
            log,
            out: Box::new(console),
            status_file: status_file.map(String::from),
            status_head: String::new(),
            bar: bar.then(|| Bar { last: String::new(), from: 0.0 }),
            reasons: vec![],
            failed_step: String::new(),
            cpu_failed: false,
            t0: Instant::now(),
            stop_file: None,
        }
    }
    /// The player stopped the run: Ctrl+C, SIGTERM or the stop file.
    fn stopped(&self) -> bool {
        stop::seen() != 0 || self.stop_file.as_deref().is_some_and(exists)
    }
    /// A line for the console, the log and, when it is one of the protocol's, the status file.
    fn emit(&mut self, line: &str) {
        self.log.write(line);
        self.say(line);
    }
    /// The same without the log.
    fn say(&mut self, line: &str) {
        if self.bar.is_none() {
            (self.out)(&format!("{line}\n"));
        }
        if ["LOG ", "PROGRESS ", "RESULT "].iter().any(|p| line.starts_with(p)) {
            self.status(line);
        }
    }
    /// On Windows the replace fails while the setup has the status file open (it reads it every 250 ms). A lost
    /// PROGRESS line is harmless, a lost RESULT line left the setup's build page waiting for ever (issue #193: data,
    /// stamp and RESULT came within a millisecond, all during one read). So retry: briefly for PROGRESS, up to
    /// STATUS_RESULT_WAIT for the RESULT line.
    fn status(&mut self, line: &str) {
        let Some(file) = &self.status_file else { return };
        if line.starts_with("LOG ") {
            self.status_head = line.to_string();
        }
        let mut text = format!("{}\n{}\n", self.status_head, if line == self.status_head { "" } else { line });
        if line.starts_with("RESULT ok=0") {
            text.extend(self.reasons.iter().map(|r| format!("REASON {r}\n")));
        }
        let end = Instant::now() + if line.starts_with("RESULT ") { STATUS_RESULT_WAIT } else { STATUS_WAIT };
        while write_status(file, &text).is_err() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn elapsed(&self) -> u64 {
        self.t0.elapsed().as_secs()
    }
    fn progress(&mut self, i: usize, done: u64, total: u64) {
        let part = if total > 0 { done as f64 / total as f64 } else { 0.0 };
        let sum: f64 = self.steps.iter().map(|s| s.weight).sum();
        let frac = |s: &Step| s.weight / sum;
        let before = self.steps[..i].iter().map(frac).fold(0.0, |a, b| a + b);
        let pct = 100.0 * (before + frac(&self.steps[i]) * part.min(1.0));
        let (n, name, secs) = (self.steps.len(), self.steps[i].name, self.elapsed());
        self.emit(&format!(
            "PROGRESS step={}/{n} name={name} done={done} total={total} elapsed={secs} pct={pct:.1}",
            i + 1
        ));
        let label = self.steps[i].label;
        self.draw(pct, label);
    }
    fn draw(&mut self, pct: f64, label: &str) {
        if let Some(b) = &mut self.bar {
            b.show(&mut self.out, pct, label);
        }
    }
    fn end_bar(&mut self) {
        if let Some(b) = &mut self.bar {
            b.end(&mut self.out);
        }
    }
    /// One command of a step: its exit code and its lines, None when the player stopped the run; the command and all it
    /// started are gone then.
    fn run_cmd(&mut self, c: &Ctx, i: usize, argv: &[String]) -> Res<Option<(i32, Vec<String>)>> {
        self.log.write(&format!("$ {}", argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")));
        let t = Instant::now();
        // the steps always run at a lower priority (#209)
        let cmd = Cmd::new(argv).cwd(&c.root).env(&c.env()).stdout(Out::Pipe).merge().low(true).tree();
        let mut p = match cmd.spawn() {
            Ok(p) => p,
            Err(e) => {
                let e = error_text(&e, (!WINDOWS).then_some(argv[0].as_str()));
                self.emit(&format!("cannot start {}: {e}", argv[0]));
                return Ok(Some((127, vec![e])));
            }
        };
        let (send, lines) = channel::<String>();
        let out = p.out.take();
        std::thread::spawn(move || {
            if let Some(out) = out {
                read_lines(out, |l| send.send(l).is_ok());
            }
        });
        let mut captured = vec![];
        let mut stopping = None;
        loop {
            match lines.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => {
                    self.emit(&line);
                    if self.steps[i].ninja
                        && let Some((done, total)) = ninja_count(&line)
                    {
                        self.progress(i, done, total);
                    }
                    captured.push(line);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            // looked at with every line too: a talking step is stopped as soon as a silent one
            match stopping {
                None if self.stopped() => {
                    p.stop_tree(STOP_GRACE);
                    stopping = Some(Instant::now());
                }
                // its last words are in the pipe; a program that got away and still holds it is not waited for
                Some(since) if since.elapsed() > Duration::from_secs(2) => break,
                _ => {}
            }
        }
        if stopping.is_some() {
            return Ok(None);
        }
        let rc = p.wait().at(&argv[0])?;
        if self.stopped() {
            return Ok(None);
        }
        self.log.write(&format!("# exit {} after {:.1} s", code_text(rc), t.elapsed().as_secs_f64()));
        Ok(Some((rc, captured)))
    }
    fn run(&mut self, c: &mut Ctx) -> Res<i32> {
        match self.run_steps(c)? {
            Some(rc) => Ok(rc),
            None => {
                self.log.write("## stopped: the running step left no marker, the next run resumes there");
                Ok(self.cancelled(c))
            }
        }
    }
    fn cancelled(&mut self, c: &Ctx) -> i32 {
        self.result(c, false, "cancelled");
        130
    }
    /// None: stopped by the player.
    fn run_steps(&mut self, c: &mut Ctx) -> Res<Option<i32>> {
        let (steps, n) = (self.steps, self.steps.len());
        for (i, step) in steps.iter().enumerate() {
            if self.stopped() {
                return Ok(None);
            }
            if !step.always && is_done(c, i, step)? {
                self.log.write(&format!("## step {}/{n} {}: done earlier, skipped", i + 1, step.name));
                self.progress(i, 1, 1);
                continue;
            }
            self.log.write(&format!("## step {}/{n} {}: {}", i + 1, step.name, step.label));
            note(c, "start", json!({"step": step.name}));
            let t = Instant::now();
            if let Some(f) = step.before
                && let Some(did) = f(c)?
            {
                self.emit(&did);
            }
            let cmds = (step.commands)(c);
            self.progress(i, 0, cmds.len().max(1) as u64);
            if !cmds.is_empty()
                && let Some(why) = not_a_clone(c, step)
            {
                note(c, "fail", json!({"step": step.name, "exit": 1}));
                return Ok(Some(self.failed(c, step.name, &[why])));
            }
            for (k, argv) in cmds.iter().enumerate() {
                let Some((rc, out)) = self.run_cmd(c, i, argv)? else { return Ok(None) };
                if rc != 0 {
                    self.emit(&format!("step {} failed: exit {}", step.name, code_text(rc)));
                    note(c, "fail", json!({"step": step.name, "exit": i64::from(rc)}));
                    let why = self.why_failed(step, &out, rc);
                    return Ok(Some(self.failed(c, step.name, &why)));
                }
                if !step.ninja {
                    self.progress(i, k as u64 + 1, cmds.len() as u64);
                }
            }
            if let Some(f) = step.after {
                f(c)?;
            }
            if step.name == "check" {
                write_paths(&c.work, &c.paths, &c.root)?;
            }
            self.progress(i, 1, 1);
            self.log.write(&format!("## step {} done in {:.1} s", step.name, t.elapsed().as_secs_f64()));
            mark_done(c, i, step, t.elapsed().as_secs_f64())?;
            note(c, "done", json!({"step": step.name, "secs": t.elapsed().as_secs_f64()}));
        }
        Ok(Some(self.result(c, true, "-")))
    }
    /// The check: one reason per file it found missing or different; another step: its last error line, else its last
    /// line.
    fn why_failed(&mut self, step: &Step, out: &[String], rc: i32) -> Vec<String> {
        if step.name == "check" {
            let bad = |l: &&String| {
                let word = l.split(is_space).next().unwrap_or("");
                l.len() > word.len() && ["MISSING", "WRONG", "DIFFERENT", "FAIL"].contains(&word)
            };
            let fails: Vec<String> = out.iter().filter(bad).map(|l| squash(l)).collect();
            self.cpu_failed |=
                fails.iter().any(|l| l.split(' ').nth(1).is_some_and(|w| w.trim_end_matches(':') == "CPU"));
            if !fails.is_empty() {
                return fails;
            }
        }
        let lines: Vec<&str> = out.iter().map(|l| strip(l)).filter(|l| !l.is_empty()).collect();
        let last = lines.iter().rev().find(|l| names_an_error(l)).or(lines.last());
        let more = last.map_or(String::new(), |l| format!(": {}", cut(l, REASON_MAX)));
        vec![format!("the step \"{}\" failed (exit {}){more}", step.label, code_text(rc))]
    }
    fn failed(&mut self, c: &Ctx, step: &str, reasons: &[String]) -> i32 {
        self.failed_step = step.to_string();
        self.reasons =
            reasons.iter().map(|r| cut(&squash(r), REASON_MAX).to_string()).filter(|r| !r.is_empty()).collect();
        for r in self.reasons.clone() {
            self.log.write(&r);
            self.say(&format!("REASON {r}"));
        }
        self.result(c, false, step)
    }
    fn result(&mut self, c: &Ctx, ok: bool, step: &str) -> i32 {
        self.end_bar();
        self.emit(&format!("RESULT ok={} step={step} elapsed={}", i32::from(ok), self.elapsed()));
        let exit = if ok {
            0
        } else if step == "cancelled" {
            130
        } else {
            1
        };
        let at = if ok { Value::Null } else { step.into() };
        note(c, "end", json!({"ok": ok, "step": at, "secs": self.t0.elapsed().as_secs_f64(), "exit": exit}));
        i32::from(!ok)
    }
}
fn write_status(file: &str, text: &str) -> std::io::Result<()> {
    let tmp = format!("{file}.tmp");
    write_text(&tmp, text)?;
    replace(&tmp, file)
}
/// The first n characters.
fn cut(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}
/// A program's output as lines: \n, \r\n and a lone \r (a bar that redraws) end one, as in Python's text files. Goes on
/// until the end or until `line` says no.
fn read_lines(mut from: impl Read, mut line: impl FnMut(String) -> bool) {
    let mut buf = vec![0u8; 1 << 16];
    let mut have: Vec<u8> = vec![];
    let mut after_cr = false;
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for b in &buf[..n] {
            let second = after_cr && *b == b'\n';
            after_cr = *b == b'\r';
            if second {
                continue;
            }
            if matches!(b, b'\r' | b'\n') {
                if !line(String::from_utf8_lossy(&have).into_owned()) {
                    return;
                }
                have.clear();
            } else {
                have.push(*b);
            }
        }
    }
    if !have.is_empty() {
        line(String::from_utf8_lossy(&have).into_owned());
    }
}
/// "[x/y] ..." of Ninja.
fn ninja_count(line: &str) -> Option<(u64, u64)> {
    let (a, b) = line.strip_prefix('[')?.split_once(']')?.0.split_once('/')?;
    let number = |s: &str| if s.bytes().all(|c| c.is_ascii_digit()) { s.parse().ok() } else { None };
    Some((number(a)?, number(b)?))
}
/// \b(error|no |FAILED)\b in any case.
fn names_an_error(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    ["error", "no ", "failed"].iter().any(|w| {
        low.match_indices(w).any(|(i, _)| {
            let next = low[i + w.len()..].chars().next().is_some_and(is_word);
            !low[..i].chars().last().is_some_and(is_word) && next == w.ends_with(' ')
        })
    })
}

fn dry_run(c: &mut Ctx) -> Res<i32> {
    let on = if c.dlss_on() { "on" } else { "off" };
    outln!("firstrun (dry run): {}, work {}, {} jobs, DLSS {on}", c.root, c.work, c.jobs);
    for (name, var, _) in INPUTS {
        let p = c.paths.text(name);
        outln!("  {var:<14} {p}{}", if exists(p) { "" } else { "   (not there)" });
    }
    for (i, s) in TABLE.iter().enumerate() {
        let state = if s.always {
            "every run"
        } else if is_done(c, i, s)? {
            "done"
        } else {
            "to do"
        };
        outln!("{}. {:<8} {state:<9} {}", i + 1, s.name, s.label);
        for argv in (s.commands)(c) {
            outln!("     $ {}", argv.join(" "));
        }
    }
    Ok(0)
}

// -------------------------------------------------------------------------------- the copy made ready before the steps
/// r[k] of an answer that must have it.
fn need<'d>(r: &'d Dict, k: &str) -> Res<&'d str> {
    r.get(k).and_then(Value::as_str).ok_or_else(|| Error::new("KeyError", repr(k)))
}
/// The problems' texts of an answer.
fn problems(r: &Dict) -> Vec<String> {
    let list = r.get("problems").and_then(Value::as_array);
    list.into_iter().flatten().map(|p| p.get("text").map_or_else(|| dumps(p), py_str)).collect()
}
const LATER: &str = "; data_ps3.psarc is made after the build, with the key the game passes";
fn later(r: &Dict) -> &'static str {
    if r.truthy("pending") { LATER } else { "" }
}
/// --rpcs3: the paths from the player's RPCS3 and its decrypted copies (rpcs3_import::prepare); saved in work/paths.env.
/// Returns [] when done, else the problems' texts.
fn use_rpcs3(c: &mut Ctx, hint: &str, say: Say, step: Files) -> Res<Vec<String>> {
    let r = rpcs3_import::prepare(&c.work, Some(hint).filter(|h| !h.is_empty()), None, say, step)?;
    take(c, &r, true, from_rpcs3, say)
}
/// --disc: the game installed from the player's disc by the pinned official RPCS3 and its decrypted EBOOT and data
/// archive (rpcs3_disc::prepare); saved in work/paths.env. Returns [] when done, else the problems' texts.
fn use_disc(c: &mut Ctx, disc: &str, say: Say, step: Files) -> Res<Vec<String>> {
    let r = rpcs3_disc::prepare(&c.work, disc, None, say, step)?;
    take(c, &r, true, from_disc, say)
}
/// --copy: whatever copy of the game the player points at (intake::identify), prepared by its route (intake::prepare);
/// the paths saved in work/paths.env like --disc's. Returns [] when done, else the problems' texts.
fn use_copy(c: &mut Ctx, path: &str, rap: Option<&str>, say: Say, step: Files) -> Res<Vec<String>> {
    let ident = intake::identify(path, rap, Some(&c.work));
    record_copy(&ident);
    if ident.text("result") != "ok" {
        return Ok(vec![ident.text("message").to_string()]);
    }
    say(ident.text("message"));
    let r = intake::prepare(&c.work, &ident, None, say, step)?;
    take(c, &r, false, from_copy, say)
}
/// A route's answer: its paths saved and what was done said, or its problems' texts. whole: it names all three, "" for
/// an archive that is not there; else what it does not name stays as it was.
fn take(c: &mut Ctx, r: &Dict, whole: bool, said: fn(&Dict) -> Res<String>, say: Say) -> Res<Vec<String>> {
    if r.text("status") != "ok" {
        return Ok(problems(r));
    }
    let said = said(r)?;
    for k in ["game", "eboot", "psarc"] {
        // psarc: RPCS3's copy in work/prep, or the European disc's own data_ps3.psarc, read where it is
        if whole || r.truthy(k) {
            c.paths.set(k, r.text(k));
        }
    }
    write_paths(&c.work, &c.paths, &c.root)?;
    say(&said);
    Ok(vec![])
}
fn from_rpcs3(r: &Dict) -> Res<String> {
    let prep = dirname(need(r, "eboot")?);
    let psarc = need(r, "psarc")?;
    let both = !psarc.is_empty() && same_dir(&dirname(psarc), &prep) && !r.truthy("pending");
    let made = if both { "EBOOT.elf and data_ps3.psarc" } else { "EBOOT.elf" };
    Ok(format!("From RPCS3: the game in {}; {made} made by your RPCS3 in {prep}{}", need(r, "game")?, later(r)))
}
fn from_disc(r: &Dict) -> Res<String> {
    let (game, prep) = (need(r, "game")?, dirname(need(r, "eboot")?));
    let how = if need(r, "psarc")?.is_empty() { "installed in" } else { "in" };
    Ok(format!("From the disc: the game {how} {game}; EBOOT.elf made in {prep}{}", later(r)))
}
fn from_copy(r: &Dict) -> Res<String> {
    Ok(format!("Your copy is ready: EBOOT.elf in {}{}", dirname(need(r, "eboot")?), later(r)))
}
/// The copy's kind and edition, which the install record cannot find itself.
fn record_copy(ident: &Dict) {
    install_record::context(ident.get("kind").and_then(Value::as_str), ident.get("edition").and_then(Value::as_str));
}
/// The PC check before the routes of --copy, --disc and --rpcs3 (they used to start with none): the REASON texts of the
/// failed items (the run stops), warnings written by `note` (the log). The copy's own bytes come from intake::identify
/// (need_bytes), and GitHub is asked only when this run downloads the official RPCS3 (need_rpcs3 and not yet in work/).
fn pc_check(c: &Ctx, a: &Args, note: &mut dyn FnMut(&str)) -> Vec<String> {
    let path = ["--copy", "--disc", "--rpcs3"].iter().find_map(|o| given(a, o));
    let (mut game, mut need, mut online) = (None, None, false);
    if let Some(path) = path {
        let rap = given(a, "--copy").and_then(|_| given(a, "--rap"));
        let ident = intake::identify(path, rap, Some(&c.work));
        if ident.text("result") == "ok" {
            game = ["src", "path"].iter().find(|k| ident.truthy(k)).map(|k| ident.text(k).to_string());
            need = Some(u64::try_from(ident.int("need_bytes")).unwrap_or(0));
            let wanted = ident.get("need_rpcs3").is_some_and(|v| py_str(v) == "1");
            online = wanted && rpcs3_disc::installed_exe(&c.work).is_none();
        }
    }
    let items = precheck::check(&c.root, &c.work, game.as_deref(), need, online);
    refused(&items, resumed(&c.work), note)
}
/// An earlier run's files are in work/ already (its paths saved, or a copy step stopped halfway in work/prep).
fn resumed(work: &str) -> bool {
    isfile(&join!(work, PATHS_FILE)) || listdir(&join!(work, "prep")).is_ok_and(|l| !l.is_empty())
}
fn refused(items: &[precheck::Item], resumed: bool, note: &mut dyn FnMut(&str)) -> Vec<String> {
    let mut out = vec![];
    for i in items {
        // an earlier run's files are in work/ already: the free space left is not the need
        let status = if i.item == "space" && resumed && i.status == "fail" { "warn" } else { i.status };
        if status == "fail" {
            let cpu = if i.item == "cpu" { "CPU: " } else { "" };
            out.push(format!("{cpu}{}", if i.fix.is_empty() { &i.detail } else { &i.fix }));
        } else if status == "warn" {
            note(&format!("precheck: {}: {}: {}", i.item, i.detail, i.fix));
        }
    }
    out
}
/// The file each file input names; a folder given for one is looked into for it (the Advanced answer of the question,
/// decrypted files): the file of that name in it (or in its USRDIR) when there is one, else the folder itself, which the
/// check then names as a folder.
fn in_folder(name: &str, path: &str) -> String {
    let want = match name {
        "eboot" => "EBOOT.elf",
        "psarc" => "data_ps3.psarc",
        _ => return path.to_string(),
    };
    let places = [join!(path, want), join!(path, "USRDIR", want)];
    places.into_iter().find(|p| isdir(path) && isfile(p)).unwrap_or_else(|| path.to_string())
}

// ------------------------------------------------------------------------------------------------- --interactive
fn notice(root: &str) -> String {
    format!(
        "Project Vekta {}: first run\nThis builds the game on this PC from your own copy. Your files are only read, \
         never changed.",
        read_version(root)
    )
}
fn dlss_question(path: &str) -> String {
    format!(
        "NVIDIA DLSS (optional, for NVIDIA RTX graphics cards): this build can download the DLSS SDK from\n\
         NVIDIA's own repository and build DLSS in. It is NVIDIA's software under NVIDIA's licence, not this project's:\n\
         \x20 {DLSS_LICENSE_URL}\n\
         \x20 (its text, downloaded: {path})\n\
         Without it the port builds with AMD FSR 3.1 as its temporal upscaler, and DLSS shows as \"(not built)\".\n\
         To change this later: {} --dlss accept (or --dlss decline).",
        if WINDOWS { "scripts\\run.cmd" } else { "scripts/run.sh" }
    )
}
/// The DLSS SDK licence's text, downloaded for the player to read (fetch-toolchain --license-only): its path, or None
/// when it could not be fetched.
fn fetch_license(c: &Ctx) -> Option<String> {
    let argv = c.tool("fetch-toolchain", &["--set", DLSS_SET, "--license-only", "--cache", &c.w("toolchain-cache")]);
    let done =
        Cmd::new(&argv).env(&c.env()).stdout(Out::Pipe).stderr(Out::Pipe).capture(Some(Duration::from_secs(120)));
    let (rc, out, _) = done.ok()?;
    let out = newlines(&String::from_utf8_lossy(&out));
    let line = splitlines(&out).into_iter().find_map(|l| l.strip_prefix("dlss-sdk ").map(String::from));
    line.filter(|_| rc == 0)
}
/// The console the first run asks in, and what it takes from oneq and intake: the tests have their own.
struct Doors<'a> {
    /// input(prompt)
    ask: &'a dyn Fn(&str) -> Res<String>,
    /// print(text)
    say: &'a dyn Fn(&str),
    /// oneq::choose on the console: (root, work, hint, saved, dlss, extra)
    #[allow(clippy::type_complexity)]
    choose: &'a dyn Fn(
        &str,
        &str,
        Option<&str>,
        &Dict,
        &mut dyn FnMut() -> Option<String>,
        &[String],
    ) -> Res<Option<Choice>>,
    /// intake::prepare
    prepare: &'a dyn Fn(&str, &Dict, Say, Files) -> Res<Dict>,
    nvidia: &'a dyn Fn() -> bool,
    license: &'a dyn Fn(&Ctx) -> Option<String>,
}
/// Once: the licence's link and text, then accept or decline; the answer is kept in work/dlss-choice.
fn ask_dlss(c: &mut Ctx, d: &Doors) -> Res<()> {
    let path = (d.license)(c).unwrap_or("(could not be downloaded; read it at the link)".into());
    (d.say)(&dlss_question(&path));
    let got = (d.ask)("Download NVIDIA DLSS and accept the NVIDIA DLSS SDK licence? [y/N] ")?;
    let yes = ["y", "yes"].contains(&strip(&got).to_lowercase().as_str());
    let choice = if yes { "accept" } else { "decline" };
    c.dlss = Some(choice.into());
    write_dlss(&c.work, choice)
}
/// The bar's share for making the copy ready (intake::prepare) before the steps, when there is one.
const PREP_SHARE: f64 = 20.0;
const BUILD_TOOLS: &str = "Download: the build tools (CMake, Ninja and ps3recomp's Python packages) from PyPI.";
/// The copy the question took, made ready by intake::prepare on the first PREP_SHARE % of the bar; its paths saved like
/// --rpcs3's. Returns [] when done, else the problems' texts.
fn make_ready(c: &mut Ctx, ident: &Dict, r: &mut Runner, d: &Doors) -> Res<Vec<String>> {
    let label = "Getting your game ready";
    r.draw(0.0, label);
    let got = {
        let shared = RefCell::new(&mut *r);
        let mut log = |l: &str| shared.borrow_mut().log.write(l);
        let mut step = |i: usize, n: usize, name: &str| {
            let part = if n > 0 { (i as f64 / n as f64).min(1.0) } else { 0.0 };
            shared.borrow_mut().draw(PREP_SHARE * part, &format!("{label}: {name}"));
        };
        (d.prepare)(&c.work, ident, &mut log, &mut step)
    };
    // any surprise is told, and the question is asked again
    let probs = match &got {
        _ if stop::seen() != 0 => return Err(Error::new("KeyboardInterrupt", "stopped")),
        Err(e) if e.name == "KeyboardInterrupt" => return Err(e.clone()),
        Err(e) => Some(vec![format!("it stopped: {}: {e}", e.name)]),
        Ok(a) if a.text("status") == "ok" => None,
        Ok(a) if a.truthy("problems") => Some(problems(a)),
        Ok(_) => Some(vec!["it did not finish".into()]),
    };
    if let Some(p) = probs {
        r.end_bar();
        return Ok(p);
    }
    let a = got?;
    c.paths.set("game", need(&a, "game")?);
    c.paths.set("eboot", need(&a, "eboot")?);
    if a.truthy("psarc") {
        c.paths.set("psarc", a.text("psarc"));
    }
    write_paths(&c.work, &c.paths, &c.root)?;
    c.cache.clear();
    r.draw(PREP_SHARE, label);
    Ok(vec![])
}
fn listed(lines: &[String]) -> String {
    lines.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")
}
/// The first run in a console: one question ("Where is your game?", oneq::choose), one confirmation with Install, then
/// one bar for making the copy ready and every step. A copy the check refuses asks the question again.
fn interactive(c: &mut Ctx, a: &Args, d: &Doors, steps: &[Step], out: &dyn Fn(&str)) -> Res<i32> {
    let say = d.say;
    say(&notice(&c.root));
    let extra: Vec<String> = if cmd_venv(c).is_empty() { vec![] } else { vec![BUILD_TOOLS.into()] };
    let rc = loop {
        quit_on_ctrl_c();
        let (root, work, saved) = (c.root.clone(), c.work.clone(), read_paths(&c.work));
        let mut wrong = Ok(());
        let mut dlss = || {
            // Windows: only with an NVIDIA driver
            if c.dlss.is_none() && dlss_unavailable(&Env::os()).is_none() && (d.nvidia)() {
                wrong = ask_dlss(c, d);
            }
            let line = "NVIDIA DLSS: downloaded from NVIDIA during the build (you accepted its licence).";
            c.dlss_on().then(|| line.into())
        };
        let choice = (d.choose)(&root, &work, given(a, "--rpcs3"), &saved, &mut dlss, &extra);
        wrong?;
        let Some(choice) = choice? else {
            note(c, "end", json!({"ok": false, "step": "question", "exit": 130}));
            say("Stopped. Nothing was installed.");
            return Ok(130);
        };
        record_copy(&choice.ident);
        if choice.kind == ChoiceKind::Files {
            for (n, p) in &choice.paths {
                c.paths.set(n, in_folder(n, &py_str(p)));
            }
            c.cache.clear();
        }
        stop::catch(true);
        let log = Log::new(c, redactor())?;
        let log_path = log.path.clone();
        say(&format!("Installing. The log: {log_path}"));
        let mut r = Runner::new(steps, log, given(a, "--status-file"), true);
        r.out = Box::new(out);
        if choice.kind == ChoiceKind::Copy {
            note(c, "start", json!({"step": "copy"}));
            let t = Instant::now();
            let probs = make_ready(c, &choice.ident, &mut r, d)?;
            let secs = t.elapsed().as_secs_f64();
            if !probs.is_empty() {
                note(c, "fail", json!({"step": "copy", "exit": 1}));
                note(c, "end", json!({"ok": false, "step": "copy", "secs": secs, "exit": 1}));
                say(&format!(
                    "Your game could not be made ready:\n{}\nAnswer the question again, or q to quit.",
                    listed(&probs)
                ));
                continue;
            }
            note(c, "done", json!({"step": "copy", "secs": secs}));
            r.bar.iter_mut().for_each(|b| b.from = PREP_SHARE);
        }
        r.stop_file = given(a, "--stop-file").map(String::from);
        let rc = r.run(c)?;
        if rc == 0 || rc == 130 {
            break rc;
        }
        if r.failed_step == "check" && !r.cpu_failed {
            say(&format!(
                "\nYour game files did not pass the check:\n{}\nAnswer the question again with another copy, or q to quit.",
                listed(&r.reasons)
            ));
            continue;
        }
        say(&format!("\nThe install stopped:\n{}\nThe whole log: {log_path}", listed(&r.reasons)));
        return Ok(rc);
    };
    if rc != 0 {
        say("Stopped. Start it again to go on where it stopped.");
        return Ok(rc);
    }
    if a.has("--cleanup") {
        say(&freed_text(&c.work));
    }
    say(&format!("Done. Play with: {}", play_command(&c.root)));
    if !WINDOWS {
        quit_on_ctrl_c();
        let wanted = match a.on_off("--desktop") {
            Some(v) => v,
            None => {
                let got = (d.ask)("Add Project Vekta to the applications menu? [Y/n] ")?;
                !["n", "no"].contains(&strip(&got).to_lowercase().as_str())
            }
        };
        if wanted {
            install_desktop(&c.root)?;
            say(&format!("Menu entry: {}", desktop_path()));
        }
    }
    Ok(rc)
}
fn no_more_answers() -> Error {
    Error::new("EOFError", "EOF when reading a line")
}
/// input(prompt)
fn input(prompt: &str) -> Res<String> {
    console(prompt);
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) => Err(no_more_answers()),
        Ok(_) => Ok(line.trim_end_matches(['\r', '\n']).to_string()),
        Err(e) => Err(e.into()),
    }
}
/// While a question waits for its answer nothing runs yet, so Ctrl+C ends this program at once: "stopped", exit code
/// 130. stop::catch, which only sets a flag, would leave the player at the question: a line is read on after a signal.
fn quit_on_ctrl_c() {
    #[cfg(unix)]
    unsafe {
        extern "C" fn on(_: i32) {
            let text = b"\nstopped\n";
            // SAFETY: both may be called in a signal handler
            unsafe {
                libc::write(1, text.as_ptr().cast(), text.len());
                libc::_exit(130);
            }
        }
        libc::signal(libc::SIGINT, on as extern "C" fn(i32) as usize);
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        if !stop::ignored(libc::SIGHUP) {
            libc::signal(libc::SIGHUP, libc::SIG_DFL);
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        unsafe extern "system" fn on(kind: u32) -> windows_sys::core::BOOL {
            if kind < 2 {
                outln!("\nstopped");
                std::process::exit(130);
            }
            0
        }
        // the handler added last is asked first: out and in again, over the one stop::catch adds for a run
        SetConsoleCtrlHandler(Some(on), 0);
        SetConsoleCtrlHandler(Some(on), 1);
    }
}

// ----------------------------------------------------------------------------------------------------- command line
/// An option's value, None when it is missing or empty.
fn given<'a>(a: &'a Args, name: &str) -> Option<&'a str> {
    a.get(name).filter(|v| !v.is_empty())
}
fn spec() -> Spec {
    let about = "The first run: check the player's own files, then patch, lift and build the port on their machine, as \
                 one command with one progress bar, and remember where the files are.";
    Spec::new("vekta firstrun", about)
        .opt("--game", "the installed game folder (NPUA80856 or NPEA00418: PARAM.SFO, TROPDIR, USRDIR) (KZ_GAME)")
        .opt("--eboot", "the decrypted EBOOT (EBOOT.elf) (KZ_EBOOT)")
        .opt(
            "--psarc",
            "the decrypted data archive (data_ps3.psarc, made by RPCS3 from the game's USRDIR/data_ps3.psarc.edat) \
             (KZ_PSARC)",
        )
        .opt(
            "--dlss",
            "accept: you accept NVIDIA's DLSS SDK licence \
             (https://github.com/NVIDIA/DLSS/blob/v310.9.16/LICENSE.txt), and the build downloads the SDK from NVIDIA \
             and builds DLSS in; decline: no DLSS. Kept for later runs (work/dlss-choice); --interactive asks once when \
             it was never answered",
        )
        .choices(&["accept", "decline"])
        .opt_maybe(
            "--rpcs3",
            "take the game from your RPCS3 (its folder, else the usual places); your RPCS3 decrypts a copy of EBOOT.BIN \
             into work/prep",
        )
        .opt(
            "--disc",
            "the game from your Killzone Trilogy disc (its folder, or PS3_EXTRA's package) or your European Killzone \
             disc (a copy of its folder) with no RPCS3 installed: the official RPCS3 is downloaded (pinned, SHA-256 \
             checked) to install and decrypt it into work/",
        )
        .opt(
            "--copy",
            "your copy of the game, whatever it is (an installed game folder, a disc copy's folder or package, a \
             PlayStation Store .pkg, a disc image .iso): vekta intake says what it is and prepares it into work/ (with \
             the official RPCS3, downloaded pinned, when needed)",
        )
        .opt(
            "--rap",
            "with --copy: the PlayStation Store licence (.rap) of the .pkg, when it is not beside it named after the \
             content ID (never read: linked or copied for the official RPCS3)",
        )
        .opt("--jobs", "parallel jobs (default: KZ_JOBS, else from free memory)")
        .int()
        .flag(
            "--cleanup",
            "after a good build, remove what no later build reads (the toolchain's downloaded archives, the Windows \
             libraries' build folder)",
        )
        .opt("--root", "the source tree (the tests use a copy)")
        .opt("--status-file", "keep the LOG line and the latest PROGRESS/RESULT line in this file")
        .opt("--stop-file", "stop when this file appears; the next run resumes there")
        .flag("--bar", "one console progress bar instead of the steps' lines")
        .flag("--interactive", "ask for the files, check them, then build")
        .flag("--dry-run", "print the plan; run and write nothing")
        .on_off(
            "--desktop",
            "add (--no-desktop: do not add) the applications-menu entry after a build; --interactive asks when neither \
             is given",
        )
        .flag("--remove-desktop", "remove the applications-menu entry and stop")
        .flag(
            "--save-paths",
            "write the paths given as options (only those) into work/paths.env and stop: the Windows setup program \
             keeps the player's answers this way, before or instead of a build",
        )
}
/// One of the routes before the steps, inside the status protocol: the setup's build page waits for a RESULT line, so a
/// failure here ends with one (it hung on a failed --rpcs3 that only printed to stderr). One PROGRESS line per file,
/// naming it: the setup shows which one (the PSN archive takes a minute or more, and the page would otherwise look
/// stuck). None: stopped by the player.
fn route(
    c: &mut Ctx,
    r: &mut Runner,
    name: &str,
    f: impl FnOnce(&mut Ctx, Say, Files) -> Res<Vec<String>>,
) -> Option<Vec<String>> {
    let head = format!("PROGRESS step=0/{} name={name}", r.steps.len());
    r.emit(&format!("{head} done=0 total=0 elapsed=0 pct=0.0"));
    let t0 = Instant::now();
    let shared = RefCell::new(r);
    let mut say = |l: &str| shared.borrow_mut().emit(l);
    let mut step = |i: usize, n: usize, file: &str| {
        let secs = t0.elapsed().as_secs();
        shared.borrow_mut().emit(&format!("{head} done={i} total={n} elapsed={secs} pct=0.0 file={file}"));
    };
    let got = f(c, &mut say, &mut step);
    if stop::seen() != 0 {
        return None;
    }
    // any surprise still ends the setup's wait
    Some(got.unwrap_or_else(|e| {
        let name = if name == "rpcs3" { "RPCS3" } else { name };
        vec![format!("the {name} step stopped: {}: {e}", e.name)]
    }))
}
/// --copy, --disc or --rpcs3: the exit code when the run ends here.
fn before_steps(c: &mut Ctx, r: &mut Runner, a: &Args) -> Option<i32> {
    // before the routes: with this archive they decrypt only the EBOOT
    if let Some(said) = edition_here(c).and_then(|e| legacy_archive(c, e.psarc)) {
        r.emit(&said);
    }
    let probs = pc_check(c, a, &mut |l| r.log.write(l));
    if !probs.is_empty() {
        errln!("firstrun: this PC cannot build the port yet:\n{}", listed(&probs));
        return Some(r.failed(c, "precheck", &probs));
    }
    let mut what = "your RPCS3";
    let (name, probs) = if let Some(p) = given(a, "--copy") {
        what = "your copy";
        ("copy", route(c, r, "copy", |c, say, step| use_copy(c, p, given(a, "--rap"), say, step)))
    } else if let Some(p) = given(a, "--disc") {
        what = "the disc";
        ("disc", route(c, r, "disc", |c, say, step| use_disc(c, p, say, step)))
    } else {
        let hint = a.get("--rpcs3").unwrap_or("");
        (
            "rpcs3",
            route(c, r, "rpcs3", |c, say, step| {
                // the same folder as --game: launch's game box (firstrun_args), which never named RPCS3
                let game_box = !hint.is_empty() && given(a, "--game").is_some_and(|g| same_dir(g, hint));
                let mut hint = hint.to_string();
                if game_box {
                    let field = rpcs3_import::game_field(&hint);
                    if let Some(text) = field.get("problem").and_then(|p| p.get("text")) {
                        what = "the game";
                        return Ok(vec![py_str(text)]);
                    }
                    hint = field.text("hint").to_string();
                }
                let probs = use_rpcs3(c, &hint, say, step)?;
                let nowhere = ["not_found", "not_rpcs3"].map(rpcs3_import::help);
                if game_box
                    && probs.first().is_some_and(|p| nowhere.contains(&p.as_str()))
                    && rpcs3_import::game_of(&hint).is_some()
                {
                    what = "the game"; // the game is there, no RPCS3 has it
                    return Ok(vec![rpcs3_import::help("game_no_rpcs3").into()]);
                }
                Ok(probs)
            }),
        )
    };
    let Some(probs) = probs else { return Some(r.cancelled(c)) };
    if probs.is_empty() {
        return None;
    }
    errln!("firstrun: {what} cannot be used:\n{}", listed(&probs));
    let reasons: Vec<String> = probs.iter().map(|p| format!("{what} cannot be used: {p}")).collect();
    Some(r.failed(c, name, &reasons))
}
fn run_main(argv: &[String]) -> Res<i32> {
    let a = match spec().parse(argv) {
        Ok(a) => a,
        Err(rc) => return Ok(rc),
    };
    if given(&a, "--rap").is_some() && given(&a, "--copy").is_none() {
        errln!("firstrun: --rap goes with --copy");
        return Ok(2);
    }
    if a.int("--jobs").is_some_and(|n| n < 1) {
        errln!("firstrun: --jobs must be 1 or more");
        return Ok(2);
    }
    let root = abspath(&a.get("--root").map_or_else(root, String::from));
    let work = match getenv("KZ_WORK") {
        w if !w.is_empty() => w,
        _ => join2(&root, "work"),
    };
    let mut options = Dict::new();
    for (name, ..) in INPUTS {
        if let Some(p) = given(&a, &format!("--{name}")) {
            options.set(name, p);
        }
    }
    let mut c = Ctx::new(&root, &work, resolve_paths(&root, &work, &options));
    c.argv = argv.to_vec();
    let asked = a.int("--jobs").and_then(|n| usize::try_from(n).ok());
    c.jobs = asked.or_else(|| env_jobs(&Env::os())).unwrap_or_else(|| jobs_for(available_ram(), None));
    if cfg!(debug_assertions) {
        c.tree_tools = getenv("VEKTA_TEST_TREE_TOOLS").split(',').map(String::from).collect();
    }
    if let Some(d) = a.get("--dlss").filter(|_| !a.has("--dry-run")) {
        write_dlss(&work, d)?;
    }
    c.dlss = a.get("--dlss").map(String::from).or_else(|| read_dlss(&work));
    if c.dlss.as_deref() == Some("accept")
        && let Some(why) = dlss_unavailable(&Env::os())
    {
        outln!("{why}");
    }
    if a.has("--save-paths") {
        if options.is_empty() {
            errln!("firstrun: --save-paths needs at least one path option");
            return Ok(2);
        }
        let mut paths = read_paths(&work);
        for (name, p) in &options {
            paths.set(name, abspath(&expanduser(&py_str(p))));
        }
        write_paths(&work, &paths, &root)?;
        outln!("paths: {}", join!(&work, PATHS_FILE));
        return Ok(0);
    }
    if a.has("--remove-desktop") {
        match remove_desktop()? {
            Some(p) => outln!("removed {p}"),
            None => outln!("no menu entry at {}", desktop_path()),
        }
        return Ok(0);
    }
    if a.has("--dry-run") {
        return dry_run(&mut c);
    }
    if a.has("--interactive") {
        say_moved(&heal_moved_paths(&mut c), &mut |l| outln!("{l}"));
        let ui: RefCell<Box<dyn Ui>> = RefCell::new(oneq::console_ui());
        let d = Doors {
            ask: &|prompt| {
                let got = input(prompt);
                if got.is_err() {
                    // the DLSS question is asked from inside oneq::choose, which would ask on
                    outln!("\nstopped");
                    std::process::exit(130);
                }
                got
            },
            say: &|l| outln!("{l}"),
            choose: &|root, work, hint, saved, dlss, extra| {
                let (mut ui, mut dlss) = (ui.borrow_mut(), |_: &mut dyn Ui| dlss());
                let got = oneq::choose(&mut **ui, root, work, hint, Some(saved), Some(&mut dlss), extra);
                if got.is_none() && ui.failed() { Err(no_more_answers()) } else { Ok(got) }
            },
            prepare: &|work, ident, log, step| intake::prepare(work, ident, None, log, step),
            nvidia: &oneq::nvidia_present,
            license: &fetch_license,
        };
        return match interactive(&mut c, &a, &d, &TABLE, &console) {
            Err(e) if ["KeyboardInterrupt", "EOFError"].contains(&e.name) => {
                outln!("\nstopped");
                Ok(130)
            }
            r => r,
        };
    }
    stop::catch(true);
    let log = Log::new(&c, redactor())?;
    let line = format!("LOG {}", log.path);
    let mut r = Runner::new(&TABLE, log, given(&a, "--status-file"), a.has("--bar"));
    r.emit(&line);
    // after the LOG line: whatever happens next, the setup's build page and the launchers have the log (issue #193)
    say_moved(&heal_moved_paths(&mut c), &mut |l| r.emit(l));
    if (given(&a, "--copy").is_some() || given(&a, "--disc").is_some() || a.has("--rpcs3"))
        && let Some(rc) = before_steps(&mut c, &mut r, &a)
    {
        return Ok(rc);
    }
    r.stop_file = given(&a, "--stop-file").map(String::from);
    let rc = r.run(&mut c)?;
    drop(r);
    if rc == 0 && a.has("--cleanup") {
        outln!("{}", freed_text(&c.work));
    }
    if rc == 0 && a.on_off("--desktop") == Some(true) && !WINDOWS {
        install_desktop(&c.root)?;
        outln!("Menu entry: {}", desktop_path());
    }
    Ok(rc)
}
/// The value of an option in a line whose parsing may have failed.
fn raw_option<'a>(argv: &'a [String], name: &str) -> Option<&'a str> {
    argv.iter().enumerate().find_map(|(i, v)| {
        if v == name {
            return argv.get(i + 1).map(String::as_str);
        }
        v.strip_prefix(name)?.strip_prefix('=')
    })
}
/// An unexpected error: its text in work/logs/firstrun-crash.log and a RESULT line with the reason in the status file, so
/// that the setup's build page and the launchers say what happened at once instead of waiting two minutes for a first
/// line (issue #193).
fn crashed(argv: &[String], text: &str) -> i32 {
    errln!("{text}");
    let work = match getenv("KZ_WORK") {
        w if !w.is_empty() => w,
        _ => join!(abspath(&raw_option(argv, "--root").map_or_else(root, String::from)), "work"),
    };
    let crash = join!(work, "logs", "firstrun-crash.log");
    let kept = makedirs(&dirname(&crash)).is_ok() && write_text(&crash, &(redactor()(text) + "\n")).is_ok();
    if let Some(status) = raw_option(argv, "--status-file") {
        let old = read_text(status).unwrap_or_default();
        let mut head = strip(old.split('\n').next().unwrap_or("")).to_string();
        if !head.starts_with("LOG ") && kept {
            head = format!("LOG {crash}");
        }
        let reason = squash(&format!("the first run stopped on an error: {text}"));
        let reason = cut(&reason, REASON_MAX);
        let _ = write_status(status, &format!("{head}\nRESULT ok=0 step=start elapsed=0\nREASON {reason}\n"));
    }
    1
}
pub fn main(argv: &[String]) -> i32 {
    let line = argv.to_vec();
    // a fault of this program is told in the same way: the release build ends right after this hook
    std::panic::set_hook(Box::new(move |info| std::process::exit(crashed(&line, &info.to_string()))));
    match run_main(argv) {
        Ok(rc) => rc,
        Err(e) if e.name == "KeyboardInterrupt" => 130,
        Err(e) => crashed(argv, &format!("{}: {e}", e.name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a small tree in it and a Ctx there, gone at the end.
    struct Here(Ctx);
    impl Here {
        fn new(name: &str) -> Here {
            let top = join!(
                realpath(&std::env::temp_dir().to_string_lossy()),
                format!("vekta-first-{name}-{}", std::process::id())
            );
            rmtree(&top);
            let h = Here(Ctx::new(&join!(&top, "root"), &join!(&top, "root", "work"), Dict::new()));
            makedirs(&h.0.work).unwrap();
            for f in ["tools/kzbuild.py", "tools/psarc_ls.py", "tools/edition_map.py", "re/eu/a.tsv", "VERSION"] {
                h.write(f, f);
            }
            h
        }
        fn p(&self, rel: &str) -> String {
            rel.split('/').fold(self.0.root.clone(), |p, n| join2(&p, n))
        }
        fn write(&self, rel: &str, data: impl AsRef<[u8]>) -> String {
            let p = self.p(rel);
            makedirs(&dirname(&p)).unwrap();
            fs::write(&p, data).unwrap();
            p
        }
        fn runner<'a>(&self, steps: &'a [Step], bar: bool) -> Runner<'a> {
            let log = Log::new(&self.0, redactor_for("/home/jane", false)).unwrap();
            Runner::new(steps, log, Some(&self.p("status.txt")), bar)
        }
    }
    impl Drop for Here {
        fn drop(&mut self) {
            rmtree(&dirname(&self.0.root));
        }
    }
    fn dict(v: Value) -> Dict {
        v.as_object().unwrap().clone()
    }
    fn env(pairs: &[(&str, &str)]) -> Env {
        let mut e = Env::default();
        pairs.iter().for_each(|(k, v)| e.set(k, *v));
        e
    }

    #[test]
    fn jobs() {
        let gib = |n: f64| Some((n * GIB as f64) as u64);
        for (avail, cores, want) in [
            (None, 16, 4), // unknown memory
            (gib(32.0), 16, 16),
            (gib(64.0), 32, 16), // never more than 16
            (gib(32.0), 8, 8),   // plenty of memory: one job per physical core
            // #209: a Steam Deck (4 physical cores, 9.1 GiB free) got 6 jobs from the old rule and ran out of memory
            (gib(9.1), 4, 3),
            (gib(14.0), 4, 4),
            (gib(7.0), 16, 2),
            (gib(2.0), 16, 1),
        ] {
            assert_eq!(jobs_for(avail, Some(cores)), want, "{avail:?} {cores}");
        }
        assert!(physical_cores().is_none_or(|n| n >= 1 && logical_cores().is_none_or(|l| n <= l)));
        assert!(available_ram().is_some_and(|m| m > 1 << 20));
        for (v, want) in [("4", Some(4)), (" 12 ", Some(12)), ("", None), ("0", None), ("x", None), ("+3", None)] {
            assert_eq!(env_jobs(&env(&[("KZ_JOBS", v)])), want, "{v}");
        }
        assert_eq!(env_jobs(&Env::default()), None);
    }
    #[test]
    fn dlss() {
        let h = Here::new("dlss");
        assert_eq!(dlss_unavailable(&env(&[("KZ_LINUX_TOOLCHAIN", "pinned")])).is_some(), !WINDOWS);
        assert_eq!(dlss_unavailable(&Env::default()), None);
        assert_eq!(read_dlss(&h.0.work), None);
        write_dlss(&h.0.work, "accept").unwrap();
        assert_eq!(fs::read(h.p("work/dlss-choice")).unwrap(), b"accept\n");
        assert_eq!(read_dlss(&h.0.work).as_deref(), Some("accept"));
        h.write("work/dlss-choice", "perhaps");
        assert_eq!(read_dlss(&h.0.work), None);
    }
    #[cfg(not(windows))]
    #[test]
    fn the_menu_entry() {
        let root = "/opt/my \"odd\" $dir";
        let text = desktop_entry(root);
        assert!(text.contains(r#"Exec="/opt/my \\"odd\\" \\$dir/tools/play.sh""#), "{text}");
        assert!(
            text.contains(&format!("Icon={root}/assets/icon.svg\n"))
                && text.ends_with("StartupWMClass=project-vekta\n")
        );
        assert!(desktop_entry("/a\\b").contains(r#"Exec="/a\\\b/tools"#));
    }
    #[test]
    fn the_steps() {
        let names: Vec<&str> = STEPS.iter().map(|s| s.0).collect();
        assert_eq!(names.join(" "), "check venv patch lift vfs dlss compile data stamp");
        // the disc package's archive is made after the build: its appearing must not make the next run lift again
        assert_eq!(TABLE[3].keys[0], "game");
        let mut h = Here::new("steps");
        h.0.paths =
            dict(json!({"game": h.p(""), "eboot": h.write("EBOOT.elf", "elf"), "psarc": h.p("data_ps3.psarc")}));
        let (game, files) = (h.0.part("game").unwrap(), h.0.part("files").unwrap());
        h.write("data_ps3.psarc", "PSAR");
        assert_eq!(h.0.part("files").unwrap(), files);
        TABLE[7].after.unwrap()(&mut h.0).unwrap();
        assert_ne!(h.0.part("files").unwrap(), files);
        h.0.cache.clear();
        assert_eq!(h.0.part("game").unwrap(), game);
    }
    /// A package without the .py files: a step's fingerprint names this program's module instead, and is not the one of
    /// a tree where the file only went missing.
    #[test]
    fn fingerprints_in_a_package() {
        let mut h = Here::new("package");
        let with = h.0.part("vfs").unwrap();
        for f in ["tools/kzbuild.py", "tools/psarc_ls.py"] {
            fs::remove_file(h.p(f)).unwrap();
        }
        h.0.cache.clear();
        let without = h.0.part("vfs").unwrap();
        let id = |i: usize| format!("vekta {} {:016x}\n", TOOL_IDS[i].0, TOOL_IDS[i].1);
        assert_eq!(without, h16(id(0) + &id(1)));
        assert_ne!(with, without);
        assert_ne!(without, h16("missing tools/kzbuild.py\nmissing tools/psarc_ls.py\n"));
        assert_eq!(source_id(b"foobar"), 0x85944171f73967e8);
        assert_eq!(
            TOOL_IDS[0].1,
            source_id(&fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/src/kzbuild.rs")).unwrap())
        );
        // the release folder: no pin and no git, the patched tree's .patchset names the patch
        h.write("work/ps3recomp-patched/.patchset", "95072bcd0674440a-ae92407\n");
        assert_eq!(h.0.pin(), "95072bcd0674440a-ae92407");
        assert!(cmd_patch(&h.0).is_empty());
    }
    #[test]
    fn a_step_for_a_source_clone() {
        let h = Here::new("clone");
        assert!(not_a_clone(&h.0, &TABLE[2]).is_none() && not_a_clone(&h.0, &TABLE[3]).is_none());
        fs::remove_file(h.p("tools/kzbuild.py")).unwrap();
        let (patch, why) = ([TABLE].map(|[_, _, p, ..]| p), not_a_clone(&h.0, &TABLE[2]).unwrap());
        assert_eq!(
            why,
            format!(
                "the step \"Patching ps3recomp\" needs a source clone's tools: there is no {}",
                h.p("tools/kzbuild.py")
            )
        );
        let mut h = h;
        let mut r = h.runner(&patch, true);
        assert_eq!((r.run(&mut h.0).unwrap(), r.reasons.clone()), (1, vec![why.clone()]));
        assert!(read_text(&h.p("status.txt")).unwrap().ends_with(&format!("step=patch elapsed=0\nREASON {why}\n")));
    }
    #[test]
    fn saved_paths() {
        let h = Here::new("paths");
        let odd = "/x/a \"b\" $c `d` \\e\\\\f";
        let paths = dict(json!({"psarc": "", "eboot": odd, "game": "C:\\Games\\Kill zone"}));
        write_paths(&h.0.work, &paths, &h.0.root).unwrap();
        assert_eq!(read_paths(&h.0.work), dict(json!({"game": "C:\\Games\\Kill zone", "eboot": odd})));
        assert_eq!(read_paths_root(&h.0.work), h.0.root);
        // no root given: the one of the file stays
        write_paths(&h.0.work, &paths, "").unwrap();
        assert_eq!(read_paths_root(&h.0.work), h.0.root);
        let given = dict(json!({"eboot": "/x/../y"}));
        let got = resolve_paths(&h.0.root, &h.0.work, &given);
        assert_eq!(
            (got.text("eboot"), got.text("psarc")),
            (abspath("/y").as_str(), h.p("Game/data_ps3.psarc").as_str())
        );
    }
    /// Issue #193: a port folder moved to another drive, the game in RPCS3's folder on a third.
    #[test]
    fn a_moved_folder() {
        let tail = join!("work", "prep", "EBOOT.elf");
        assert_eq!(own_tail("C:\\Games\\ProjectVekta\\work\\prep\\EBOOT.elf"), Some(tail.clone()));
        assert_eq!((own_tail("/x/y/EBOOT.elf"), own_tail("/x/work")), (None, None));
        let r = join!(getcwd(), "port");
        assert_eq!(under(&join!(&r, "a", "b"), &r), Some(join!("a", "b")));
        for p in [r.as_str(), &(r.clone() + "2/a"), "a", "", &dirname(&r)] {
            assert_eq!(under(p, &r), None, "{p}");
        }
        #[cfg(windows)]
        assert_eq!(under("D:\\RPCS3\\game", "C:\\Games\\Vekta"), None);
        let mut h = Here::new("moved");
        let old = join!(dirname(&h.0.root), "old");
        let made = h.write("work/prep/EBOOT.elf", "e");
        for (cache, root) in [(true, true), (false, true), (false, false)] {
            let saved = dict(json!({"game": join!(getcwd(), "gone"), "eboot": join!(&old, &tail)}));
            write_paths(&h.0.work, &saved, if root { &old } else { &h.0.root }).unwrap();
            let bdir = build_dir(&h.0);
            rmtree(&bdir);
            if cache {
                makedirs(&bdir).unwrap();
                let home = join!(&old, "port", "kz1hd").replace('\\', "/");
                fs::write(join!(&bdir, "CMakeCache.txt"), format!("x\nCMAKE_HOME_DIRECTORY:INTERNAL={home}\n"))
                    .unwrap();
            }
            h.0.paths = saved.clone();
            let want = if root || cache { normpath(&old) } else { "moved".into() };
            assert_eq!(heal_moved_paths(&mut h.0), want);
            assert_eq!((h.0.paths.text("eboot"), h.0.paths.text("game")), (made.as_str(), saved.text("game")));
            assert_eq!(read_paths(&h.0.work).text("eboot"), made);
            assert_eq!(read_paths_root(&h.0.work), h.0.root);
        }
        // a path of the player's own stays the run's
        h.0.paths.set("eboot", "/mine.elf");
        write_paths(&h.0.work, &dict(json!({"eboot": join!(&old, &tail)})), &old).unwrap();
        assert_eq!(heal_moved_paths(&mut h.0), old);
        assert_eq!(h.0.paths.text("eboot"), "/mine.elf");
    }
    /// A stand-in ELF with nothing of a program in it but its process parameters (fake_game_files.eboot_elf).
    fn eboot(sdk: u32) -> Vec<u8> {
        let mut b = b"\x7fELF\x02\x02\x01\x66".to_vec();
        b.resize(0x40, 0);
        b[0x20..0x28].copy_from_slice(&0x40u64.to_be_bytes());
        b[0x36..0x3a].copy_from_slice(&[0, 0x38, 0, 1]);
        b.extend(0x60000001u32.to_be_bytes());
        for v in [0u32, 0, 0x78, 0, 0, 0, 0, 0, 0x24, 0, 0x24, 0, 8] {
            b.extend(v.to_be_bytes());
        }
        for v in [0x24, 0x13BCC5F6, 0x00330000, sdk, 0, 0, 0, 0, 0] {
            b.extend(v.to_be_bytes());
        }
        b
    }
    #[test]
    fn a_copy_signed_again() {
        let mut h = Here::new("resigned");
        let (tested, mine) = (eboot(edition::SDK_VERSION), eboot(0x00330001));
        let sha: &'static str = sha256_hex(&tested).leak();
        let want = (tested.len() as u64, sha);
        let src = h.write("mine.elf", &mine);
        h.0.paths.set("eboot", src.as_str());
        h.0.part("files").unwrap();
        let said = resigned_eboot(&mut h.0, want).unwrap();
        let made = h.p("work/prep/EBOOT.elf");
        assert!(said.starts_with(&format!("EBOOT.elf: {src} is the tested file but for one word")), "{said}");
        assert!(
            said.contains("(3.30 here, 4.10") && said.ends_with(&format!("made from it in {made} and is used instead"))
        );
        assert_eq!((fs::read(&made).unwrap(), fs::read(&src).unwrap()), (tested, mine.clone()));
        assert!(h.0.paths.text("eboot") == made && h.0.cache.is_empty());
        // the tested file is left as it is, and one that differs in another byte is the check's to refuse
        assert_eq!(resigned_eboot(&mut h.0, want), None);
        let other = h.write("mine.elf", [&mine[..mine.len() - 1], b"X"].concat());
        h.0.paths.set("eboot", other.as_str());
        assert_eq!(resigned_eboot(&mut h.0, want), None);
        assert_eq!(h.0.paths.text("eboot"), other);
    }
    /// An install up to 0.8.x used the plaintext the port had decrypted in work/edat-cache.
    #[test]
    fn an_archive_of_an_earlier_version() {
        let mut h = Here::new("legacy");
        let sha: &'static str = sha256_hex(b"PSAR stand-in").leak();
        let dec = h.write("work/edat-cache/0123.dec", "PSAR stand-iX");
        h.write("work/edat-cache/data_ps3.psarc.ok", format!("{dec}\n"));
        h.0.paths.set("psarc", "/none");
        assert_eq!(legacy_archive(&mut h.0, (13, sha)), None);
        assert!(isfile(&dec) && h.0.paths.text("psarc") == "/none");
        fs::write(&dec, "PSAR stand-in").unwrap();
        let made = h.p("work/prep/data_ps3.psarc");
        assert_eq!(
            legacy_archive(&mut h.0, (13, sha)),
            Some(format!(
                "data_ps3.psarc: the archive an earlier version prepared ({dec}) was checked and moved to {made}"
            ))
        );
        assert!(h.0.paths.text("psarc") == made && isfile(&made) && !exists(&dec));
        assert_eq!(legacy_archive(&mut h.0, (13, sha)), None);
        // another install's (this folder was copied from it): used, and it stays there
        let other = join!(dirname(&h.0.root), "other", "work", "edat-cache", "0123.dec");
        makedirs(&dirname(&other)).unwrap();
        fs::write(&other, "PSAR stand-in").unwrap();
        h.write("work/edat-cache/data_ps3.psarc.ok", format!("{other}\n"));
        h.0.paths.set("psarc", "/none");
        assert!(legacy_archive(&mut h.0, (13, sha)).unwrap().ends_with("was checked and is used"));
        assert!(isfile(&other) && h.0.paths.text("psarc") == other);
    }
    /// The user's name in the paths the system makes with it.
    #[test]
    fn the_users_name_in_other_paths() {
        let r = redactor_with("/home/jane", of_user("jane"), false);
        for (line, want) in [
            ("/home/jane/x /var/home/jane/x", "~/x ~/x"),
            ("/run/media/jane/KZ DISC/PS3_GAME", "/run/media/~/KZ DISC/PS3_GAME"),
            ("rpcs3: /media/jane: x", "rpcs3: /media/~: x"),
            ("/media/janet/x /media/disc /mnt/jane", "/media/janet/x /media/disc /mnt/jane"),
        ] {
            assert_eq!(r(line), want);
        }
        let r = redactor_with("/var/home/jane", of_user("jane"), false);
        assert_eq!(r("/home/jane/x /var/home/jane/x"), "~/x ~/x");
        assert!(of_user("").is_empty());
        let short = vec![("C:\\Users\\JANEDO~1".to_string(), "~".to_string())];
        let r = redactor_with("C:\\Users\\Jane Doe", short, true);
        assert_eq!(r("C:\\Users\\JANEDO~1\\AppData c:/users/janedo~1/x C:/Users/Jane Doe/x"), "~\\AppData ~/x ~/x");
    }
    /// An old log that cannot be deleted (open in an editor on Windows; a folder stands for it here).
    #[test]
    fn an_old_log_that_stays() {
        let h = Here::new("old-log");
        for i in 0..KEEP_LOGS + 2 {
            h.write(&format!("work/logs/firstrun-2026010{i}-000000.log/x"), "");
        }
        assert!(isfile(&Log::new(&h.0, redactor_for("/home/jane", false)).unwrap().path));
    }
    #[test]
    fn a_folder_for_a_file() {
        let h = Here::new("folder");
        let (dir, deep) = (h.p("got"), h.write("got/USRDIR/EBOOT.elf", ""));
        assert_eq!((in_folder("eboot", &dir), in_folder("psarc", &dir)), (deep.clone(), dir.clone()));
        assert_eq!((in_folder("game", &dir), in_folder("eboot", &deep)), (dir, deep.clone()));
    }
    #[test]
    fn cleaning_up() {
        let h = Here::new("cleanup");
        for f in ["toolchain-cache/downloads/x/a", "win-deps-build/a", "toolchain-cache/cmake/a", "build/a"] {
            h.write(&format!("work/{f}"), [0; 1000]);
        }
        assert_eq!(cleanup(&h.0.work), 2000);
        assert_eq!(listdir(&h.p("work/toolchain-cache")).unwrap(), ["cmake"]);
        assert!(isfile(&h.p("work/build/a")) && !exists(&h.p("work/win-deps-build")));
    }
    #[test]
    fn the_pc_check() {
        let item = |item, status, detail: &str, fix: &str| precheck::Item {
            item,
            status,
            detail: detail.into(),
            fix: fix.into(),
            ..Default::default()
        };
        let items = [
            item("space", "fail", "C: 2.0 GB free", "Free 5 GB."),
            item("vulkan", "warn", "no loader", "Install a driver."),
            item("cpu", "fail", "x86-64-v2", ""),
            item("path", "ok", "", ""),
        ];
        for (resumed, stops, notes) in [
            (false, "Free 5 GB.|CPU: x86-64-v2", "precheck: vulkan: no loader: Install a driver."),
            (
                true, // its files are in work/ already
                "CPU: x86-64-v2",
                "precheck: space: C: 2.0 GB free: Free 5 GB.|precheck: vulkan: no loader: Install a driver.",
            ),
        ] {
            let mut said = vec![];
            let got = refused(&items, resumed, &mut |l| said.push(l.to_string()));
            assert_eq!((got.join("|").as_str(), said.join("|").as_str()), (stops, notes));
        }
        let h = Here::new("precheck");
        assert!(!resumed(&h.0.work));
        makedirs(&h.p("work/prep")).unwrap();
        assert!(!resumed(&h.0.work));
        h.write("work/prep/x", "");
        assert!(resumed(&h.0.work));
    }
    /// What the routes answer when a real copy is at hand, which no test can have.
    #[test]
    fn a_copy_made_ready() {
        let mut h = Here::new("routes");
        let (prep, game) = (h.p("work/prep"), h.p("game"));
        let (elf, psarc) = (join!(&prep, "EBOOT.elf"), join!(&prep, "data_ps3.psarc"));
        let answer = |psarc: &str, pending: bool| {
            let mut r = dict(json!({"status": "ok", "game": game, "eboot": elf, "psarc": psarc, "problems": []}));
            if pending {
                r.set("pending", "key");
            }
            r
        };
        let own = join!(&game, "data_ps3.psarc");
        let after = "; data_ps3.psarc is made after the build, with the key the game passes";
        for (from, r, want) in [
            (
                from_rpcs3 as fn(&Dict) -> Res<String>,
                answer(&psarc, false),
                format!("From RPCS3: the game in {game}; EBOOT.elf and data_ps3.psarc made by your RPCS3 in {prep}"),
            ),
            (
                from_rpcs3,
                answer(&psarc, true),
                format!("From RPCS3: the game in {game}; EBOOT.elf made by your RPCS3 in {prep}{after}"),
            ),
            (
                from_rpcs3,
                answer(&own, false),
                format!("From RPCS3: the game in {game}; EBOOT.elf made by your RPCS3 in {prep}"),
            ),
            (
                from_disc,
                answer(&psarc, true),
                format!("From the disc: the game in {game}; EBOOT.elf made in {prep}{after}"),
            ),
            (
                from_disc,
                answer("", false),
                format!("From the disc: the game installed in {game}; EBOOT.elf made in {prep}"),
            ),
            (from_copy, answer("", false), format!("Your copy is ready: EBOOT.elf in {prep}")),
        ] {
            let mut said = vec![];
            let whole = !want.starts_with("Your copy");
            h.0.paths.set("psarc", "/before");
            assert_eq!(
                take(&mut h.0, &r, whole, from, &mut |l| said.push(l.to_string())).unwrap(),
                Vec::<String>::new()
            );
            assert_eq!(said, [want]);
            assert_eq!(h.0.paths.text("psarc"), if whole { r.text("psarc") } else { "/before" });
            assert_eq!(read_paths(&h.0.work).text("eboot"), elf);
        }
        let bad =
            dict(json!({"status": "problems", "problems": [{"code": "x", "text": "RPCS3 stopped."}, {"code": "y"}]}));
        let got = take(&mut h.0, &bad, true, from_disc, &mut |_| panic!()).unwrap();
        assert_eq!(got, ["RPCS3 stopped.", "{\"code\": \"y\"}"]);
        let none = dict(json!({"status": "ok"}));
        assert_eq!(take(&mut h.0, &none, false, from_copy, &mut |_| panic!()).unwrap_err().text, "'eboot'");
    }
    #[test]
    fn output_lines() {
        let mut got = vec![];
        let text: &[u8] = b"a\r\nb\rc\n\r\n\xff \xc3\xa9\r";
        // a byte at a time: \r and \n in two reads are one end
        struct Slow<'a>(&'a [u8]);
        impl Read for Slow<'_> {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.len().min(1);
                b[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        read_lines(Slow(text), |l| {
            got.push(l);
            true
        });
        assert_eq!(got, ["a", "b", "c", "", "\u{fffd} é"]);
        assert_eq!((ninja_count("[3/12] cc"), ninja_count("[x/1]"), ninja_count("[1/2")), (Some((3, 12)), None, None));
        for (l, want) in [
            ("a.c:1: Error: x", true),
            ("FAILED: b.o", true),
            ("there is no way", true),
            ("no ", false),
            ("no: way", false),
            ("terrors, errors, failed_x", false),
            ("éerror", false),
            ("casino night", false),
        ] {
            assert_eq!(names_an_error(l), want, "{l}");
        }
        assert_eq!((cut("añb", 2), cut("a", 2)), ("añ", "a"));
    }
    #[test]
    fn the_bar() {
        let mut said = String::new();
        let mut b = Bar { last: String::new(), from: 0.0 };
        b.end(&mut |t| said += t);
        b.show(&mut |t| said += t, 50.0, "Compiling");
        b.show(&mut |t| said += t, 50.0, "Compiling");
        b.from = PREP_SHARE;
        b.show(&mut |t| said += t, 100.0, &"é".repeat(50));
        b.end(&mut |t| said += t);
        let half = format!("\r[{}{}]  50.0%  Compiling{}", "#".repeat(15), ".".repeat(15), " ".repeat(31));
        assert_eq!(said, format!("{half}\r[{}] 100.0%  {}\n", "#".repeat(30), "é".repeat(40)));
    }
    /// Issue #193: the RESULT line must arrive while the setup holds the status file open.
    #[test]
    fn a_busy_status_file() {
        let h = Here::new("status");
        let mut r = h.runner(&[], true);
        r.emit("LOG x.log");
        // a folder where the .tmp goes stands for the sharing violation
        let tmp = h.p("status.txt.tmp");
        fs::create_dir(&tmp).unwrap();
        let t = std::thread::spawn({
            let tmp = tmp.clone();
            move || {
                std::thread::sleep(Duration::from_millis(700));
                fs::remove_dir(tmp).unwrap();
            }
        });
        r.emit("PROGRESS step=1/1"); // given up after half a second
        r.emit("RESULT ok=1 step=- elapsed=202");
        t.join().unwrap();
        assert_eq!(read_text(&h.p("status.txt")).unwrap(), "LOG x.log\nRESULT ok=1 step=- elapsed=202\n");
    }
    /// The player stops while a step's grandchild holds the output open: Python waited for it, and it went on.
    #[cfg(unix)]
    #[test]
    fn a_stopped_step_leaves_nothing_running() {
        const STEPS: [Step; 2] = [
            Step {
                name: "one",
                label: "One",
                weight: 1.0,
                commands: |_| {
                    let line = "echo /home/jane/x; nice; sh -c 'echo $$ >\"$KZ_WORK/pid\"; sleep 60' & \
                                sleep 0.2; touch \"$KZ_WORK/stop\"; wait";
                    vec![vec!["sh".into(), "-c".into(), line.into()]]
                },
                ..PLAIN
            },
            Step { name: "two", label: "Two", weight: 1.0, commands: |_| panic!(), ..PLAIN },
        ];
        let mut h = Here::new("stopped");
        let t = Instant::now();
        let mut r = h.runner(&STEPS, true);
        r.stop_file = Some(h.p("work/stop"));
        assert_eq!(r.run(&mut h.0).unwrap(), 130);
        assert!(t.elapsed() < Duration::from_secs(9));
        let pid = read_text(&h.p("work/pid")).unwrap();
        // gone, or ended and not yet collected by the system's first process
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
        assert!(stat.is_empty() || stat.contains(") Z "), "{stat}");
        assert!(!exists(&h.p("work/.firstrun")));
        assert!(read_text(&h.p("status.txt")).unwrap().contains("RESULT ok=0 step=cancelled"));
        let log = read_text(&r.log.path).unwrap();
        // SAFETY: a plain question to the system
        let low = (unsafe { libc::nice(0) } + 10).min(19);
        assert!(log.contains(&format!("\n~/x\n{low}\n")) && log.contains("\n## stopped: "), "{log}");
    }
    /// --interactive with doors of its own: a copy that cannot be made ready asks again, then the steps on one bar.
    #[test]
    fn the_question() {
        const STEPS: [Step; 1] = [Step { name: "stamp", label: "Finishing", weight: 1.0, ..PLAIN }];
        let mut h = Here::new("question");
        let (said, drawn) = (RefCell::new(vec![]), RefCell::new(String::new()));
        let answers = RefCell::new(vec!["n", "Y"]);
        let copies = RefCell::new(vec!["disc", "broken"]);
        let game = h.p("game");
        let d = Doors {
            ask: &|q| {
                said.borrow_mut().push(q.to_string());
                answers.borrow_mut().pop().map(String::from).ok_or_else(no_more_answers)
            },
            say: &|t| said.borrow_mut().push(t.to_string()),
            choose: &|_, _, hint, _, dlss, extra| {
                assert_eq!((hint, extra.len()), (Some("/rpcs3"), usize::from(!WINDOWS)));
                let answer = format!("dlss {:?}", dlss());
                said.borrow_mut().push(answer);
                let path = copies.borrow_mut().pop();
                Ok(path.map(|p| Choice {
                    kind: ChoiceKind::Copy,
                    ident: dict(json!({"kind": "disc-us", "path": p})),
                    args: vec![],
                    paths: Dict::new(),
                }))
            },
            prepare: &|_, ident, log, step| {
                log("prepared");
                step(1, 2, "EBOOT.BIN");
                if ident.text("path") == "broken" {
                    return Err(Error::new("PermissionError", "no"));
                }
                Ok(dict(json!({"status": "ok", "game": game, "eboot": "/e"})))
            },
            nvidia: &|| true,
            license: &|_| None,
        };
        let line: Vec<String> = ["--rpcs3", "/rpcs3", "--no-desktop"].map(String::from).to_vec();
        let a = spec().parse(&line).unwrap();
        let out = |t: &str| drawn.borrow_mut().push_str(t);
        assert_eq!(interactive(&mut h.0, &a, &d, &STEPS, &out).unwrap(), 0);
        let text = said.borrow().join("\n");
        let asked = "Download NVIDIA DLSS and accept the NVIDIA DLSS SDK licence? [y/N] ";
        assert_eq!(text.matches(asked).count(), 1, "{text}");
        assert!(text.contains("downloaded: (could not be downloaded; read it at the link))\n"), "{text}");
        assert!(text.contains("dlss Some(\"NVIDIA DLSS: downloaded from NVIDIA during the build"), "{text}");
        let again =
            "Your game could not be made ready:\n  it stopped: PermissionError: no\nAnswer the question again, or";
        assert!(
            text.contains(again) && text.contains(&format!("Done. Play with: {}", play_command(&h.0.root))),
            "{text}"
        );
        assert_eq!(read_dlss(&h.0.work).as_deref(), Some("accept"));
        assert_eq!((h.0.paths.text("game"), read_paths(&h.0.work).text("eboot")), (h.p("game").as_str(), "/e"));
        let shown = drawn.borrow().clone();
        assert!(
            shown.contains(" 10.0%  Getting your game ready: EBOOT.BIN ")
                && shown.ends_with("100.0%  Finishing                               \n")
        );
        assert!(!shown.contains("PROGRESS") && shown.matches('\n').count() == 2, "{shown}");
        // the player quits
        copies.borrow_mut().clear();
        assert_eq!(interactive(&mut h.0, &a, &d, &STEPS, &out).unwrap(), 130);
        assert_eq!(said.borrow().last().map(String::as_str), Some("Stopped. Nothing was installed."));
    }
    #[test]
    fn options_of_a_broken_line() {
        let v: Vec<String> = ["--x", "--status-file=a=b", "--root", "/r", "--stop-file"].map(String::from).to_vec();
        assert_eq!((raw_option(&v, "--status-file"), raw_option(&v, "--root")), (Some("a=b"), Some("/r")));
        assert_eq!((raw_option(&v, "--stop-file"), raw_option(&v, "--x-file")), (None, None));
    }

    #[test]
    fn a_linux_home() {
        let r = redactor_for("/srv/players/jane", false);
        for (text, want) in [
            ("/srv/players/jane/Games and /srv/players/janet/x", "~/Games and /srv/players/janet/x"),
            ("-I/srv/players/jane//x:/srv/players/jane", "-I~//x:~"),
            ("//srv\\players/jane\\x", "~\\x"),
            ("/srv/players/jane: no", "~: no"),
            ("/srv/players/jane\n", "~\n"),
            ("/srv/players/jané/x", "/srv/players/jané/x"),
            (
                "/srv/players/jane_2 /srv/players/Jane/x /srv/player",
                "/srv/players/jane_2 /srv/players/Jane/x /srv/player",
            ),
            ("/srv/players/srv/players/jane/x", "/srv/players~/x"),
            ("", ""),
        ] {
            assert_eq!(r(text), want, "{text}");
        }
        assert_eq!(redactor_for("/srv/players/jane//", false)("/srv/players/jane/x"), "~/x");
    }
    #[test]
    fn a_home_with_an_accent() {
        for name in ["José", "Müller", "Zoë Ñandú", "Łukasz", "Иван", "山田"] {
            let h = format!("/home/{name}");
            let r = redactor_for(&h, false);
            assert_eq!(r(&format!("'{h}' {h}/a {h}: {h}\n{h}")), "'~' ~/a ~: ~\n~", "{name}");
            assert_eq!(r(&format!("{h}é/a {h}x/a")), format!("{h}é/a {h}x/a"), "{name}");
            let w = redactor_for(&format!("C:\\Users\\{name}"), true);
            for t in [name.to_string(), name.to_uppercase(), name.to_lowercase()] {
                for p in ["C:\\Users\\", "c:/users/", "C_/Users/", "C:\\\\Users\\\\"] {
                    assert_eq!(w(&format!("\"{p}{t}\" {p}{t}\\x")), "\"~\" ~\\x", "{p}{t}");
                }
            }
        }
        // the Turkish capital dotted I, and an accent written as a letter and a mark
        assert_eq!(redactor_for("C:\\Users\\İnci", true)("c:/users/inci/x"), "~/x");
        assert_eq!(redactor_for("/home/Jose\u{301}", false)("/home/Jose\u{301}: x"), "~: x");
    }
    #[test]
    fn a_windows_home() {
        let w = redactor_for("D:\\Profiles\\jane", true);
        for t in ["D:\\Profiles\\jane\\x", "D:/Profiles/jane/x", "d:/profiles/JANE/x", "D_/Profiles/jane/x"] {
            assert_eq!(w(t), format!("~{}", &t[16..]));
        }
        assert_eq!(w("D:/Profiles/janet/x E:/Profiles/jane"), "D:/Profiles/janet/x E:/Profiles/jane");
        assert_eq!(redactor_for("\\\\nas\\homes\\jane", true)("\\\\NAS\\homes\\jane\\x"), "~\\x");
        // on Linux a drive is a plain name
        assert_eq!(redactor_for("D:/x", false)("D_/x d:/x D:/x"), "D_/x d:/x ~");
    }
    /// A name that ends in a sign: Python left it in before a quote, a colon or a space.
    #[test]
    fn a_home_that_ends_in_a_sign() {
        let w = redactor_for("C:\\Users\\Jane (PC)", true);
        assert_eq!(w("\"C:\\Users\\Jane (PC)\", C:/Users/Jane (PC): C:/Users/Jane (PC)/x"), "\"~\", ~: ~/x");
        assert_eq!(redactor_for("/home/j.", false)("/home/j. /home/j.x /home/j"), "~ ~x /home/j");
    }
    #[test]
    fn no_home() {
        for h in ["", "/", "~", "//"] {
            assert_eq!(redactor_for(h, false)("~ / a//b"), "~ / a//b");
        }
    }
}
