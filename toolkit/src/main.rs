//! Project Vekta's player-side tools in one program (experiment X5). Each sub-command takes the options of the Python
//! tool of the same name; toolkit/PORTING.md has the table and the rules.
mod args;
mod build_linux_deps;
mod build_win_deps;
mod check_game_files;
mod console_feed;
mod edition;
mod fetch_toolchain;
mod firstrun;
mod gen_hle_nids;
mod https_open;
mod install_record;
mod intake;
mod kzbuild;
mod launch;
mod oneq;
mod precheck;
mod proc;
mod psarc;
mod py;
mod rpcs3_disc;
mod rpcs3_import;
mod rpcs3_locate;
mod sessions;
mod stop;
mod support;
mod symbols;
mod version_check;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod winform;

type Main = fn(&[String]) -> i32;
/// (sub-command, the Python tool it stands for, its main)
const TOOLS: &[(&str, &str, Main)] = &[
    ("launch", "tools/release/launch.py", launch::main),
    ("firstrun", "tools/release/firstrun.py", firstrun::main),
    ("oneq", "tools/release/oneq.py", oneq::main),
    ("intake", "tools/release/intake.py", intake::main),
    ("precheck", "tools/release/precheck.py", precheck::main),
    ("kzbuild", "tools/kzbuild.py", kzbuild::main),
    ("check-game-files", "tools/check-game-files.py", check_game_files::main),
    ("psarc-ls", "tools/psarc_ls.py", psarc::main),
    ("rpcs3-import", "tools/release/rpcs3_import.py", rpcs3_import::main),
    ("rpcs3-disc", "tools/release/rpcs3_disc.py", rpcs3_disc::main),
    ("rpcs3-locate", "tools/release/rpcs3_locate.py", rpcs3_locate::main),
    ("console-feed", "tools/release/console_feed.py", console_feed::main),
    ("install-record", "tools/release/install_record.py", install_record::main),
    ("symbols", "tools/release/symbols.py", symbols::main),
    ("version-check", "tools/release/version_check.py", version_check::main),
    ("fetch-toolchain", "tools/release/fetch_toolchain.py", fetch_toolchain::main),
    ("build-win-deps", "tools/release/build_win_deps.py", build_win_deps::main),
    ("build-linux-deps", "tools/release/build_linux_deps.py", build_linux_deps::main),
    ("gen-hle-nids", "third_party/ps3recomp/tools/gen_hle_nids.py", gen_hle_nids::main),
    // the parity cases' way into modules without a command line
    #[cfg(debug_assertions)]
    ("x-oneq", "tools/release/oneq.py", oneq::selftest),
    #[cfg(debug_assertions)]
    ("x-sessions", "tools/release/sessions.py", sessions::selftest),
    #[cfg(debug_assertions)]
    ("x-support", "tools/release/support.py", support::selftest),
    #[cfg(debug_assertions)]
    ("x-launch", "tools/release/launch.py", launch::selftest),
];
/// What a player types: (word, the tool, the options it stands for). The scripts/ wrappers say the same.
const ALIASES: &[(&str, &str, &[&str])] = &[
    ("play", "launch", &["--build-if-needed"]),
    ("run", "firstrun", &["--interactive", "--bar"]),
    ("prepare", "launch", &["--prepare"]),
    ("repair", "launch", &["--repair"]),
    ("support", "launch", &["--support-package"]),
];

fn run(argv: &[String]) -> i32 {
    let first = argv.first().map(String::as_str).unwrap_or("");
    if let Some(t) = TOOLS.iter().find(|t| t.0 == first) {
        return t.2(&argv[1..]);
    }
    if let Some((_, tool, opts)) = ALIASES.iter().find(|a| a.0 == first) {
        let line: Vec<String> = opts.iter().map(|o| o.to_string()).chain(argv[1..].iter().cloned()).collect();
        return TOOLS.iter().find(|t| t.0 == *tool).unwrap().2(&line);
    }
    match first {
        // started with no tool (a double click, a launcher): the game
        "" => launch::main(&["--build-if-needed".to_string()]),
        "--version" => {
            outln!("vekta {}", py::read_text(&py::join2(&py::root(), "VERSION")).unwrap_or_default().trim());
            0
        }
        "-h" | "--help" | "help" => {
            outln!("usage: vekta TOOL [options]    (vekta TOOL --help: its options)\n\nFor the player:");
            for (a, tool, opts) in ALIASES {
                outln!("  {a:<18} {tool} {}", opts.join(" "));
            }
            outln!("\nThe tools:");
            for (name, from, _) in TOOLS {
                outln!("  {name:<18} {from}");
            }
            0
        }
        // the launcher's own options, as project-vekta takes them
        o if o.starts_with("--") => {
            let line: Vec<String> =
                std::iter::once("--build-if-needed".to_string()).chain(argv.iter().cloned()).collect();
            launch::main(&line)
        }
        o => {
            errln!("vekta: no tool named {}; vekta --help lists them", py::repr(o));
            2
        }
    }
}
fn main() {
    // The Linux release folder (its toolchain is there, the source tree's Python tools are not) builds with what it
    // brought, however the first run is started.
    let r = py::root();
    if !py::WINDOWS
        && std::env::var_os("KZ_LINUX_TOOLCHAIN").is_none()
        && py::isdir(&join!(&r, "work", "toolchain-cache", "zig"))
        && !py::isfile(&join!(&r, "tools", "kzbuild.py"))
    {
        // SAFETY: the only thread there is
        unsafe { std::env::set_var("KZ_LINUX_TOOLCHAIN", "pinned") };
    }
    let argv: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    std::process::exit(run(&argv));
}
