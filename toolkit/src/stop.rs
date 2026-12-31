//! Ctrl+C, a closed console window and SIGTERM, as flags the long steps look at (Python raised KeyboardInterrupt).
use std::sync::atomic::{AtomicI32, Ordering};

static SIG: AtomicI32 = AtomicI32::new(0);
pub const INT: i32 = 2;
pub const TERM: i32 = 15;

/// From now on Ctrl+C (and, with `term`, SIGTERM) sets the flag instead of ending this program. Children in the same
/// group still get their own.
pub fn catch(term: bool) {
    #[cfg(unix)]
    unsafe {
        extern "C" fn on(n: i32) {
            SIG.store(n, Ordering::SeqCst);
        }
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on as extern "C" fn(i32) as usize;
        // no SA_RESTART: a blocked read or wait returns
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
        if term {
            libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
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
/// The signal seen since `catch` (INT or TERM), 0 for none.
pub fn seen() -> i32 {
    SIG.load(Ordering::SeqCst)
}
pub fn clear() {
    SIG.store(0, Ordering::SeqCst);
}
