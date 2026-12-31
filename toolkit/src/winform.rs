//! The first start's windows on Windows: the question, the confirmation, a choice of buttons, and the system's own
//! folder and file pickers. oneq.py drew them with a PowerShell script (WIN_FORM); here they are plain dialogs made in
//! memory, so nothing is written to disk and no other program is started.
//!
//! Every window runs on a thread of its own (`on_thread`), which has what a window needs and the rest of the program
//! must not get: the DPI awareness, COM's apartment and the visual styles.
//!
//! None from a function here means that the window could not be made.
use crate::win::{from_wide, message_box, wide};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, SetFocus, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::{GUID, HRESULT, PWSTR};

const TITLE: &str = "Project Vekta";
// in the system's headers, not in windows-sys
const ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID: u32 = 0x4;
const ACTCTX_FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
const SS_NOPREFIX: u32 = 0x80;
const SS_EDITCONTROL: u32 = 0x2000;
/// After the result and the procedure, a pointer each.
const DWLP_USER: i32 = 2 * size_of::<usize>() as i32;
/// The question's answer.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// Next: the text of the box, as the player left it.
    Path(String),
    Help,
    Advanced,
    Quit,
}
pub struct Question<'a> {
    pub head: &'a str,
    pub text: &'a str,
    /// The box's list.
    pub copies: &'a [&'a str],
    pub default: &'a str,
    /// The two links.
    pub help: &'a str,
    pub advanced: &'a str,
    /// The file picker's kinds: (name, "*.a;*.b").
    pub filter: &'a [(&'a str, &'a str)],
}

// ----------------------------------------------------------------------------------------------- what the port calls
pub fn question(q: &Question) -> Option<Answer> {
    let form = Form {
        head: q.head.into(),
        text: q.text.into(),
        combo: Some((q.copies.iter().map(|c| c.to_string()).collect(), q.default.into())),
        filter: q.filter.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        links: vec![(HELP, q.help.into()), (ADVANCED, q.advanced.into())],
        buttons: vec![(OK, "Next".into()), (CANCEL, "Quit".into())],
        ..Form::default()
    };
    Some(match form.show()? {
        OK => Answer::Path(form.typed.take()),
        HELP => Answer::Help,
        ADVANCED => Answer::Advanced,
        _ => Answer::Quit,
    })
}
/// Whether the player pressed ok.
pub fn confirm(head: &str, text: &str, ok: &str, back: &str) -> Option<bool> {
    let buttons = vec![(OK, ok.into()), (CANCEL, back.into())];
    let form = Form { head: head.into(), text: text.into(), buttons, ..Form::default() };
    form.show().map(|id| id == OK)
}
/// One button for each option, named by it, and back: the option pressed.
pub fn choose(head: &str, options: &[&str], back: &str) -> Option<Option<usize>> {
    let form = Form {
        head: head.into(),
        options: options.iter().zip(OPTION..).map(|(o, id)| (id, o.to_string())).collect(),
        buttons: vec![(CANCEL, back.into())],
        ..Form::default()
    };
    form.show().map(|id| usize::try_from(id - OPTION).ok().filter(|i| *i < options.len()))
}
/// The folder picked, Some(None) when the player went back.
pub fn pick_folder(title: &str) -> Option<Option<String>> {
    on_thread(|| with_owner(|o| folder_dialog(o, title)))?
}
/// The file picked, Some(None) when the player went back.
pub fn pick_file(title: &str, filter: &[(&str, &str)]) -> Option<Option<String>> {
    on_thread(|| with_owner(|o| file_dialog(o, title, filter)))?
}
/// A message box over the other windows, in front (the launcher that started this program may have one): the button's
/// id, 0 when it could not be shown.
pub fn message(text: &str, flags: u32) -> i32 {
    on_thread(|| message_box(text, flags | MB_SETFOREGROUND | MB_TOPMOST)).unwrap_or(0)
}

