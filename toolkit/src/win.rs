//! The few Windows calls the tools make.
#![cfg(windows)]
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows_sys::Win32::System::Registry::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn from_wide(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}
/// GetShortPathNameW: the 8.3 form of a path that is there, None when it has no other.
pub fn short_path(p: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let mut b = vec![0u16; 1024];
    // SAFETY: the length is the buffer's
    let n = unsafe { GetShortPathNameW(wide(p).as_ptr(), b.as_mut_ptr(), b.len() as u32) } as usize;
    let short = (0 < n && n < b.len()).then(|| from_wide(&b))?;
    (short != p).then_some(short)
}
/// MessageBoxW without an owner window: the button's id.
pub fn message_box(text: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Project Vekta").as_ptr(), flags) }
}
/// Whether standard input (0), output (1) or error (2) can be used: none in a program started without a console and
/// without handles; one that was closed since counts as none too, as in Python.
pub fn has_std(n: usize) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, INVALID_HANDLE_VALUE, SetLastError};
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
    // SAFETY: GetFileType only looks at the handle, whatever it is
    unsafe {
        let h = GetStdHandle(STD[n]);
        SetLastError(0);
        !h.is_null() && h != INVALID_HANDLE_VALUE && (GetFileType(h) != FILE_TYPE_UNKNOWN || GetLastError() == 0)
    }
}
const STD: [u32; 3] = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
/// While it lives this process has no standard handles. A child started with CREATE_NEW_CONSOLE meanwhile uses its new
/// console; std's Command would hand it this program's own handles, and its window would stay empty.
#[allow(dead_code)] // the lock is held, not read
pub struct WithoutStd([windows_sys::Win32::Foundation::HANDLE; 3], std::sync::MutexGuard<'static, ()>);
impl WithoutStd {
    pub fn new() -> WithoutStd {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the handles stay open, and drop puts them back
        WithoutStd(
            STD.map(|n| unsafe {
                let h = GetStdHandle(n);
                SetStdHandle(n, std::ptr::null_mut());
                h
            }),
            one,
        )
    }
}
impl Drop for WithoutStd {
    fn drop(&mut self) {
        for (n, h) in STD.iter().zip(self.0) {
            // SAFETY: the handle `new` took out
            unsafe { SetStdHandle(*n, h) };
        }
    }
}
/// os.startfile: a file or an address in the program Windows has for it.
pub fn shell_open(what: &str) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let none = std::ptr::null();
    // SAFETY: the texts live until the call returns
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(what).as_ptr(), none, none, SW_SHOWNORMAL)
    };
    r as usize > 32
}
/// GetDriveTypeW of "X:": 2 removable, 3 fixed, 4 network, 5 CD.
pub fn drive_type(drive: &str) -> u32 {
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide(&format!("{drive}\\")).as_ptr()) }
}
/// GetLogicalDrives: one bit for each letter.
pub fn drives() -> u32 {
    unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() }
}
/// The memory a program can still take without swapping, in bytes (GlobalMemoryStatusEx).
pub fn available_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain struct of numbers that says its own size
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullAvailPhys)
    }
}
/// The CPU's physical cores (GetLogicalProcessorInformationEx, RelationProcessorCore).
pub fn physical_cores() -> Option<usize> {
    use windows_sys::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore};
    // SAFETY: the first call asks for the size, the second fills a buffer of that size (u64s: aligned for the records)
    let b = unsafe {
        let mut n = 0u32;
        GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut n);
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        if n == 0 || GetLogicalProcessorInformationEx(RelationProcessorCore, b.as_mut_ptr().cast(), &mut n) == 0 {
            return None;
        }
        b.into_iter().flat_map(u64::to_le_bytes).take(n as usize).collect::<Vec<u8>>()
    };
    // one record for each core: Relationship (4 bytes), Size (4 bytes), ...
    let (mut count, mut at) = (0, 0);
    while let Some(s) = b.get(at + 4..at + 8) {
        let size = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
        if size == 0 {
            break;
        }
        count += 1;
        at += size;
    }
    (count > 0).then_some(count)
}
/// SetErrorMode: the old mode.
pub fn error_mode(mode: u32) -> u32 {
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode(mode) }
}
/// A text value of the registry (REG_SZ or REG_EXPAND_SZ, not expanded). `view`: 0, KEY_WOW64_64KEY or KEY_WOW64_32KEY.
pub fn reg_text(hive: HKEY, key: &str, name: &str, view: u32) -> Option<String> {
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(hive, wide(key).as_ptr(), 0, KEY_READ | view, &mut k) != ERROR_SUCCESS {
            return None;
        }
        let (mut kind, mut n) = (0u32, 0u32);
        let nm = wide(name);
        let mut out = None;
        if RegQueryValueExW(k, nm.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut n) == ERROR_SUCCESS
            && (kind == REG_SZ || kind == REG_EXPAND_SZ)
        {
            let mut b = vec![0u16; n as usize / 2 + 1];
            if RegQueryValueExW(k, nm.as_ptr(), std::ptr::null(), &mut kind, b.as_mut_ptr().cast(), &mut n)
                == ERROR_SUCCESS
            {
                out = Some(from_wide(&b));
            }
        }
        RegCloseKey(k);
        out
    }
}
/// A number of the registry (REG_DWORD).
pub fn reg_dword(hive: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: v is the 4 bytes n names
    let rc = unsafe {
        RegGetValueW(
            hive,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut v).cast(),
            &mut n,
        )
    };
    (rc == ERROR_SUCCESS).then_some(v)
}
pub const HKCU: HKEY = HKEY_CURRENT_USER;
pub const HKLM: HKEY = HKEY_LOCAL_MACHINE;

