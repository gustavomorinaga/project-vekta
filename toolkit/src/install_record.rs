//! tools/release/install_record.py
use crate::py::*;

pub const NAME: &str = "install-record.jsonl";
/// context(copy=, edition=): what the record cannot find itself, for the rest of this run.
pub fn context(copy: Option<&str>, edition: Option<&str>) {
    todo!()
}
/// One line for the Runner (note(ctx, event, **fields)); never fails. game: the game's folder or "". argv: the tool's
/// own arguments (for copy_kind).
pub fn note(root: &str, work: &str, game: &str, argv: &[String], event: &str, fields: Dict) {
    todo!()
}
pub fn parse(text: &str) -> Vec<Dict> {
    todo!()
}
/// summary(entries, n)
pub fn summary(entries: &[Dict], n: usize) -> Vec<String> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