// ------------------------------------------------------------------------------------------------- a thread for it
fn on_thread<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        let run = || {
            let _look = Look::new();
            f()
        };
        std::thread::Builder::new().spawn_scoped(s, run).ok()?.join().ok()
    })
}
/// The thread's looks: sharp text on every monitor, today's controls instead of Windows 95's, and COM for the folder
/// picker. Each is left out when the system has none; the windows work without.
struct Look {
    context: HANDLE,
    cookie: usize,
    com: HRESULT,
}
impl Look {
    fn new() -> Look {
        // SAFETY: plain calls; the texts and the ACTCTXW live until CreateActCtxW returned
        unsafe {
            // the second for Windows 10 before 1703
            if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
            }
            let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            // common controls 6 are asked for by a manifest: this program has none, so shell32.dll's own is used (its
            // resource 124, there since Windows XP)
            let mut dir = [0u16; 300];
            GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32);
            let dll = wide(&format!("{}\\shell32.dll", from_wide(&dir)));
            let mut a: ACTCTXW = std::mem::zeroed();
            a.cbSize = size_of::<ACTCTXW>() as u32;
            a.dwFlags = ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID;
            a.lpSource = dll.as_ptr();
            a.lpAssemblyDirectory = dir.as_ptr();
            a.lpResourceName = 124 as *const u16;
            let mut cookie = 0;
            let mut context = CreateActCtxW(&a);
            if context != INVALID_HANDLE_VALUE && ActivateActCtx(context, &mut cookie) == 0 {
                ReleaseActCtx(context);
                context = INVALID_HANDLE_VALUE;
            }
            Look { context, cookie, com }
        }
    }
}
impl Drop for Look {
    fn drop(&mut self) {
        // SAFETY: on the thread that made them, each once
        unsafe {
            if self.context != INVALID_HANDLE_VALUE {
                DeactivateActCtx(0, self.cookie);
                ReleaseActCtx(self.context);
            }
            if self.com >= 0 {
                CoUninitialize();
            }
        }
    }
}
/// The work area (without the taskbar) of the monitor the mouse is on, or of a window's.
fn work_area(hwnd: Option<HWND>) -> RECT {
    // SAFETY: the structs are filled by the calls; the monitor is always one that exists (DEFAULTTONEAREST)
    unsafe {
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let m = match hwnd {
            Some(h) => MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST),
        };
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut i);
        i.rcWork
    }
}
/// f with an owner for a picker that has no window of ours behind it: an empty one that stays on top, so that the picker
/// opens in front, its corner there: not in the screen's corner.
fn with_owner<T>(f: impl FnOnce(HWND) -> T) -> T {
    let r = work_area(None);
    let (x, y) = (r.left + size(&r).0 / 5, r.top + size(&r).1 / 6);
    // SAFETY: a window of a system class, destroyed on its own thread
    unsafe {
        let o = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            wide("STATIC").as_ptr(),
            wide(TITLE).as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        SetForegroundWindow(o);
        let r = f(o);
        DestroyWindow(o);
        r
    }
}

