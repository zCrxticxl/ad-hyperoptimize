//! Process manager: live list, kill, priority and CPU-affinity control.
//! Critical system processes are protected from kill at the backend level.

use crate::ps;
use serde_json::{json, Value};
use std::time::Duration;
use sysinfo::{Pid, System};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE,
};

const PROTECTED: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "memory compression",
    "msmpeng.exe",
    "tiworker.exe",
    "searchindexer.exe",
    "searchapplication.exe",
    "secure system",
    "lsaiso.exe",
    "ngciso.exe",
    "sihost.exe",
    "audiodg.exe",
    "wudfhost.exe",
    // Defender and Windows Security.
    "mpdefendercoreservice.exe",
    "nissrv.exe",
    "securityhealthservice.exe",
    "defendersessionhelper.exe",
    "defenderaiplatformhost.exe",
    // Display drivers.
    "nvdisplay.container.exe",
    "atiesrxx.exe",
    "atieclxx.exe",
];

/// Anti-cheat processes: games refuse to start or ban without them.
const ANTI_CHEAT: &[&str] = &[
    "vgc.exe",
    "vgtray.exe",
    "vgk.exe",
    "beservice.exe",
    "beservice_x64.exe",
    "bedaisy.exe",
    "faceit.exe",
    "faceitclient.exe",
    "faceitservice.exe",
];

pub(crate) fn is_protected(name: &str) -> bool {
    let name = name.to_lowercase();
    PROTECTED.contains(&name.as_str())
        || ANTI_CHEAT.contains(&name.as_str())
        || name.starts_with("easyanticheat")
}

/// Folder that identifies the program an executable belongs to, so all its
/// processes form one group. Games inside a Steam library are their own group.
pub(crate) fn program_root(path: &str) -> String {
    let path = path.trim_matches('"').replace('/', "\\").to_lowercase();
    let parts: Vec<&str> = path.split('\\').collect();
    let after = |marker: &str| parts.iter().position(|p| *p == marker).map(|i| i + 1);
    let take =
        |start: usize, count: usize| parts[..(start + count).min(parts.len() - 1)].join("\\");
    if let Some(i) = after("windowsapps") {
        // The folder name carries the version: keep the package name only.
        let package = parts.get(i).unwrap_or(&"").split('_').next().unwrap_or("");
        return format!("windowsapps\\{package}");
    }
    if let Some(i) = after("steamapps") {
        return take(i, 2);
    }
    let base = after("local")
        .or_else(|| after("roaming"))
        .or_else(|| after("program files"))
        .or_else(|| after("program files (x86)"))
        .or_else(|| after("programdata"));
    match base {
        Some(i) => {
            // Folders that hold several unrelated programs.
            let shared = matches!(
                parts.get(i).copied(),
                Some("programs" | "microsoft" | "google" | "common files" | "nvidia corporation")
            );
            take(i, if shared { 2 } else { 1 })
        }
        None => parts[..parts.len().saturating_sub(1)].join("\\"),
    }
}

/// Consoles and web views work for the program that started them.
fn is_helper(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "conhost.exe"
            | "openconsole.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "msedgewebview2.exe"
    )
}

/// "windows" | "service" | "driver" | "program".
fn category(name: &str, path: &str, windows: &str) -> &'static str {
    let path = path.to_lowercase();
    if name.eq_ignore_ascii_case("svchost.exe") {
        "service"
    } else if path.contains("\\driverstore\\")
        || path.contains("\\nvidia corporation\\")
        || path.contains("\\amd\\")
        || path.contains("\\realtek\\")
    {
        "driver"
    } else if path.is_empty()
        || path.contains("\\windows defender")
        || path.starts_with(&format!("{}\\", windows.to_lowercase()))
    {
        "windows"
    } else {
        "program"
    }
}

/// Programs the gaming level offers to close: no voice chat, recording,
/// overlay or launcher, and nothing a running game needs.
const CLOSE_SUGGESTED: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "chatgpt.exe",
    "spotify.exe",
    "onedrive.exe",
    "googledrivefs.exe",
    "dropbox.exe",
    "slack.exe",
    "ollama.exe",
    "ollama app.exe",
    "stats.cc.exe",
    "creative cloud.exe",
];

