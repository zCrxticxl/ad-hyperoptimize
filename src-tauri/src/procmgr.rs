//! Process manager: live list, kill, priority and CPU-affinity control.
//! Critical system processes are protected from kill at the backend level.

use crate::ps;
use serde_json::{json, Value};
use std::time::Duration;
use sysinfo::{Pid, System};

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

pub fn list() -> Value {
    let mut sys = System::new_all();
    sys.refresh_processes();
    std::thread::sleep(Duration::from_millis(300));
    sys.refresh_processes();

    let ncpu = sys.cpus().len().max(1);
    let windows = ps::windows_dir();
    let own = own_tree(&sys);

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
            let close = if *kind != "program" || is_protected(p.name()) || own.contains(&p.pid()) {
                "never"
            } else if suggested.contains(group.as_str()) {
                "suggest"
            } else {
                "choice"
            };
            json!({
                "ppid": p.parent().map(|x| x.as_u32()),
                "started": p.start_time(),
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
                "protected": is_protected(p.name()),
            })
        })
        .collect();
    procs.sort_by(|a, b| {
        b["cpu"]
            .as_f64()
            .partial_cmp(&a["cpu"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    json!({ "coreCount": ncpu, "processes": procs })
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
    fn open(pid: u32, started: u64) -> Result<Self, String> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_INVALID_PARAMETER, FILETIME};
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };
        // SAFETY: plain call; the result is checked before use.
        let handle = unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if handle.is_null() {
            // SAFETY: reads this thread's last error.
            let gone = unsafe { GetLastError() } == ERROR_INVALID_PARAMETER;
            return Err(if gone { GONE } else { NOT_ENDED }.into());
        }
        let target = Self(handle);
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: valid handle and four writable FILETIME values.
        if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) }
            == 0
        {
            return Err(NOT_ENDED.into());
        }
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        if (ticks / 10_000_000).saturating_sub(11_644_473_600) != started {
            return Err(GONE.into());
        }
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
fn check_end(sys: &System, pid: u32) -> Result<String, String> {
    let p = sys.process(Pid::from_u32(pid)).ok_or(GONE)?;
    // Same rule as the list: Windows, services and drivers are never ended.
    if is_protected(p.name()) || owner(sys, p, &ps::windows_dir()).0 != "program" {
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

pub fn kill(pid: u32, started: u64) -> Result<Value, String> {
    let mut sys = System::new();
    sys.refresh_processes();
    check_end(&sys, pid)?;
    #[cfg(windows)]
    {
        Target::open(pid, started)?.terminate()?;
        Ok(json!({ "killed": pid }))
    }
    #[cfg(not(windows))]
    {
        let _ = started;
        Err("Windows only".into())
    }
}

#[derive(serde::Deserialize, Clone, Copy)]
pub struct CloseTarget {
    pid: u32,
    started: u64,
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
    let mut sys = System::new();
    sys.refresh_processes();
    #[cfg(windows)]
    {
        let mut results = Vec::new();
        let mut open = Vec::new();
        for t in targets {
            let checked = check_end(&sys, t.pid);
            let name = match checked {
                Ok(name) => name,
                Err(e) => {
                    let status = if e == GONE { "closed" } else { "refused" };
                    results.push(json!({ "pid": t.pid, "status": status, "error": e }));
                    continue;
                }
            };
            match Target::open(t.pid, t.started) {
                Ok(target) => open.push((t.pid, name, target)),
                Err(e) => {
                    let status = if e == GONE { "closed" } else { "failed" };
                    results
                        .push(json!({ "pid": t.pid, "name": name, "status": status, "error": e }));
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
                target.terminate().map(|()| "closed")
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
const PRIORITIES: &[&str] = &[
    "Idle",
    "BelowNormal",
    "Normal",
    "AboveNormal",
    "High",
    "RealTime",
];

pub fn set_priority(pid: u32, priority: String) -> Result<Value, String> {
    if !PRIORITIES.contains(&priority.as_str()) {
        return Err(format!("Invalid priority '{priority}'"));
    }
    refuse_protected_pid(pid)?;
    ps::run(&format!(
        "(Get-Process -Id {pid} -ErrorAction Stop).PriorityClass = '{priority}'; 'OK'"
    ))?;
    Ok(json!({ "pid": pid, "priority": priority }))
}

/// `mask` = bitmask of allowed cores (bit 0 = core 0, …).
pub fn set_affinity(pid: u32, mask: u64) -> Result<Value, String> {
    if mask == 0 {
        return Err("Select at least one core.".into());
    }
    refuse_protected_pid(pid)?;
    ps::run(&format!(
        "(Get-Process -Id {pid} -ErrorAction Stop).ProcessorAffinity = [IntPtr]{mask}; 'OK'"
    ))?;
    Ok(json!({ "pid": pid, "mask": mask }))
}

// ---------- permanent priority via IFEO PerfOptions ----------
// Documented Windows mechanism: HKLM\...\Image File Execution Options\<exe>\
// PerfOptions\CpuPriorityClass. Applies to every future start of the exe.
// RealTime is intentionally not supported here (not honored + dangerous).

#[cfg(windows)]
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
#[cfg(windows)]
use winreg::RegKey;

#[cfg(windows)]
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

/// Set permanent priority for an exe name (e.g. "chrome.exe") and apply it to
/// all currently running instances too.
pub fn perm_set(exe: String, priority: String) -> Result<Value, String> {
    if !is_valid_exe_name(&exe) {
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
        // Journaled like every other registry change: the previous value
        // (another tool's override, or none) is restorable from the history.
        let path = format!("{IFEO}\\{exe}\\PerfOptions");
        let item = crate::safety::ChangeItem::Registry {
            root: "HKLM".into(),
            path: path.clone(),
            name: "CpuPriorityClass".into(),
            prev: crate::tweaks::reg_read("HKLM", &path, "CpuPriorityClass")?,
            new: crate::safety::RegVal::Dword(d),
        };
        let entry_id = crate::safety::append_entry(crate::safety::JournalEntry {
            id: format!(
                "permPriority-{}",
                chrono::Local::now().format("%Y%m%d%H%M%S%6f")
            ),
            tweak_id: format!("permPriority:{}", exe.to_lowercase()),
            tweak_name: format!("Permanent priority: {exe} = {priority}"),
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
            let _ = crate::safety::with_journal(|entries| {
                if let Some(en) = entries.iter_mut().find(|en| en.id == entry_id) {
                    en.reverted = true;
                }
                Ok(())
            });
            return Err(format!("IFEO: {e}"));
        }
        crate::safety::with_journal(|entries| {
            if let Some(en) = entries.iter_mut().find(|en| en.id == entry_id) {
                en.completed = true;
            }
            Ok(())
        })?;
        // Best effort: also apply to running instances right now.
        let base = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
        let _ = ps::run(&format!(
            "Get-Process -Name '{base}' -ErrorAction SilentlyContinue | ForEach-Object {{ $_.PriorityClass = '{priority}' }}"
        ));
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
        let ifeo = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(IFEO, winreg::enums::KEY_ALL_ACCESS)
            .map_err(|e| e.to_string())?;
        // Only the value this app sets is removed. IFEO\<exe> can hold
        // MitigationOptions/Debugger/GlobalFlag and PerfOptions can hold
        // IoPriority/PagePriority from other tools; RegDeleteKey would drop
        // a key's values silently, so keys are deleted only when verifiably
        // empty (no values, no subkeys).
        let perf_path = format!("{exe}\\PerfOptions");
        match ifeo.open_subkey_with_flags(&perf_path, winreg::enums::KEY_ALL_ACCESS) {
            Ok(perf) => match perf.delete_value("CpuPriorityClass") {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(json!({ "exe": exe, "removed": false }));
            }
            Err(e) => return Err(e.to_string()),
        }
        let is_empty = |path: &str| {
            ifeo.open_subkey_with_flags(path, KEY_READ)
                .and_then(|k| k.query_info())
                .is_ok_and(|i| i.values == 0 && i.sub_keys == 0)
        };
        if is_empty(&perf_path) {
            let _ = ifeo.delete_subkey(&perf_path);
            if is_empty(&exe) {
                let _ = ifeo.delete_subkey(&exe);
            }
        }
        Ok(json!({ "exe": exe, "removed": true }))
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
                assert!(check_end(&sys, p.pid().as_u32()).is_err(), "{}", p.name());
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn this_app_is_never_ended() {
        let own = std::process::id();
        let mut sys = System::new();
        sys.refresh_processes();
        let started = sys.process(Pid::from_u32(own)).unwrap().start_time();
        assert!(kill(own, started).is_err());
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
        let mut sys = System::new();
        sys.refresh_processes();
        let started = sys.process(Pid::from_u32(child.id())).unwrap().start_time();
        assert!(Target::open(child.id(), started - 5).is_err());
        assert!(child.try_wait().unwrap().is_none());
        // The right identity ends exactly this process.
        Target::open(child.id(), started)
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

    #[test]
    fn exe_name_validation() {
        assert!(is_valid_exe_name("chrome.exe"));
        assert!(is_valid_exe_name("My App (x64).exe"));
        assert!(is_valid_exe_name("CHROME.EXE"));
        assert!(is_valid_exe_name("evil.exe.exe.exe"));
        assert!(!is_valid_exe_name(""));
    }
}
