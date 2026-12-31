//! tools/kzbuild.py: the build steps.
//!
//!     vekta kzbuild lift         work/lift: the game's code as C++
//!     vekta kzbuild vfs          work/vfs: the folder the game runs from
//!     vekta kzbuild build        work/build/KZ1HD (Linux, clang) or work/build-win/KZ1HD.exe (Windows, llvm-mingw)
//!     vekta kzbuild build --win  work/build-win/KZ1HD.exe from Linux, with the pinned llvm-mingw
//!     vekta kzbuild data         the disc package's data archive, after the build (see cmd_data); nothing when
//!                                data_ps3.psarc is already there
//!     vekta kzbuild env          the paths below, as the steps see them
//!
//! `kzbuild patch` belongs to a source clone and stays with tools/kzbuild.py (toolkit/PORTING.md): here it only says so,
//! unless the patched tree is already the one port/patches makes.
//!
//! The paths are tools/env.sh's: each KZ_* variable from the environment, else work/paths.env, else its default under
//! Game/ and work/. KZ_JOBS: parallel jobs (default: firstrun's cap from free memory and physical cores).
//! KZ_PY: the Python that runs ps3recomp's lifters (default work/venv's, else the package's, else python3 on PATH: they
//! need only the standard library). KZ_DLSS_SDK (default unset: no DLSS): the NVIDIA DLSS SDK folder, as firstrun's
//! dlss step fetches it into work/toolchain-cache/dlss-sdk after the player accepted NVIDIA's licence; the build then
//! has DLSS and its runtime library goes beside the program. Unset, the build has no DLSS and no NVIDIA file is left
//! beside it. KZ_DATA_TIMEOUT (default 300, seconds; ASSUMPTION: enough for a slow hard disk, not measured): how long
//! the data step waits for the game to pass its key. KZ_NO_LINK=1 (default unset): the build step compiles every
//! object and library but does not link the program (CI's hostile-path job; see ninja).
//! Exit 0 = done, 1 = a step failed (its reason on stderr).
use crate::args::{self, Spec};
use crate::edition::{self, Row};
use crate::fetch_toolchain::{place, symlink};
use crate::proc::{Cmd, Env, Out, code_text, myself, which_in};
use crate::py::*;
use crate::rpcs3_import::Decrypt;
use crate::{errln, firstrun, join, launch, outln, psarc, rpcs3_disc, rpcs3_import, stop};
use regex_lite::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, PipeReader, PipeWriter, Read};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

const PATH_VARS: [&str; 7] = ["KZ_GAME", "KZ_EBOOT", "KZ_PSARC", "KZ_WORK", "KZ_VFS", "PS3RECOMP_DIR", "KZ_PY"];
/// The data archive the port was made from (docs/GETTING-FILES.md) is the decrypted data_ps3.psarc (KZ_PSARC). The port
/// opens no encrypted file (patch 4023): the installed game's .edat is decrypted by the player's RPCS3 first
/// (rpcs3_import, rpcs3_disc).
const EDAT_NAME: &str = "data_ps3.psarc.edat";
const PSARC_NAME: &str = "data_ps3.psarc";

fn fail<T>(text: impl Into<String>) -> Res<T> {
    Err(Error::fail(text))
}