/// Priority and affinity are refused for the same processes as kill: Idle
/// or a single core on csrss/dwm/lsass stalls the whole system.
fn refuse_protected_pid(pid: u32) -> Result<(), String> {
    let mut sys = System::new();
    sys.refresh_processes();
    let p = sys
        .process(Pid::from_u32(pid))
        .ok_or("Process not found (already terminated?)")?;
    if is_protected(p.name()) {
        return Err(format!(
            "'{}' is a protected system process; priority and cores stay unchanged.",
            p.name()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn collect_service_pids(
    mut page: impl FnMut(&mut u32, &mut std::collections::HashSet<u32>) -> Result<bool, String>,
) -> Result<std::collections::HashSet<u32>, String> {
    let mut pids = std::collections::HashSet::new();
    let mut resume = 0;
    loop {
        let previous = resume;
        if !page(&mut resume, &mut pids)? {
            break;
        }
        if resume == 0 || resume == previous {
            return Err("Incomplete Windows service list.".into());
        }
    }
    pids.remove(&0);
    if pids.is_empty() {
        return Err("No active Windows services found.".into());
    }
    Ok(pids)
}

#[cfg(windows)]
fn service_pids() -> Result<std::collections::HashSet<u32>, String> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_MORE_DATA};
    use windows_sys::Win32::System::Services::*;
    struct Manager(SC_HANDLE);
    impl Drop for Manager {
        fn drop(&mut self) {
            // SAFETY: this wrapper owns the successful OpenSCManagerW result.
            unsafe {
                CloseServiceHandle(self.0);
            }
        }
    }
    // SAFETY: null selects the local machine and default database.
    let handle = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let scm = Manager(handle);
    // SCM accepts at most 256 KiB per page. Keep records aligned.
    let mut rows = vec![
        ENUM_SERVICE_STATUS_PROCESSW::default();
        256 * 1024 / size_of::<ENUM_SERVICE_STATUS_PROCESSW>()
    ];
    collect_service_pids(|resume, pids| {
        let (mut needed, mut count) = (0, 0);
        // SAFETY: valid manager, writable buffer, counters and resume handle.
        let ok = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                rows.as_mut_ptr().cast(),
                std::mem::size_of_val(rows.as_slice()) as u32,
                &mut needed,
                &mut count,
                resume,
                null(),
            )
        };
        if ok == 0 {
            // SAFETY: read the error before any other Windows call.
            let error = unsafe { GetLastError() };
            if error != ERROR_MORE_DATA {
                return Err(std::io::Error::from_raw_os_error(error as i32).to_string());
            }
        }
        pids.extend(
            rows[..count as usize]
                .iter()
                .map(|r| r.ServiceStatusProcess.dwProcessId),
        );
        Ok(ok == 0)
    })
}

#[cfg(not(windows))]
fn service_pids() -> Result<std::collections::HashSet<u32>, String> {
    Err("Windows only".into())
}

fn service_kind<'a>(pid: u32, kind: &'a str, services: &std::collections::HashSet<u32>) -> &'a str {
    if services.contains(&pid) {
        "service"
    } else {
        kind
    }
}

