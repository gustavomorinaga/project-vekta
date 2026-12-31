//! tools/check-game-files.py: checks the player's own files against what the port was made from
//! (docs/GETTING-FILES.md), before a lift.
//!
//!     vekta check-game-files [--quick] [--root DIR] [--work DIR]
//!
//! Reads the paths from the same environment variables as tools/env.sh (KZ_GAME, KZ_EBOOT, KZ_PSARC), with the same
//! defaults under Game/. A missing data_ps3.psarc whose game folder holds the disc package's .edat (licence type 3)
//! is PENDING, not missing: the first run's data step makes it after the build. Each file is checked by size and
//! SHA-256 (--quick: size and magic only, skipping the 3 GB archive's hash). Prints one line per file and what to do
//! about a mismatch; exits 1 if a required file is missing or different. Reads, never writes.
//!
//! With --root (the port's folder) and --work (its work folder), firstrun's check step also checks the place the
//! build runs in, each FAIL saying what to do: a path holding [ ] or ; (CMake reads them as list syntax and stops
//! while configuring), a folder inside OneDrive (it syncs and locks the build's files while they are written), and a
//! PC clock behind the port's own files (Ninja then sees them as changed forever). After Project Helghast's
//! firstrun_check.py checks P1, O1 and T1 (undecuple, MIT). It also checks the CPU against the x86-64 level the build
//! is made for (KZ_MARCH, default x86-64-v3): port/kz1hd/cpu_check.c's test, before an hour of building.
use crate::edition::{self, Edition};
use crate::kzbuild;
use crate::proc::{Cmd, Env};
use crate::py::*;
use crate::{join, outln};
use std::collections::HashSet;
use std::time::Duration;

const CLOCK_SLACK: f64 = 24.0 * 3600.0; // a day: file times from another time zone are not a wrong clock
const CLOCK_FILES: [&str; 4] = ["VERSION", "tools/kzbuild.py", "tools/check-game-files.py", "port/kz1hd/main.cpp"];
const ONEDRIVE_VARS: [&str; 3] = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];
const EDAT_NAME: &str = "data_ps3.psarc.edat";

fn inside(path: &str, base: &str) -> bool {
    let (p, b) = (normcase(&abspath(path)), normcase(&abspath(base)));
    p == b || p.starts_with(&format!("{}{SEP}", b.trim_end_matches(SEP)))
}
/// The FAIL lines for the place the build runs in (see above); none when it is fine.
pub fn place_problems(root: &str, work: &str) -> Vec<String> {
    problems_at(root, work, &Env::os(), time() as f64)
}
fn problems_at(root: &str, work: &str, env: &Env, now: f64) -> Vec<String> {
    let mut out = vec![];
    for (what, path) in [("port folder", root), ("work folder", work)] {
        if path.is_empty() {
            continue;
        }
        // in code point order: ; [ ]
        let bad: Vec<&str> = [";", "[", "]"].into_iter().filter(|c| path.contains(c)).collect();
        if !bad.is_empty() {
            out.push(format!(
                "FAIL     the {what} {path} has {} in its path: the build tools (CMake) stop on these characters. Move \
                 or unpack the port to a folder whose whole path has none of [ ] ;",
                bad.join(" ")
            ));
        }
        if let Some(od) = ONEDRIVE_VARS.iter().map(|v| env.text(v)).find(|d| !d.is_empty() && inside(path, d)) {
            out.push(format!(
                "FAIL     the {what} {path} is inside OneDrive ({od}), which syncs and locks the build's files while \
                 they are written. Move the port to a folder outside OneDrive"
            ));
        }
    }
    if !root.is_empty() {
        let times = CLOCK_FILES.iter().map(|f| join2(root, f)).filter(|p| isfile(p)).filter_map(|p| getmtime(&p).ok());
        let last = times.fold(f64::MIN, f64::max);
        if last > now + CLOCK_SLACK {
            let day = |t: f64| local(t.floor() as i64).date();
            out.push(format!(
                "FAIL     the PC's clock ({}) is behind the port's own files ({}): the build would never finish. Set \
                 the date and time right (on Windows: set the time automatically), then run it again",
                day(now),
                day(last)
            ));
        }
    }
    out
}

