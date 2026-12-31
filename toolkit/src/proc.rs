//! Child processes, as Python's subprocess gives them to the tools: argv lists, the environment, merged output, a
//! timeout, a low priority, a process group of its own.
use crate::py;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, PipeReader, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// An environment: os.environ and its copies. On Windows the names are upper case, as os.environ keeps them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Env(pub BTreeMap<String, String>);
impl Env {
    /// dict(os.environ)
    pub fn os() -> Env {
        let mut e = Env::default();
        for (k, v) in std::env::vars_os() {
            if let (Ok(k), Ok(v)) = (k.into_string(), v.into_string()) {
                e.set(&k, v);
            }
        }
        e
    }
    fn key(k: &str) -> String {
        if py::WINDOWS { k.to_uppercase() } else { k.to_string() }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.get(&Self::key(k)).map(String::as_str)
    }
    /// e.get(k, "")
    pub fn text(&self, k: &str) -> &str {
        self.get(k).unwrap_or("")
    }
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        self.0.insert(Self::key(k), v.into());
    }
    pub fn setdefault(&mut self, k: &str, v: impl Into<String>) {
        self.0.entry(Self::key(k)).or_insert_with(|| v.into());
    }
    pub fn remove(&mut self, k: &str) -> Option<String> {
        self.0.remove(&Self::key(k))
    }
}
/// os.environ.get(k, "")
pub fn getenv(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

/// Where a child's output goes.
pub enum Out {
    /// This program's own (the console, or the pipe this program writes to).
    Inherit,
    Null,
    /// Read it from `Proc::out` / `Proc::err`.
    Pipe,
    File(File),
}
#[derive(Clone, Copy, PartialEq)]
pub enum In {
    Inherit,
    Null,
    Pipe,
}
pub struct Cmd {
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: Option<Env>,
    pub stdin: In,
    pub stdout: Out,
    /// Not used with `merge`.
    pub stderr: Out,
    /// stderr=subprocess.STDOUT
    pub merge: bool,
    /// nice 10, or BELOW_NORMAL_PRIORITY_CLASS
    pub low: bool,
    /// start_new_session=True (Linux): the group `Proc::kill_group` ends.
    pub session: bool,
    /// The child and all it starts can be ended with `Proc::stop_tree`, and they end when this program does, however
    /// that happens: on Windows a job, on Linux a SIGTERM the kernel sends the child (its own children are its to end).
    pub tree: bool,
    /// CREATE_NO_WINDOW (Windows)
    pub no_window: bool,
    /// CREATE_NEW_CONSOLE (Windows)
    pub new_console: bool,
}
impl Cmd {
    pub fn new<S: AsRef<str>>(argv: &[S]) -> Cmd {
        Cmd {
            argv: argv.iter().map(|s| s.as_ref().to_string()).collect(),
            cwd: None,
            env: None,
            stdin: In::Inherit,
            stdout: Out::Inherit,
            stderr: Out::Inherit,
            merge: false,
            low: false,
            session: false,
            tree: false,
            no_window: false,
            new_console: false,
        }
    }
    pub fn cwd(mut self, d: &str) -> Cmd {
        self.cwd = Some(d.to_string());
        self
    }
    pub fn env(mut self, e: &Env) -> Cmd {
        self.env = Some(e.clone());
        self
    }
    pub fn stdin(mut self, i: In) -> Cmd {
        self.stdin = i;
        self
    }
    pub fn stdout(mut self, o: Out) -> Cmd {
        self.stdout = o;
        self
    }
    pub fn stderr(mut self, o: Out) -> Cmd {
        self.stderr = o;
        self
    }
    pub fn merge(mut self) -> Cmd {
        self.merge = true;
        self
    }
    pub fn low(mut self, on: bool) -> Cmd {
        self.low = on;
        self
    }
    pub fn session(mut self) -> Cmd {
        self.session = true;
        self
    }
    pub fn tree(mut self) -> Cmd {
        self.tree = true;
        self
    }
    pub fn no_window(mut self) -> Cmd {
        self.no_window = true;
        self
    }
    pub fn new_console(mut self) -> Cmd {
        self.new_console = true;
        self
    }

    pub fn spawn(self) -> io::Result<Proc> {
        let exe = self.argv.first().ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut c = Command::new(exe);
        c.args(&self.argv[1..]);
        if let Some(d) = &self.cwd {
            c.current_dir(d);
        }
        if let Some(e) = &self.env {
            c.env_clear().envs(&e.0);
        }
        c.stdin(match self.stdin {
            In::Inherit => Stdio::inherit(),
            In::Null => Stdio::null(),
            In::Pipe => Stdio::piped(),
        });
        #[cfg(windows)]
        let _without = (self.new_console
            && !self.merge
            && self.stdin == In::Inherit
            && matches!((&self.stdout, &self.stderr), (Out::Inherit, Out::Inherit)))
        .then(crate::win::WithoutStd::new);
        let mut out = None;
        let mut err = None;
        if self.merge {
            let (a, b): (Stdio, Stdio) = match self.stdout {
                Out::Inherit => stdout_twice()?,
                Out::Null => (Stdio::null(), Stdio::null()),
                Out::File(f) => (f.try_clone()?.into(), f.into()),
                Out::Pipe => {
                    let (r, w) = io::pipe()?;
                    out = Some(r);
                    (w.try_clone()?.into(), w.into())
                }
            };
            c.stdout(a).stderr(b);
        } else {
            for (o, slot, is_err) in [(self.stdout, &mut out, false), (self.stderr, &mut err, true)] {
                let s: Stdio = match o {
                    Out::Inherit => Stdio::inherit(),
                    Out::Null => Stdio::null(),
                    Out::File(f) => f.into(),
                    Out::Pipe => {
                        let (r, w) = io::pipe()?;
                        *slot = Some(r);
                        w.into()
                    }
                };
                if is_err {
                    c.stderr(s)
                } else {
                    c.stdout(s)
                };
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let (low, session, tree) = (self.low, self.session, self.tree);
            if low || session || tree {
                let me = std::process::id();
                // SAFETY: only async-signal-safe calls, which touch no memory of ours
                unsafe {
                    c.pre_exec(move || {
                        if session {
                            libc::setsid();
                        }
                        if tree {
                            end_with_parent(me, libc::SIGTERM);
                        }
                        if low {
                            libc::nice(10);
                        }
                        Ok(())
                    });
                }
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut f = 0;
            if self.low {
                f |= 0x4000; // BELOW_NORMAL_PRIORITY_CLASS
            }
            if self.no_window {
                f |= 0x0800_0000; // CREATE_NO_WINDOW
            } else if self.new_console {
                f |= 0x10; // CREATE_NEW_CONSOLE
            }
            c.creation_flags(f);
        }
        let mut child = c.spawn()?;
        drop(c); // the write ends of the pipes: the reader sees the end when the child goes
        Ok(Proc {
            stdin: child.stdin.take(),
            out,
            err,
            #[cfg(windows)]
            job: if self.tree { crate::win::Job::around(&child).ok() } else { None },
            child,
            session: self.session,
            argv: self.argv,
        })
    }
    /// subprocess.run(...).returncode, with this program's own output or files.
    pub fn status(self) -> io::Result<i32> {
        let mut p = self.spawn()?;
        p.wait()
    }
    /// subprocess.run(..., stdout=PIPE): (return code, output); with `merge` the errors are in it too.
    pub fn output(self, timeout: Option<Duration>) -> io::Result<(i32, Vec<u8>)> {
        let (rc, out, _) = self.stdout(Out::Pipe).capture(timeout)?;
        Ok((rc, out))
    }
    /// subprocess.run with whatever is `Out::Pipe` read to its end; over the timeout the child is killed and the error
    /// kind is TimedOut.
    pub fn capture(self, timeout: Option<Duration>) -> io::Result<(i32, Vec<u8>, Vec<u8>)> {
        let mut p = self.spawn()?;
        let reader = |r: Option<PipeReader>| {
            std::thread::spawn(move || {
                let mut v = vec![];
                if let Some(mut r) = r {
                    let _ = r.read_to_end(&mut v);
                }
                v
            })
        };
        let (a, b) = (reader(p.out.take()), reader(p.err.take()));
        p.stdin = None;
        let rc = match timeout {
            None => p.wait()?,
            Some(t) => match p.wait_timeout(t)? {
                Some(rc) => rc,
                None => {
                    p.kill_group(true);
                    let _ = p.wait();
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
                }
            },
        };
        Ok((rc, a.join().unwrap_or_default(), b.join().unwrap_or_default()))
    }
}
/// The kernel sends this process sig when its parent (process id `parent`) ends, also by SIGKILL. Python left a build
/// running, unseen, when the launcher was stopped. For a new child, between fork and exec: only system calls.
#[cfg(unix)]
pub fn end_with_parent(parent: u32, sig: i32) {
    #[cfg(target_os = "linux")]
    // SAFETY: plain system calls
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, sig as libc::c_ulong);
        if libc::getppid() as u32 != parent {
            libc::_exit(128 + sig); // it ended before the line above
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (parent, sig);
}
/// This program's own standard output, for both of a child's.
fn stdout_twice() -> io::Result<(Stdio, Stdio)> {
    #[cfg(unix)]
    let f = {
        use std::os::fd::AsFd;
        File::from(io::stdout().as_fd().try_clone_to_owned()?)
    };
    #[cfg(windows)]
    let f = {
        use std::os::windows::io::AsHandle;
        match io::stdout().as_handle().try_clone_to_owned() {
            Ok(h) => File::from(h),
            Err(_) => return Ok((Stdio::inherit(), Stdio::inherit())),
        }
    };
    Ok((f.try_clone()?.into(), f.into()))
}

pub struct Proc {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub out: Option<PipeReader>,
    pub err: Option<PipeReader>,
    #[cfg_attr(windows, allow(dead_code))]
    session: bool,
    #[cfg(windows)]
    job: Option<crate::win::Job>,
    /// Popen.args
    pub argv: Vec<String>,
}
impl Proc {
    #[cfg_attr(windows, allow(dead_code))]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn wait(&mut self) -> io::Result<i32> {
        self.child.wait().map(code)
    }
    pub fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(self.child.try_wait()?.map(code))
    }
    /// None when it still runs after t.
    pub fn wait_timeout(&mut self, t: Duration) -> io::Result<Option<i32>> {
        let end = Instant::now() + t;
        let mut nap = Duration::from_millis(1);
        loop {
            if let Some(rc) = self.poll()? {
                return Ok(Some(rc));
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            std::thread::sleep(nap.min(left));
            nap = (nap * 2).min(Duration::from_millis(50));
        }
    }
    pub fn terminate(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(self.pid() as i32, libc::SIGTERM);
        }
        #[cfg(windows)]
        let _ = self.child.kill();
    }
    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }
    #[cfg(unix)]
    pub fn signal(&mut self, sig: i32) {
        // SAFETY: a signal to a child that is not reaped yet
        unsafe { libc::kill(self.pid() as i32, sig) };
    }
    /// The child and everything it started: its process group when it has its own (`session`), else the child alone.
    pub fn kill_group(&mut self, hard: bool) {
        #[cfg(unix)]
        if self.session {
            unsafe {
                libc::killpg(self.pid() as i32, if hard { libc::SIGKILL } else { libc::SIGTERM });
            }
            return;
        }
        if hard {
            self.kill();
        } else {
            self.terminate();
        }
    }
    /// The child and everything it started, down to the last grandchild (`Cmd::tree`), and waits for it. Linux: asked
    /// to stop (SIGTERM), then killed after the grace; Windows has no such question for a program without a window.
    ///
    /// Python ended the child alone: a stopped `kzbuild build` left Ninja and its compilers running.
    pub fn stop_tree(&mut self, grace: Duration) {
        #[cfg(unix)]
        stop_tree_of(self.pid() as i32, grace);
        #[cfg(windows)]
        match &self.job {
            Some(j) => j.kill(),
            None => self.kill(),
        }
        #[cfg(windows)]
        let _ = grace;
        let _ = self.wait();
    }
}
#[cfg(unix)]
#[derive(Clone, Copy)]
struct Living {
    pid: i32,
    parent: i32,
    group: i32,
    /// With the pid it names one process: a pid is given out again.
    started: u64,
}
/// Every process that runs now (/proc/PID/stat), zombies left out.
#[cfg(unix)]
fn living() -> Vec<Living> {
    let one = |name: &str| {
        let pid = name.parse().ok()?;
        let stat = std::fs::read(format!("/proc/{name}/stat")).ok()?;
        // the program's name, in brackets, may hold spaces and brackets
        let rest = String::from_utf8_lossy(&stat[stat.iter().rposition(|c| *c == b')')? + 1..]).into_owned();
        let f: Vec<&str> = rest.split_whitespace().collect();
        if matches!(*f.first()?, "Z" | "X") {
            return None;
        }
        let number = |i: usize| f.get(i)?.parse::<i64>().ok();
        Some(Living { pid, parent: number(1)? as i32, group: number(2)? as i32, started: number(19)? as u64 })
    };
    py::listdir("/proc").unwrap_or_default().iter().filter_map(|n| one(n)).collect()
}
/// `Proc::stop_tree` for a process id (Linux).
///
/// SIGTERM goes to the child and to what it started in its own process group. A program in a group of its own is left
/// to the one that started it, which knows how to end it: Ninja its compilers, the data step the player's RPCS3. What
/// still runs after the grace is killed.
#[cfg(unix)]
pub fn stop_tree_of(pid: i32, grace: Duration) {
    let all = living();
    let Some(top) = all.iter().find(|p| p.pid == pid).copied() else { return };
    let mut tree = vec![top];
    let grow = |tree: &mut Vec<Living>, all: &[Living]| {
        let mut i = 0;
        while i < tree.len() {
            let up = tree[i].pid;
            tree.extend(
                all.iter()
                    .filter(|p| p.parent == up && !tree.iter().any(|t| t.pid == p.pid))
                    .copied()
                    .collect::<Vec<_>>(),
            );
            i += 1;
        }
    };
    let same = |a: &Living, b: &Living| a.pid == b.pid && a.started == b.started;
    grow(&mut tree, &all);
    for p in tree.iter().filter(|p| p.pid == pid || p.group == top.group) {
        // SAFETY: a signal to a process seen a moment ago
        unsafe { libc::kill(p.pid, libc::SIGTERM) };
    }
    let end = Instant::now() + grace;
    loop {
        std::thread::sleep(Duration::from_millis(30));
        let all = living();
        tree.retain(|p| all.iter().any(|q| same(p, q)));
        grow(&mut tree, &all);
        if tree.is_empty() {
            return;
        }
        if Instant::now() >= end {
            for p in &tree {
                // SAFETY: as above
                unsafe { libc::kill(p.pid, libc::SIGKILL) };
            }
            return;
        }
    }
}
/// Popen.returncode: the exit code, or minus the signal that ended it. On Windows it is the unsigned code as Python
/// shows it, kept in an i32: use `code_text` to print it.
fn code(s: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(n) = s.signal() {
            return -n;
        }
    }
    s.code().unwrap_or(1)
}
/// The return code as Python prints it (Windows: unsigned, 3221225477 for an access violation).
pub fn code_text(rc: i32) -> String {
    if py::WINDOWS { (rc as u32).to_string() } else { rc.to_string() }
}

