//! tools/release/intake.py
use crate::py::*;

/// identify(path, rap, work): never fails; a problem answer instead.
pub fn identify(path: &str, rap: Option<&str>, work: Option<&str>) -> Dict {
    todo!()
}
pub fn is_disc(path: &str) -> bool {
    todo!()
}
pub fn games_inside(d: &str) -> Vec<String> {
    todo!()
}
/// rpcs3_hint(paths): paths holds game, eboot and psarc.
pub fn rpcs3_hint(paths: &Dict) -> Option<String> {
    todo!()
}
/// find(hint, work=work)
pub fn find(hint: Option<&str>, work: Option<&str>) -> Vec<Dict> {
    todo!()
}
pub fn prepare(work: &str, ident: &Dict, exe: Option<&[String]>, log: Log, step: Step) -> Res<Dict> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