/// The x86-64 levels by /proc/cpuinfo's flag names (port/kz1hd/cpu_level.h has the same rules by CPUID bit; the
/// kernel drops the AVX flags when it does not save the YMM state).
const CPU_FLAGS: [&[&str]; 3] = [
    &["cx16", "lahf_lm", "popcnt", "pni", "sse4_1", "sse4_2", "ssse3"],
    &["avx", "avx2", "bmi1", "bmi2", "f16c", "fma", "abm", "movbe", "xsave"],
    &["avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl"],
];
pub const CPU_NEEDS: [(u32, &str); 3] = [
    (2, "SSE4.2, POPCNT: Intel Nehalem (2008) or AMD Bulldozer (2011) and later"),
    (3, "AVX2, FMA, BMI2: Intel Haswell (2013) or AMD Excavator (2015) and later"),
    (4, "AVX-512: Intel Skylake-X, Ice Lake or later, AMD Zen 4 or later"),
];
const LAUNCHER: &str = "Project Vekta.exe";

fn level_of_cpuinfo(text: &str) -> Option<u32> {
    let line = text.lines().find(|l| l.starts_with("flags"))?;
    let flags: HashSet<&str> = line.split_once(':').map_or("", |l| l.1).split_whitespace().collect();
    Some(1 + CPU_FLAGS.iter().take_while(|need| need.iter().all(|f| flags.contains(f))).count() as u32)
}
/// This CPU's x86-64 level, None when it cannot be told: Linux reads /proc/cpuinfo; Windows asks the release folder's
/// launcher (Project Vekta.exe --cpu-check, which exits with it; a Git clone has no launcher).
pub fn cpu_level(root: &str) -> Option<u32> {
    if !WINDOWS {
        return level_of_cpuinfo(&read_text("/proc/cpuinfo").ok()?);
    }
    let own = if root.is_empty() { crate::py::root() } else { root.to_string() };
    let exe = join2(&own, LAUNCHER);
    if !isfile(&exe) {
        return None;
    }
    let mut p = Cmd::new(&[&exe, "--cpu-check"]).spawn().ok()?;
    let Ok(Some(rc)) = p.wait_timeout(Duration::from_secs(30)) else {
        p.kill();
        return None;
    };
    u32::try_from(rc).ok().filter(|rc| (1..=4).contains(rc))
}
/// The line for the CPU: FAIL when it is below the level the build is made for. The FAIL's label is "CPU:" (firstrun
/// ends the first run on it: no file the player gives can fix it).
fn cpu_line(have: Option<u32>, need: Option<u32>) -> Option<String> {
    let need = need?;
    Some(match have {
        None => format!("ok       CPU: not checked here (the build needs x86-64-v{need})"),
        Some(h) if h >= need => format!("ok       CPU: x86-64-v{h} (the build needs x86-64-v{need})"),
        Some(h) => {
            let what = CPU_NEEDS.iter().find(|c| c.0 == need).map_or("", |c| c.1);
            format!(
                "FAIL     CPU: this build of Project Vekta needs a CPU with x86-64-v{need} ({what}), and this one has \
                 x86-64-v{h}. The game cannot run on it"
            )
        }
    })
}

const RPCS3_ROUTE: &str = "install it in your RPCS3, then start again: it is found by itself, and RPCS3 makes the \
    decrypted copies (or answer \"Where is your game?\" with your copy: a folder, a .pkg or an .iso)";

