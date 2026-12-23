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
];

fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&name.to_lowercase().as_str())
}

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
    let mut procs: Vec<Value> = sys
        .processes()
        .values()
        .map(|p| {
            json!({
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

pub fn kill(pid: u32) -> Result<Value, String> {
    let mut sys = System::new();
    sys.refresh_processes();
    let p = sys
        .process(Pid::from_u32(pid))
        .ok_or("Process not found (already terminated?)")?;
    if is_protected(p.name()) {
        return Err(format!(
            "'{}' is a protected system process. Ending it would crash Windows.",
            p.name()
        ));
    }
    if p.kill() {
        Ok(json!({ "killed": pid }))
    } else {
        Err(
            "The process could not be ended. Restart the app as administrator and try again."
                .into(),
        )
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
    use super::is_valid_exe_name;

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