/// A job that ends every process in it when its handle is closed, also when this process ends by TerminateProcess.
fn new_job() -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: the new handle has one owner; the struct is plain numbers
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut limit: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limit).cast(),
            size_of_val(&limit) as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}
/// A job around a child that std's Command started a moment ago. What the child starts from now on is in it too; a
/// program needs longer than this call to start its first one.
pub struct Job(OwnedHandle);
impl Job {
    pub fn around(child: &std::process::Child) -> io::Result<Job> {
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        let job = new_job()?;
        // SAFETY: two open handles
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Job(job))
    }
    pub fn kill(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: an open handle
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}
/// A program started by `spawn_only`, in a job that ends it and what it starts when this is dropped or when this
/// process ends, even by TerminateProcess.
pub struct OnlyChild {
    process: OwnedHandle,
    job: OwnedHandle,
}
/// Starts argv without a window, with no input and its output in log, inheriting `also` and nothing else: the handles
/// it may have are named in the start-up list (PROC_THREAD_ATTRIBUTE_HANDLE_LIST), so an inheritable handle this
/// process holds, or got from its own parent, stays out. std's Command hands over every inheritable handle.
pub fn spawn_only(
    argv: &[String],
    cwd: &str,
    env: &crate::proc::Env,
    log: &File,
    also: &impl AsRawHandle,
) -> io::Result<OnlyChild> {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::*;
    let check = |ok: i32| if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    let nul = File::open("NUL")?;
    let list = [nul.as_raw_handle(), log.as_raw_handle(), also.as_raw_handle()];
    let mut line = wide(&crate::proc::list2cmdline(argv));
    let mut block: Vec<u16> = env.0.iter().flat_map(|(k, v)| wide(&format!("{k}={v}"))).collect();
    block.extend([0, 0]);
    let cwd = wide(cwd);
    // SAFETY: every pointer below is to a value that lives until CreateProcessW returned; the attribute list is as long
    // as InitializeProcThreadAttributeList asked for and is deleted once
    unsafe {
        let job = new_job()?;
        let mut n = 0;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut n);
        let mut attributes = vec![0usize; n.div_ceil(size_of::<usize>())];
        let attributes: LPPROC_THREAD_ATTRIBUTE_LIST = attributes.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(attributes, 1, 0, &mut n))?;
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = list[0];
        si.StartupInfo.hStdOutput = list[1];
        si.StartupInfo.hStdError = list[1];
        si.lpAttributeList = attributes;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let started = check(UpdateProcThreadAttribute(
            attributes,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            list.as_ptr().cast(),
            size_of_val(&list),
            std::ptr::null_mut(),
            std::ptr::null(),
        ))
        // the list only takes handles that may be inherited; the caller closes them right after this
        .and_then(|_| {
            list.iter().try_for_each(|h| check(SetHandleInformation(*h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)))
        })
        .and_then(|_| {
            check(CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                // suspended until it is in the job, so that nothing it starts can be outside
                CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                block.as_ptr().cast(),
                cwd.as_ptr(),
                &si.StartupInfo,
                &mut pi,
            ))
        });
        DeleteProcThreadAttributeList(attributes);
        started?;
        let (process, thread) = (OwnedHandle::from_raw_handle(pi.hProcess), OwnedHandle::from_raw_handle(pi.hThread));
        let child = OnlyChild { process, job };
        if AssignProcessToJobObject(child.job.as_raw_handle(), pi.hProcess) == 0
            || ResumeThread(thread.as_raw_handle()) == u32::MAX
        {
            let e = io::Error::last_os_error();
            TerminateProcess(pi.hProcess, 1);
            return Err(e);
        }
        Ok(child)
    }
}
impl OnlyChild {
    /// The exit code, None while it runs.
    pub fn poll(&mut self) -> io::Result<Option<i32>> {
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        let h = self.process.as_raw_handle();
        // SAFETY: an open process handle
        unsafe {
            let mut rc = 0u32;
            if WaitForSingleObject(h, 0) != 0 {
                return Ok(None);
            }
            if GetExitCodeProcess(h, &mut rc) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(rc as i32))
        }
    }
    /// Ends it and everything in its job; its exit code.
    pub fn kill(&mut self) -> Option<i32> {
        use windows_sys::Win32::System::{JobObjects::TerminateJobObject, Threading::WaitForSingleObject};
        // SAFETY: open handles
        unsafe {
            TerminateJobObject(self.job.as_raw_handle(), 1);
            WaitForSingleObject(self.process.as_raw_handle(), 10_000);
        }
        self.poll().ok().flatten()
    }
}