pub fn list() -> Value {
    let mut sys = System::new_all();
    sys.refresh_processes();
    std::thread::sleep(Duration::from_millis(300));
    // Pin each PID across the final refresh so a later lookup cannot
    // attach a replacement process's identity to an older row.
    #[cfg(windows)]
    let handles: std::collections::HashMap<_, _> = sys
        .processes()
        .keys()
        .filter_map(|pid| Target::query(pid.as_u32(), 0).ok().map(|t| (*pid, t)))
        .collect();
    sys.refresh_processes();

    let ncpu = sys.cpus().len().max(1);
    let windows = ps::windows_dir();
    let own = own_tree(&sys);
    let services = service_pids();

    let owners: std::collections::HashMap<Pid, (&'static str, String)> = sys
        .processes()
        .values()
        .map(|p| (p.pid(), owner(&sys, p, &windows)))
        .collect();
    let suggested: std::collections::HashSet<&str> = sys
        .processes()
        .values()
        .filter(|p| CLOSE_SUGGESTED.contains(&p.name().to_lowercase().as_str()))
        .map(|p| owners[&p.pid()].1.as_str())
        .collect();

    let mut procs: Vec<Value> = sys
        .processes()
        .values()
        .map(|p| {
            let (kind, group) = &owners[&p.pid()];
            let kind = services
                .as_ref()
                .map_or(*kind, |ids| service_kind(p.pid().as_u32(), kind, ids));
            #[cfg(windows)]
            let started = handles.get(&p.pid()).and_then(|t| t.creation().ok());
            #[cfg(not(windows))]
            let started: Option<String> = None;
            let close = if started.is_none()
                || services.is_err()
                || kind != "program"
                || is_protected(p.name())
                || own.contains(&p.pid())
            {
                "never"
            } else if suggested.contains(group.as_str()) {
                "suggest"
            } else {
                "choice"
            };
            json!({
                "ppid": p.parent().map(|x| x.as_u32()),
                "started": started,
                "category": kind,
                "group": group,
                "close": close,
                "own": own.contains(&p.pid()),
                "pid": p.pid().as_u32(),
                "name": p.name(),
                // normalize: sysinfo reports % of one core
                "cpu": ((p.cpu_usage() / ncpu as f32) * 10.0).round() / 10.0,
                "memMb": p.memory() / 1_048_576,
                "path": p.exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
                "protected": kind == "service" || is_protected(p.name()),
            })
        })
        .collect();
    procs.sort_by(|a, b| {
        b["cpu"]
            .as_f64()
            .partial_cmp(&a["cpu"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    json!({ "coreCount": ncpu, "processes": procs, "serviceError": services.err() })
}

/// (category, group) of a process; helpers follow the program that uses them.
fn owner(sys: &System, p: &sysinfo::Process, windows: &str) -> (&'static str, String) {
    let path_of = |p: &sysinfo::Process| {
        p.exe()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut current = p;
    for _ in 0..16 {
        if !is_helper(current.name()) {
            break;
        }
        match parent_of(sys, current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    let path = path_of(current);
    let kind = category(current.name(), &path, windows);
    if kind == "program" || kind == "driver" {
        return (kind, program_root(&path));
    }
    // A console started by Windows itself stays what it is.
    let path = path_of(p);
    match category(p.name(), &path, windows) {
        // A web view of the Start menu or the search box.
        "program" if p.name().eq_ignore_ascii_case("msedgewebview2.exe") => {
            ("windows", p.name().to_lowercase())
        }
        "program" => ("program", program_root(&path)),
        kind => (kind, p.name().to_lowercase()),
    }
}

/// Real parent: Windows reuses process ids, so a "parent" that started
/// later is a different process.
fn parent_of<'a>(sys: &'a System, p: &sysinfo::Process) -> Option<&'a sysinfo::Process> {
    sys.process(p.parent()?)
        .filter(|parent| parent.start_time() <= p.start_time())
}

/// This app and everything it started (its own web view and scripts).
fn own_tree(sys: &System) -> std::collections::HashSet<Pid> {
    let own = Pid::from_u32(std::process::id());
    sys.processes()
        .values()
        .filter(|p| {
            let mut current = Some(*p);
            for _ in 0..16 {
                match current {
                    Some(c) if c.pid() == own => return true,
                    Some(c) => current = parent_of(sys, c),
                    None => return false,
                }
            }
            false
        })
        .map(|p| p.pid())
        .collect()
}

const GONE: &str = "The program was already closed.";
const NOT_ENDED: &str =
    "The process could not be ended. Restart the app as administrator and try again.";

/// Open process whose start time was compared with the one the page showed.
/// While the handle is open Windows cannot give the id to another process.
#[cfg(windows)]
struct Target(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Drop for Target {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess and is closed once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}
#[cfg(windows)]
impl Target {
    fn query(pid: u32, access: u32) -> Result<Self, String> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_INVALID_PARAMETER};
        use windows_sys::Win32::System::Threading::OpenProcess;
        // SAFETY: the returned handle is checked and owned by Target.
        let handle = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            // SAFETY: reads this thread's last error.
            let gone = unsafe { GetLastError() } == ERROR_INVALID_PARAMETER;
            return Err(if gone { GONE } else { NOT_ENDED }.into());
        }
        Ok(Self(handle))
    }

    fn creation(&self) -> Result<String, String> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetProcessTimes;
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: valid handle and four writable FILETIME values.
        if unsafe { GetProcessTimes(self.0, &mut created, &mut exited, &mut kernel, &mut user) }
            == 0
        {
            return Err(NOT_ENDED.into());
        }
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        if ticks == 0 {
            return Err(GONE.into());
        }
        Ok(ticks.to_string())
    }

    fn open(pid: u32, started: &str, access: u32) -> Result<Self, String> {
        let target = Self::query(pid, access)?;
        if target.creation()? != started {
            return Err(GONE.into());
        }
        Ok(target)
    }

    fn for_settings(pid: u32, started: &str) -> Result<Self, String> {
        let target = Self::open(pid, started, PROCESS_SET_INFORMATION)?;
        refuse_protected_pid(pid)?;
        Ok(target)
    }

    fn exited(&self, wait_ms: u32) -> bool {
        // SAFETY: valid handle with SYNCHRONIZE access.
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.0, wait_ms) == 0 }
    }
    fn terminate(&self) -> Result<(), String> {
        // SAFETY: valid handle with PROCESS_TERMINATE access.
        let ok = unsafe { windows_sys::Win32::System::Threading::TerminateProcess(self.0, 1) } != 0;
        if (ok && self.exited(3000)) || self.exited(0) {
            Ok(())
        } else {
            Err(NOT_ENDED.into())
        }
    }
}

/// Refuse everything Windows, a game or this app needs.
fn check_end(
    sys: &System,
    pid: u32,
    services: &std::collections::HashSet<u32>,
) -> Result<String, String> {
    let p = sys.process(Pid::from_u32(pid)).ok_or(GONE)?;
    // Same rule as the list: Windows, services and drivers are never ended.
    if is_protected(p.name())
        || service_kind(pid, owner(sys, p, &ps::windows_dir()).0, services) != "program"
    {
        return Err(format!(
            "'{}' is protected: Windows, your security or a game needs it.",
            p.name()
        ));
    }
    if own_tree(sys).contains(&p.pid()) {
        return Err("This process belongs to AD HyperOptimize.".into());
    }
    Ok(p.name().to_string())
}

#[derive(serde::Deserialize)]
pub struct CloseTarget {
    pid: u32,
    started: String,
}

/// Ask the visible windows of these processes to close, like the X button,
/// so programs can ask about unsaved work.
#[cfg(windows)]
fn ask_to_close(pids: &std::collections::HashSet<u32>) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        // SAFETY: data is the set passed below, alive during EnumWindows.
        let pids = unsafe { &*(data as *const std::collections::HashSet<u32>) };
        let mut pid = 0;
        // SAFETY: the window handle comes from EnumWindows.
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            if pids.contains(&pid) && IsWindowVisible(window) != 0 {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(visit), pids as *const _ as LPARAM) };
}

