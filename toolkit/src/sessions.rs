//! tools/release/sessions.py
use crate::py::*;

use std::collections::BTreeMap;
/// Port the functions launch.py calls with their Python names: ABNORMAL, BAD, begin, classify, end_line, exit_text,
/// finish, gpu_lost_code, mark_interrupted, meaning, prune, report_files, reports_since, rotate, scan, tidy,
/// unfinished. The exit codes' table (kz_exit.h) is `Codes`.
pub type Codes = BTreeMap<String, (i32, String)>;
pub type Reports = BTreeMap<String, f64>;
/// What scan() saw in the log: the dict of sessions.py.
pub type Seen = Dict;
pub fn is_abnormal(kind: &str) -> bool {
    todo!()
}
pub fn gpu_lost_code(codes: &Codes) -> Option<i32> {
    todo!()
}
pub fn exit_text(rc: i64) -> String {
    todo!()
}
pub fn meaning(rc: i64, codes: &Codes) -> String {
    todo!()
}
pub fn scan(log: &str) -> Seen {
    todo!()
}
pub fn classify(rc: i64, seen: &Seen, codes: &Codes, reports: &[String]) -> String {
    todo!()
}
pub fn end_line(rc: i64, seconds: f64, kind: &str, codes: &Codes) -> String {
    todo!()
}
pub fn unfinished(work: &str) -> Option<Dict> {
    todo!()
}
pub fn mark_interrupted(work: &str, log: &str) -> Res<()> {
    todo!()
}
pub fn rotate(work: &str, log: &str) -> Res<()> {
    todo!()
}
pub fn prune(work: &str) {
    todo!()
}
pub fn begin(work: &str, version: &str, started_by: &str) -> Res<Dict> {
    todo!()
}
pub fn report_files(work: &str) -> Reports {
    todo!()
}
pub fn reports_since(work: &str, before: &Reports) -> Vec<String> {
    todo!()
}
#[allow(clippy::too_many_arguments)]
pub fn finish(
    work: &str,
    sess: Dict,
    rc: i64,
    seconds: f64,
    kind: &str,
    reports: &[String],
    signature: &str,
    codes: &Codes,
) -> Res<Dict> {
    todo!()
}
/// (lines in, lines out)
pub fn tidy(log: &str, redact: &dyn Fn(&str) -> String, extra: &str) -> Res<(usize, usize)> {
    todo!()
}
