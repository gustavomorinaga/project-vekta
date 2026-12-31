//! tools/release/launch.py
use crate::py::*;

use crate::proc::Env;
pub fn started_by(root: &str, env: &Env) -> String {
    todo!()
}
/// vulkan_present(): whether a Vulkan loader opens.
pub fn vulkan_present() -> bool {
    todo!()
}
/// (argv, cwd, env, log path) of the game; Err (ValueError's text) names the missing step. data_step: the call from
/// kzbuild data, which starts the game while work/vfs has only the .edat.
pub fn plan(
    root: &str,
    environ: Option<&Env>,
    fullscreen: bool,
    data_step: bool,
) -> Result<(Vec<String>, String, Env, String), String> {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
