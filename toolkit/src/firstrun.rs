//! tools/release/firstrun.py
use crate::py::*;

use crate::proc::Env;
pub const DLSS_LICENSE_URL: &str = "";
/// JOB_MEMORY: bytes for each compile job.
pub const JOB_MEMORY: u64 = 3 << 29;
/// STEPS: (name, label) in order.
pub const STEPS: [(&str, &str); 0] = [];
pub fn available_ram() -> Option<u64> {
    todo!()
}
pub fn physical_cores() -> Option<usize> {
    todo!()
}
pub fn jobs_for(avail: Option<u64>, cores: Option<usize>) -> usize {
    todo!()
}
pub fn env_jobs(env: &Env) -> Option<usize> {
    todo!()
}
pub fn read_version(root: &str) -> String {
    todo!()
}
pub fn read_patchset(work: &str) -> Option<String> {
    todo!()
}
pub fn read_stamp(work: &str) -> Option<Dict> {
    todo!()
}
pub fn read_dlss(work: &str) -> Option<String> {
    todo!()
}
pub fn write_dlss(work: &str, choice: &str) -> Res<()> {
    todo!()
}
pub fn dlss_unavailable(env: &Env) -> Option<String> {
    todo!()
}
pub fn desktop_path() -> String {
    todo!()
}
pub fn desktop_entry(root: &str) -> String {
    todo!()
}
pub fn install_desktop(root: &str) -> Res<()> {
    todo!()
}
/// The home folder becomes ~ (redactor()).
pub fn redactor() -> Box<dyn Fn(&str) -> String> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