// ------------------------------------------------------------------------------------------------------ the pickers
type This = *mut *const Vtable;
/// IFileDialog's methods, in their order; those not called here are a pointer's room.
#[repr(C)]
struct Vtable {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(This) -> u32,
    show: unsafe extern "system" fn(This, HWND) -> HRESULT,
    file_types_and_events: [usize; 5],
    set_options: unsafe extern "system" fn(This, u32) -> HRESULT,
    get_options: unsafe extern "system" fn(This, *mut u32) -> HRESULT,
    folders_and_names: [usize; 6],
    set_title: unsafe extern "system" fn(This, *const u16) -> HRESULT,
    labels: [usize; 2],
    get_result: unsafe extern "system" fn(This, *mut Item) -> HRESULT,
}
type Item = *mut *const ItemVtable;
/// IShellItem's.
#[repr(C)]
struct ItemVtable {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(Item) -> u32,
    bind_and_parent: [usize; 2],
    get_display_name: unsafe extern "system" fn(Item, i32, *mut PWSTR) -> HRESULT,
}
fn folder_dialog(owner: HWND, title: &str) -> Option<Option<String>> {
    const CLSID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    const IID_IFILEOPENDIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    // FOS_NOCHANGEDIR, FOS_PICKFOLDERS, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST
    const OPTIONS: u32 = 0x8 | 0x20 | 0x40 | 0x800;
    const SIGDN_FILESYSPATH: i32 = 0x8005_8000_u32 as i32;
    const CANCELLED: HRESULT = 0x8007_04c7_u32 as i32;
    // SAFETY: the tables above are the interfaces' own; each object is released once, after its last use
    unsafe {
        let mut d: This = null_mut();
        let made = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILEOPENDIALOG,
            (&raw mut d).cast(),
        );
        if made < 0 || d.is_null() {
            return None;
        }
        let v = &**d;
        let mut options = 0;
        (v.get_options)(d, &mut options);
        let mut out = None;
        // without its options it would pick files
        if (v.set_options)(d, options | OPTIONS) >= 0 {
            (v.set_title)(d, wide(title).as_ptr());
            let shown = (v.show)(d, owner);
            let mut item: Item = null_mut();
            if shown == CANCELLED {
                out = Some(None);
            } else if shown >= 0 && (v.get_result)(d, &mut item) >= 0 && !item.is_null() {
                let mut p: PWSTR = null_mut();
                // a path as long as it is: no MAX_PATH here
                if ((**item).get_display_name)(item, SIGDN_FILESYSPATH, &mut p) >= 0 && !p.is_null() {
                    let n = (0..).take_while(|i| *p.add(*i) != 0).count();
                    out = Some(Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
                    CoTaskMemFree(p.cast());
                }
                ((**item).release)(item);
            }
        }
        (v.release)(d);
        out
    }
}
fn file_dialog<S: AsRef<str>>(owner: HWND, title: &str, filter: &[(S, S)]) -> Option<Option<String>> {
    // "name\0*.a;*.b\0name\0*.*\0\0"
    let mut kinds: Vec<u16> = filter.iter().flat_map(|(a, b)| [wide(a.as_ref()), wide(b.as_ref())].concat()).collect();
    kinds.push(0);
    let title = wide(title);
    // the longest path Windows has; a longer answer than this is refused by the dialog, not cut
    let mut path = vec![0u16; 32768];
    // SAFETY: the buffers live until the call returned, and nMaxFile is the last one's length
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = kinds.as_ptr();
        o.lpstrFile = path.as_mut_ptr();
        o.nMaxFile = path.len() as u32;
        o.lpstrTitle = title.as_ptr();
        o.Flags = OFN_EXPLORER
            | OFN_ENABLESIZING
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut o) != 0 {
            return Some(Some(from_wide(&path)));
        }
        // no error: the player went back
        (CommDlgExtendedError() == 0).then_some(None)
    }
}

// --------------------------------------------------------------------------------------------------------- the form
const OK: i32 = IDOK;
const CANCEL: i32 = IDCANCEL;
const COMBO: i32 = 10;
const FOLDER: i32 = 11;
const FILE: i32 = 12;
const HELP: i32 = 13;
const ADVANCED: i32 = 14;
const HEAD: i32 = 15;
const TEXT: i32 = 16;
/// The same text in a box that scrolls, shown instead when it is too long for the screen.
const LONG_TEXT: i32 = 17;
const OPTION: i32 = 100;

