//! tools/release/console_feed.py. Windows only: run a program in a console of its own, hidden, with one line on its
//! standard input (the data step's RPCS3).
//!
//!     vekta console-feed -- PROGRAM [ARGS...]      (the line comes on standard input, a pipe)
//!
//! Why: on Windows, RPCS3's --decrypt attaches to its parent's console (or opens a new one when the parent has none) and
//! writes its questions there, but it reads the key it asks for from the standard input it was started with, one word at
//! a time; an empty read (end of file) ends the run, and a refused key gets the question again. A key typed into the
//! console's input (CONIN$) never reaches it: RPCS3 moves its input to the console only in a step it skips when it has
//! already attached a console for its log, which it has by then. Seen on a Windows 11 machine with the pinned
//! 0.0.43-20640 build of rpcs3_disc.rs and the player's RPCS3 (2026-12-16: a key typed there, RPCS3 read end of file at
//! once and ended with 0); read for behaviour only in RPCS3's rpcs3/rpcs3.cpp (the --decrypt branch) and
//! rpcs3/util/console.cpp, master 9b8974d. RPCS3 is GPL-2.0 and nothing of it is copied here.
//!
//! How: rpcs3_import starts this with CREATE_NO_WINDOW: a console of its own with no window, so none is shown and none
//! is handed to Windows Terminal. It reads the line from its standard input, starts the program on this console with a
//! pipe for its input, writes the line and a newline there and closes the pipe, so that a refused key is followed by end
//! of file. When the program asks for the key a second time (RPCS3's ASK on the screen twice: the key was refused), it
//! is ended, in case it does not stop at end of file. When the program ends, the text it wrote on the console goes to
//! standard output and this exits with its code (1 when it was ended). The line goes only through the two pipes: to no
//! file, command line, environment or console.
use crate::py::*;

/// kill_on_close: the child and what it starts end when this is dropped or when this program ends, even by
/// TerminateProcess (Windows; nothing on Linux).
pub struct Job {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}
#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is this Job's own and is closed once
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
    }
}
/// Closes the job: what is in it ends.
pub fn close(_: Job) {}
#[cfg(not(windows))]
pub fn kill_on_close(_: &crate::proc::Proc) -> Res<Job> {
    Ok(Job {})
}
/// Assigned just after the process started, so a child it starts in its first moments could escape; console-feed starts
/// its program only after the line it waits for, which is sent after this.
#[cfg(windows)]
pub fn kill_on_close(p: &crate::proc::Proc) -> Res<Job> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: plain calls on a job made here and on the handle p keeps open
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let failed = || {
            let n = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            Error::new("OSError", format!("[Errno {n}] kill_on_close: the job could not be made"))
        };
        if handle.is_null() {
            return Err(failed());
        }
        let job = Job { handle };
        let size = std::mem::size_of_val(&info) as u32;
        if SetInformationJobObject(handle, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) == 0
            || AssignProcessToJobObject(handle, p.child.as_raw_handle()) == 0
        {
            return Err(failed());
        }
        Ok(job)
    }
}

/// The rows of a console's screen as text, trailing blanks cut. A row filled to the last column is taken as wrapped and
/// joined to the next one (a line exactly that long is joined too).
#[cfg(any(windows, test))]
fn joined(rows: impl Iterator<Item = String>, width: usize) -> String {
    let mut lines: Vec<String> = vec![];
    let mut wrapped = false;
    for row in rows {
        let row = row.trim_end();
        match lines.last_mut() {
            Some(l) if wrapped => l.push_str(row),
            _ => lines.push(row.to_string()),
        }
        wrapped = row.encode_utf16().count() == width;
    }
    lines.join("\n").trim_matches('\n').to_string()
}
/// What is on this console's screen (the program's output).
#[cfg(windows)]
fn screen() -> String {
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Console::*;
    // SAFETY: the buffer holds the width the calls are told, and the handle is closed at the end
    unsafe {
        let out = CreateFileW(
            crate::win::wide("CONOUT$").as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if out.is_null() || out == INVALID_HANDLE_VALUE {
            return String::new();
        }
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        let mut text = String::new();
        if GetConsoleScreenBufferInfo(out, &mut info) != 0 {
            let width = info.dwSize.X.max(0) as usize;
            let mut buf = vec![0u16; width];
            let rows = (0..=info.dwCursorPosition.Y).filter_map(|y| {
                let mut n = 0u32;
                let at = COORD { X: 0, Y: y };
                let ok = ReadConsoleOutputCharacterW(out, buf.as_mut_ptr(), width as u32, at, &mut n) != 0;
                ok.then(|| String::from_utf16_lossy(&buf[..width.min(n as usize)]))
            });
            text = joined(rows, width);
        }
        CloseHandle(out);
        text
    }
}

/// RPCS3's question (rpcs3.cpp, see above); a second one means the key was refused.
#[cfg(windows)]
const ASK: &str = "Enter KLIC of ";

#[cfg(windows)]
fn run(argv: &[String]) -> std::io::Result<i32> {
    use crate::proc::{Cmd, In};
    use std::io::Write;
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    // shortcut: the watchdog or a stop kills this program here, so a hung RPCS3's console text is not in the log; give
    // this its own deadline below the watchdog if a hang on Windows needs that text.
    let mut p = Cmd::new(argv).stdin(In::Pipe).spawn()?; // attaches to this console, reads the key from the pipe
    let mut key = line.trim().as_bytes().to_vec();
    key.push(b'\n');
    if let Some(mut to) = p.stdin.take() {
        // then end of file: a refused key is not waited on. The program already gone (a broken pipe): its exit code says
        // what happened
        let _ = to.write_all(&key);
    }
    crate::kzbuild::wipe(&mut key);
    let mut line = line.into_bytes();
    crate::kzbuild::wipe(&mut line);
    let rc = loop {
        if let Some(rc) = p.wait_timeout(std::time::Duration::from_millis(250))? {
            break rc;
        }
        if screen().matches(ASK).count() > 1 {
            p.kill(); // the key was refused and RPCS3 waits for another: end it
        }
    };
    let text = screen();
    if !text.is_empty() {
        crate::outln!("{text}");
    }
    Ok(rc)
}
pub fn main(argv: &[String]) -> i32 {
    #[cfg(not(windows))]
    let _ = argv;
    #[cfg(windows)]
    if argv.len() >= 2 && argv[0] == "--" {
        return run(&argv[1..]).unwrap_or_else(|e| {
            crate::errln!("{}: {}", error_name(&e), error_text(&e, Some(&argv[1])));
            1
        });
    }
    crate::errln!("usage (Windows): vekta console-feed -- PROGRAM [ARGS...] < line");
    2
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_screen() {
        let rows = |r: &[&str]| joined(r.iter().map(|s| s.to_string()), 4);
        assert_eq!(rows(&["", "ab  ", "cdef", "gh  ", "", "i", " "]), "ab\ncdefgh\n\ni");
        assert_eq!(rows(&[]), "");
    }
    #[test]
    fn a_wrong_line() {
        assert_eq!(main(&[]), 2);
        assert_eq!(main(&["program".into(), "x".into()]), 2);
    }
}