/// shutil.which(name) on this program's PATH.
pub fn which(name: &str) -> Option<String> {
    which_in(name, &getenv("PATH"))
}
pub fn which_in(name: &str, path: &str) -> Option<String> {
    let exts: Vec<String> = if py::WINDOWS {
        let e = getenv("PATHEXT");
        let e = if e.is_empty() { ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC".into() } else { e };
        let e: Vec<String> = e.split(';').filter(|x| !x.is_empty()).map(String::from).collect();
        if e.iter().any(|x| name.to_lowercase().ends_with(&x.to_lowercase())) { vec![String::new()] } else { e }
    } else {
        vec![String::new()]
    };
    if name.contains('/') || (py::WINDOWS && name.contains('\\')) {
        return exts.iter().map(|e| format!("{name}{e}")).find(|p| executable(p));
    }
    let mut dirs: Vec<&str> = path.split(if py::WINDOWS { ';' } else { ':' }).filter(|d| !d.is_empty()).collect();
    if py::WINDOWS {
        dirs.insert(0, ".");
    }
    dirs.iter().flat_map(|d| exts.iter().map(move |e| py::join2(d, &format!("{name}{e}")))).find(|p| executable(p))
}
/// A file this user may run (os.access(p, X_OK)).
pub fn executable(p: &str) -> bool {
    #[cfg(unix)]
    let may = std::ffi::CString::new(p).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 });
    #[cfg(windows)]
    let may = true;
    may && py::isfile(p)
}

