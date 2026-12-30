//! Pre-game check: system activity that competes with a game right now
//! (Windows Update installing, Defender scanning, search indexing, .NET
//! optimization after updates, cloud sync, updaters), and a reversible
//! "pause until I'm done" for the parts Windows lets an app pause safely.
//!
//! Pausing never touches Windows Update or Defender settings: a running
//! Defender scan can be cancelled (Windows schedules it again), the search
//! indexer service is stopped and restarted afterwards, OneDrive is closed
//! and started again. Everything else is only reported.

use serde_json::{json, Value};

/// (process name without .exe, activity key). Matched case-insensitively.
const ACTIVITY: &[(&str, &str)] = &[
    ("TiWorker", "windowsUpdate"),
    ("TrustedInstaller", "windowsUpdate"),
    ("MoUsoCoreWorker", "windowsUpdate"),
    ("wuauclt", "windowsUpdate"),
    ("MsMpEng", "defender"),
    ("MpCmdRun", "defender"),
    ("SearchIndexer", "indexing"),
    ("SearchProtocolHost", "indexing"),
    ("SearchFilterHost", "indexing"),
    ("mscorsvw", "dotnet"),
    ("ngen", "dotnet"),
    ("CompatTelRunner", "compat"),
    ("DismHost", "maintenance"),
    ("mrt", "maintenance"),
    ("OneDrive", "onedrive"),
    ("GoogleDriveFS", "sync"),
    ("Dropbox", "sync"),
    ("GoogleUpdate", "updater"),
    ("MicrosoftEdgeUpdate", "updater"),
    ("AdobeARM", "updater"),
];

/// A process counts as busy above this share of the whole machine or this
/// disk throughput (MB/s), measured over ~1.5 s.
const BUSY_CPU_PCT: f32 = 2.0;
const BUSY_DISK_MBS: f64 = 5.0;

/// Activities the app can pause and resume.
pub const PAUSABLE: &[&str] = &["defender", "indexing", "onedrive"];

pub fn activity_of(process: &str) -> Option<&'static str> {
    let base = process.strip_suffix(".exe").unwrap_or(process);
    ACTIVITY
        .iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(base))
        .map(|(_, a)| *a)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Busy {
    pub process: String,
    pub activity: &'static str,
    pub cpu: f32,
    pub disk_mbs: f64,
}

pub fn is_busy(cpu: f32, disk_mbs: f64) -> bool {
    cpu >= BUSY_CPU_PCT || disk_mbs >= BUSY_DISK_MBS
}

