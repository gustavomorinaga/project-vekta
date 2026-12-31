//! The launcher as a process: what a signal and an error in the program itself do. The unit tests beside the code cover
//! the rest; here the made-up game is a shell script.
#![cfg(target_os = "linux")]
use std::os::unix::{fs::PermissionsExt, process::ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let d = std::env::temp_dir().join(format!("vekta-stopping-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Folder(d)
    }
    fn put(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
    fn vekta(&self, args: &[&str], path: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_vekta"));
        c.args(args).current_dir(&self.0).env_clear().env("HOME", &self.0).env("PATH", path);
        c.env("VEKTA_ROOT", &self.0).env("KZ_VULKAN_CHECK", "0");
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn wait_for(p: &Path) {
    let t = Instant::now();
    while !p.exists() {
        assert!(t.elapsed() < Duration::from_secs(20), "no {}", p.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}
/// Ctrl+C, SIGTERM and a closed terminal while the game runs: the game ends in its own way, its session is written as
/// ended by the player, and the launcher ends as that signal ends a program.
#[test]
fn a_signal_during_the_game() {
    let one = |sig: i32| {
        let f = Folder::new(&format!("signal-{sig}"));
        f.put("VERSION", "9.8.7\n");
        f.put("work/vfs/PS3_GAME/USRDIR/EBOOT.elf", "made up");
        let script = "#!/bin/sh\ntrap 'echo \"[kz] quitting (signal)\"; sleep 0.5; echo all > save; exit 0' INT TERM HUP\n\
                      echo > up\nwhile :; do sleep 0.05; done\n";
        f.put("work/build/KZ1HD", script);
        let mut p = f.vekta(&["launch"], "/usr/bin:/bin").spawn().unwrap();
        wait_for(&f.0.join("work/vfs/up"));
        // SAFETY: a signal to a child that is not reaped yet
        unsafe { libc::kill(p.id() as i32, sig) };
        assert_eq!(p.wait().unwrap().signal(), Some(sig));
        assert_eq!(std::fs::read_to_string(f.0.join("work/vfs/save")).unwrap(), "all\n");
        let journal = std::fs::read_to_string(f.0.join("work/logs/sessions.jsonl")).unwrap();
        assert!(journal.contains("\"kind\": \"quit\"") && journal.contains("\"end\": "), "{journal}");
    };
    // each waits the seconds the game has for the signal it may have got itself
    std::thread::scope(|s| {
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            s.spawn(move || one(sig));
        }
    });
}
/// Started from a file manager there is no terminal: an error in the program itself is said in a window.
#[test]
fn an_error_in_the_program_is_seen() {
    let f = Folder::new("panic");
    let said = f.0.join("said");
    f.put("bin/zenity", &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", said.display()));
    let mut c = f.vekta(&["x-launch"], f.0.join("bin").to_str().unwrap());
    c.env("DISPLAY", ":0").stdin(Stdio::piped());
    let mut p = c.spawn().unwrap();
    std::io::Write::write_all(&mut p.stdin.take().unwrap(), b"[[\"no such call\"]]").unwrap();
    assert_eq!(p.wait().unwrap().code(), Some(1));
    let said = std::fs::read_to_string(said).unwrap();
    assert!(said.contains("an error in the program itself") && said.contains("no such call"), "{said}");
}
