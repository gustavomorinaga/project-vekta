//! tools/release/rpcs3_disc.py
use crate::py::*;

pub const CONTENT_ID: &str = "";
pub const EU_CONTENT_ID: &str = "";
pub const PKG_MAGIC: &[u8; 4] = b"\x7fPKG";
pub const NEED_FREE: u64 = 0;
pub const INSTALL_TIMEOUT: f64 = 0.0;
pub const GRACE: f64 = 0.0;
/// SEVENZR: (version, url, size, sha256)
pub const SEVENZR: (&str, &str, u64, &str) = ("", "", 0, "");
pub fn help(code: &str) -> &'static str {
    todo!()
}
/// PIN[os_key()]: (name, size, sha256, ...), as the Python table has it.
pub fn pin_size() -> u64 {
    todo!()
}
pub fn is_disc(path: &str) -> bool {
    todo!()
}
pub fn pkg_content_id(path: &str) -> Option<String> {
    todo!()
}
pub fn find_eu_disc(path: &str) -> Option<String> {
    todo!()
}
pub fn eu_disc_problem(game: &str, psarc_size: u64) -> Option<&'static str> {
    todo!()
}
pub fn installed_exe(work: &str) -> Option<Vec<String>> {
    todo!()
}
/// seven_zip_exes() on this PC.
pub fn seven_zip_exes() -> Vec<String> {
    todo!()
}
/// unpack_tools(archive, dest): the argv of each program that can open it.
pub fn unpack_tools(archive: &str, dest: &str) -> Vec<Vec<String>> {
    todo!()
}
/// fetch(work, log): the pinned RPCS3's argv, or the problem's code.
pub fn fetch(work: &str, log: Log) -> Res<Result<Vec<String>, &'static str>> {
    todo!()
}
pub fn install_env(cfg: &str) -> crate::proc::Env {
    todo!()
}
pub fn game_dir(cfg: &str) -> String {
    todo!()
}
/// tree_stats(root): (files, bytes)
pub fn tree_stats(root: &str) -> (u64, u64) {
    todo!()
}
pub fn known_lines(cfg: &str, out_file: &str) -> Vec<String> {
    todo!()
}
pub fn scrub_logs(cfg: &str) {
    todo!()
}
pub fn prepare(work: &str, disc: &str, exe: Option<&[String]>, log: Log, step: Step) -> Res<Dict> {
    todo!()
}
pub fn lines(res: &Dict) -> Vec<String> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