/// One window, from the top: the heading, the text, the box with Folder... and File..., the links, one button for each
/// option, the buttons.
#[derive(Default)]
struct Form {
    head: String,
    text: String,
    combo: Option<(Vec<String>, String)>,
    filter: Vec<(String, String)>,
    links: Vec<(i32, String)>,
    options: Vec<(i32, String)>,
    buttons: Vec<(i32, String)>,
    /// The box's text when the window closed.
    typed: RefCell<String>,
    fonts: Cell<Fonts>,
}
#[derive(Clone, Copy)]
struct Fonts {
    text: HFONT,
    head: HFONT,
    link: HFONT,
}
impl Default for Fonts {
    fn default() -> Fonts {
        Fonts { text: null_mut(), head: null_mut(), link: null_mut() }
    }
}
impl Fonts {
    fn new(dpi: i32) -> Fonts {
        let make = |points: i32, weight: u32, underline: u32| {
            // SAFETY: plain numbers and a text; the system gives another font when it has no Segoe UI
            unsafe {
                CreateFontW(
                    -(points * dpi + 36) / 72,
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    underline,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide("Segoe UI").as_ptr(),
                )
            }
        };
        Fonts { text: make(10, FW_NORMAL, 0), head: make(13, FW_BOLD, 0), link: make(10, FW_NORMAL, 1) }
    }
    fn delete(self) {
        for f in [self.text, self.head, self.link] {
            if !f.is_null() {
                // SAFETY: made by new, and no control uses it any more
                unsafe { DeleteObject(f) };
            }
        }
    }
}
/// A button's name: "&" is a letter of it, not the sign of a shortcut.
fn plain(name: &str) -> String {
    name.replace('&', "&&")
}
/// The size text takes in font, broken into lines of at most `wide_` pixels (a path longer than a line too).
fn measure(hwnd: HWND, font: HFONT, text: &str, wide_: i32) -> (i32, i32) {
    let w = wide(text);
    let mut r = RECT { left: 0, top: 0, right: wide_, bottom: 0 };
    // SAFETY: the window's own device context, given back after use
    unsafe {
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, font);
        DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
    }
    (r.right, r.bottom)
}
fn size(r: &RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}
impl Form {
    /// Shows the window until it is answered: the id of the button or link pressed (CANCEL for Esc and the X too).
    fn show(&self) -> Option<i32> {
        /// The form is used by the window's thread alone while the caller waits for it.
        struct ForThread<'a>(&'a Form);
        // SAFETY: on_thread returns only after that thread ended
        unsafe impl Send for ForThread<'_> {}
        let form = ForThread(self);
        let id = on_thread(move || {
            let form = form;
            // a DLGTEMPLATE: its style, no controls (WM_INITDIALOG makes them), no menu, the dialogs' own class, the
            // title; 4 bytes aligned
            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32;
            let ex = WS_EX_TOPMOST | WS_EX_APPWINDOW;
            let mut t: Vec<u16> = vec![style as u16, (style >> 16) as u16, ex as u16, (ex >> 16) as u16];
            t.extend([0; 7]);
            t.extend(wide(TITLE));
            let t: Vec<u32> = t.chunks(2).map(|c| c[0] as u32 | (*c.get(1).unwrap_or(&0) as u32) << 16).collect();
            // SAFETY: the template and the form outlive the call; the procedure reads the form through a shared
            // reference, and what changes in it is in cells
            unsafe {
                DialogBoxIndirectParamW(
                    GetModuleHandleW(null()),
                    t.as_ptr().cast(),
                    null_mut(),
                    Some(procedure),
                    std::ptr::from_ref(form.0) as LPARAM,
                )
            }
        })?;
        self.fonts.take().delete();
        i32::try_from(id).ok().filter(|id| *id > 0)
    }
    /// The controls, in the Tab key's order; layout places them. False when one could not be made.
    fn create(&self, hwnd: HWND) -> bool {
        let make = |class: &str, id: i32, text: &str, style: u32| {
            // SAFETY: a child of a system class; the texts live until the call returned
            let h = unsafe {
                CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    0,
                    0,
                    hwnd,
                    id as usize as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            !h.is_null()
        };
        let label = SS_NOPREFIX | SS_EDITCONTROL;
        let button = |id: i32, name: &str| {
            let first = if self.default_id() == id { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
            make("BUTTON", id, &plain(name), WS_TABSTOP | first as u32)
        };
        let mut ok = make("STATIC", HEAD, &self.head, label);
        if !self.text.is_empty() {
            ok &= make("STATIC", TEXT, &self.text, label);
            let scrolls = WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
            ok &= make("EDIT", LONG_TEXT, &self.text.replace('\n', "\r\n"), scrolls);
        }
        if let Some((items, default)) = &self.combo {
            let style = WS_VSCROLL | WS_TABSTOP | (CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32;
            ok &= make("COMBOBOX", COMBO, "", style);
            // SAFETY: messages to a control of this window
            unsafe {
                let c = GetDlgItem(hwnd, COMBO);
                SendMessageW(c, CB_LIMITTEXT, 32767, 0);
                for i in items {
                    SendMessageW(c, CB_ADDSTRING, 0, wide(i).as_ptr() as LPARAM);
                }
                SetWindowTextW(c, wide(default).as_ptr());
            }
            ok &= button(FOLDER, "Folder...") && button(FILE, "File...");
        }
        for (id, name) in &self.links {
            ok &= make("BUTTON", *id, name, WS_TABSTOP | BS_OWNERDRAW as u32);
        }
        self.options.iter().chain(&self.buttons).fold(ok, |ok, (id, name)| button(*id, name) && ok)
    }
    /// The button Enter presses: the first option, else the first button.
    fn default_id(&self) -> i32 {
        self.options.first().or(self.buttons.first()).map_or(OK, |b| b.0)
    }
    /// Fonts, sizes and places for this DPI. The window goes to the middle of its screen, or to `at` (its new corner
    /// when it was moved to another one).
    fn layout(&self, hwnd: HWND, dpi: i32, at: Option<(i32, i32)>) {
        let old = self.fonts.replace(Fonts::new(dpi));
        let fonts = self.fonts.get();
        let s = |n: i32| (n * dpi + 48) / 96;
        let area = work_area(Some(hwnd));
        let (screen_w, screen_h) = size(&area);
        // SAFETY: calls on this window and its controls; the RECTs are filled by them
        unsafe {
            let item = |id| GetDlgItem(hwnd, id);
            let font = |id: i32, f: HFONT| SendMessageW(item(id), WM_SETFONT, f as WPARAM, 1);
            for id in [TEXT, LONG_TEXT, COMBO, FOLDER, FILE] {
                font(id, fonts.text);
            }
            font(HEAD, fonts.head);
            self.links.iter().for_each(|l| _ = font(l.0, fonts.link));
            self.options.iter().chain(&self.buttons).for_each(|b| _ = font(b.0, fonts.text));
            old.delete();

            let (mut outer, mut inner): (RECT, RECT) = std::mem::zeroed();
            GetWindowRect(hwnd, &mut outer);
            GetClientRect(hwnd, &mut inner);
            let frame = (size(&outer).0 - size(&inner).0, size(&outer).1 - size(&inner).1);
            let (pad, gap) = (s(14), s(8));
            let most = s(600).min(screen_w - frame.0 - 2 * pad);
            let line = measure(hwnd, fonts.text, "X", most).1;
            let button = |name: &str| (measure(hwnd, fonts.text, name, most).0 + s(28)).max(s(88));
            let high = line + s(12);
            let head = measure(hwnd, fonts.head, &self.head, most);
            let mut text = if self.text.is_empty() { (0, 0) } else { measure(hwnd, fonts.text, &self.text, most) };
            text.1 += s(2); // a label like an edit box leaves out a line that does not fit whole
            let option = self.options.iter().map(|o| button(&o.1)).max().unwrap_or(0);

            // the client area's size when the text takes text_h; with place, every control is put where it goes
            let rows = |text_h: i32, place: bool| {
                let (mut w, mut y) = (0, pad);
                let mut put = |id: i32, x: i32, y: i32, cx: i32, cy: i32| {
                    w = w.max(x + cx);
                    if place {
                        SetWindowPos(item(id), null_mut(), x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                };
                put(HEAD, pad, y, head.0 + s(4), head.1);
                y += head.1 + gap;
                if !self.text.is_empty() {
                    put(TEXT, pad, y, text.0 + s(4), text_h);
                    put(LONG_TEXT, pad, y, text.0 + s(30), text_h);
                    y += text_h + gap;
                }
                if self.combo.is_some() {
                    // the height given is the open list's; the box itself is as high as its font
                    let mut r: RECT = std::mem::zeroed();
                    GetWindowRect(item(COMBO), &mut r);
                    let (a, b) = (button("Folder..."), button("File..."));
                    let box_w = s(430).min(most - a - b - 2 * gap);
                    put(COMBO, pad, y + (high - size(&r).1) / 2, box_w, s(260));
                    put(FOLDER, pad + box_w + gap, y, a, high);
                    put(FILE, pad + box_w + gap + a + gap, y, b, high);
                    y += high + gap;
                }
                let mut x = pad;
                for (id, name) in &self.links {
                    let (cx, cy) = measure(hwnd, fonts.link, name, most);
                    put(*id, x, y, cx + s(4), cy + s(4));
                    x += cx + s(4) + 2 * gap;
                }
                if !self.links.is_empty() {
                    y += line + s(4) + gap;
                }
                for (id, _) in &self.options {
                    put(*id, pad, y, option, high);
                    y += high + gap;
                }
                y += gap;
                let mut x = pad;
                for (id, name) in &self.buttons {
                    let cx = button(name);
                    put(*id, x, y, cx, high);
                    x += cx + gap;
                }
                (w + pad, y + high + pad)
            };
            // too long for the screen: the text scrolls, the buttons stay in sight
            let over = rows(text.1, false).1 + frame.1 - screen_h;
            if over > 0 {
                text.1 = (text.1 - over).max(3 * line);
            }
            ShowWindow(item(TEXT), if over > 0 { SW_HIDE } else { SW_SHOWNA });
            ShowWindow(item(LONG_TEXT), if over > 0 { SW_SHOWNA } else { SW_HIDE });
            let (w, h) = rows(text.1, true);
            let (w, h) = (w + frame.0, h + frame.1);
            if let Some((items, _)) = &self.combo {
                // the open list shows whole paths, as far as the screen goes
                let long = items.iter().map(|i| measure(hwnd, fonts.text, i, 1 << 20).0).max().unwrap_or(0);
                SendMessageW(item(COMBO), CB_SETDROPPEDWIDTH, (long + s(30)).min(screen_w - 2 * pad) as WPARAM, 0);
            }
            let (x, y) = at.unwrap_or((area.left + (screen_w - w) / 2, area.top + ((screen_h - h) / 2).max(0)));
            SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(hwnd, null(), 1);
        }
    }
    /// Folder... and File...: the answer goes into the box, and Enter then means Next.
    fn browse(&self, hwnd: HWND, folder: bool) {
        let got = if folder { folder_dialog(hwnd, &self.head) } else { file_dialog(hwnd, &self.head, &self.filter) };
        if let Some(Some(p)) = got {
            // SAFETY: this window's controls
            unsafe {
                SetWindowTextW(GetDlgItem(hwnd, COMBO), wide(&p).as_ptr());
                SendMessageW(hwnd, WM_NEXTDLGCTL, GetDlgItem(hwnd, OK) as WPARAM, 1);
            }
        }
    }
    /// Whether h is one of the links.
    fn is_link(&self, h: HWND) -> bool {
        // SAFETY: only reads the id
        let id = unsafe { GetDlgCtrlID(h) };
        self.links.iter().any(|l| l.0 == id)
    }
    /// A link: blue and underlined, with the dotted frame when the keyboard is on it.
    fn draw_link(&self, d: &DRAWITEMSTRUCT) {
        let Some((_, name)) = self.links.iter().find(|l| l.0 == d.CtlID as i32) else { return };
        let mut r = d.rcItem;
        // SAFETY: the device context the system gave for this item, left as it was
        unsafe {
            FillRect(d.hDC, &r, GetSysColorBrush(COLOR_3DFACE));
            let old = SelectObject(d.hDC, self.fonts.get().link);
            SetBkMode(d.hDC, TRANSPARENT as i32);
            SetTextColor(d.hDC, GetSysColor(COLOR_HOTLIGHT));
            let style = DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX;
            DrawTextW(d.hDC, wide(name).as_ptr(), -1, &mut r, style);
            SelectObject(d.hDC, old);
            if d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0 {
                SetTextColor(d.hDC, GetSysColor(COLOR_BTNTEXT));
                DrawFocusRect(d.hDC, &d.rcItem);
            }
        }
    }
}
/// The dialogs' procedure: 1 for what was handled here.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: lp of WM_INITDIALOG is show's form, kept with the window and alive until DialogBoxIndirectParamW returns;
    // the other pointers are the system's for the message at hand
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, DWLP_USER, lp);
            let form = &*(lp as *const Form);
            if !form.create(hwnd) {
                EndDialog(hwnd, -1);
                return 0;
            }
            // Windows would stretch the controls itself on a monitor with another DPI, on top of layout. Asked for by
            // name: Windows 10 before 1703 has no such function, nor the need
            let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
            if let Some(f) = GetProcAddress(user32, c"SetDialogDpiChangeBehavior".as_ptr().cast()) {
                let f: unsafe extern "system" fn(HWND, i32, i32) -> i32 = std::mem::transmute(f);
                f(hwnd, DDC_DISABLE_ALL, DDC_DISABLE_ALL);
            }
            // on the mouse's monitor first: the window then has that one's DPI
            let r = work_area(None);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            form.layout(hwnd, GetDpiForWindow(hwnd) as i32, None);
            SetForegroundWindow(hwnd);
            SetFocus(GetDlgItem(hwnd, if form.combo.is_some() { COMBO } else { form.default_id() }));
            // the focus was on the text for a moment, which selected all of it: back to its first line
            SendMessageW(GetDlgItem(hwnd, LONG_TEXT), EM_SETSEL, 0, 0);
            SendMessageW(GetDlgItem(hwnd, LONG_TEXT), EM_SCROLLCARET, 0, 0);
            return 0; // the focus is set
        }
        let form = GetWindowLongPtrW(hwnd, DWLP_USER) as *const Form;
        let Some(form) = form.as_ref() else { return 0 };
        match msg {
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                form.layout(hwnd, (wp & 0xffff) as i32, Some((r.left, r.top)));
                1
            }
            WM_DRAWITEM => {
                form.draw_link(&*(lp as *const DRAWITEMSTRUCT));
                1
            }
            WM_SETCURSOR if form.is_link(wp as HWND) => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as i32, 1);
                1
            }
            WM_COMMAND if wp >> 16 == BN_CLICKED as usize => {
                let mut id = (wp & 0xffff) as i32;
                let focus = GetFocus();
                // Enter on a link: the system presses the default button, as a link is no push button to it
                if id == form.default_id() && GetKeyState(VK_RETURN as i32) < 0 && form.is_link(focus) {
                    id = GetDlgCtrlID(focus);
                }
                match id {
                    FOLDER | FILE => form.browse(hwnd, id == FOLDER),
                    HEAD | TEXT | LONG_TEXT | COMBO => return 0,
                    _ => {
                        let c = GetDlgItem(hwnd, COMBO);
                        let mut b = vec![0u16; GetWindowTextLengthW(c).max(0) as usize + 1];
                        GetWindowTextW(c, b.as_mut_ptr(), b.len() as i32);
                        *form.typed.borrow_mut() = from_wide(&b);
                        EndDialog(hwnd, id as isize);
                    }
                }
                1
            }
            _ => 0,
        }
    }
}
