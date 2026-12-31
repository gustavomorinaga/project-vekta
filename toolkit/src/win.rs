//! The few Windows calls the tools make.
#![cfg(windows)]
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn from_wide(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}
/// MessageBoxW without an owner window: the button's id.
pub fn message_box(text: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Project Vekta").as_ptr(), flags) }
}
/// GetDriveTypeW of "X:": 2 removable, 3 fixed, 4 network, 5 CD.
pub fn drive_type(drive: &str) -> u32 {
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide(&format!("{drive}\\")).as_ptr()) }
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
/// GetLogicalDrives: one bit for each letter.
pub fn drives() -> u32 {
    unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() }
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