/// Close programs. Without `force` they are only asked to close; whatever is
/// still open afterwards is reported as "running" and needs a second, forced
/// call. Status: closed | running | refused | failed.
pub fn close(targets: Vec<CloseTarget>, force: bool) -> Result<Value, String> {
    #[cfg(windows)]
    {
        let mut results = Vec::new();
        let mut verified = Vec::new();
        let access = PROCESS_SYNCHRONIZE | if force { PROCESS_TERMINATE } else { 0 };
        for t in targets {
            match Target::open(t.pid, &t.started, access) {
                Ok(target) => verified.push((t.pid, target)),
                Err(e) => {
                    let status = if e == GONE { "closed" } else { "failed" };
                    results.push(json!({ "pid": t.pid, "status": status, "error": e }));
                }
            }
        }
        // Take the protection snapshot only after pinning every verified PID.
        let mut sys = System::new();
        sys.refresh_processes();
        let services = service_pids()?;
        let mut open = Vec::new();
        for (pid, target) in verified {
            match check_end(&sys, pid, &services) {
                Ok(name) => open.push((pid, name, target)),
                Err(e) => {
                    let status = if e == GONE { "closed" } else { "refused" };
                    results.push(json!({ "pid": pid, "status": status, "error": e }));
                }
            }
        }
        if !force && !open.is_empty() {
            ask_to_close(&open.iter().map(|(pid, ..)| *pid).collect());
            let end = std::time::Instant::now() + Duration::from_secs(6);
            while std::time::Instant::now() < end && !open.iter().all(|(_, _, t)| t.exited(0)) {
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        for (pid, name, target) in open {
            let result = if target.exited(0) {
                Ok("closed")
            } else if force {
                service_pids().and_then(|ids| {
                    if ids.contains(&pid) {
                        return Err("Protected service process.".into());
                    }
                    target.terminate().map(|()| "closed")
                })
            } else {
                Ok("running")
            };
            results.push(match result {
                Ok(status) => json!({ "pid": pid, "name": name, "status": status }),
                Err(e) => json!({ "pid": pid, "name": name, "status": "failed", "error": e }),
            });
        }
        Ok(json!({ "results": results }))
    }
    #[cfg(not(windows))]
    {
        let _ = (targets, force);
        Err("Windows only".into())
    }
}
pub fn set_priority(pid: u32, started: &str, priority: String) -> Result<Value, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::*;
        let class = match priority.as_str() {
            "Idle" => IDLE_PRIORITY_CLASS,
            "BelowNormal" => BELOW_NORMAL_PRIORITY_CLASS,
            "Normal" => NORMAL_PRIORITY_CLASS,
            "AboveNormal" => ABOVE_NORMAL_PRIORITY_CLASS,
            "High" => HIGH_PRIORITY_CLASS,
            "RealTime" => REALTIME_PRIORITY_CLASS,
            _ => return Err(format!("Invalid priority '{priority}'")),
        };
        let target = Target::for_settings(pid, started)?;
        // SAFETY: this is the verified handle with PROCESS_SET_INFORMATION.
        if unsafe { SetPriorityClass(target.0, class) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(json!({ "pid": pid, "priority": priority }))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, started, priority);
        Err("Windows only".into())
    }
}

