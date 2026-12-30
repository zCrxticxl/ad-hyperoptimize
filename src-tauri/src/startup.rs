//! Startup manager. Enumerates Run keys (HKCU/HKLM/Wow6432Node), Startup
//! folders and the startup tasks of Store apps. Toggles entries exactly like
//! Task Manager does: via the StartupApproved registry values (REG_BINARY:
//! first byte 0x02 = enabled, 0x03 = disabled) or the task's `State` value.
//! Nothing is ever deleted; toggles are fully reversible.

use serde_json::{json, Value};
#[cfg(windows)]
use std::fs;
#[cfg(windows)]
use std::path::PathBuf;

#[cfg(windows)]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
#[cfg(windows)]
use winreg::{RegKey, RegValue};

const APPROVED_RUN: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const APPROVED_RUN32: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32";
const APPROVED_FOLDER: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder";

// Manifest: Microsoft.MicrosoftOfficeHub, copilotapp_proxy.exe, windows.startupTask.
pub(crate) const COPILOT_TASK: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe\WebViewHostStartupId";
pub(crate) const COPILOT_NAME: &str = "Microsoft Copilot";
pub(crate) const COPILOT_SCOPE: &str = "copilot_startup_task";

#[cfg(windows)]
fn copilot_entry(state: u32) -> Value {
    // Windows.ApplicationModel.StartupTaskState: 0/1 disabled, 2 enabled,
    // 3/4 controlled by policy. Never overwrite policy or future states.
    json!({
        "name": COPILOT_NAME, "scope": COPILOT_SCOPE, "kind": "startupTask",
        "command": "copilotapp_proxy.exe", "enabled": matches!(state, 2 | 4),
        "locked": state > 2, "unknown": state > 4
    })
}

/// Startup tasks of Store apps: `<SystemAppData>\<package family>\<task id>`,
/// value `State`. The entry name is `<package family>/<task id>`.
const STORE_TASKS: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
#[cfg(windows)]
const STORE_PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
pub(crate) const STORE_SCOPE: &str = "store_startup_task";

/// Registry key of a Store app startup task; None for anything that is not
/// exactly one package family and one task id.
pub(crate) fn store_task_path(name: &str) -> Option<String> {
    let (family, task) = name.split_once('/')?;
    let valid = |s: &str| {
        !s.is_empty() && s.len() <= 255 && !s.contains('\\') && !s.chars().any(char::is_control)
    };
    if !valid(family) || !valid(task) {
        return None;
    }
    let path = format!(r"{STORE_TASKS}\{family}\{task}");
    // Copilot has its own entry.
    (!path.eq_ignore_ascii_case(COPILOT_TASK)).then_some(path)
}

/// (family, package name) of a full package name; None for resource packages.
#[cfg(any(windows, test))]
fn package_family(full: &str) -> Option<(String, &str)> {
    let mut parts = full.split('_');
    let (name, _version, _arch, resource, publisher) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    (parts.next().is_none() && resource.is_empty())
        .then(|| (format!("{name}_{publisher}").to_ascii_lowercase(), name))
}

