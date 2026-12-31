//! tools/release/oneq.py
use crate::py::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChoiceKind {
    Copy,
    Files,
    Saved,
}
/// What the player chose (oneq.Choice).
#[derive(Clone, Debug)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub ident: Dict,
    /// firstrun's options for it.
    pub args: Vec<String>,
    /// game, eboot and psarc, for Files.
    pub paths: Dict,
}
/// A window's progress (LinuxUi.progress, _zenity_progress, _plain_box): show(percent, label).
pub trait Progress {
    fn show(&mut self, pct: i64, label: &str);
    fn end(&mut self);
}
/// ConsoleUi, LinuxUi and WinUi.
pub trait Ui {
    /// The answer: a path, HELP or ADVANCED; None when the player quits.
    fn question(&mut self, found: &[Dict], default: &str) -> Option<String>;
    fn info(&mut self, text: &str, error: bool);
    fn confirm(&mut self, text: &str) -> bool;
    fn yes_no(&mut self, text: &str) -> bool;
    fn choose(&mut self, title: &str, options: &[&str]) -> Option<usize>;
    fn pick_folder(&mut self, title: &str) -> Option<String>;
    fn pick_file(&mut self, title: &str, exts: &[&str]) -> Option<String>;
    /// True once the dialog program did not start (LinuxUi.failed).
    fn failed(&self) -> bool {
        false
    }
    /// The progress window, for a UI that has one.
    fn progress(&mut self) -> Option<Box<dyn Progress>> {
        None
    }
}
pub fn console_ui() -> Box<dyn Ui> {
    todo!()
}
/// pick_ui(work, tty)'s answer.
pub enum Picked {
    Console,
    Window(Box<dyn Ui>),
    None,
}
pub fn pick_ui(work: &str, tty: bool) -> Picked {
    todo!()
}
/// choose(ui, root, work, hint, saved, dlss, extra)
#[allow(clippy::too_many_arguments)]
pub fn choose(
    ui: &mut dyn Ui,
    root: &str,
    work: &str,
    hint: Option<&str>,
    saved: Option<&Dict>,
    dlss: Option<&mut dyn FnMut(&mut dyn Ui) -> Option<String>>,
    extra: &[String],
) -> Option<Choice> {
    todo!()
}
/// "zenity" or "kdialog", when there is a display.
pub fn linux_tool() -> Option<&'static str> {
    todo!()
}
pub fn terminal_argv(argv: &[String], done: Option<&str>) -> Option<Vec<String>> {
    todo!()
}
pub fn linux_message(text: &str, error: bool) -> bool {
    todo!()
}
pub fn linux_ask(text: &str) -> Option<bool> {
    todo!()
}
pub fn nvidia_present() -> bool {
    todo!()
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}
