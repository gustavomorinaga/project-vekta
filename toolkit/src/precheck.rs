//! tools/release/precheck.py
use crate::py::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub item: &'static str,
    /// ok, warn or fail
    pub status: &'static str,
    pub detail: String,
    pub fix: String,
    /// The space item's numbers.
    pub need: Option<u64>,
    pub free: Option<u64>,
}
/// check(root, work, game, need_bytes, online), every item that applies to this system.
pub fn check(root: &str, work: &str, game: Option<&str>, need_bytes: Option<u64>, online: bool) -> Vec<Item> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
