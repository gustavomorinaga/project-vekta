//! tools/release/rpcs3_locate.py
use crate::py::*;

/// find_rpcs3(hint): each RPCS3 found, {root, source, dev_hdd0, ...}.
pub fn find_rpcs3(hint: Option<&str>) -> Vec<Dict> {
    todo!()
}
pub fn is_rpcs3(root: &str) -> bool {
    todo!()
}
pub fn game_path(root: &str, serial: &str) -> Dict {
    todo!()
}
pub fn locate(rpcs3_dir: Option<&str>, wants: &[&str], extra_eboots: &[String]) -> Dict {
    todo!()
}
/// redact(path) with no roots: the home folder and the user's name are not in the result.
pub fn redact(path: &str) -> String {
    todo!()
}
/// _portable_bases(): (folder, source)
pub fn portable_bases() -> Vec<(String, String)> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