/// What to say when a folder was given where a file is wanted (the setup asks for files, a player may give the game's
/// folder for each).
fn folder_note(label: &str, path: &str) -> String {
    let usr = Some(join2(path, "USRDIR")).filter(|u| isdir(u)).unwrap_or_else(|| path.to_string());
    if isfile(&join2(&usr, "EBOOT.BIN")) || isfile(&join2(&usr, EDAT_NAME)) {
        format!(
            "{path} is the installed game's folder, which holds only the encrypted EBOOT.BIN and .edat, not {label}; \
             {RPCS3_ROUTE}"
        )
    } else {
        format!("{path} is a folder; give the file {label} itself")
    }
}
/// What to say about a file that starts with the wrong bytes, by what it is instead.
fn wrong_kind(label: &str, head: &[u8]) -> String {
    if head == b"SCE\0" {
        "this is still encrypted (an EBOOT.BIN). The port needs the decrypted file; when the game is installed in \
         RPCS3, `firstrun.py --rpcs3` (offered by scripts/run.cmd, scripts/run.sh and install.sh) has your RPCS3 \
         decrypt a copy"
            .into()
    } else if head == b"NPD\0" && label == "data_ps3.psarc" {
        format!("this is the encrypted .edat the package installs, not its decrypted copy; {RPCS3_ROUTE}")
    } else {
        format!("it starts with {}", hex(head))
    }
}
/// For a missing file saved inside a port folder's Game/ or work/ that is not this one: the port folder was most
/// likely moved or renamed since (issue #193); else "".
fn moved_note(path: &str, root: &str) -> String {
    if root.is_empty() || path.is_empty() {
        return String::new();
    }
    let slashes = path.replace('\\', "/");
    let parts: Vec<String> = slashes.split('/').filter(|p| !p.is_empty()).map(normcase).collect();
    let own = |p: &String| *p == normcase("Game") || *p == normcase("work");
    if parts.len() < 3 || !parts[1..parts.len() - 1].iter().any(own) {
        return String::new();
    }
    let flat = |p: &str| normcase(&abspath(p)).replace('\\', "/");
    if flat(path).starts_with(&(flat(root).trim_end_matches('/').to_string() + "/")) {
        return String::new();
    }
    let how = if WINDOWS {
        "scripts\\prepare.cmd --game, --eboot and --psarc, or the setup program"
    } else {
        "scripts/prepare.sh --game, --eboot and --psarc, or tools/install.sh in a source tree"
    };
    format!(
        "\n         this path is in another copy of the port's folder: if you moved or renamed it, give your files \
         again ({how}), and the saved paths are written anew"
    )
}
/// The game's .edat is the disc package's (licence type 3), whose archive the first run's data step makes after the
/// build (vekta kzbuild data).
fn pending_edat(game: &str) -> bool {
    head(&join!(game, "USRDIR", EDAT_NAME), 12).is_ok_and(|h| kzbuild::disc_edat(&h))
}