/// Mask of allowed cores (bit 0 = core 0).
pub fn set_affinity(pid: u32, started: &str, mask: u64) -> Result<Value, String> {
    if mask == 0 {
        return Err("Select at least one core.".into());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::SetProcessAffinityMask;
        let mask = usize::try_from(mask).map_err(|e| e.to_string())?;
        let target = Target::for_settings(pid, started)?;
        // SAFETY: this is the verified handle with PROCESS_SET_INFORMATION.
        if unsafe { SetProcessAffinityMask(target.0, mask) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(json!({ "pid": pid, "mask": mask }))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, started);
        Err("Windows only".into())
    }
}

// ---------- permanent priority via IFEO PerfOptions ----------
// Documented Windows mechanism: HKLM\...\Image File Execution Options\<exe>\
// PerfOptions\CpuPriorityClass. Applies to every future start of the exe.
// RealTime is intentionally not supported here (not honored + dangerous).

#[cfg(windows)]
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
#[cfg(windows)]
use winreg::RegKey;

const IFEO: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options";

#[cfg(windows)]
fn prio_to_dword(p: &str) -> Option<u32> {
    Some(match p {
        "Idle" => 1,
        "BelowNormal" => 5,
        "Normal" => 2,
        "AboveNormal" => 6,
        "High" => 3,
        _ => return None,
    })
}

#[cfg(windows)]
fn dword_to_prio(d: u32) -> &'static str {
    match d {
        1 => "Idle",
        5 => "BelowNormal",
        2 => "Normal",
        6 => "AboveNormal",
        3 => "High",
        _ => "?",
    }
}

/// Exe names are embedded in PS single-quoted strings and used as registry
/// subkey names; require a plain, shell-safe file name.
fn is_valid_exe_name(exe: &str) -> bool {
    !exe.is_empty()
        && exe.len() <= 255
        && exe.to_lowercase().ends_with(".exe")
        && !exe.contains(['\\', '/'])
        && ps::is_safe_ident(exe)
}

/// All exes with a permanent CpuPriorityClass override.
pub fn perm_list() -> Value {
    #[cfg(windows)]
    {
        let mut out = serde_json::Map::new();
        if let Ok(ifeo) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(IFEO, KEY_READ)
        {
            for exe in ifeo.enum_keys().filter_map(|k| k.ok()) {
                if let Ok(po) = ifeo.open_subkey_with_flags(format!("{exe}\\PerfOptions"), KEY_READ)
                {
                    if let Ok(d) = po.get_value::<u32, _>("CpuPriorityClass") {
                        out.insert(exe.to_lowercase(), json!(dword_to_prio(d)));
                    }
                }
            }
        }
        Value::Object(out)
    }
    #[cfg(not(windows))]
    json!({})
}

// The registry journal variant requires a new value. Like leftovers, use
// a reversible command for deletion. Only DWORDs are priority overrides.
// Leave both keys in place: deleting even an apparently empty key could
// race a foreign writer. RegistryKey treats the path literally.
fn priority_item(
    path: &str,
    prev: Option<crate::safety::RegVal>,
    new: Option<u32>,
) -> Result<Option<crate::safety::ChangeItem>, String> {
    use crate::perftweaks::ps_line;
    use crate::safety::{ChangeItem, RegVal};
    if let Some(value) = new {
        return Ok(Some(ChangeItem::Registry {
            root: "HKLM".into(),
            path: path.into(),
            name: "CpuPriorityClass".into(),
            prev,
            new: RegVal::Dword(value),
        }));
    }
    let Some(value) = prev else { return Ok(None) };
    let RegVal::Dword(d) = value else {
        return Err("The existing priority is not a DWORD and was left unchanged.".into());
    };
    // RegistryKey exposes REG_DWORD as a signed Int32, including high-bit values.
    let signed = d as i32;
    let init = format!("$ErrorActionPreference = 'Stop'; $root = [Microsoft.Win32.Registry]::LocalMachine; $path = '{path}'; $name = 'CpuPriorityClass';");
    Ok(Some(ChangeItem::Command {
        applied: ps_line(&format!("{init} $key = $root.OpenSubKey($path, $true); \
            if ($key.GetValueKind($name) -ne 'DWord' -or $key.GetValue($name) -ne {signed}) {{ throw 'The priority has changed.' }}; \
            $key.DeleteValue($name)")),
        revert: ps_line(&format!("{init} $key = $root.CreateSubKey($path); \
            if ($key.GetValueNames() -contains $name) {{ \
                if ($key.GetValueKind($name) -ne 'DWord' -or $key.GetValue($name) -ne {signed}) {{ throw 'The priority has changed.' }} \
            }} else {{ $key.SetValue($name, [int]{signed}, [Microsoft.Win32.RegistryValueKind]::DWord) }}")),
    }))
}

