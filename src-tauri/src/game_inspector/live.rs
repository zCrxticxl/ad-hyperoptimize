use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{
    ERROR_NO_MORE_FILES, FILETIME, HWND, INVALID_HANDLE_VALUE, LPARAM,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn last_error() -> String {
    io::Error::last_os_error().to_string()
}

unsafe extern "system" fn find_window(hwnd: HWND, data: LPARAM) -> i32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    // EnumWindows calls back synchronously, with our (requested PID, found) pair.
    let search = unsafe { &mut *(data as *mut (u32, bool)) };
    if pid == search.0 && unsafe { IsWindowVisible(hwnd) } != 0 {
        search.1 = true;
        return 0;
    }
    1
}

fn foreground() -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    }
    pid
}

static POWER_MODE: AtomicI32 = AtomicI32::new(-1);
unsafe extern "system" fn power_changed(mode: i32, _: *const core::ffi::c_void) {
    POWER_MODE.store(mode, Ordering::Release);
}

fn effective_mode() -> Option<bool> {
    // The OS supplies one initial notification, then only notifies on changes.
    // Keep the module and callback alive until process exit. Older Windows
    // builds without the V2 API must still be able to start the application.
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    let available = AVAILABLE.get_or_init(|| unsafe {
        let name: Vec<_> = "powrprof.dll\0".encode_utf16().collect();
        let dll = LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return false;
        }
        let Some(address) = GetProcAddress(
            dll,
            c"PowerRegisterForEffectivePowerModeNotifications"
                .as_ptr()
                .cast(),
        ) else {
            return false;
        };
        type Callback = unsafe extern "system" fn(i32, *const core::ffi::c_void);
        type Register = unsafe extern "system" fn(
            u32,
            Callback,
            *const core::ffi::c_void,
            *mut *mut core::ffi::c_void,
        ) -> i32;
        let register: Register = std::mem::transmute(address);
        let mut handle = std::ptr::null_mut();
        register(2, power_changed, std::ptr::null(), &mut handle) == 0
    });
    if !available {
        return None;
    }
    match POWER_MODE.load(Ordering::Acquire) {
        -1 => None,
        mode => Some(mode == 5), // EffectivePowerModeGameMode in powersetting.h
    }
}

fn overlays(pid: u32) -> Result<BTreeMap<String, &'static str>, String> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = MODULEENTRY32W {
        dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Module32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(last_error());
    }
    let mut found = BTreeMap::new();
    loop {
        let end = entry
            .szModule
            .iter()
            .position(|&n| n == 0)
            .unwrap_or(entry.szModule.len());
        let name = String::from_utf16_lossy(&entry.szModule[..end]).to_ascii_lowercase();
        if let Some(vendor) = super::overlay(&name) {
            found.insert(name, vendor);
        }
        if unsafe { Module32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
                return Err(err.to_string());
            }
            return Ok(found);
        }
    }
}

fn listed(process: &OwnedHandle) -> Result<bool, String> {
    use winreg::enums::HKEY_CURRENT_USER;
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut size)
    } == 0
    {
        return Err(last_error());
    }
    let exe = String::from_utf16_lossy(&path[..size as usize]).to_lowercase();
    let children = match winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"System\GameConfigStore\Children")
    {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    };
    for sub in children.enum_keys() {
        let child = children
            .open_subkey(sub.map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        match child.get_value::<String, _>("MatchedExeFullPath") {
            Ok(s) if s.to_lowercase() == exe => return Ok(true),
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(false)
}

pub(super) fn sample(pid: u32, started: u64) -> Result<Value, String> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(last_error());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut times = [FILETIME::default(); 4];
    if unsafe {
        GetProcessTimes(
            raw,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        )
    } == 0
    {
        return Err(last_error());
    }
    let creation = (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
    let mut target = (pid, false);
    unsafe {
        EnumWindows(Some(find_window), std::ptr::addr_of_mut!(target) as LPARAM);
    }
    if started != creation || !target.1 {
        return Err("The selected process or window changed. Refresh the window list.".into());
    }
    let modules = overlays(pid);
    let membership = listed(&process);
    let front = foreground() == pid;
    let mode = if front { effective_mode() } else { None };
    let front = front && foreground() == pid;
    let mut exit_code = 0;
    if unsafe { GetExitCodeProcess(raw, &mut exit_code) } == 0 || exit_code != 259 {
        return Err("The selected process exited during the scan.".into());
    }
    Ok(
        json!({"overlays": modules.as_ref().ok().cloned().unwrap_or_default(), "moduleError": modules.err(),
        "listed": membership.as_ref().ok(), "listError":membership.as_ref().err(),
        "foreground":front, "gameMode": if front {mode} else {None} }),
    )
}
