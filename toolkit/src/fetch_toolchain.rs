//! tools/release/fetch_toolchain.py
use crate::py::*;

use serde_json::Value;
/// load(manifest)
pub fn load(path: &str) -> Res<Value> {
    todo!()
}
/// The default manifest: ROOT/tools/release/toolchain.json.
pub fn manifest() -> String {
    todo!()
}
pub fn place(src: &str, dst: &str) -> Res<()> {
    todo!()
}
/// download(url, dest): written aside and renamed; its SHA-256.
pub fn download(url: &str, dest: &str) -> Res<String> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
