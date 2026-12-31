//! Ctrl+C, a closed console window or terminal and SIGTERM, as flags the long steps look at (Python raised
//! KeyboardInterrupt).
use std::sync::atomic::{AtomicI32, Ordering};

static SIG: AtomicI32 = AtomicI32::new(0);
#[cfg(windows)]
const INT: i32 = 2;

/// From now on Ctrl+C (and, with `term`, SIGTERM and a closed terminal's SIGHUP) sets the flag instead of ending this
/// program. Children in the same group still get their own; one in a session of its own (RPCS3) does not, so without the
/// SIGHUP it was left running when the terminal was closed.
///
/// A Ctrl+C or a SIGHUP this program was started to ignore (a script's `&`, nohup) stays ignored.
pub fn catch(term: bool) {
    #[cfg(unix)]
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on as extern "C" fn(i32) as usize;
        // no SA_RESTART: a blocked read or wait returns
        for n in if term { &[libc::SIGINT, libc::SIGHUP, libc::SIGTERM][..] } else { &[libc::SIGINT] } {
            if *n == libc::SIGTERM || !ignored(*n) {
                libc::sigaction(*n, &sa, std::ptr::null_mut());
            }
        }
    }
    #[cfg(windows)]
    unsafe {
        let _ = term;
        unsafe extern "system" fn on(kind: u32) -> windows_sys::core::BOOL {
            // CTRL_C, CTRL_BREAK; a closing window (2) ends this program after the handler, so it only sets the flag
            SIG.store(INT, Ordering::SeqCst);
            i32::from(kind < 2)
        }
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(on), 1);
    }
}
#[cfg(unix)]
extern "C" fn on(n: i32) {
    SIG.store(n, Ordering::SeqCst);
}
/// What a signal does now (SIG_DFL, SIG_IGN or a handler).
#[cfg(unix)]
fn does(n: i32) -> usize {
    // SAFETY: only asks
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        libc::sigaction(n, std::ptr::null(), &mut sa);
        sa.sa_sigaction
    }
}
#[cfg(unix)]
pub fn ignored(n: i32) -> bool {
    does(n) == libc::SIG_IGN
}
/// The signals `catch` took end this program again.
#[cfg(unix)]
pub fn release() {
    for n in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
        if does(n) == on as extern "C" fn(i32) as usize {
            // SAFETY: the system's own action
            unsafe { libc::signal(n, libc::SIG_DFL) };
        }
    }
}
/// Ends this program as the signal does when nobody caught it: the parent sees the same exit.
#[cfg(unix)]
pub fn end_by(n: i32) -> ! {
    // SAFETY: the system's own action, then the signal to this thread
    unsafe {
        libc::signal(n, libc::SIG_DFL);
        libc::raise(n);
    }
    std::process::exit(128 + n)
}
/// The signal seen since `catch` (INT, TERM or HUP), 0 for none.
pub fn seen() -> i32 {
    SIG.load(Ordering::SeqCst)
}