struct Want {
    label: &'static str,
    path: String,
    size: Option<u64>,
    sha: &'static str,
    magic: Option<&'static [u8]>,
    required: bool,
    what: String,
}
/// The files, for the edition of the game in KZ_GAME.
fn wanted(root: &str, game: &str, ed: &Edition, env: &Env) -> [Want; 4] {
    let at = |var: &str, name: &str| env.get(var).map_or_else(|| join!(root, "Game", name), String::from);
    [
        Want {
            label: "PARAM.SFO",
            path: join2(game, "PARAM.SFO"),
            size: None,
            sha: ed.sfo,
            magic: Some(b"\x00PSF"),
            required: true,
            what: format!("the installed game's PARAM.SFO (title {}, version 01.00)", ed.titles[0]),
        },
        Want {
            label: "TROPHY.TRP",
            path: join!(game, "TROPDIR", "NPWR03819_00", "TROPHY.TRP"),
            size: None,
            sha: "6a770bcec111b64c66a5f674f2107b8957334845d4876f4e8dbcfc93bbc10858",
            magic: None,
            required: false,
            what: "the installed game's trophy set (only for trophy names; the game runs without it)".into(),
        },
        Want {
            label: "EBOOT.elf",
            path: at("KZ_EBOOT", "EBOOT.elf"),
            size: Some(ed.eboot.0),
            sha: ed.eboot.1,
            magic: Some(b"\x7fELF"),
            required: true,
            what: "the decrypted EBOOT of the installed game (an ELF, not the EBOOT.BIN container)".into(),
        },
        // The port opens no encrypted file (patch 4023, since 0.9.0): the installed game's data_ps3.psarc.edat is
        // decrypted by the player's RPCS3 (firstrun --rpcs3 or --disc).
        Want {
            label: "data_ps3.psarc",
            path: at("KZ_PSARC", "data_ps3.psarc"),
            size: Some(ed.psarc.0),
            sha: ed.psarc.1,
            magic: Some(b"PSAR"),
            required: true,
            what: "the decrypted data archive (a PSARC), made by your RPCS3 from the game's \
                   USRDIR/data_ps3.psarc.edat"
                .into(),
        },
    ]
}
/// One file: the lines to print, and whether they stop the build.
fn check_one(w: &Want, game: &str, title: &str, quick: bool, root: &str, work: &str, env: &Env) -> Res<(String, bool)> {
    let Want { label, path, size, sha, magic, required, what } = w;
    let mut no_rpcs3 = false;
    if !isfile(path) && *label == "data_ps3.psarc" && pending_edat(game) {
        let mut e = env.clone();
        if !work.is_empty() {
            e.set("KZ_WORK", work);
        }
        let e = kzbuild::resolve(&e, &crate::py::root());
        // looked for now, not an hour later after the build
        if kzbuild::data_rpcs3(&e).is_some_and(|x| !x.is_empty()) {
            let line = format!(
                "PENDING  data_ps3.psarc: the game's data_ps3.psarc.edat (the disc's package) needs the key the game \
                 passes when it starts; the first run's data step makes {} with your RPCS3, after the build",
                kzbuild::data_target(&e)
            );
            return Ok((line, false));
        }
        no_rpcs3 = true;
    }
    if !isfile(path) {
        let mut place =
            if isdir(path) { folder_note(label, path) } else { format!("nothing at {path}") + &moved_note(path, root) };
        if no_rpcs3 {
            place += &format!(
                "\n         the game's data_ps3.psarc.edat (the disc's package) is decrypted after the build by RPCS3 \
                 with the key the game passes, and no RPCS3 was found: install RPCS3 ({}), or {RPCS3_ROUTE}",
                if WINDOWS { "rpcs3.exe in the RPCS3 folder the game is in" } else { "rpcs3 on PATH or an AppImage" }
            );
        } else if *label == "data_ps3.psarc" && isfile(&join!(game, "USRDIR", EDAT_NAME)) {
            place += &format!("\n         the game folder has only the encrypted data_ps3.psarc.edat; {RPCS3_ROUTE}");
        }
        let tag = if *required { "required" } else { "optional" };
        return Ok((format!("MISSING  {label} ({tag}): {place}\n         expected: {what}"), *required));
    }
    let got_size = getsize(path).at(path)?;
    let first = head(path, 4).at(path)?;
    if magic.is_some_and(|m| m != first) {
        let why = wrong_kind(label, &first);
        return Ok((format!("WRONG    {label}: {path}: {why}\n         expected: {what}"), *required));
    }
    if let Some(size) = size.filter(|s| *s != got_size) {
        let line = format!(
            "WRONG    {label}: {path} is {got_size} bytes, the tested file is {size}\n         expected: {what}"
        );
        return Ok((line, *required));
    }
    if quick && got_size > 64 << 20 {
        return Ok((format!("ok       {label}: size and type match (hash skipped with --quick)"), false));
    }
    let got = sha256_file(path).at(path)?;
    if got == *sha {
        return Ok((format!("ok       {label}"), false));
    }
    if *label == "PARAM.SFO" && edition::sfo_tested(path) {
        let line =
            format!("ok       {label}: {title}, version 01.00 (its fields; a copy of the disc changes other bytes)");
        return Ok((line, false));
    }
    if *label == "EBOOT.elf"
        && let Some(word) = edition::resigned_eboot(path, (got_size, sha), None).at(path)?
    {
        // reads, never writes: the first run makes the tested file from this one (firstrun's before_check)
        let line = format!(
            "DIFFERENT {label}: SHA-256 {}..., {}\n         the first run (tools/install.sh, tools/release/firstrun.py, \
             scripts/run.cmd, scripts/run.sh) makes the tested file from it in work/prep/EBOOT.elf and uses that one: \
             run it with this file, or point KZ_EBOOT at the file it made; expected: {what}",
            &got[..16],
            edition::resigned_note(word)
        );
        return Ok((line, true));
    }
    let then = if *required {
        "the check stops here: the port is made from the tested file, and no other has been tried"
    } else {
        "nobody has tried this version; it is optional, so the check goes on"
    };
    let line = format!(
        "DIFFERENT {label}: SHA-256 {}..., the tested file is {}...\n         {then}; expected: {what}",
        &got[..16],
        &sha[..16]
    );
    Ok((line, *required))
}
pub fn main(argv: &[String]) -> i32 {
    // as the Python: anything else on the line is not looked at
    let quick = argv.iter().any(|a| a == "--quick");
    let opt = |name: &str| {
        let i = argv.iter().position(|a| a == name);
        i.and_then(|i| argv.get(i + 1)).map_or("", String::as_str)
    };
    let (root, work) = (opt("--root"), opt("--work"));
    let (own, env) = (crate::py::root(), Env::os());
    let mut bad = false;
    for line in place_problems(root, work) {
        outln!("{line}");
        bad = true;
    }
    // the first run's check: the CPU against the level the build will be made for (KZ_MARCH)
    if !root.is_empty()
        && let Some(line) = cpu_line(cpu_level(root), kzbuild::cpu_required(&kzbuild::march(&env)))
    {
        outln!("{line}");
        bad |= line.starts_with("FAIL");
    }
    let game = env.get("KZ_GAME").map_or_else(|| join!(&own, "Game", "NPUA80856"), String::from);
    // The edition, from the game's PARAM.SFO (US when there is none, or for a title the port does not know: the
    // PARAM.SFO line then says what it is).
    let title = edition::sfo_title(&join2(&game, "PARAM.SFO")).unwrap_or_default();
    let ed = edition::edition_of(&title).unwrap_or(&edition::US);
    for w in wanted(&own, &game, ed, &env) {
        match check_one(&w, &game, &title, quick, root, work, &env) {
            Ok((line, stops)) => {
                outln!("{line}");
                bad |= stops;
            }
            Err(e) => {
                crate::errln!("{}: {e}", e.name);
                return 1;
            }
        }
    }
    if bad {
        outln!("\nSomething above stops the build: see docs/GETTING-FILES.md.");
    }
    i32::from(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place() {
        let d = join!(std::env::temp_dir().to_string_lossy(), format!("vekta-cgf-place-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(join2(&d, "VERSION"), "0.5.0\n").unwrap();
        let now = getmtime(&join2(&d, "VERSION")).unwrap();
        let none = Env::default();
        assert!(problems_at(&d, &join2(&d, "work"), &none, now).is_empty());
        let p = problems_at("/x/Vekta [v0.5]", "/x/Vekta [v0.5]/work", &none, now);
        assert!(p.len() == 2 && p.iter().all(|l| l.starts_with("FAIL") && l.contains("has [ ] in")), "{p:?}");
        assert!(problems_at("/x/a;b", "", &none, now)[0].contains(" has ; in "));
        let mut e = Env::default();
        e.set("OneDriveCommercial", join2(&d, "OneDrive - Contoso"));
        let p = problems_at(&join!(&d, "OneDrive - Contoso", "Vekta"), "", &e, now);
        assert!(p.len() == 1 && p[0].contains("inside OneDrive"), "{p:?}");
        assert!(problems_at(&join!(&d, "OneDrive - Contoso2", "Vekta"), "", &e, now).is_empty());
        let p = problems_at(&d, "", &none, now - 3.0 * 86400.0);
        assert!(p.len() == 1 && p[0].contains("clock"), "{p:?}");
        assert!(problems_at(&d, "", &none, now - 3600.0).is_empty());
        rmtree(&d);
    }
    #[test]
    fn the_cpu() {
        let v2 = "pni ssse3 cx16 sse4_1 sse4_2 popcnt lahf_lm";
        let v3 = format!("{v2} avx xsave avx2 bmi1 bmi2 fma f16c abm movbe");
        let v4 = format!("{v3} avx512f avx512bw avx512cd avx512dq avx512vl");
        for (flags, want) in [(v2, 2), (&format!("{v2} avx xsave"), 2), (&v3, 3), (&v4, 4), ("pni ssse3", 1)] {
            let t = format!("processor\t: 0\nflags\t\t: {flags}\n\nprocessor\t: 1\n");
            assert_eq!(level_of_cpuinfo(&t), Some(want), "{flags}");
        }
        assert_eq!(level_of_cpuinfo("model: x\n"), None);
        let fail = cpu_line(Some(2), Some(3)).unwrap();
        assert!(fail.starts_with("FAIL     CPU: ") && fail.contains("Haswell") && fail.contains("has x86-64-v2"));
        assert!(cpu_line(Some(4), Some(3)).unwrap().starts_with("ok       CPU: x86-64-v4"));
        assert!(cpu_line(None, Some(3)).unwrap().starts_with("ok       CPU: not checked"));
        assert_eq!(cpu_line(Some(1), None), None);
    }
    #[test]
    fn kinds() {
        assert!(wrong_kind("EBOOT.elf", b"SCE\0").contains("still encrypted"));
        assert!(wrong_kind("data_ps3.psarc", b"NPD\0").contains("found by itself"));
        assert_eq!(wrong_kind("EBOOT.elf", b"NP"), "it starts with 4e50");
        assert_eq!(moved_note("/old/Vekta/Game/EBOOT.elf", ""), "");
        assert!(moved_note("/old/Vekta/Game/EBOOT.elf", "/new/Vekta").contains("another copy"));
        assert_eq!(moved_note("/new/Vekta/Game/EBOOT.elf", "/new/Vekta"), "");
        assert_eq!(moved_note("/files/EBOOT.elf", "/new/Vekta"), "");
    }
}