/// Decode only the exact command pair emitted by priority_item, including
/// the signed PowerShell representation of the previous DWORD.
pub(crate) fn priority_removal<'a>(applied: &'a str, revert: &str) -> Option<(&'a str, u32)> {
    let path = applied.split_once("$path = '")?.1.split_once('\'')?.0;
    let exe = path
        .strip_prefix(IFEO)?
        .strip_prefix('\\')?
        .strip_suffix(r"\PerfOptions")?;
    if !is_valid_exe_name(exe) {
        return None;
    }
    let d = applied
        .split_once("$key.GetValue($name) -ne ")?
        .1
        .split_once(')')?
        .0
        .parse::<i32>()
        .ok()? as u32;
    let crate::safety::ChangeItem::Command {
        applied: a,
        revert: r,
    } = priority_item(path, Some(crate::safety::RegVal::Dword(d)), None).ok()??
    else {
        return None;
    };
    (a == applied && r == revert).then_some((path, d))
}

#[cfg(windows)]
fn journal_priority(exe: &str, new: Option<u32>, tweak_name: String) -> Result<bool, String> {
    let path = format!("{IFEO}\\{exe}\\PerfOptions");
    let prev = crate::tweaks::reg_read("HKLM", &path, "CpuPriorityClass")?;
    let Some(item) = priority_item(&path, prev.clone(), new)? else {
        return Ok(false);
    };
    let entry_id = crate::safety::append_entry(crate::safety::JournalEntry {
        id: format!(
            "permPriority-{}",
            chrono::Local::now().format("%Y%m%d%H%M%S%6f")
        ),
        tweak_id: format!("permPriority:{}", exe.to_lowercase()),
        tweak_name,
        origin: None,
        session: None,
        time: chrono::Local::now().to_rfc3339(),
        items: vec![item.clone()],
        reverted: false,
        backup_files: vec![],
        completed: false,
        attempted: 1,
        reverted_items: 0,
        untrusted: false,
    })?;
    if let Err(e) = crate::tweaks::apply_item(&item) {
        // A timeout may happen after the write. Keep an undo entry
        // unless the original state is confirmed unchanged.
        if crate::tweaks::reg_read("HKLM", &path, "CpuPriorityClass").is_ok_and(|v| v == prev) {
            let _ = crate::safety::with_journal(|entries| {
                if let Some(en) = entries.iter_mut().find(|en| en.id == entry_id) {
                    en.reverted = true;
                }
                Ok(())
            });
        }
        return Err(format!("IFEO: {e}"));
    }
    crate::safety::with_journal(|entries| {
        if let Some(en) = entries.iter_mut().find(|en| en.id == entry_id) {
            en.completed = true;
        }
        Ok(())
    })?;
    Ok(true)
}

fn exact_image(exe: &str, image: &str) -> bool {
    let stem = |name: &str| name.to_lowercase().strip_suffix(".exe").map(str::to_owned);
    !is_protected(image) && stem(exe).is_some_and(|s| stem(image).as_ref() == Some(&s))
}

#[cfg(windows)]
fn apply_running_priority(exe: &str, priority: &str) {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    let mut sys = System::new();
    sys.refresh_processes();
    for p in sys
        .processes()
        .values()
        .filter(|p| exact_image(exe, p.name()))
    {
        let pid = p.pid().as_u32();
        let Ok(target) = Target::query(pid, 0) else {
            continue;
        };
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        // SAFETY: a pinned query handle and a writable UTF-16 buffer of len units.
        if unsafe { QueryFullProcessImageNameW(target.0, 0, path.as_mut_ptr(), &mut len) } == 0 {
            continue;
        }
        let Ok(path) = String::from_utf16(&path[..len as usize]) else {
            continue;
        };
        if let Some(image) = std::path::Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
        {
            if exact_image(exe, image) {
                if let Ok(started) = target.creation() {
                    let _ = set_priority(pid, &started, priority.into());
                }
            }
        }
    }
}

/// Set permanent priority and apply it to matching running instances.
pub fn perm_set(exe: String, priority: String) -> Result<Value, String> {
    if !is_valid_exe_name(&exe) || exe.contains(['*', '?', '[', ']']) {
        return Err("erwarte einen Exe-Namen wie 'chrome.exe'".into());
    }
    if is_protected(&exe) {
        return Err(format!(
            "'{exe}' is a protected system process and cannot get a permanent priority."
        ));
    }
    #[cfg(windows)]
    {
        if !ps::is_admin() {
            return Err("A permanent priority requires administrator rights.".into());
        }
        let d = prio_to_dword(&priority)
            .ok_or("Invalid priority. RealTime cannot be set permanently.")?;
        let _engine = crate::tweaks::engine_guard()?;
        journal_priority(
            &exe,
            Some(d),
            format!("Permanent priority: {exe} = {priority}"),
        )?;
        // Best effort: also apply to running instances right now.
        apply_running_priority(&exe, &priority);
        Ok(json!({ "exe": exe, "priority": priority, "permanent": true }))
    }
    #[cfg(not(windows))]
    {
        let _ = (exe, priority);
        Err("Windows only".into())
    }
}