/// Text in the console programs' code page ("oem"), as wevtutil writes it.
pub fn from_oem(b: &[u8]) -> String {
    // declared here: windows-sys has it under a feature of its own
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MultiByteToWideChar(cp: u32, flags: u32, src: *const u8, n: i32, dst: *mut u16, cap: i32) -> i32;
    }
    const CP_OEMCP: u32 = 1;
    let Ok(n) = i32::try_from(b.len()) else { return String::from_utf8_lossy(b).into_owned() };
    if n == 0 {
        return String::new();
    }
    unsafe {
        let need = MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), n, std::ptr::null_mut(), 0);
        let mut w = vec![0u16; need.max(0) as usize];
        let got = MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), n, w.as_mut_ptr(), need);
        if got <= 0 {
            return String::from_utf8_lossy(b).into_owned();
        }
        String::from_utf16_lossy(&w[..got as usize])
    }
}
/// This PC's name as socket.gethostname gives it.
pub fn host_name() -> String {
    use windows_sys::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
    let mut b = [0u16; 512];
    let mut n = b.len() as u32;
    if unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, b.as_mut_ptr(), &mut n) } == 0 {
        return String::new();
    }
    from_wide(&b)
}
/// (major, minor, build, service pack, a client Windows and not a server) of the running system, whatever this
/// program's manifest says.
pub fn os_version() -> (u32, u32, u32, u16, bool) {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOEXW;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(v: *mut OSVERSIONINFOEXW) -> i32;
    }
    unsafe {
        let mut v: OSVERSIONINFOEXW = std::mem::zeroed();
        v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOEXW>() as u32;
        RtlGetVersion(&mut v);
        (v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber, v.wServicePackMajor, v.wProductType == 1)
    }
}
/// The serial number of the volume a file or folder is on (os.stat(p).st_dev).
pub fn volume_serial(p: &str) -> Option<u32> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    // access 0 and FILE_FLAG_BACKUP_SEMANTICS: a folder opens too, and nothing is read
    let f = std::fs::File::options().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(p).ok()?;
    unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        (GetFileInformationByHandle(f.as_raw_handle(), &mut i) != 0).then_some(i.dwVolumeSerialNumber)
    }
}