// ------------------------------------------------------------------------------------------------------------ paths
/// work/paths.env's `: "${VAR:=value}"` lines as {VAR: value}.
pub fn read_paths_env(path: &str) -> BTreeMap<String, String> {
    let line = Regex::new(r#"^: "\$\{(\w+):=(.*)\}"$"#).unwrap();
    let escaped = Regex::new(r#"\\([\\"$`])"#).unwrap();
    let text = read_text(path).unwrap_or_default();
    let of = |l: &str| {
        let m = line.captures(l.trim())?;
        Some((m[1].to_string(), escaped.replace_all(&m[2], "$1").into_owned()))
    };
    text.lines().filter_map(of).collect()
}
fn venv_bin(work: &str) -> String {
    join!(work, "venv", if WINDOWS { "Scripts" } else { "bin" })
}
/// The Python that stands where kzbuild.py had its own (sys.executable): on Windows the package's embeddable one
/// (work\toolchain-cache\python, neither registered nor on PATH; installer/launcher/launcher.c starts it from there),
/// else python3 on PATH.
fn own_python(e: &Env, root: &str) -> String {
    if WINDOWS {
        for w in [e.text("KZ_WORK").to_string(), join2(root, "work")] {
            let p = join!(w, "toolchain-cache", "python", "python.exe");
            if isfile(&p) {
                return p;
            }
        }
    }
    let on_path = |n: &str| which_in(n, e.text("PATH"));
    on_path("python3")
        .or_else(|| if WINDOWS { on_path("python") } else { None })
        .or_else(|| e.get("KZ_PY").filter(|p| !p.is_empty()).map(String::from))
        .unwrap_or_else(|| "python3".into())
}
/// resolve(environ, root): tools/env.sh's values (and PATH with work/venv's tools first).
pub fn resolve(env: &Env, root: &str) -> Env {
    let mut e = env.clone();
    let some = |e: &Env, k: &str| e.get(k).filter(|v| !v.is_empty()).map(String::from);
    let work = some(&e, "KZ_WORK").unwrap_or_else(|| join2(root, "work"));
    for (k, v) in read_paths_env(&join2(&work, "paths.env")) {
        e.setdefault(&k, v);
    }
    let or = |e: &mut Env, k: &str, v: String| {
        if some(e, k).is_none() {
            e.set(k, v);
        }
    };
    or(&mut e, "KZ_GAME", join!(root, "Game", "NPUA80856"));
    or(&mut e, "KZ_EBOOT", join!(root, "Game", "EBOOT.elf"));
    or(&mut e, "KZ_PSARC", join!(root, "Game", PSARC_NAME));
    or(&mut e, "KZ_WORK", work);
    let w = e.text("KZ_WORK").to_string();
    or(&mut e, "KZ_VFS", join2(&w, "vfs"));
    or(&mut e, "PS3RECOMP_DIR", join2(&w, "ps3recomp-patched"));
    let bin = venv_bin(&w);
    let venv_py = join2(&bin, if WINDOWS { "python.exe" } else { "python" });
    let py = if isfile(&venv_py) { venv_py } else { own_python(&e, root) };
    or(&mut e, "KZ_PY", py);
    e.set("KZ_ROOT", root);
    if isdir(&bin) {
        path_first(&mut e, &[bin]);
    }
    e
}
/// PATH with these folders before what it has.
fn path_first(e: &mut Env, dirs: &[String]) {
    let sep = if WINDOWS { ";" } else { ":" };
    let p = format!("{}{sep}{}", dirs.join(sep), e.text("PATH"));
    e.set("PATH", p);
}
/// The player's decrypted data_ps3.psarc. The installed game's .edat is not opened by the port (patch 4023).
fn archive(e: &Env) -> Res<String> {
    let psarc = e.text("KZ_PSARC");
    if isfile(psarc) {
        return Ok(psarc.into());
    }
    let edat = join!(e.text("KZ_GAME"), "USRDIR", EDAT_NAME);
    let more = if isfile(&edat) {
        format!(
            "; the game's {edat} is encrypted: install it in your RPCS3, then start again: it is found by itself (or \
             answer \"Where is your game?\" with your copy)"
        )
    } else {
        String::new()
    };
    fail(format!("no {psarc} (KZ_PSARC; docs/GETTING-FILES.md){more}"))
}
/// The first 12 bytes of an .edat of licence type 3, the disc package's: RPCS3 needs the key the game passes when it
/// starts (see rpcs3_import).
pub fn disc_edat(head: &[u8]) -> bool {
    head.len() == 12 && head[..4] == *b"NPD\0" && head[8..] == [0, 0, 0, 3]
}
/// The installed game's data_ps3.psarc.edat when the data step is still to make the archive from it: no KZ_PSARC yet,
/// and the disc package's .edat. Else None.
fn pending_edat(e: &Env) -> Option<String> {
    let edat = join!(e.text("KZ_GAME"), "USRDIR", EDAT_NAME);
    (!isfile(e.text("KZ_PSARC")) && head(&edat, 12).is_ok_and(|h| disc_edat(&h))).then_some(edat)
}
/// KZ_JOBS, else firstrun's cap from free memory and physical cores: every core lifting and compiling at once ran a
/// Steam Deck out of memory (#209), whichever way the build was started.
fn jobs(e: &mut Env) -> String {
    if e.text("KZ_JOBS").is_empty() {
        let n = firstrun::jobs_for(firstrun::available_ram(), firstrun::physical_cores());
        e.set("KZ_JOBS", n.to_string());
    }
    e.text("KZ_JOBS").into()
}

// -------------------------------------------------------------------------------------------------------- running
enum To<'a> {
    Through,
    Null,
    Capture,
    File(&'a str),
}
/// Runs argv and returns its output (`To::Capture`; "" for the others). stderr goes through. A non-zero exit is a Fail.
fn run<S: AsRef<str>>(argv: &[S], e: &Env, to: To) -> Res<String> {
    let mut argv: Vec<String> = argv.iter().map(|a| a.as_ref().to_string()).collect();
    if dirname(&argv[0]).is_empty() {
        // a bare name from env's PATH, on Windows too
        argv[0] = which_in(&argv[0], e.text("PATH")).unwrap_or_else(|| argv[0].clone());
    }
    let c = Cmd::new(&argv).env(e).tree(); // Ninja and the lifters end with this program
    let done = match to {
        To::Through => c.status().map(|rc| (rc, vec![])),
        To::Null => c.stdout(Out::Null).status().map(|rc| (rc, vec![])),
        To::File(p) => {
            let f = File::create(p).at(p)?;
            c.stdout(Out::File(f)).status().map(|rc| (rc, vec![]))
        }
        To::Capture => c.output(None),
    };
    let (rc, out) = done.or_else(|x| {
        fail(format!("cannot run {}: {}", argv[0], error_text(&x, (!WINDOWS).then_some(argv[0].as_str()))))
    })?;
    if rc != 0 {
        let what = argv.get(1).map(|a| basename(a)).unwrap_or_default();
        return fail(format!("{} {what} failed (exit {})", basename(&argv[0]), code_text(rc)));
    }
    Ok(newlines(&String::from_utf8_lossy(&out)))
}
/// This program's own tool, where kzbuild.py ran the script of the same name.
fn tool(name: &str, args: &[&str]) -> Vec<String> {
    myself(name).into_iter().chain(args.iter().map(|a| a.to_string())).collect()
}
fn tail(text: &str, n: usize) {
    let lines = splitlines(text);
    for l in &lines[lines.len().saturating_sub(n)..] {
        outln!("{l}");
    }
}

// ---------------------------------------------------------------------------------------------------------- patch
/// The patches, in order. One that is not in the series is an error.
fn read_series(root: &str) -> Res<Vec<String>> {
    let folder = join!(root, "port", "patches");
    let p = join2(&folder, "series");
    let text = read_text(&p).at(&p)?;
    let series: Vec<String> =
        text.lines().filter(|s| !s.trim().is_empty() && !s.starts_with('#')).map(String::from).collect();
    for p in patches(&folder)? {
        if !series.contains(&p) {
            return fail(format!("port/patches/{p} is not in port/patches/series"));
        }
    }
    Ok(series)
}
fn patches(folder: &str) -> Res<Vec<String>> {
    let mut v = listdir(folder).at(folder)?;
    v.retain(|p| p.ends_with(".patch") && !p.starts_with('.'));
    Ok(v)
}
/// The patch set a tree was made from: sha256 of the series and every patch (in name order), and the pin.
fn patchset_id(root: &str, e: &Env) -> Res<String> {
    let folder = join!(root, "port", "patches");
    let mut all = vec![];
    for name in std::iter::once("series".to_string()).chain(patches(&folder)?) {
        let p = join2(&folder, &name);
        all.extend(fs::read(&p).at(&p)?);
    }
    let sub = join!(root, "third_party", "ps3recomp");
    let git = which_in("git", e.text("PATH"));
    let head = git.and_then(|g| {
        let c = Cmd::new(&[&g, "-C", &sub, "rev-parse", "--short", "HEAD"]).env(e).stderr(Out::Null);
        c.output(None).ok().filter(|r| r.0 == 0).map(|r| String::from_utf8_lossy(&r.1).trim().to_string())
    });
    let pin = head.unwrap_or_else(|| match read_text(&(sub + ".pin")) {
        Ok(t) => {
            let t = t.trim_end_matches('\n');
            t.split('\n').map(|l| l.chars().take(7).collect()).collect::<Vec<String>>().join("\n")
        }
        Err(_) => "unknown".into(),
    });
    Ok(format!("{}-{pin}", &sha256_hex(&all)[..16]))
}
/// Applying the patches needs git, the submodule and a source clone's tools. A tree that is already port/patches's says
/// what the Python says when it finds nothing to change.
fn cmd_patch(e: &mut Env) -> Res<()> {
    let root = e.text("KZ_ROOT").to_string();
    if !isfile(&join!(&root, "third_party", "ps3recomp", "CMakeLists.txt")) {
        return fail("third_party/ps3recomp is empty; run: git submodule update --init");
    }
    let series = read_series(&root)?;
    let have = read_text(&join2(e.text("PS3RECOMP_DIR"), ".patchset")).unwrap_or_default();
    if have != patchset_id(&root, e)? + "\n" {
        return fail("the patch step needs a source clone's Python tools: run python3 tools/kzbuild.py patch");
    }
    outln!("applied {} patches", series.len());
    outln!("synced: 0 file(s) changed, 0 removed");
    Ok(())
}

// ----------------------------------------------------------------------------------------------------------- lift
/// The functions a native folder reimplements (the lifters emit them as <name>_lifted), comma-separated.
fn native_names(folder: &str, ext: &str, pattern: &str) -> String {
    let rx = Regex::new(&format!("(?m){pattern}")).unwrap();
    let mut names = vec![];
    for f in listdir(folder).unwrap_or_default().iter().filter(|f| f.ends_with(ext)) {
        let text = read_text(&join2(folder, f)).unwrap_or_default();
        names.extend(rx.captures_iter(&text).map(|m| m[1].to_string()));
    }
    names.join(",")
}
fn read_seeds(path: &str) -> Res<Vec<String>> {
    let text = read_text(path).at(path)?;
    Ok(text.lines().filter(|l| !l.starts_with('#')).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}
/// The edition of Killzone HD in KZ_GAME, from its PARAM.SFO's TITLE_ID: US or EU. KZ_EDITION overrides it; a game folder
/// without a PARAM.SFO is taken as US, the edition the port was made from.
fn edition_name(e: &Env) -> Res<&'static str> {
    if let Some(n) = e.get("KZ_EDITION").filter(|n| !n.is_empty()) {
        return match edition::named(n) {
            Some(ed) => Ok(ed.name),
            None => fail(format!("KZ_EDITION is {n}: US or EU")),
        };
    }
    match edition::sfo_title(&join2(e.text("KZ_GAME"), "PARAM.SFO")) {
        None => Ok("US"),
        Some(t) => edition::edition_of(&t).map(|ed| ed.name).map_err(Error::fail),
    }
}
/// A US EBOOT address the lift passes to a tool, in the edition `rows` maps to (none: US), as 0x hex.
fn guest(ed: &str, rows: Option<&[Row]>, us: u32) -> Res<String> {
    match rows.map_or(Some(us), |r| edition::eu(us, r)) {
        Some(a) => Ok(format!("0x{a:X}")),
        None => fail(format!("0x{us:X} has no {ed} address in re/eu/address_map.tsv")),
    }
}
fn hex32(s: &str) -> Res<u32> {
    let bad = |_| Error::new("ValueError", format!("invalid literal for int() with base 16: {}", repr(s)));
    u32::from_str_radix(s.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).map_err(bad)
}
/// gen/eboot_id.h: the size and SHA-256 of the EBOOT the lift is made from, which port/kz1hd/main.cpp checks the EBOOT
/// it loads against (eboot_check.h). Only the two numbers: nothing of the file is copied. An EU lift also defines
/// KZ_EBOOT_EDITION_EU, which the build follows (lift_defs) and main.cpp checks against KZ_EDITION_EU.
fn write_eboot_id(eboot: &str, gen_dir: &str, ed: &str) -> Res<()> {
    fs::create_dir_all(gen_dir).at(gen_dir)?;
    let (sha, size) = (sha256_file(eboot).at(eboot)?, getsize(eboot).at(eboot)?);
    let p = join2(gen_dir, "eboot_id.h");
    let text = format!(
        "/* written by tools/kzbuild.py lift: the EBOOT.elf this lift was made from (port/kz1hd/eboot_check.h) */\n\
         #define KZ_EBOOT_SHA256 \"{sha}\"\n#define KZ_EBOOT_SIZE {size}LL\n{}",
        if ed == "EU" { "#define KZ_EBOOT_EDITION_EU 1\n" } else { "" }
    );
    fs::write(&p, text).at(&p)
}
fn cmd_lift(e: &mut Env) -> Res<()> {
    let (root, py) = (e.text("KZ_ROOT").to_string(), e.text("KZ_PY").to_string());
    let recomp = e.text("PS3RECOMP_DIR").to_string();
    let tools = join2(&recomp, "tools");
    let script = |n: &str| join2(&tools, n);
    let port = join!(&root, "port", "kz1hd");
    let k = join2(e.text("KZ_WORK"), "lift");
    let eboot = e.text("KZ_EBOOT").to_string();
    if !isfile(&script("ppu_lifter.py")) {
        return fail(format!("no {}: run tools/ps3recomp-patched.sh first", script("ppu_lifter.py")));
    }
    if !isfile(&eboot) {
        return fail(format!("no EBOOT (KZ_EBOOT; docs/GETTING-FILES.md) at {eboot}"));
    }
    let analysis = join2(&k, "analysis");
    let an = |n: &str| join2(&analysis, n);
    fs::create_dir_all(&analysis).at(&analysis)?;
    // The lifters write text in the locale's encoding: UTF-8 everywhere (on Windows they would use the code page; their
    // line endings stay the system's, which clang reads the same).
    e.set("PYTHONUTF8", "1");

    outln!("== PPU");
    // The loader's view of the EBOOT (segments, imports, the functions its tables name), then the function list from
    // those and the seeds in re/function_seeds.txt.
    let ed = edition_name(e)?;
    let map = if ed == "US" { None } else { Some(edition::load(&edition::tsv(&root)).map_err(Error::fail)?) };
    let rows = map.as_deref();
    outln!("edition: {ed}");
    run(&[&py, &script("ppu_loader.py"), &eboot, "-o", &format!("{analysis}{SEP}")], e, To::Null)?;
    // The seeds are the US EBOOT's function starts; another edition's are the same functions, moved.
    let mut seeds = read_seeds(&join!(&root, "re", "function_seeds.txt"))?;
    if rows.is_some() {
        seeds = seeds.iter().map(|s| guest(ed, rows, hex32(s)?)).collect::<Res<_>>()?;
    }
    let put = |p: String, t: String| fs::write(&p, t).at(&p);
    put(an("seeds.json"), dumps(&json!(seeds)))?;
    let functions = an("functions.json");
    let (from_tables, from_seeds) = (an("EBOOT.functions.json"), an("seeds.json"));
    let a = [&py, &script("find_functions.py"), &eboot, "--seed-json", &from_tables, "--seed-json", &from_seeds];
    run(&[&a[..], &["--output", &functions]].concat(), e, To::Null)?;
    // Functions port/kz1hd/native_ppu/ reimplements: the lifter emits them as <name>_lifted.
    let native = native_names(&join2(&port, "native_ppu"), ".cpp", r"^void (func_[0-9A-F]*)\(ppu_context\* ctx\)$");
    e.set("PPU_LIFT_NATIVE", native);
    // The build globs the folder's sources: a chunk an earlier lift left there (another version's chunk count) would be
    // compiled in, so each lift starts from an empty folder, as the SPU one does. Both are written beside their place
    // (gen.new, spu.new) and moved in only when complete, so a lift cut short never leaves half a folder (CO3).
    let gen_new = join2(&k, "gen.new");
    rmtree(&gen_new);
    let mut more: Vec<String> = vec![];
    if let Some(rows) = rows {
        // Another edition's functions keep the US names the port calls (patch 3038's --func-names).
        let bad = || Error::new("ValueError", format!("{functions}: not a list of functions"));
        let v: Value = serde_json::from_slice(&fs::read(&functions).at(&functions)?).map_err(|_| bad())?;
        let starts = v.as_array().ok_or_else(bad)?.iter();
        let starts: Vec<u32> =
            starts.map(|f| hex32(f.get("start").and_then(Value::as_str).ok_or_else(bad)?)).collect::<Res<_>>()?;
        let names: BTreeMap<u32, String> = edition::func_names(&starts, rows).into_iter().collect();
        put(an("func_names.txt"), names.iter().map(|(a, n)| format!("0x{a:08X} {n}\n")).collect())?;
        more = vec!["--func-names".into(), an("func_names.txt")];
    }
    // Patch 3049's --lean-drain: no trampoline check after a direct call that cannot leave one; KZ_LEAN_DRAIN=0 (read
    // here, at lift time; default on) lifts with every check, for an A/B.
    if e.get("KZ_LEAN_DRAIN") != Some("0") {
        more.push("--lean-drain".into());
    }
    // 0x3B5CB0/0x3B5DD4: its libc setjmp/longjmp, which Lua 4.0 raises its errors with; 0x52F740: the code's end.
    let mut a = vec![py.clone(), script("ppu_lifter.py"), eboot.clone(), "--functions".into(), functions.clone()];
    a.extend(["--hle-stubs".into(), an("EBOOT.imports.json")]);
    a.extend(["--setjmp".into(), guest(ed, rows, 0x3B5CB0)?, "--longjmp".into(), guest(ed, rows, 0x3B5DD4)?]);
    a.extend(["--code-end".into(), guest(ed, rows, 0x52F740)?.to_lowercase()]);
    a.extend(more);
    a.extend(["--chunk-lines".into(), "150000".into(), "-j".into(), jobs(e)]);
    a.extend(["--output".into(), format!("{gen_new}{SEP}")]);
    let log = join2(&k, "lift.log");
    run(&a, e, To::File(&log))?;
    tail(&read_text(&log).at(&log)?, 2);
    // Guest registers in host locals inside each function (see the tool's header): ~+7% in Level 1 at 144 Hz.
    tail(&run(&[&py, &script("ppu_regcache.py"), &gen_new], e, To::Capture)?, 1);
    write_eboot_id(&eboot, &gen_new, ed)?;

    outln!("== SPU");
    // Functions port/kz1hd/native/ reimplements: the lifter emits them as <name>_lifted.
    let rx = r"^void ([a-z0-9_]*_spu_func_[0-9A-F]*)\(spu_context\* ctx\)$";
    e.set("SPU_LIFT_NATIVE", native_names(&join2(&port, "native"), ".c", rx));
    let s = join2(&k, "spu.new");
    let sp = |n: &str| join2(&s, n);
    rmtree(&s);
    fs::create_dir_all(sp("images")).at(&s)?;
    run(&[&py, &script("extract_spu_images.py"), &eboot, "--output", &sp("images")], e, To::Null)?;
    let modules = join!(&root, "tools", "extract_spu_modules.py");
    let pm = guest(ed, rows, 0x5B9180)? + ":12160";
    let a = [&py, &modules, &eboot, "--out", &s, "--pm", &pm, "--ps3recomp", &recomp];
    tail(&run(&a, e, To::Capture)?, 1);
    let (jobmods, register) = (sp("jobmods"), sp("jobmods_register.c"));
    let a = [&py, &script("lift_jobmods.py"), "--jobmods", &jobmods, "--out", &s, "--register", &register];
    tail(&run(&[&a[..], &["--symbol-prefix", "kz1"]].concat(), e, To::Capture)?, 1);
    let (images, workloads) = (sp("images"), sp("spu_workloads.c"));
    let a = [&py, &script("build_spu_workloads.py"), "--images", &images, "--lifted", &s, "--out", &workloads];
    let b = ["--register-fn", "kz1_spu_register_all", "--constructor", "--title", "kz1hd"];
    tail(&run(&[&a[..], &b].concat(), e, To::Capture)?, 1);

    // Both halves move in together, after the SPU one: a failed SPU lift keeps the old gen beside the old spu, never the
    // new PPU code beside the SPU code of another EBOOT. With spu go the folders of the firmware's MP3 decoder, lifted
    // here up to 0.5.x.
    move_in(&[(gen_new, join2(&k, "gen")), (s, join2(&k, "spu"))])?;

    // work/fw held the firmware libsre lifted by the port before 0.6.0; the SPURS queue it ran is in the runtime now.
    rmtree(&join2(e.text("KZ_WORK"), "fw"));
    Ok(())
}
/// Puts each finished folder new in its dst's place: their files flushed to disk first, so that a crash or a power cut
/// right after cannot leave the move done and a file empty (an empty spu_workloads.c, 2026-12-03).
fn move_in(pairs: &[(String, String)]) -> Res<()> {
    #[cfg(unix)]
    // SAFETY: sync takes nothing and cannot fail
    unsafe {
        libc::sync()
    };
    #[cfg(windows)] // each file is flushed (FlushFileBuffers wants the file open for writing)
    for (new, _) in pairs {
        for (d, _, files) in walk(new) {
            for f in files {
                let p = join2(&d, &f);
                File::options().read(true).write(true).open(&p).and_then(|f| f.sync_all()).at(&p)?;
            }
        }
    }
    for (new, dst) in pairs {
        rmtree(dst);
        replace(new, dst).at(new)?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------------------ vfs
/// dst -> src: a symbolic link, else (Windows without the right to make one) a hard link, else a copy.
fn link_or_copy(src: &str, dst: &str) -> Res<&'static str> {
    let src = realpath(src);
    if lexists(dst) {
        if !islink(dst) && isfile(dst) && samefile(&src, dst) {
            return Ok("kept");
        }
        fs::remove_file(dst).at(dst)?;
    }
    if symlink(&src, dst).is_ok() {
        return Ok("link");
    }
    if fs::hard_link(&src, dst).is_ok() {
        return Ok("hard link");
    }
    copy2(&src, dst).at(&src)?;
    Ok("copy")
}
fn drop_file(p: &str) -> Res<()> {
    if lexists(p) { fs::remove_file(p).at(p) } else { Ok(()) }
}
fn cmd_vfs(e: &mut Env) -> Res<()> {
    let (game, vfs, eboot) = (e.text("KZ_GAME"), e.text("KZ_VFS"), e.text("KZ_EBOOT"));
    let sfo = join2(game, "PARAM.SFO");
    for f in [sfo.as_str(), eboot] {
        if !isfile(f) {
            return fail(format!("no {f} (KZ_GAME, KZ_EBOOT; docs/GETTING-FILES.md)"));
        }
    }
    let edat = pending_edat(e);
    let src = if edat.is_some() { String::new() } else { archive(e)? };
    let u = join!(vfs, "PS3_GAME", "USRDIR");
    fs::create_dir_all(&u).at(&u)?;
    let as_sfo = join!(vfs, "PS3_GAME", "PARAM.SFO");
    make_way(&sfo, &as_sfo).at(&as_sfo)?;
    copyfile(&sfo, &as_sfo).at(&sfo)?;
    let trophies = join2(game, "TROPDIR");
    if isdir(&trophies) {
        copytree(&trophies, &join!(vfs, "PS3_GAME", "TROPDIR")).at(&trophies)?;
    } else {
        outln!("no TROPDIR in {game}: trophies are logged without their names");
    }
    // The game opens data_ps3.psarc and, when there is none, data_ps3.psarc.edat: only one of them is placed. The .edat
    // only until the data step has made the archive (the game then passes the archive's key, cmd_data).
    let (as_psarc, as_edat, as_eboot) = (join2(&u, PSARC_NAME), join2(&u, EDAT_NAME), join2(&u, "EBOOT.elf"));
    if let Some(edat) = edat {
        drop_file(&as_psarc)?;
        link_or_copy(eboot, &as_eboot)?;
        link_or_copy(&edat, &as_edat)?;
        outln!("vfs: {vfs} (the data archive and its movies come in the data step, after the build)");
        return Ok(());
    }
    drop_file(&as_edat)?;
    let how = [link_or_copy(eboot, &as_eboot)?, link_or_copy(&src, &as_psarc)?];
    if how.contains(&"copy") {
        outln!("note: no links on this file system: EBOOT.elf and data_ps3.psarc were copied into the game folder");
    }
    psarc::extract_matching(&src, &u, &[".avi"], &mut |_| {}).map_err(|x| Error::fail(x.to_string()))?;
    let n: usize = walk(&u).iter().map(|(_, _, f)| f.iter().filter(|f| f.ends_with(".avi")).count()).sum();
    outln!("vfs: {vfs} ({n} movies)");
    Ok(())
}

// ----------------------------------------------------------------------------------------------------------- data
/// The game's environment in the data step: none of the switches that trace, dump, record or let a debugger in, so
/// nothing beyond the usual log is written while the process holds the key (these and any *_DUMP* or *_TRACE* switch).
const DATA_DROP: [&str; 4] = ["KZ_PTRACER", "LD_RECORD", "KZ_CRASH_TEST", "KZ_KLIC_PIPE"];

/// Overwrites bytes that held the key, in a way the compiler does not leave out.
fn wipe(b: &mut [u8]) {
    for x in b {
        // SAFETY: a valid byte of the slice
        unsafe { std::ptr::write_volatile(x, 0) };
    }
}
/// What the game sent: at most 21 bytes (a record is 20). Wiped when dropped; it has no Debug.
struct Record(Vec<u8>);
impl Drop for Record {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl Record {
    fn read(mut r: PipeReader) -> Record {
        let mut b = Record(vec![0; 21]); // one buffer, never moved: no second copy of the key is left in memory
        let mut n = 0;
        while n < b.0.len() {
            match r.read(&mut b.0[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        b.0.truncate(n);
        b
    }
    /// The key as RPCS3 reads it (32 hex digits), when this is a whole record.
    fn key(&self) -> Option<Key> {
        let b = &self.0;
        if b.len() != 20 || b[..4] != *b"KZK1" || b[4..].iter().all(|x| *x == 0) {
            return None;
        }
        let mut k = String::with_capacity(32);
        for x in &b[4..] {
            for d in [x >> 4, x & 15] {
                k.push(char::from(b"0123456789ABCDEF"[d as usize]));
            }
        }
        Some(Key(k))
    }
}
struct Key(String);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: zeros are valid UTF-8
        wipe(unsafe { self.0.as_bytes_mut() });
    }
}

/// The started game, in a group or job of its own.
struct Game {
    #[cfg(unix)]
    child: std::process::Child,
    #[cfg(windows)]
    child: crate::win::OnlyChild,
}
impl Game {
    /// Starts the game with its output in log and the pipe's write end w: its number is in KZ_KLIC_PIPE, and it is the
    /// one thing the game inherits beside its standard streams, whatever this program itself was started with.
    fn start(argv: &[String], cwd: &str, mut env: Env, log: File, w: PipeWriter) -> io::Result<Game> {
        env.0.retain(|k, _| !DATA_DROP.contains(&k.as_str()) && !k.contains("_DUMP") && !k.contains("_TRACE"));
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            let fd = w.as_raw_fd(); // never 0 to 2, which the game refuses: Rust keeps those open from its start
            env.set("KZ_KLIC_PIPE", fd.to_string());
            let mut c = std::process::Command::new(&argv[0]);
            c.args(&argv[1..]).current_dir(cwd).env_clear().envs(&env.0);
            c.stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log);
            let me = std::process::id();
            // SAFETY: only system calls that are allowed between fork and exec, and no memory of ours
            unsafe {
                c.pre_exec(move || {
                    libc::setsid();
                    crate::proc::end_with_parent(me, libc::SIGKILL);
                    close_on_exec_but(fd);
                    Ok(())
                });
            }
            Ok(Game { child: c.spawn()? })
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            env.set("KZ_KLIC_PIPE", (w.as_raw_handle() as usize).to_string());
            Ok(Game { child: crate::win::spawn_only(argv, cwd, &env, &log, &w)? })
        }
    }
    /// The exit code, None when it still runs after t (or when `stop` says so).
    fn wait(&mut self, t: Duration) -> io::Result<Option<i32>> {
        let end = Instant::now() + t;
        loop {
            #[cfg(unix)]
            let rc = self.child.try_wait()?.map(|s| {
                use std::os::unix::process::ExitStatusExt;
                s.code().unwrap_or_else(|| -s.signal().unwrap_or(1))
            });
            #[cfg(windows)]
            let rc = self.child.poll()?;
            if rc.is_some() || Instant::now() >= end || stop::seen() != 0 {
                return Ok(rc);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// Ends the game and whatever it started; its exit code.
    fn kill(&mut self) -> Option<i32> {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            // SAFETY: the group is the child's own (setsid), and the child is not reaped yet
            unsafe { libc::killpg(self.child.id() as i32, libc::SIGKILL) };
            self.child.wait().ok().map(|s| s.code().unwrap_or_else(|| -s.signal().unwrap_or(1)))
        }
        #[cfg(windows)]
        self.child.kill()
    }
}
/// Every open file above the standard streams closes when the game starts, but fd stays open. Between fork and exec.
#[cfg(unix)]
unsafe fn close_on_exec_but(fd: i32) {
    unsafe {
        const CLOSE_RANGE_CLOEXEC: libc::c_uint = 4;
        if libc::syscall(libc::SYS_close_range, 3 as libc::c_uint, libc::c_uint::MAX, CLOSE_RANGE_CLOEXEC) != 0 {
            // a kernel before 5.11
            let mut l: libc::rlimit = std::mem::zeroed();
            libc::getrlimit(libc::RLIMIT_NOFILE, &mut l);
            for n in 3..l.rlim_cur.min(1 << 20) as i32 {
                libc::fcntl(n, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
        libc::fcntl(fd, libc::F_SETFD, 0);
    }
}

struct Sent {
    record: Record,
    rc: Option<i32>,
    timed_out: bool,
}
/// Starts the game in its prepare mode (main.cpp, KZ_KLIC_PIPE) with the write end of a new pipe, and reads what it
/// sends. This process keeps none of that end. The game is stopped after secs without a record, and 10 s after one. On
/// Windows it is in a job that ends it when this process ends, even when the setup's stop button ends this process
/// outright.
fn klic_from_game(argv: &[String], cwd: &str, env: Env, log: &str, secs: u64) -> Res<Sent> {
    let (r, w) = io::pipe()?;
    let f = File::create(log).at(log)?;
    let mut game = Game::start(argv, cwd, env, f, w).at(&argv[0])?;
    let (tx, rx) = channel();
    std::thread::spawn(move || tx.send(Record::read(r)));
    let end = Instant::now() + Duration::from_secs(secs);
    let stopped = |game: &mut Game| {
        game.kill();
        Err(Error::new("SystemExit", "130"))
    };
    let record = loop {
        if stop::seen() != 0 {
            return stopped(&mut game);
        }
        let left = end.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(b) => break Some(b),
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            Err(_) => break None,
        }
    };
    let Some(record) = record else {
        game.kill();
        // the pipe closes with the game: the thread ends, and wipes what it had when nobody takes it
        let _ = rx.recv_timeout(Duration::from_secs(5));
        return Ok(Sent { record: Record(vec![]), rc: None, timed_out: true });
    };
    let rc = game.wait(Duration::from_secs(10)).unwrap_or(None);
    if stop::seen() != 0 {
        return stopped(&mut game);
    }
    Ok(Sent { record, rc: rc.or_else(|| game.kill()), timed_out: false })
}

/// The RPCS3 that decrypts the archive: the disc route's pinned one when the game was installed from the disc
/// (work/prep/disc), else the one the RPCS3 route used (its record in work/prep), else the player's own found from the
/// RPCS3 folder the game is in (rpcs3_import::find_exe). An argv prefix, or None.
pub fn data_rpcs3(e: &Env) -> Option<Vec<String>> {
    let game = abspath(e.text("KZ_GAME"));
    let prep = abspath(&join2(e.text("KZ_WORK"), "prep"));
    if game.starts_with(&format!("{}{SEP}", join2(&prep, "disc"))) {
        return rpcs3_disc::installed_exe(e.text("KZ_WORK"));
    }
    let recorded = rpcs3_import::recorded_exe(&prep).filter(|x| !x.is_empty());
    recorded.or_else(|| rpcs3_import::find_exe(rpcs3_import::rpcs3_root_of(&game).as_deref(), None, None))
}
/// Where the data step makes the archive: KZ_PSARC when it is in work, else work/prep/data_ps3.psarc (the default
/// KZ_PSARC, Game/data_ps3.psarc, is outside work), which cmd_data then saves in work/paths.env.
pub fn data_target(e: &Env) -> String {
    let (w, dst) = (abspath(e.text("KZ_WORK")), abspath(e.text("KZ_PSARC")));
    if dst.starts_with(&format!("{w}{SEP}")) { dst } else { join!(w, "prep", PSARC_NAME) }
}
/// work/paths.env with its KZ_PSARC line set to path (firstrun's form; the other lines are kept).
fn save_psarc(work: &str, path: &str) -> Res<()> {
    let p = join2(work, "paths.env");
    let old = read_text(&p).unwrap_or_default();
    let mut lines: Vec<String> =
        splitlines(&old).iter().filter(|l| !l.starts_with(": \"${KZ_PSARC:=")).map(|l| l.to_string()).collect();
    let mut v = String::new();
    for c in path.chars() {
        if "\\\"$`".contains(c) {
            v.push('\\');
        }
        v.push(c);
    }
    lines.push(format!(": \"${{KZ_PSARC:={v}}}\""));
    write_replace(&p, &(lines.join("\n") + "\n")).at(&p)
}
/// With KZ_PSARC there: nothing. With the disc package's .edat (pending_edat): the built game runs once from work/vfs
/// without a window and hands the key it passes for its data archive to this step over a pipe (main.cpp's prepare mode,
/// patch 4024); the player's RPCS3 decrypts the archive with it into KZ_PSARC (rpcs3_import::decrypt with a key), checked
/// by size and SHA-256; then work/vfs gets the archive and its movies (cmd_vfs). The key goes to no file, log, command
/// line, environment or error text; the game's log is work/prepare-data.log. On Windows RPCS3 runs in a hidden console
/// of its own and gets the key on its input from console_feed.
fn cmd_data(e: &mut Env) -> Res<()> {
    let Some(edat) = pending_edat(e) else {
        archive(e)?;
        outln!("data: the decrypted data_ps3.psarc is used as it is; nothing to prepare");
        return Ok(());
    };
    let w = abspath(e.text("KZ_WORK"));
    let dst = data_target(e);
    let Some(exe) = data_rpcs3(e).filter(|x| !x.is_empty()) else {
        return fail(rpcs3_import::help("no_exe"));
    };
    let vfs = e.text("KZ_VFS").to_string();
    let u = join!(&vfs, "PS3_GAME", "USRDIR");
    // A vfs step skipped as done can leave an archive that is gone, or no .edat: the game would then never ask for the
    // key and the step would wait out KZ_DATA_TIMEOUT (seen on Windows, 2026-12-22). Place the .edat again.
    if lexists(&join2(&u, PSARC_NAME)) || !isfile(&join2(&u, EDAT_NAME)) {
        cmd_vfs(e)?;
    }
    // The stop button and firstrun's --timeout send SIGTERM to this process only: from here on it is a flag, so that
    // klic_from_game and rpcs3_import stop the game and RPCS3, which run in sessions of their own.
    stop::catch(true);
    let ended = || if stop::seen() != 0 { Err(Error::new("SystemExit", "130")) } else { Ok(()) };
    let (argv, _, mut env, _) = launch::plan(e.text("KZ_ROOT"), Some(e), false, true).map_err(Error::fail)?;
    let log = join2(&w, "prepare-data.log");
    // The run folder, not the saves folder: the game stops at the archive's key, before it reads a save.
    env.set("PS3RECOMP_VK_WINDOW", "0");
    env.set("KZ_LOG", log.as_str());
    env.set("PS3_VFS_ROOT", vfs.replace('\\', "/"));
    let secs = match e.text("KZ_DATA_TIMEOUT") {
        "" => 300,
        t => t
            .trim()
            .parse()
            .map_err(|_| Error::new("ValueError", format!("invalid literal for int() with base 10: {}", repr(t))))?,
    };
    outln!("data: starting the game once, without a window, for the key of its data archive ({log})");
    let sent = klic_from_game(&argv, &vfs, env, &log, secs)?;
    if sent.timed_out {
        return fail(format!(
            "the game did not pass the key of its data archive within {secs} s (KZ_DATA_TIMEOUT); see {log}"
        ));
    }
    let Some(key) = sent.record.key() else {
        let text = read_text(&log).at(&log)?;
        let lines = splitlines(&text);
        return fail(format!(
            "the game stopped (exit {}) without passing the key of its data archive ({} bytes came); the last lines of \
             {log}:\n{}",
            sent.rc.map_or_else(|| "None".into(), code_text),
            sent.record.0.len(),
            lines[lines.len().saturating_sub(12)..].join("\n")
        ));
    };
    drop(sent);
    outln!("data: the game passed its data key; your RPCS3 decrypts the archive now (3 GB, a minute or two)");
    let title = edition::sfo_title(&join2(e.text("KZ_GAME"), "PARAM.SFO")).unwrap_or_default();
    let title = if rpcs3_import::TITLES.contains(&title.as_str()) { title } else { rpcs3_import::TITLE.into() };
    let spec = rpcs3_import::files_for(&title).1;
    let out_name = spec.out_name.clone();
    let what = Decrypt {
        exe: &exe,
        sources: &[(edat, spec)],
        prep: &dirname(&dst),
        hdd0: None,
        title: rpcs3_import::TITLE,
        key: Some(&key.0),
    };
    let res = rpcs3_import::decrypt(&what, &mut |line| outln!("{line}"), &mut |_, _, _| {});
    drop(key);
    ended()?;
    let res = res?;
    if !res.truthy("ok") {
        let of = |p: &Value| p.get("text").and_then(Value::as_str).unwrap_or("").to_string();
        let texts: Vec<String> = res.get("problems").and_then(Value::as_array).into_iter().flatten().map(of).collect();
        return fail(format!("your RPCS3 did not make the data archive: {}", texts.join("; ")));
    }
    let made = res.get("files").and_then(|f| f.get(&out_name)).and_then(Value::as_str).unwrap_or("").to_string();
    replace(&made, &dst).at(&made)?;
    if dst != abspath(e.text("KZ_PSARC")) {
        save_psarc(&w, &dst)?;
        outln!("data: KZ_PSARC is now {dst} (saved in {})", join2(&w, "paths.env"));
        e.set("KZ_PSARC", dst);
    }
    cmd_vfs(e)?;
    ended()
}

// ---------------------------------------------------------------------------------------------------------- build
fn lift_defs(e: &Env) -> Res<Vec<String>> {
    let lift = join2(e.text("KZ_WORK"), "lift");
    if !isfile(&join!(&lift, "gen", "ppu_recomp.h")) {
        return fail(format!("no lift in {lift}: run tools/lift.sh first"));
    }
    let id = join!(&lift, "gen", "eboot_id.h");
    // the edition the lift was made from
    let ed = if read_text(&id).at(&id)?.contains("KZ_EBOOT_EDITION_EU") { "EU" } else { "US" };
    Ok(vec![
        format!("-DPS3RECOMP_DIR={}", e.text("PS3RECOMP_DIR")),
        format!("-DRECOMP_DIR={}", join2(&lift, "gen")),
        format!("-DSPU_DIR={}", join2(&lift, "spu")),
        format!("-DKZ_EDITION={ed}"),
    ])
}
fn is_object(n: &str) -> bool {
    [".o", ".obj", ".a", ".lib"].iter().any(|x| n.ends_with(x))
}
/// The targets of `ninja -t targets all` that are objects or static libraries: everything the program's link reads but
/// the link itself (KZ_NO_LINK).
fn objects_only(listing: &str) -> Vec<String> {
    let name = |l: &str| l.rsplit_once(": ").map_or("", |x| x.0).trim().to_string();
    splitlines(listing).into_iter().map(name).filter(|n| is_object(n)).collect()
}
/// The objects and static libraries `ninja -t query PROGRAM` names as the program's inputs (explicit and implicit): what
/// its link reads (KZ_NO_LINK). Not every object in the build graph: ps3recomp is added with EXCLUDE_FROM_ALL, and its
/// own tests (v0.20.0 brought one that does not build against the port's patches) stay out, as in a real build.
fn link_inputs(query: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut inputs = false;
    for t in splitlines(query).into_iter().map(str::trim) {
        if t.starts_with("input:") {
            inputs = true;
        } else if t.starts_with("outputs:") {
            inputs = false;
        } else if inputs && !t.starts_with("||") {
            let name = t.strip_prefix('|').map_or(t, str::trim);
            if is_object(name) && !out.iter().any(|o| o == name) {
                out.push(name.into());
            }
        }
    }
    out
}
/// Ninja in the build folder. KZ_NO_LINK=1 (default unset; CI's hostile-path job, which builds from a stand-in lift,
/// tools/stub_lift.py): every object and static library, not the program itself.
fn ninja(e: &mut Env, b: &str) -> Res<()> {
    let j = jobs(e);
    let build = ["ninja", "-C", b, "-j", &j];
    if e.get("KZ_NO_LINK") != Some("1") {
        return run(&build, e, To::Through).map(|_| ());
    }
    let listed = run(&["ninja", "-C", b, "-t", "targets", "all"], e, To::Capture)?;
    let there = |n: &&str| splitlines(&listed).iter().any(|l| l.starts_with(&format!("{n}: ")));
    let targets = match ["KZ1HD.exe", "KZ1HD"].into_iter().find(there) {
        Some(prog) => link_inputs(&run(&["ninja", "-C", b, "-t", "query", prog], e, To::Capture)?),
        None => objects_only(&listed),
    };
    if targets.is_empty() {
        return fail(format!("KZ_NO_LINK: ninja lists no object in {b}"));
    }
    outln!("build: KZ_NO_LINK=1, {} objects and libraries, no link", targets.len());
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    run(&[&build[..], &targets].concat(), e, To::Through).map(|_| ())
}
/// The -march of the build (KZ_MARCH, default x86-64-v3): the Linux and Windows builds both pass it to CMake.
pub fn march(env: &Env) -> String {
    env.get("KZ_MARCH").filter(|m| !m.is_empty()).unwrap_or("x86-64-v3").into()
}
/// cpu_required(march): the x86-64 level port/kz1hd/cpu_check.c checks for with that -march (CMakeLists.txt's rule): 2,
/// 3 or 4; None for any other (no check).
pub fn cpu_required(m: &str) -> Option<u32> {
    m.strip_prefix("x86-64-v").and_then(|v| ["2", "3", "4"].contains(&v).then(|| v.parse().ok())?)
}
/// CMake's own words are dropped; its errors come on stderr.
fn configure(e: &Env, b: &str, options: &[String]) -> Res<()> {
    let src = join!(e.text("KZ_ROOT"), "port", "kz1hd");
    let a = ["cmake", "-G", "Ninja", "-S", &src, "-B", b].map(String::from);
    run(&[&a[..], options].concat(), e, To::Null).map(|_| ())
}
/// KZ_BUILD, else the folder of that name in work.
fn build_dir(e: &Env, name: &str) -> String {
    let own = e.get("KZ_BUILD").filter(|b| !b.is_empty());
    own.map_or_else(|| join2(e.text("KZ_WORK"), name), String::from)
}
/// Linux build of the port: clang, Ninja and the Vulkan renderer. KZ_MARCH sets -march (default x86-64-v3).
/// KZ_LINUX_TOOLCHAIN=pinned (the Linux release folder's run.sh sets it) builds with the pinned toolchain instead of the
/// system's: build_linux_pinned.
fn build_linux(e: &mut Env) -> Res<()> {
    if e.get("KZ_LINUX_TOOLCHAIN") == Some("pinned") {
        return build_linux_pinned(e);
    }
    let b = build_dir(e, "build");
    let defs = lift_defs(e)?;
    // -O1 for the base flags, as in the maintainer's build; the lifted PPU code gets KZ_PPU_OPT (-O2) on its own.
    let mut o: Vec<String> =
        ["-DCMAKE_C_COMPILER=clang", "-DCMAKE_CXX_COMPILER=clang++", "-DCMAKE_C_FLAGS=-O1", "-DCMAKE_CXX_FLAGS=-O1"]
            .map(String::from)
            .to_vec();
    o.extend([format!("-DKZ_MARCH={}", march(e)), "-DPS3RECOMP_RSX_VULKAN=ON".into(), dlss_def(e, &LINUX)?]);
    o.extend(defs);
    configure(e, &b, &o)?;
    ninja(e, &b)?;
    place_dlss(e, &b, &LINUX)?;
    if e.get("KZ_NO_LINK") != Some("1") {
        outln!("build: {}", join2(&b, "KZ1HD"));
    }
    Ok(())
}

/// The NGX library each build links and the DLSS runtime library it puts beside the program (the SDK's own paths; NGX
/// looks in the program's folder).
struct Dlss {
    lib: &'static str,
    runtime: &'static str,
    names: &'static str,
}
const LINUX: Dlss = Dlss {
    lib: "lib/Linux_x86_64/libnvsdk_ngx.a",
    runtime: "lib/Linux_x86_64/rel",
    names: r"^libnvidia-ngx-dlss\.so(\.[0-9.]+)?$",
};
const WIN: Dlss = Dlss {
    lib: "lib/Windows_x86_64/x64/nvsdk_ngx_s.lib",
    runtime: "lib/Windows_x86_64/rel",
    names: r"(?i)^nvngx_dlss\.dll$",
};
fn in_sdk(sdk: &str, rel: &str) -> String {
    rel.split('/').fold(sdk.to_string(), |a, b| join2(&a, b))
}
/// -DPS3RECOMP_DLSS_SDK from KZ_DLSS_SDK; empty when unset, so a build reconfigured after a decline drops it.
fn dlss_def(e: &Env, target: &Dlss) -> Res<String> {
    let sdk = e.text("KZ_DLSS_SDK");
    if !sdk.is_empty() && !isfile(&in_sdk(sdk, target.lib)) {
        return fail(format!("KZ_DLSS_SDK={sdk} is not the DLSS SDK (no {})", target.lib));
    }
    Ok(format!("-DPS3RECOMP_DLSS_SDK={sdk}"))
}
/// The DLSS runtime library beside the program when the build has DLSS; otherwise none is left there. A copy, not a link
/// as `place` makes: players swap that file, and writing over a link would change the SDK's own file, which
/// fetch-toolchain --set checks against its pin.
fn place_dlss(e: &Env, b: &str, target: &Dlss) -> Res<()> {
    let sdk = e.text("KZ_DLSS_SDK");
    let src = in_sdk(sdk, target.runtime);
    let rx = Regex::new(target.names).unwrap();
    let of =
        |d: &str| -> Res<BTreeSet<String>> { Ok(listdir(d).at(d)?.into_iter().filter(|n| rx.is_match(n)).collect()) };
    let want = if !sdk.is_empty() && isdir(&src) { of(&src)? } else { BTreeSet::new() };
    if !isdir(b) {
        return Ok(());
    }
    for n in of(b)?.difference(&want) {
        drop_file(&join2(b, n))?;
    }
    for n in &want {
        let (s, d) = (join2(&src, n), join2(b, n));
        if !exists(&d) || getmtime(&s).at(&s)? > getmtime(&d).at(&d)? {
            copy2(&s, &d).at(&s)?;
        }
    }
    Ok(())
}

const LINUX_PINNED: &str = "zig,cmake-linux,ninja-linux,sdl2-src,ffmpeg-linux,zlib,glslang,vulkan-headers";
/// KZ1HD with the pinned Linux toolchain (tools/release/toolchain.json, host native): Zig as the compiler for
/// x86_64-linux-gnu.2.31 (tools/release/zig/, port/cmake/zig-linux.cmake), the pinned CMake and Ninja, and the libraries
/// build_linux_deps builds; nothing from the system but Python. The program needs only glibc 2.31 or newer, the system's
/// libSDL2-2.0.so.0 and a Vulkan driver; the pinned FFmpeg goes to <build>/lib (links to the staged libraries, see
/// place), which tools/play.sh puts on LD_LIBRARY_PATH.
fn build_linux_pinned(e: &mut Env) -> Res<()> {
    let (root, w) = (e.text("KZ_ROOT").to_string(), e.text("KZ_WORK").to_string());
    let b = build_dir(e, "build");
    let (cache, deps) = (join2(&w, "toolchain-cache"), join2(&w, "linux-deps"));
    run(&tool("fetch-toolchain", &["--only", LINUX_PINNED]), e, To::Null)?;
    run(&tool("build-linux-deps", &["--cache", &cache, "--prefix", &deps]), e, To::Through)?;
    path_first(e, &[join!(&cache, "cmake-linux", "bin"), join2(&cache, "ninja-linux")]);
    e.set("KZ_ZIG", join!(&cache, "zig", "zig"));
    let include = join2(&deps, "include");
    let mut o = vec![
        format!("-DCMAKE_TOOLCHAIN_FILE={}", join!(&root, "port", "cmake", "zig-linux.cmake")),
        format!("-DKZ_LINUX_DEPS={deps}"),
        "-DCMAKE_C_FLAGS=-O1".into(),
        "-DCMAKE_CXX_FLAGS=-O1".into(),
        format!("-DKZ_MARCH={}", march(e)),
        "-DPS3RECOMP_RSX_VULKAN=ON".into(),
        format!("-DPS3RECOMP_VULKAN_INCLUDE_DIR={include}"),
        format!("-DKZ_FFMPEG_INCLUDE_DIR={include}"),
        format!("-DPython3_EXECUTABLE={}", own_python(e, &root)),
        // the link-only SDL2 in linux-deps must never be found at run time: no build RPATH
        "-DCMAKE_SKIP_BUILD_RPATH=ON".into(),
        // pkg-config answers with the system's libraries, past the toolchain file's rule that only linux-deps is
        // searched: ps3recomp's Metal shader part took an installed libspirv-cross-c-shared, which Zig cannot link
        "-DCMAKE_DISABLE_FIND_PACKAGE_PkgConfig=ON".into(),
        dlss_def(e, &LINUX)?,
    ];
    o.extend(lift_defs(e)?);
    configure(e, &b, &o)?;
    ninja(e, &b)?;
    place_dlss(e, &b, &LINUX)?;
    let (from, lib) = (join2(&deps, "ffmpeg"), join2(&b, "lib"));
    fs::create_dir_all(&lib).at(&lib)?;
    for f in listdir(&from).at(&from)? {
        let (src, dst) = (join2(&from, &f), join2(&lib, &f));
        if let Ok(to) = fs::read_link(&src) {
            drop_file(&dst)?;
            symlink(&to.to_string_lossy(), &dst).at(&dst)?;
        } else {
            place(&src, &dst)?;
        }
    }
    if e.get("KZ_NO_LINK") != Some("1") {
        outln!("build: {}", join2(&b, "KZ1HD"));
    }
    Ok(())
}

const FFMPEG_HEADERS: [&str; 5] = ["libavcodec", "libavformat", "libavutil", "libswscale", "libswresample"];
/// KZ1HD.exe with the pinned toolchain (tools/release/toolchain.json): llvm-mingw, SDL2, zlib, glslang, the Vulkan
/// headers and FFmpeg's LGPL build, fetched and checked by fetch_toolchain, the libraries built and staged by
/// build_win_deps (both do nothing when that is done). On Windows, CMake and Ninja come from the same cache.
fn build_windows(e: &mut Env) -> Res<()> {
    let (root, w) = (e.text("KZ_ROOT").to_string(), e.text("KZ_WORK").to_string());
    let b = build_dir(e, "build-win");
    let defs = lift_defs(e)?;
    let (cache, deps) = (join2(&w, "toolchain-cache"), join2(&w, "win-deps"));
    let llvm = if WINDOWS { "llvm-mingw" } else { "llvm-mingw-linux" };
    let tools = if WINDOWS { "llvm-mingw,cmake,ninja" } else { llvm };
    if WINDOWS {
        // the cache's CMake and Ninja, before any on PATH
        path_first(e, &[join!(&cache, "cmake", "bin"), join2(&cache, "ninja")]);
    }
    let only = format!("{tools},sdl2,zlib,glslang,vulkan-headers");
    run(&tool("fetch-toolchain", &["--only", &only]), e, To::Null)?;
    // FFmpeg (served from this repository's deps-ffmpeg-* release): when it cannot be fetched (offline), the host's
    // headers and no DLLs.
    if run(&tool("fetch-toolchain", &["--only", "ffmpeg"]), e, To::Null).is_err() {
        outln!("note: FFmpeg's pinned build could not be fetched: the host's headers, no movie DLLs");
    }
    let mingw = join2(&cache, llvm);
    let a = ["--cache", &cache, "--prefix", &deps, "--llvm-mingw", &mingw];
    run(&tool("build-win-deps", &a), e, To::Through)?;
    let include = join2(&deps, "include");
    let mut ff = include.clone();
    if !isfile(&join!(&ff, "libavcodec", "avcodec.h")) {
        ff = join2(&w, "win-headers");
        if !isdir(&join2(&ff, "libavcodec")) {
            if WINDOWS || !isdir("/usr/include/libavcodec") {
                return fail(
                    "no FFmpeg headers: fetch the pinned FFmpeg (tools/release/fetch_toolchain.py --only ffmpeg; \
                     docs/dev/deps-mirror.md)",
                );
            }
            for h in FFMPEG_HEADERS {
                let src = join2("/usr/include", h);
                copytree(&src, &join2(&ff, h)).at(&src)?;
            }
        }
    }
    let mut o = vec![
        format!("-DCMAKE_TOOLCHAIN_FILE={}", join!(&root, "port", "cmake", "llvm-mingw.cmake")),
        format!("-DLLVM_MINGW_ROOT={mingw}"),
        format!("-DKZ_WIN_DEPS={deps}"),
        "-DCMAKE_BUILD_TYPE=Release".into(),
        format!("-DKZ_MARCH={}", march(e)),
    ];
    o.extend(defs);
    o.extend([
        "-DPS3RECOMP_RSX_VULKAN=ON".into(),
        format!("-DPS3RECOMP_VULKAN_INCLUDE_DIR={include}"),
        format!("-DKZ_FFMPEG_INCLUDE_DIR={ff}"),
        // the build's generators (gen_hle_nids.py and ps3recomp's): the bundled Python on Windows, which is neither
        // registered nor on PATH
        format!("-DPython3_EXECUTABLE={}", own_python(e, &root)),
        dlss_def(e, &WIN)?,
    ]);
    configure(e, &b, &o)?;
    ninja(e, &b)?;
    place_dlss(e, &b, &WIN)?;
    // SDL2 and the FFmpeg libraries the movie loader opens (not avdevice or avfilter).
    let bin = join2(&deps, "bin");
    let dlls = if isdir(&bin) { listdir(&bin).at(&bin)? } else { vec![] };
    for d in dlls.iter().filter(|d| d.ends_with(".dll") && !d.starts_with("avdevice-") && !d.starts_with("avfilter-")) {
        place(&join2(&bin, d), &join2(&b, d))?;
    }
    if !listdir(&b).at(&b)?.iter().any(|f| f.starts_with("avcodec-") && f.ends_with(".dll")) {
        outln!("note: no FFmpeg DLLs in {b} (the movies are skipped)");
    }
    if e.get("KZ_NO_LINK") != Some("1") {
        outln!("built: {}", join2(&b, "KZ1HD.exe"));
    }
    Ok(())
}

// ----------------------------------------------------------------------------------------------------------- main
pub fn main(argv: &[String]) -> i32 {
    const STEPS: [&str; 6] = ["patch", "lift", "vfs", "data", "env", "build"];
    let about = "The build steps: lift, vfs, build, data; env prints the paths they use.";
    let (cmd, rest) = match args::sub("vekta kzbuild", about, argv, &STEPS) {
        Ok(x) => x,
        Err(rc) => return rc,
    };
    let mut spec = Spec::new(format!("vekta kzbuild {cmd}"), about);
    if cmd == "build" {
        spec = spec.flag("--win", "the Windows exe, cross-built with the pinned llvm-mingw");
    }
    let a = match spec.parse(rest) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let mut e = resolve(&Env::os(), &root());
    let done = match cmd {
        "patch" => cmd_patch(&mut e),
        "lift" => cmd_lift(&mut e),
        "vfs" => cmd_vfs(&mut e),
        "data" => cmd_data(&mut e),
        "build" if a.has("--win") || WINDOWS => build_windows(&mut e),
        "build" => build_linux(&mut e),
        _ => {
            for k in PATH_VARS {
                outln!("{k}={}", e.text(k));
            }
            Ok(())
        }
    };
    match done {
        Ok(()) => 0,
        // stopped by the player or by firstrun
        Err(x) if x.name == "SystemExit" => x.text.parse().unwrap_or(130),
        Err(x) if x.name == "Fail" => {
            errln!("kzbuild {cmd}: {x}");
            1
        }
        Err(x) => {
            errln!("kzbuild {cmd}: {}: {x}", x.name);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    fn folder(name: &str) -> String {
        let d = join2(&std::env::temp_dir().to_string_lossy(), &format!("kzbuild-{name}-{}", std::process::id()));
        rmtree(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn env(pairs: &[(&str, &str)]) -> Env {
        let mut e = Env::default();
        for (k, v) in pairs {
            e.set(k, *v);
        }
        e
    }

    /// A disc's files are read-only and so are their copies: the step runs again over them (every update does). And a
    /// copy that is a link is never written through.
    #[test]
    fn over_a_read_only_copy() {
        let d = folder("read-only");
        let (game, vfs) = (join2(&d, "game"), join2(&d, "vfs"));
        let put = |p: &str, text: &str| {
            fs::create_dir_all(dirname(p)).unwrap();
            fs::write(p, text).unwrap();
        };
        let trophy = join!(&game, "TROPDIR", "A", "TROPHY.TRP");
        put(&trophy, "one");
        put(&join2(&game, "PARAM.SFO"), "sfo");
        let mode = |p: &str, ro: bool| {
            let mut m = fs::metadata(p).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            m.set_readonly(ro);
            fs::set_permissions(p, m).unwrap();
        };
        mode(&trophy, true);
        put(&join2(&d, "EBOOT.elf"), "elf");
        put(&join!(&game, "USRDIR", EDAT_NAME), "NPD\0\0\0\0\u{4}\0\0\0\u{3}"); // a disc's
        let elf = join2(&d, "EBOOT.elf");
        let mut e = env(&[("KZ_GAME", &game), ("KZ_VFS", &vfs), ("KZ_EBOOT", &elf), ("KZ_WORK", &d)]);
        cmd_vfs(&mut e).unwrap();
        let (copy, sfo) = (join!(&vfs, "PS3_GAME", "TROPDIR", "A", "TROPHY.TRP"), join!(&vfs, "PS3_GAME", "PARAM.SFO"));
        mode(&trophy, false);
        fs::write(&trophy, "two").unwrap();
        mode(&trophy, true);
        let mine = join2(&d, "mine");
        put(&mine, "mine");
        fs::remove_file(&sfo).unwrap();
        if symlink(&mine, &sfo).is_err() {
            put(&sfo, "x"); // Windows without the right to make links
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dirname(&copy), fs::Permissions::from_mode(0o555)).unwrap(); // Python's copy of a disc
        }
        cmd_vfs(&mut e).unwrap();
        assert_eq!((read_text(&copy).unwrap(), read_text(&sfo).unwrap()), ("two".into(), "sfo".into()));
        assert_eq!(read_text(&mine).unwrap(), "mine");
        assert!(fs::metadata(&trophy).unwrap().permissions().readonly());
        for f in [&trophy, &copy] {
            mode(f, false);
        }
        rmtree(&d);
    }
    #[test]
    fn paths() {
        let w = folder("paths");
        // what save_psarc writes is what read_paths_env reads, whatever the folder is called
        let odd = r#"/x/it's "mine" $HOME `id` \ {a}/data_ps3.psarc"#;
        fs::write(join2(&w, "paths.env"), "# mine\n: \"${KZ_GAME:=/g}\"\n: \"${KZ_PSARC:=/old}\"\n").unwrap();
        save_psarc(&w, odd).unwrap();
        let text = read_text(&join2(&w, "paths.env")).unwrap();
        assert!(text.starts_with("# mine\n: \"${KZ_GAME:=/g}\"\n: \"${KZ_PSARC:="), "{text}");
        let e = resolve(&env(&[("KZ_WORK", &w), ("KZ_GAME", "/env"), ("KZ_VFS", "")]), "/r");
        assert_eq!((e.text("KZ_PSARC"), e.text("KZ_GAME")), (odd, "/env"));
        assert_eq!((e.text("KZ_VFS"), e.text("KZ_ROOT")), (join2(&w, "vfs").as_str(), "/r"));
        assert_eq!(e.text("KZ_EBOOT"), join!("/r", "Game", "EBOOT.elf"));
        rmtree(&w);
    }

    #[test]
    fn the_archives_place() {
        let w = abspath("w");
        let inside = join!(&w, "x", "a.psarc");
        assert_eq!(data_target(&env(&[("KZ_WORK", &w), ("KZ_PSARC", &inside)])), inside);
        // a folder whose name only starts like work's is outside
        let beside = join2(&(w.clone() + "2"), "a.psarc");
        assert_eq!(data_target(&env(&[("KZ_WORK", &w), ("KZ_PSARC", &beside)])), join!(&w, "prep", PSARC_NAME));
        assert!(disc_edat(b"NPD\0\0\0\0\x04\0\0\0\x03"));
        assert!(!disc_edat(b"NPD\0\0\0\0\x04\0\0\0\x02") && !disc_edat(b"NPD\0\0\0\0\x04\0\0\0") && !disc_edat(b""));
    }

    #[test]
    fn the_cpu_level() {
        for (m, n) in [("x86-64-v2", Some(2)), ("x86-64-v3", Some(3)), ("x86-64-v4", Some(4)), ("x86-64-v5", None)] {
            assert_eq!(cpu_required(m), n);
        }
        assert!(["", "native", "x86-64", "x86-64-v33", "x86-64-v3 "].iter().all(|m| cpu_required(m).is_none()));
        assert_eq!(march(&env(&[("KZ_MARCH", "")])), "x86-64-v3");
    }

    #[test]
    fn what_ninja_lists() {
        assert_eq!(objects_only("all: phony\na b/x.c.o: C: \nl.lib: AR\nx.c.o\nKZ1HD: L\n"), ["l.lib"]);
        assert_eq!(objects_only("C:/a/x.obj: CXX\r\n"), ["C:/a/x.obj"]);
        let q = "KZ1HD:\n  input: LINK\n    a.o\n    | b.a\n    || c.a\n    a.o\n    d.txt\n  outputs:\n    e.o\n";
        assert_eq!(link_inputs(q), ["a.o", "b.a"]);
    }

    #[test]
    fn half_a_lift_never_moves_in() {
        let k = folder("move");
        let p = |n: &str| join2(&k, n);
        for (d, f) in [("gen", "old"), ("gen.new", "new")] {
            fs::create_dir_all(p(d)).unwrap();
            fs::write(join2(&p(d), f), f).unwrap();
        }
        move_in(&[(p("gen.new"), p("gen"))]).unwrap();
        assert_eq!(listdir(&p("gen")).unwrap(), ["new"]);
        assert!(!exists(&p("gen.new")));
        // the link of an installed file is kept or made new, and never writes into the file it names
        fs::write(p("src"), "src").unwrap();
        fs::write(p("dst"), "a copy").unwrap();
        link_or_copy(&p("src"), &p("dst")).unwrap();
        // Wine 9 says that it made a symbolic link, and makes none
        if lexists(&p("dst")) {
            link_or_copy(&p("src"), &p("dst")).unwrap();
            assert_eq!(read_text(&p("dst")).unwrap(), "src");
        }
        assert_eq!(read_text(&p("src")).unwrap(), "src");
        rmtree(&k);
    }

    #[test]
    fn records() {
        let key = |b: &[u8]| Record(b.to_vec()).key().map(|k| k.0.clone());
        let of = |tag: &[u8], n: usize| [tag, &vec![0xA5; n]].concat();
        assert_eq!(key(&of(b"KZK1", 16)), Some("A5".repeat(16)));
        for bad in [of(b"KZK1", 15), of(b"KZK1", 17), of(b"KZK2", 16), vec![], [&b"KZK1"[..], &[0; 16]].concat()] {
            assert_eq!(key(&bad), None);
        }
    }

    /// Not a test of its own: `the_key_of_the_game` starts this program again with this one test as its game.
    #[test]
    fn fake_game() {
        let Ok(mode) = std::env::var("FAKE_GAME") else { return };
        let number = |k: &str| std::env::var(k).unwrap().parse::<usize>().unwrap();
        #[cfg(unix)]
        let file = |n: usize| unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(n as i32) };
        #[cfg(windows)]
        let file = |n: usize| unsafe { <File as std::os::windows::io::FromRawHandle>::from_raw_handle(n as _) };
        // a file the setup had open and inheritable: it must not be open here
        let _ = io::Write::write(&mut *ManuallyDrop::new(file(number("LEAK"))), b"leaked");
        let dropped = |k: &String| k.ends_with("_X") || k == "LD_RECORD" || k == "KZ_PTRACER";
        let seen: Vec<String> = std::env::vars().map(|v| v.0).filter(dropped).collect();
        println!("switches: {seen:?}");
        let k = std::env::var("MADE_UP").unwrap();
        let k: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&k[2 * i..2 * i + 2], 16).unwrap()).collect();
        let sent = match mode.as_str() {
            "hang" => {
                std::thread::sleep(Duration::from_secs(60));
                vec![]
            }
            "none" => vec![],
            "short" => [&b"KZK1"[..], &k[1..]].concat(),
            "long" => [&b"KZK1"[..], &k, b"!"].concat(),
            _ => [&b"KZK1"[..], &k].concat(),
        };
        io::Write::write_all(&mut file(number("KZ_KLIC_PIPE")), &sent).unwrap();
        std::process::exit(if mode == "ok" { 0 } else { 79 });
    }

    #[test]
    fn the_key_of_the_game() {
        let d = folder("klic");
        let (log, leak) = (join2(&d, "game.log"), join2(&d, "leak"));
        // a made-up key, new at each run
        let n = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 1);
        let key = format!("{:016X}{:016X}", n(), n());
        let open = File::create(&leak).unwrap();
        #[cfg(unix)]
        let number = {
            use std::os::fd::AsRawFd;
            // SAFETY: an open file
            unsafe { libc::fcntl(open.as_raw_fd(), libc::F_SETFD, 0) };
            open.as_raw_fd().to_string()
        };
        #[cfg(windows)]
        let number = {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
            // SAFETY: an open file
            unsafe { SetHandleInformation(open.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
            (open.as_raw_handle() as usize).to_string()
        };
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let argv = [&me, "--exact", "kzbuild::tests::fake_game", "--nocapture"].map(String::from);
        let game = |mode: &str| {
            let mut e = Env::os();
            for (k, v) in [("FAKE_GAME", mode), ("MADE_UP", &key), ("LEAK", &number)] {
                e.set(k, v);
            }
            for k in ["PS3_TRACE_X", "RSX_DUMP_X", "LD_RECORD", "KZ_PTRACER"] {
                e.set(k, "1");
            }
            klic_from_game(&argv, &d, e, &log, if mode == "hang" { 1 } else { 60 }).unwrap()
        };
        let sent = game("ok");
        assert!((sent.rc, sent.timed_out) == (Some(0), false));
        assert!(sent.record.key().is_some_and(|k| k.0 == key));
        for (mode, n) in [("none", 0), ("short", 19), ("long", 21)] {
            let sent = game(mode);
            assert!(sent.record.key().is_none());
            assert_eq!((sent.record.0.len(), sent.rc, sent.timed_out), (n, Some(79), false), "{mode}");
        }
        // tools/tests/fake_game_klic.c built for Windows: the real game's end of the pipe (port/kz1hd/klic_pipe.h)
        if let Ok(exe) = std::env::var("FAKE_GAME_KLIC") {
            let sent = klic_from_game(&[exe], &d, Env::os(), &log, 60).unwrap();
            assert!(sent.rc == Some(0) && sent.record.key().is_some());
        }
        let start = Instant::now();
        let sent = game("hang");
        assert!(sent.timed_out && sent.record.0.is_empty() && start.elapsed() < Duration::from_secs(20));
        let text = read_text(&log).unwrap();
        assert!(text.contains("switches: []") && !text.to_uppercase().contains(&key), "the game's log");
        assert_eq!(getsize(&leak).unwrap(), 0, "the game had a file that is not its own");
        rmtree(&d);
    }
}
