//! tools/release/rpcs3_import.py
use crate::py::*;

pub const TITLE: &str = "NPUA80856";
pub const EU_TITLE: &str = "NPEA00418";
pub const TITLES: [&str; 2] = [TITLE, EU_TITLE];
pub const EU_DISC_TITLE: &str = "BCES01743";
pub const PSARC_NAME: &str = "data_ps3.psarc";
/// The folders of a licence under dev_hdd0 (EXDATA).
pub const EXDATA: [&str; 4] = ["home", "00000001", "exdata", ""];

/// One file RPCS3 makes: (in name, out name, size, sha256).
#[derive(Clone, Debug, PartialEq)]
pub struct FileSpec {
    pub in_name: String,
    pub out_name: String,
    pub size: u64,
    pub sha: String,
}
/// HELP[code], "" for a code that is not in the table.
pub fn help(code: &str) -> &'static str {
    todo!()
}
/// files_for(title): (the EBOOT, the archive).
pub fn files_for(title: &str) -> (FileSpec, FileSpec) {
    todo!()
}
/// The licence type in an .edat's header.
pub fn edat_license(path: &str) -> Option<u32> {
    todo!()
}
pub fn needs_game_key(path: &str) -> bool {
    todo!()
}
pub fn redact_key(text: &str, key: &str) -> String {
    todo!()
}
pub fn find_exe(root: Option<&str>, given: Option<&str>, home: Option<&str>) -> Option<Vec<String>> {
    todo!()
}
pub fn recorded_exe(prep: &str) -> Option<Vec<String>> {
    todo!()
}
/// Writes EXE_RECORD in prep (the two places that json.dump it).
pub fn record_exe(prep: &str, exe: &[String]) -> Res<()> {
    todo!()
}
pub fn rpcs3_root_of(path: &str) -> Option<String> {
    todo!()
}
pub fn nested_portables() -> Vec<String> {
    todo!()
}
/// _game_of(hint)
pub fn game_of(hint: &str) -> Option<String> {
    todo!()
}
/// game_field(path)
pub fn game_field(path: &str) -> Dict {
    todo!()
}
pub fn resolve(hint: Option<&str>, exe: Option<&str>) -> Dict {
    todo!()
}
/// rpcs3_env(cfg) on top of this program's environment.
pub fn rpcs3_env(cfg: &str) -> crate::proc::Env {
    todo!()
}
/// _stop(proc)
pub fn stop(p: &mut crate::proc::Proc) {
    todo!()
}
pub struct Decrypt<'a> {
    pub exe: &'a [String],
    pub sources: &'a [(String, FileSpec)],
    pub prep: &'a str,
    pub hdd0: Option<&'a str>,
    pub title: &'a str,
    /// The 32 hex digits the game passed (kzbuild data). Never logged, never in an argv, an environment or a file.
    pub key: Option<&'a str>,
}
/// decrypt(...): {"ok": bool, "files": {out name: path}, "problems": [{"code", "text"}]}
pub fn decrypt(d: &Decrypt, log: Log, step: Step) -> Res<Dict> {
    todo!()
}
pub fn prepare(work: &str, hint: Option<&str>, exe: Option<&str>, log: Log, step: Step) -> Res<Dict> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
