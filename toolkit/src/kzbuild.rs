//! tools/kzbuild.py (lift, vfs, build, data, env; the patch step stays with the source clone's Python)
use crate::py::*;

use crate::proc::Env;
pub fn read_paths_env(path: &str) -> std::collections::BTreeMap<String, String> {
    todo!()
}
/// resolve(environ, root): tools/env.sh's values.
pub fn resolve(env: &Env, root: &str) -> Env {
    todo!()
}
/// KZ_MARCH for the build.
pub fn march(env: &Env) -> String {
    todo!()
}
/// cpu_required(march): the x86-64 level it needs, None when it is no level.
pub fn cpu_required(m: &str) -> Option<u32> {
    todo!()
}
pub fn data_rpcs3(e: &Env) -> Option<Vec<String>> {
    todo!()
}
pub fn data_target(e: &Env) -> String {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
