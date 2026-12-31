//! tools/release/console_feed.py
use crate::py::*;

/// kill_on_close: the child ends when this is dropped (Windows; nothing on Linux).
pub struct Job {}
pub fn kill_on_close(p: &crate::proc::Proc) -> Res<Job> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