/// The argv that runs one of this program's own tools: [this program, tool]. It stands where the Python tools had
/// [sys.executable, "tools/release/<tool>.py"].
pub fn myself(tool: &str) -> Vec<String> {
    let me = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "vekta".into());
    vec![me, tool.to_string()]
}

/// shlex.quote
pub fn quote(s: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !s.is_empty() && s.chars().all(safe) { s.to_string() } else { format!("'{}'", s.replace('\'', "'\"'\"'")) }
}
/// subprocess.list2cmdline: the Microsoft C runtime's quoting.
pub fn list2cmdline<S: AsRef<str>>(argv: &[S]) -> String {
    let mut r = String::new();
    for a in argv {
        let a = a.as_ref();
        if !r.is_empty() {
            r.push(' ');
        }
        let q = a.is_empty() || a.contains([' ', '\t']);
        if q {
            r.push('"');
        }
        let mut bs = 0;
        for c in a.chars() {
            if c == '\\' {
                bs += 1;
                continue;
            }
            if c == '"' {
                bs = bs * 2 + 1;
            }
            r.extend(std::iter::repeat_n('\\', bs));
            bs = 0;
            r.push(c);
        }
        r.extend(std::iter::repeat_n('\\', if q { bs * 2 } else { bs }));
        if q {
            r.push('"');
        }
    }
    r
}
/// A command line for the player to copy: quoted for this system's shell.
pub fn command_line<S: AsRef<str>>(argv: &[S]) -> String {
    if py::WINDOWS { list2cmdline(argv) } else { argv.iter().map(|a| quote(a.as_ref())).collect::<Vec<_>>().join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoting() {
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), "'it'\"'\"'s'");
        assert_eq!(list2cmdline(&["a b", "c\\", "d \\", "e\"f", ""]), "\"a b\" c\\ \"d \\\\\" e\\\"f \"\"");
    }
    #[cfg(unix)]
    #[test]
    fn processes() {
        let sh = |s: &str| Cmd::new(&["sh", "-c", s]);
        assert_eq!(sh("echo a; echo b >&2; exit 3").merge().output(None).unwrap(), (3, b"a\nb\n".to_vec()));
        assert_eq!(sh("kill -9 $$").status().unwrap(), -9);
        let t = Instant::now();
        let e = sh("sleep 9 & sleep 9").session().output(Some(Duration::from_millis(80))).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(3));
        assert!(which("sh").is_some() && which("no-such-program").is_none());
    }
    /// A child ends with this program, also when that is killed: to the kernel the parent is the thread that started it,
    /// so a thread that ends stands for the program.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_child_ends_with_its_parent() {
        let start = || Cmd::new(&["sleep", "60"]).tree().spawn().unwrap();
        let mut p = std::thread::spawn(start).join().unwrap();
        assert_eq!(p.wait().unwrap(), -15);
    }
    /// A child that is gone at SIGTERM, a grandchild that is not, and one in a session of its own.
    #[cfg(unix)]
    #[test]
    fn the_whole_tree_ends() {
        let t = Instant::now();
        let script = "(trap '' TERM; echo $$; while :; do sleep 0.05; done) & setsid sh -c 'echo $$; exec sleep 60' & \
                      echo ready; wait";
        let mut p = Cmd::new(&["sh", "-c", script]).stdout(Out::Pipe).tree().spawn().unwrap();
        let mut seen = String::new();
        let mut out = p.out.take().unwrap();
        while seen.lines().count() < 3 {
            let mut b = [0u8; 64];
            let n = out.read(&mut b).unwrap();
            seen += std::str::from_utf8(&b[..n]).unwrap();
        }
        p.stop_tree(Duration::from_millis(300));
        assert_eq!(p.poll().unwrap(), Some(-15));
        // the pipe's last writer is gone: nothing of the tree is left
        out.read_to_end(&mut vec![]).unwrap();
        assert!(t.elapsed() < Duration::from_secs(10), "{seen}");
    }
}