pub fn perm_remove(exe: String) -> Result<Value, String> {
    if !is_valid_exe_name(&exe) {
        return Err("erwarte einen Exe-Namen wie 'chrome.exe'".into());
    }
    #[cfg(windows)]
    {
        if !ps::is_admin() {
            return Err("Adminrechte erforderlich.".into());
        }
        let _engine = crate::tweaks::engine_guard()?;
        let removed =
            journal_priority(&exe, None, format!("Removed permanent priority for {exe}"))?;
        Ok(json!({ "exe": exe, "removed": removed }))
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Err("Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_requires_a_string_identity() {
        for started in [json!(null), json!(133456789000000001u64)] {
            assert!(
                serde_json::from_value::<CloseTarget>(json!({"pid": 42, "started": started}))
                    .is_err()
            );
        }
        let target: CloseTarget =
            serde_json::from_value(json!({"pid": 42, "started": "133456789000000001"})).unwrap();
        assert_eq!(target.started, "133456789000000001");
    }

    #[test]
    fn security_and_anti_cheat_can_never_be_ended() {
        for name in [
            "MsMpEng.exe",
            "NisSrv.exe",
            "SecurityHealthService.exe",
            "vgc.exe",
            "VGTRAY.exe",
            "BEService.exe",
            "EasyAntiCheat_EOS.exe",
            "FACEITService.exe",
            "audiodg.exe",
            "svchost.exe",
        ] {
            assert!(is_protected(name), "{name}");
            assert!(!CLOSE_SUGGESTED.contains(&name.to_lowercase().as_str()));
        }
        assert!(!is_protected("opera.exe"));
    }

    #[test]
    fn processes_are_grouped_by_program() {
        let steam = program_root(r"C:\Program Files (x86)\Steam\steam.exe");
        assert_eq!(
            steam,
            program_root(r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe")
        );
        // A game must not be closed together with Steam.
        assert_ne!(
            steam,
            program_root(r"C:\Program Files (x86)\Steam\steamapps\common\Rust\Rust.exe")
        );
        assert_ne!(
            program_root(r"C:\Users\a\AppData\Local\Programs\Opera\opera.exe"),
            program_root(r"C:\Users\a\AppData\Local\Programs\Medal\Medal.exe")
        );
        assert_eq!(
            program_root(r"C:\Program Files\WindowsApps\OpenAI.Codex_1.0_x64__abc\app\ChatGPT.exe"),
            r"windowsapps\openai.codex"
        );
        for odd in ["", "x.exe", r"C:\x.exe", r"C:\Program Files\x.exe"] {
            program_root(odd);
        }
    }

    #[test]
    fn categories_separate_windows_services_drivers_and_programs() {
        let c = |name, path| category(name, path, r"C:\WINDOWS");
        assert_eq!(
            c("svchost.exe", r"C:\Windows\System32\svchost.exe"),
            "service"
        );
        assert_eq!(c("dwm.exe", r"C:\Windows\System32\dwm.exe"), "windows");
        assert_eq!(c("Registry", ""), "windows");
        assert_eq!(
            c("a.exe", r"C:\Windows\System32\DriverStore\x\a.exe"),
            "driver"
        );
        assert_eq!(c("a.exe", r"D:\Tools\a.exe"), "program");
    }

    #[cfg(windows)]
    #[test]
    fn windows_processes_are_refused_even_if_not_listed_by_name() {
        let mut sys = System::new();
        sys.refresh_processes();
        let windows = ps::windows_dir();
        let mut seen = 0;
        for p in sys.processes().values() {
            if owner(&sys, p, &windows).0 != "program" {
                seen += 1;
                assert!(
                    check_end(&sys, p.pid().as_u32(), &Default::default()).is_err(),
                    "{}",
                    p.name()
                );
            }
        }
        assert!(seen > 0);
    }

    #[cfg(windows)]
    #[test]
    fn this_app_is_never_ended() {
        let own = std::process::id();
        let started = Target::query(own, 0).unwrap().creation().unwrap();
        let r = close(vec![CloseTarget { pid: own, started }], true).unwrap();
        assert_eq!(r["results"][0]["status"], "refused");
    }

    #[cfg(windows)]
    #[test]
    fn a_reused_process_id_is_not_touched() {
        let mut child = std::process::Command::new(format!("{}\\ping.exe", ps::system_dir()))
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let snapshot = list();
        let row = snapshot["processes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["pid"] == pid)
            .unwrap();
        let started = row["started"].as_str().unwrap();
        let ticks = started.parse::<u64>().unwrap();
        // One 100 ns tick apart, in the same second.
        let stale = (ticks ^ 1).to_string();
        let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
        assert!(Target::open(pid, &stale, access).is_err());
        assert!(Target::for_settings(pid, &stale).is_err());
        assert!(Target::for_settings(pid, started).is_ok());
        assert!(child.try_wait().unwrap().is_none());
        Target::open(pid, started, access)
            .unwrap()
            .terminate()
            .unwrap();
        assert!(child.wait().is_ok());
    }

    #[test]
    fn system_processes_get_no_permanent_priority() {
        let err = super::perm_set("lsass.exe".into(), "Idle".into()).unwrap_err();
        assert!(err.contains("protected"), "{err}");
        assert!(super::perm_set("CSRSS.EXE".into(), "High".into()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn removal_journals_the_exact_existing_override_and_preserves_other_values() {
        use crate::safety::{ChangeItem, RegVal};
        let path = format!(r"{IFEO}\example.exe\PerfOptions");
        assert!(priority_item(&path, None, None).unwrap().is_none());
        assert!(priority_item(&path, Some(RegVal::Str("foreign".into())), None).is_err());
        for d in [0, 3, 5, 6, 42, u32::MAX] {
            let item = priority_item(&path, Some(RegVal::Dword(d)), None)
                .unwrap()
                .unwrap();
            let ChangeItem::Command { applied, revert } = item else {
                panic!()
            };
            assert!(applied.contains(&path) && applied.contains("'CpuPriorityClass'"));
            assert!(applied.ends_with("$key.DeleteValue($name)"));
            assert!(!applied.contains("DeleteSubKey"));
            assert!(revert.contains(&format!("SetValue($name, [int]{},", d as i32)));
            assert!(revert.contains("GetValueNames() -contains $name"));
        }
    }

    #[test]
    fn removal_only_owns_its_exact_priority_and_requires_both_commands() {
        use crate::{
            recovery::{overlaps, values, Setting},
            safety::{ChangeItem, RegVal},
        };
        let path = format!(r"{IFEO}\example.exe\PerfOptions");
        let prev = RegVal::Dword(u32::MAX);
        let mut item = priority_item(&path, Some(prev.clone()), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            values(&item),
            Some((Setting::Registry(Some(prev)), Setting::Registry(None)))
        );
        let other = |p| priority_item(p, None, Some(2)).unwrap().unwrap();
        assert!(overlaps(&item, &other(&path)));
        assert!(!overlaps(&item, &other("unrelated")));
        if let ChangeItem::Command { revert, .. } = &mut item {
            revert.push(' ');
        }
        assert!(values(&item).is_none());
        assert!(overlaps(&item, &other("unrelated")));
    }

    #[test]
    #[cfg(windows)]
    fn service_pages_require_a_complete_enumeration() {
        let result = collect_service_pids(|resume, pids| {
            if *resume == 0 {
                pids.extend([0, 42]);
                *resume = 7;
                Ok(true)
            } else {
                assert_eq!(*resume, 7);
                pids.extend([42, 43]);
                Ok(false)
            }
        });
        assert_eq!(result.unwrap(), [42, 43].into());
        assert!(collect_service_pids(|resume, pids| {
            if *resume != 0 {
                return Err("failed second page".into());
            }
            pids.insert(42);
            *resume = 7;
            Ok(true)
        })
        .is_err());
        assert!(collect_service_pids(|_, _| Ok(true)).is_err());
    }

    #[test]
    fn standalone_service_overrides_program_category() {
        let ids = [42].into();
        assert_eq!(service_kind(42, "program", &ids), "service");
        assert_eq!(service_kind(43, "program", &ids), "program");
    }

    #[test]
    fn exact_priority_image_keeps_repeated_extensions() {
        assert!(exact_image("game.exe.EXE", "GAME.exe.exe"));
        assert!(!exact_image("game.exe.exe", "game.exe"));
        assert!(!exact_image("g[ab]me.exe", "game.exe"));
        assert!(!exact_image("*.exe", "game.exe"));
        assert!(!exact_image("svchost.exe", "SVCHOST.EXE"));
    }

    #[test]
    fn exe_name_validation() {
        assert!(is_valid_exe_name("chrome.exe"));
        assert!(is_valid_exe_name("My App (x64).exe"));
        assert!(is_valid_exe_name("CHROME.EXE"));
        assert!(is_valid_exe_name("evil.exe.exe.exe"));
        assert!(!is_valid_exe_name(""));
    }
}
