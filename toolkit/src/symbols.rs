//! tools/release/symbols.py
use crate::py::*;

pub struct Table {}
impl Table {
    pub fn len(&self) -> usize {
        todo!()
    }
    pub fn lookup(&self, off: u64) -> Option<(String, u64)> {
        todo!()
    }
}
pub fn demangle(name: &str) -> String {
    todo!()
}
pub fn load(path: &str) -> Res<Table> {
    todo!()
}
/// symbolize(text, table): the text with the names, and how many frames got one.
pub fn symbolize(text: &str, table: &Table) -> (String, usize) {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