/// Readable name of an installed package; its display name is often only a
/// reference into the package resources.
#[cfg(windows)]
fn package_label(full: &str, name: &str, display: &str) -> String {
    #[link(name = "shlwapi")]
    extern "system" {
        fn SHLoadIndirectString(
            source: *const u16,
            out: *mut u16,
            len: u32,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    let short = name.rsplit('.').next().unwrap_or(name).to_string();
    let Some(resource) = display.strip_prefix("ms-resource:") else {
        return if display.trim().is_empty() {
            short
        } else {
            display.trim().to_string()
        };
    };
    let reference = if resource.starts_with("//") {
        display.to_string()
    } else {
        let resource = resource.trim_start_matches('/');
        let resource = resource.strip_prefix("Resources/").unwrap_or(resource);
        format!("ms-resource://{name}/Resources/{resource}")
    };
    let source: Vec<u16> = format!("@{{{full}?{reference}}}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut out = [0u16; 256];
    // SAFETY: source is NUL-terminated and out holds the length passed.
    let hr = unsafe {
        SHLoadIndirectString(source.as_ptr(), out.as_mut_ptr(), 256, std::ptr::null_mut())
    };
    let len = out.iter().position(|&c| c == 0).unwrap_or(0);
    let text = String::from_utf16_lossy(&out[..len]);
    if hr < 0 || text.trim().is_empty() || text.starts_with("ms-resource") {
        short
    } else {
        text.trim().to_string()
    }
}

#[cfg(windows)]
fn store_entries() -> Result<Vec<Value>, String> {
    let open = |path: &str| match hive("HKCU").open_subkey_with_flags(path, KEY_READ) {
        Ok(key) => Ok(Some(key)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Store apps: {e}")),
    };
    let (Some(tasks), Some(packages)) = (open(STORE_TASKS)?, open(STORE_PACKAGES)?) else {
        return Ok(Vec::new());
    };
    // Settings of removed apps stay in the registry; only installed ones count.
    let installed: std::collections::HashMap<String, String> = packages
        .enum_keys()
        .flatten()
        .filter_map(|full| package_family(&full).map(|(family, _)| (family, full.clone())))
        .collect();
    let mut out = Vec::new();
    for family in tasks.enum_keys().flatten() {
        let Some(full) = installed.get(&family.to_ascii_lowercase()) else {
            continue;
        };
        let Ok(app) = tasks.open_subkey_with_flags(&family, KEY_READ) else {
            continue;
        };
        let states: Vec<(String, u32)> = app
            .enum_keys()
            .flatten()
            .filter_map(|task| {
                let key = app.open_subkey_with_flags(&task, KEY_READ).ok()?;
                Some((task, key.get_value::<u32, _>("State").ok()?))
            })
            .filter(|(task, _)| store_task_path(&format!("{family}/{task}")).is_some())
            .collect();
        if states.is_empty() {
            continue;
        }
        let display: String = packages
            .open_subkey_with_flags(full, KEY_READ)
            .and_then(|key| key.get_value("DisplayName"))
            .unwrap_or_default();
        let label = package_label(full, full.split('_').next().unwrap_or(full), &display);
        out.extend(states.into_iter().map(|(task, state)| {
            json!({
                "name": format!("{family}/{task}"), "label": label, "scope": STORE_SCOPE,
                "kind": "startupTask", "command": task, "enabled": matches!(state, 2 | 4),
                "locked": state > 2, "unknown": state > 4
            })
        }));
    }
    Ok(out)
}

#[cfg(windows)]
fn copilot_entries() -> Result<Vec<Value>, String> {
    let task = match hive("HKCU").open_subkey(COPILOT_TASK) {
        Ok(key) => key,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{COPILOT_NAME}: {e}")),
    };
    task.get_value::<u32, _>("State")
        .map(|state| vec![copilot_entry(state)])
        .map_err(|e| format!("{COPILOT_NAME}: {e}"))
}

/// Hive and StartupApproved key of a startup scope.
pub(crate) fn approved_location(scope: &str) -> Option<(&'static str, &'static str)> {
    Some(match scope {
        "hkcu_run" => ("HKCU", APPROVED_RUN),
        "hklm_run" => ("HKLM", APPROVED_RUN),
        "hklm_run32" => ("HKLM", APPROVED_RUN32),
        "folder_user" => ("HKCU", APPROVED_FOLDER),
        "folder_common" => ("HKLM", APPROVED_FOLDER),
        _ => return None,
    })
}

#[cfg(windows)]
fn hive(root: &str) -> RegKey {
    RegKey::predef(if root == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    })
}

/// StartupApproved state: missing value or first byte 0x02/0x06 → enabled.
#[cfg(windows)]
fn approved_state(root: &str, approved_path: &str, name: &str) -> bool {
    let Ok(key) = hive(root).open_subkey_with_flags(approved_path, KEY_READ) else {
        return true;
    };
    match key.get_raw_value(name) {
        Ok(v) => v.bytes.first().map(|b| b & 0x01 == 0).unwrap_or(true),
        Err(_) => true,
    }
}

#[cfg(windows)]
fn run_key_entries(
    root: &str,
    run_path: &str,
    approved_path: &str,
    scope: &str,
) -> Result<Vec<Value>, String> {
    let key = match hive(root).open_subkey_with_flags(run_path, KEY_READ) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot read {root}/{run_path}: {error}")),
    };
    let mut entries = Vec::new();
    for value in key.enum_values() {
        let (name, _) =
            value.map_err(|error| format!("Cannot enumerate {root}/{run_path}: {error}"))?;
        // A non-string value cannot be a command Windows starts; skip it
        // instead of dropping every entry of this key.
        let Ok(command) = key.get_value::<String, _>(&name) else {
            continue;
        };
        entries.push(json!({
            "name": name,
            "command": command,
            "scope": scope,
            "enabled": approved_state(root, approved_path, &name),
            "kind": "registry",
        }));
    }
    Ok(entries)
}

/// The per-user folder comes from the known-folder API, the common one from
/// HKLM: not from `%APPDATA%`/`%ProgramData%` of the inherited environment.
#[cfg(windows)]
fn startup_folders() -> Vec<(PathBuf, &'static str)> {
    const STARTUP: &str = "Microsoft\\Windows\\Start Menu\\Programs\\Startup";
    let mut v = Vec::new();
    if let Some(appdata) = dirs::data_dir() {
        v.push((appdata.join(STARTUP), "folder_user"));
    }
    if let Ok(pd) = crate::statestore::program_data_dir() {
        v.push((pd.join(STARTUP), "folder_common"));
    }
    v
}

/// StartupApproved can outlive the actual Run entry or shortcut.
#[cfg(windows)]
pub(crate) fn source_exists(scope: &str, name: &str) -> Result<bool, String> {
    let (root, _) = approved_location(scope).ok_or("Unknown startup scope")?;
    match scope {
        "folder_user" | "folder_common" => {
            if std::path::Path::new(name)
                .file_name()
                .and_then(|v| v.to_str())
                != Some(name)
            {
                return Err("Invalid startup file name".into());
            }
            startup_folders()
                .into_iter()
                .find(|(_, folder_scope)| *folder_scope == scope)
                .ok_or("Startup folder unavailable")?
                .0
                .join(name)
                .try_exists()
                .map_err(|e| e.to_string())
        }
        _ => {
            let path = if scope == "hklm_run32" {
                r"Software\Wow6432Node\Microsoft\Windows\CurrentVersion\Run"
            } else {
                r"Software\Microsoft\Windows\CurrentVersion\Run"
            };
            match hive(root)
                .open_subkey_with_flags(path, KEY_READ)
                .and_then(|key| key.get_raw_value(name))
            {
                Ok(_) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

pub fn list() -> Value {
    #[cfg(windows)]
    {
        let mut items = Vec::new();
        let mut errors = Vec::new();
        for result in [
            copilot_entries(),
            store_entries(),
            run_key_entries(
                "HKCU",
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                APPROVED_RUN,
                "hkcu_run",
            ),
            run_key_entries(
                "HKLM",
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                APPROVED_RUN,
                "hklm_run",
            ),
            run_key_entries(
                "HKLM",
                "Software\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion\\Run",
                APPROVED_RUN32,
                "hklm_run32",
            ),
        ] {
            match result {
                Ok(found) => items.extend(found),
                Err(error) => errors.push(error),
            }
        }
        for (dir, scope) in startup_folders() {
            let root = if scope == "folder_common" {
                "HKLM"
            } else {
                "HKCU"
            };
            match fs::read_dir(&dir) {
                Ok(rd) => {
                    for e in rd {
                        let e = match e {
                            Ok(entry) => entry,
                            Err(error) => {
                                errors.push(format!("Cannot enumerate {}: {error}", dir.display()));
                                continue;
                            }
                        };
                        let fname = e.file_name().to_string_lossy().into_owned();
                        if fname.to_lowercase() == "desktop.ini" {
                            continue;
                        }
                        items.push(json!({
                            "name": fname,
                            "command": e.path().to_string_lossy(),
                            "scope": scope,
                            "enabled": approved_state(root, APPROVED_FOLDER, &fname),
                            "kind": "folder",
                        }));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => errors.push(format!("Cannot read {}: {error}", dir.display())),
            }
        }
        json!({ "items": items, "errors": errors })
    }
    #[cfg(not(windows))]
    json!({ "items": [] })
}

/// Toggle exactly like Task Manager: 12-byte REG_BINARY in StartupApproved.
pub fn toggle(scope: String, name: String, enable: bool) -> Result<Value, String> {
    toggle_locked(scope, name, enable, &crate::tweaks::engine_guard()?)
}

pub(crate) fn toggle_locked(
    scope: String,
    name: String,
    enable: bool,
    _engine: &crate::tweaks::EngineGuard,
) -> Result<Value, String> {
    #[cfg(windows)]
    {
        // Only tasks of a fresh scan: the name is input from the page.
        let store = if scope == STORE_SCOPE {
            let entry = store_entries()?
                .into_iter()
                .find(|e| e["name"].as_str() == Some(name.as_str()));
            let path = store_task_path(&name).filter(|_| entry.is_some());
            let label = entry.and_then(|e| e["label"].as_str().map(str::to_string));
            path.zip(label)
        } else {
            None
        };
        let packaged = store.is_some() || (scope == COPILOT_SCOPE && name == COPILOT_NAME);
        let label = store.as_ref().map_or(name.as_str(), |(_, label)| label);
        let (root, approved, value_name) = if let Some((path, _)) = &store {
            ("HKCU", path.as_str(), "State")
        } else if scope == STORE_SCOPE {
            return Err(format!("Startup entry not found: {name}"));
        } else if packaged {
            ("HKCU", COPILOT_TASK, "State")
        } else {
            let (root, path) =
                approved_location(&scope).ok_or_else(|| format!("unknown scope '{scope}'"))?;
            (root, path, name.as_str())
        };
        if root == "HKLM" && !crate::ps::is_admin() {
            return Err("Startup entries for all users require administrator rights.".into());
        }
        let exists = packaged || source_exists(&scope, &name)?;
        if !exists {
            return Err(format!("Startup entry not found: {scope}/{name}"));
        }
        let previous = crate::tweaks::reg_read(root, approved, value_name)?;
        let (enabled, target, raw) = if packaged {
            let Some(crate::safety::RegVal::Dword(state @ 0..=2)) = previous.as_ref() else {
                return Err(format!(
                    "{label}: the startup task is missing, unknown or managed by a policy."
                ));
            };
            let target: u32 = if enable { 2 } else { 1 };
            (
                *state == 2,
                crate::safety::RegVal::Dword(target),
                RegValue {
                    bytes: target.to_le_bytes().to_vec(),
                    vtype: winreg::enums::RegType::REG_DWORD,
                },
            )
        } else {
            let mut bytes = vec![0u8; 12];
            bytes[0] = if enable { 0x02 } else { 0x03 };
            if !enable {
                // FILETIME of "now" in the trailing 8 bytes, like Task Manager.
                let ft = (chrono::Utc::now().timestamp() as u64 + 11_644_473_600) * 10_000_000;
                bytes[4..12].copy_from_slice(&ft.to_le_bytes());
            }
            let encoded = bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            (
                approved_state(root, approved, &name),
                crate::safety::RegVal::Raw {
                    ty: "REG_BINARY".into(),
                    hex: encoded,
                },
                RegValue {
                    bytes,
                    vtype: winreg::enums::RegType::REG_BINARY,
                },
            )
        };
        if enabled == enable {
            return Ok(json!({ "name": name, "enabled": enable, "alreadySet": true }));
        }
        let entry_id = crate::safety::append_entry(crate::safety::JournalEntry {
            id: format!("startup-{}", chrono::Local::now().format("%Y%m%d%H%M%S%6f")),
            tweak_id: format!("startup:{scope}:{name}"),
            tweak_name: format!("Startup entry: {label}"),
            origin: None,
            session: None,
            time: chrono::Local::now().to_rfc3339(),
            items: vec![crate::safety::ChangeItem::Registry {
                root: root.into(),
                path: approved.into(),
                name: value_name.into(),
                prev: previous,
                new: target,
            }],
            reverted: false,
            backup_files: vec![],
            completed: false,
            attempted: 1,
            reverted_items: 0,
            untrusted: false,
        })?;
        let writable = if packaged {
            hive(root).open_subkey_with_flags(approved, winreg::enums::KEY_SET_VALUE)
        } else {
            hive(root).create_subkey(approved).map(|(key, _)| key)
        };
        let written = writable
            .map_err(|e| format!("open StartupApproved: {e}"))
            .and_then(|key| {
                key.set_raw_value(value_name, &raw)
                    .map_err(|e| format!("set state: {e}"))
            });
        if let Err(e) = written {
            // Nothing was written: close the entry so it is neither shown as
            // an unfinished change nor offered for undo.
            let _ = crate::safety::with_journal(|entries| {
                if let Some(entry) = entries.iter_mut().find(|entry| entry.id == entry_id) {
                    entry.reverted = true;
                }
                Ok(())
            });
            return Err(e);
        }
        let changed = hive(root)
            .open_subkey(approved)
            .and_then(|key| key.get_raw_value(value_name))
            .map_err(|e| format!("Cannot verify startup state for {name}: {e}"))?
            == raw;
        crate::safety::with_journal(|entries| {
            let entry = entries
                .iter_mut()
                .find(|entry| entry.id == entry_id)
                .ok_or("Startup journal entry missing")?;
            entry.completed = changed;
            Ok(())
        })?;
        if !changed {
            return Err(format!("Startup state for {name} was not updated"));
        }
        Ok(json!({ "name": name, "enabled": enable, "entryId": entry_id }))
    }
    #[cfg(not(windows))]
    {
        let _ = (scope, name, enable);
        Err("Windows only".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn store_task_names_cannot_leave_their_key() {
        assert_eq!(
            store_task_path("App_abc/Start"),
            Some(format!(r"{STORE_TASKS}\App_abc\Start"))
        );
        for bad in [
            "",
            "App_abc",
            "/Start",
            "App_abc/",
            r"App_abc/..\..\x",
            r"a\b/Start",
            "Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe/WebViewHostStartupId",
        ] {
            assert_eq!(store_task_path(bad), None, "{bad}");
        }
        assert!(toggle(STORE_SCOPE.into(), "No.Such.App_x/Task".into(), false).is_err());
    }

    #[test]
    fn package_family_skips_resource_packages() {
        assert_eq!(
            package_family("AppleInc.AppleDevices_1.17.0.0_x64__nzyj5cx40ttqa"),
            Some((
                "appleinc.appledevices_nzyj5cx40ttqa".into(),
                "AppleInc.AppleDevices"
            ))
        );
        assert_eq!(
            package_family("App_1.0.0.0_neutral_split.scale-125_abc"),
            None
        );
        assert_eq!(package_family("garbage"), None);
    }

    /// Lists the real entries: `cargo test --locked -- --ignored --nocapture store_entries_live`.
    #[test]
    #[ignore]
    fn store_entries_live() {
        for e in store_entries().unwrap() {
            println!("{e}");
        }
    }

    #[test]
    fn copilot_only_offers_user_controlled_states() {
        for state in 0..=5 {
            let item = copilot_entry(state);
            assert_eq!(item["enabled"], matches!(state, 2 | 4));
            assert_eq!(item["locked"], state > 2);
            assert_eq!(item["unknown"], state > 4);
        }
    }
}