/// Groups busy processes by activity: [{ activity, pausable, processes }].
pub fn group(busy: &[Busy]) -> Vec<Value> {
    let mut seen: Vec<&str> = Vec::new();
    for b in busy {
        if !seen.contains(&b.activity) {
            seen.push(b.activity);
        }
    }
    seen.into_iter()
        .map(|a| {
            json!({
                "activity": a,
                "pausable": PAUSABLE.contains(&a),
                "processes": busy.iter().filter(|b| b.activity == a).map(|b| json!({
                    "name": b.process,
                    "cpu": (b.cpu * 10.0).round() / 10.0,
                    "diskMbs": (b.disk_mbs * 10.0).round() / 10.0,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

pub fn scan() -> Value {
    use sysinfo::System;
    let mut sys = System::new_all();
    let cores = sys.cpus().len().max(1) as f32;
    sys.refresh_processes();
    let t = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    sys.refresh_processes();
    let secs = t.elapsed().as_secs_f64();
    let mut busy: Vec<Busy> = sys
        .processes()
        .values()
        .filter_map(|p| {
            let activity = activity_of(p.name())?;
            let d = p.disk_usage();
            let b = Busy {
                process: p.name().to_string(),
                activity,
                cpu: p.cpu_usage() / cores,
                disk_mbs: (d.read_bytes + d.written_bytes) as f64 / 1_048_576.0 / secs,
            };
            is_busy(b.cpu, b.disk_mbs).then_some(b)
        })
        .collect();
    busy.sort_by(|a, b| a.activity.cmp(b.activity));
    match paused_state() {
        Ok(plan) => json!({ "activities": group(&busy), "paused": plan }),
        Err(e) => json!({"activities": group(&busy), "error": e}),
    }
}

fn state_path() -> std::path::PathBuf {
    crate::safety::app_data_dir().join("pregame_paused.json")
}

// Older versions saved a path. Only its presence is meaningful.
fn resume_plan(v: &Value) -> Result<Value, String> {
    if !v.is_object() || v.get("indexingWasRunning").is_some_and(|s| !s.is_boolean()) {
        return Err("Invalid pregame recovery data".into());
    }
    let drive = match &v["onedrive"] {
        Value::String(_) => true,
        Value::Bool(b) => *b,
        Value::Null => false,
        _ => return Err("Invalid OneDrive recovery data".into()),
    };
    Ok(json!({"indexingWasRunning":v["indexingWasRunning"] == true,"onedrive":drive}))
}

fn paused_state() -> Result<Option<Value>, String> {
    match std::fs::read_to_string(state_path()) {
        Ok(raw) => resume_plan(&serde_json::from_str(&raw).map_err(|e| e.to_string())?).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Reading pregame recovery: {e}")),
    }
}

#[cfg(windows)]
fn trusted_root(root: &str) -> Result<std::path::PathBuf, String> {
    use std::path::{Component, Prefix};
    let path = std::path::PathBuf::from(root);
    if !path.is_absolute()
        || root.contains('%')
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
    {
        return Err("Invalid Program Files directory".into());
    }
    Ok(path)
}

#[cfg(windows)]
fn program_files(name: &str) -> Result<std::path::PathBuf, String> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    let root: String = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .and_then(|k| k.get_value(name))
        .map_err(|e| format!("Reading {name}: {e}"))?;
    trusted_root(&root)
}

#[cfg(windows)]
fn onedrive_exe() -> Result<String, String> {
    ["ProgramFilesDir", "ProgramFilesDir (x86)"]
        .into_iter()
        .filter_map(|name| program_files(name).ok())
        .map(|dir| dir.join(r"Microsoft OneDrive\OneDrive.exe"))
        .chain(dirs::data_local_dir().map(|dir| dir.join(r"Microsoft\OneDrive\OneDrive.exe")))
        .find(|path| path.is_file())
        .and_then(|path| path.into_os_string().into_string().ok())
        .ok_or_else(|| "OneDrive installation not found".into())
}

#[cfg(windows)]
fn drive_running() -> Result<bool, String> {
    let count = crate::ps::run("$session = [System.Diagnostics.Process]::GetCurrentProcess().SessionId; @(Get-Process -EA Stop | Where-Object { $_.SessionId -eq $session -and $_.ProcessName -eq 'OneDrive' }).Count")?;
    count
        .trim()
        .parse::<u32>()
        .map(|n| n > 0)
        .map_err(|_| "Cannot verify OneDrive status".into())
}

#[cfg(windows)]
fn switch_drive(start: bool) -> Result<(), String> {
    if drive_running()? == start {
        return if start {
            Ok(())
        } else {
            Err("OneDrive is not running".into())
        };
    }
    crate::tool_shell::launch_desktop(onedrive_exe()?, if start { "" } else { "/shutdown" })?;
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(400));
        if drive_running()? == start {
            return Ok(());
        }
    }
    Err("OneDrive did not reach the requested state".into())
}

#[cfg(windows)]
fn cancel_scan() -> Result<(), String> {
    let exe = program_files("ProgramFilesDir")?.join(r"Windows Defender\MpCmdRun.exe");
    crate::ps::exec(exe.to_str().ok_or("Invalid Defender path")?, &["-Cancel"]).map(|_| ())
}

fn save_plan(plan: &Value) -> Result<(), String> {
    if plan["indexingWasRunning"] == true || plan["onedrive"] == true {
        std::fs::create_dir_all(crate::safety::app_data_dir()).map_err(|e| e.to_string())?;
        crate::safety::write_user_file(&state_path(), plan.to_string().as_bytes())
    } else {
        std::fs::remove_file(state_path()).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
pub fn pause(activities: Vec<String>) -> Result<Value, String> {
    let _guard = crate::tweaks::engine_guard()?;
    if paused_state()?.is_some() {
        return Err("Already paused. Resume first.".into());
    }
    let wants = |a: &str| activities.iter().any(|s| s == a);
    let indexing = wants("indexing")
        && crate::ps::run("(Get-Service -Name WSearch -ErrorAction Stop).Status.ToString()")?
            .trim()
            == "Running";
    let drive = wants("onedrive") && drive_running()?;
    let mut plan = json!({"indexingWasRunning":indexing,"onedrive":drive});
    if indexing || drive {
        save_plan(&plan)?;
    }
    let mut done = serde_json::Map::new();
    let mut notes = Vec::new();
    for &a in PAUSABLE.iter().filter(|a| wants(a)) {
        let result = match a {
            "defender" => cancel_scan(),
            "indexing" if indexing => crate::ps::run("Stop-Service -Name WSearch -Force -ErrorAction Stop; if ((Get-Service WSearch -EA Stop).Status -ne 'Stopped') { throw 'Search is still running' }").map(|_|()),
            "onedrive" if drive => switch_drive(false),
            _ => Err("Already inactive".into()),
        };
        done.insert(a.into(), json!(result.is_ok()));
        if let Err(e) = result {
            notes.push(format!("{a}: {e}"));
            // Retain undo when the final state cannot be verified.
            match a {
                "indexing"
                    if indexing
                        && crate::ps::run("(Get-Service WSearch -EA Stop).Status.ToString()")
                            .is_ok_and(|s| s.trim() == "Running") =>
                {
                    plan["indexingWasRunning"] = json!(false)
                }
                "onedrive" if drive && drive_running() == Ok(true) => {
                    plan["onedrive"] = json!(false)
                }
                _ => {}
            }
        }
    }
    if indexing || drive {
        save_plan(&plan)?;
    }
    Ok(json!({"ok": !done.is_empty() && notes.is_empty(), "done":done, "notes":notes}))
}

#[cfg(windows)]
pub fn resume() -> Result<Value, String> {
    let _guard = crate::tweaks::engine_guard()?;
    let Some(mut plan) = paused_state()? else {
        return Ok(json!({"ok":true,"nothing":true}));
    };
    let mut errors = Vec::new();
    if plan["indexingWasRunning"] == true {
        match crate::ps::run("Start-Service -Name WSearch -ErrorAction Stop") {
            Err(e) => errors.push(format!("search indexing: {}", e.trim())),
            Ok(_) => plan["indexingWasRunning"] = json!(false),
        }
    }
    if plan["onedrive"] == true {
        match switch_drive(true) {
            Err(e) => errors.push(format!("OneDrive: {e}")),
            Ok(()) => plan["onedrive"] = json!(false),
        }
    }
    save_plan(&plan)?;
    if !errors.is_empty() {
        return Err(format!(
            "Resume incomplete ({}); try again.",
            errors.join("; ")
        ));
    }
    Ok(json!({ "ok": true }))
}

#[cfg(not(windows))]
pub fn pause(_activities: Vec<String>) -> Result<Value, String> {
    Err("Windows only".into())
}

#[cfg(not(windows))]
pub fn resume() -> Result<Value, String> {
    Err("Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_processes_to_activities() {
        assert_eq!(activity_of("TiWorker.exe"), Some("windowsUpdate"));
        assert_eq!(activity_of("msmpeng.exe"), Some("defender"));
        assert_eq!(activity_of("mscorsvw"), Some("dotnet"));
        assert_eq!(activity_of("RainbowSix.exe"), None);
        assert_eq!(activity_of("OneDriveSetup.exe"), None, "exact names only");
    }

    #[test]
    fn groups_by_activity_and_marks_pausable() {
        let b = |p: &str, a: &'static str| Busy {
            process: p.into(),
            activity: a,
            cpu: 5.0,
            disk_mbs: 0.0,
        };
        let g = group(&[
            b("MsMpEng.exe", "defender"),
            b("TiWorker.exe", "windowsUpdate"),
            b("TrustedInstaller.exe", "windowsUpdate"),
        ]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0]["activity"], "defender");
        assert_eq!(g[0]["pausable"], true);
        assert_eq!(g[1]["activity"], "windowsUpdate");
        assert_eq!(g[1]["pausable"], false);
        assert_eq!(g[1]["processes"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn legacy_drive_path_is_discarded() {
        let plan = resume_plan(&json!({"onedrive": r"C:\evil.exe"})).unwrap();
        assert_eq!(plan["onedrive"], true);
        assert!(resume_plan(&json!({"onedrive":42})).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn rejects_environment_and_relative_program_files() {
        assert!(trusted_root("%ProgramFiles%").is_err());
        assert!(trusted_root("foo").is_err());
        assert!(trusted_root(r"C:\Program Files").is_ok());
    }

    #[test]
    fn busy_threshold() {
        assert!(is_busy(2.5, 0.0));
        assert!(is_busy(0.0, 6.0));
        assert!(!is_busy(0.5, 1.0));
    }
}
