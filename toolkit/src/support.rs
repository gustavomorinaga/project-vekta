//! tools/release/support.py
use crate::py::*;

pub fn manifest(root: &str) -> Dict {
    todo!()
}
/// summary(root): the facts the bug form's link carries.
pub fn summary(root: &str) -> Dict {
    todo!()
}
/// build(root, data, out_dir, red, stamp, note=note): the zip ("" when there was nothing to put in it) and what was left out.
pub fn build(
    root: &str,
    data: &str,
    out_dir: &str,
    red: &dyn Fn(&str) -> String,
    stamp: &str,
    note: &str,
) -> Res<(String, Vec<String>)> {
    todo!()
}
