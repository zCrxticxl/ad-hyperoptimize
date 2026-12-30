//! Context menu cleaner, disable/enable Windows right-click bloat entries.
//! Disabling renames the registry key (appends "-bak") so it's fully reversible.

use crate::ps;
use serde_json::{json, Value};
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

/// Curated list of known Windows context menu bloat.
/// `path` = registry key that controls the entry.
/// Disabling: rename key leaf to "<leaf>-bak"
/// Enabling:  rename back
struct CtxEntry {
    name: &'static str,
    desc: &'static str,
    path: &'static str, // full registry path (HKLM: or HKCU: prefix)
    admin: bool,
    /// Part of "Disable all bloat". Useful entries (Defender scan, Previous
    /// Versions, Open with, pinning, OneDrive status) are only toggled one by one.
    bulk: bool,
}

static ENTRIES: &[CtxEntry] = &[
    CtxEntry {
        name: "Give access to / Share",
        desc: "Network sharing submenu on files and folders",
        path: r"HKLM:\SOFTWARE\Classes\*\shellex\ContextMenuHandlers\Sharing",
        admin: true,
        bulk: true,
    },
    CtxEntry {
        name: "Cast to Device",
        desc: "Streams media to a Chromecast or DLNA device",
        path: r"HKLM:\SOFTWARE\Classes\*\shellex\ContextMenuHandlers\{7AD84985-87B4-4a16-BE58-8B72A5B390F7}",
        admin: true,
        bulk: true,
    },
    CtxEntry {
        name: "Previous Versions",
        desc: "Restore from shadow copies / File History",
        path: r"HKLM:\SOFTWARE\Classes\AllFilesystemObjects\shellex\ContextMenuHandlers\{596AB062-B4D2-4215-9F74-E9109B0A8153}",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "Scan with Microsoft Defender",
        desc: "Adds Defender scan to every right-click",
        path: r"HKLM:\SOFTWARE\Classes\*\shellex\ContextMenuHandlers\EPP",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "Include in Library",
        desc: "Adds folders to Windows libraries",
        path: r"HKLM:\SOFTWARE\Classes\Folder\shellex\ContextMenuHandlers\Library Location",
        admin: true,
        bulk: true,
    },
    CtxEntry {
        name: "Pin to Start",
        desc: "Pin to Start menu option on apps",
        path: r"HKLM:\SOFTWARE\Classes\*\shell\pintostartscreen",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "Edit with Paint 3D",
        desc: "Adds Paint 3D to image file right-click",
        path: r"HKLM:\SOFTWARE\Classes\SystemFileAssociations\.bmp\Shell\3D Edit",
        admin: true,
        bulk: true,
    },
    CtxEntry {
        name: "Open with (extra submenu)",
        desc: "Secondary Open With submenu for all files",
        path: r"HKLM:\SOFTWARE\Classes\*\shellex\ContextMenuHandlers\Open With",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "OneDrive - Sync status",
        desc: "OneDrive file sync overlay and context menu",
        path: r"HKCU:\Software\Classes\*\shellex\ContextMenuHandlers\FileSyncEx",
        admin: false,
        bulk: false,
    },
    CtxEntry {
        name: "OneDrive - Folder sync",
        desc: "OneDrive folder sync status icons",
        path: r"HKCU:\Software\Classes\Folder\shellex\ContextMenuHandlers\FileSyncEx",
        admin: false,
        bulk: false,
    },
    CtxEntry {
        name: "Send to - Bluetooth",
        desc: "Bluetooth option in Send To submenu",
        path: r"HKLM:\SOFTWARE\Classes\AllFilesystemObjects\shellex\ContextMenuHandlers\SendTo",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "Restore to previous version",
        desc: "File-level shadow copy restore (duplicate of Previous Versions)",
        path: r"HKLM:\SOFTWARE\Classes\AllFilesystemObjects\shellex\ContextMenuHandlers\{450D8FBA-AD25-11D0-98A8-0800361B1103}",
        admin: true,
        bulk: false,
    },
    CtxEntry {
        name: "Windows Ink Workspace",
        desc: "Annotate in Windows Ink when right-clicking images",
        path: r"HKLM:\SOFTWARE\Classes\*\shell\ms-penworkspace",
        admin: true,
        bulk: true,
    },
];

/// Parse a registry path string like `HKLM:\SOFTWARE\...` into (root_key, subkey, leaf).
fn open_parent(path: &str) -> Option<(RegKey, String)> {
    // path format: HKLM:\sub\key  or  HKCU:\sub\key
    let (hive, rest) = if let Some(r) = path.strip_prefix(r"HKLM:\") {
        (HKEY_LOCAL_MACHINE, r)
    } else if let Some(r) = path.strip_prefix(r"HKCU:\") {
        (HKEY_CURRENT_USER, r)
    } else {
        let r = path.strip_prefix(r"HKCR:\")?;
        (HKEY_CLASSES_ROOT, r)
    };
    // Map HKLM:\SOFTWARE\Classes\* → HKEY_CLASSES_ROOT
    // (PowerShell HKLM:\SOFTWARE\Classes is same as HKCR:\)
    let (root, subpath) = if rest.starts_with(r"SOFTWARE\Classes\") {
        (
            RegKey::predef(HKEY_CLASSES_ROOT),
            rest.trim_start_matches(r"SOFTWARE\Classes\"),
        )
    } else {
        (RegKey::predef(hive), rest)
    };
    Some((root, subpath.to_string()))
}

fn reg_key_exists(path: &str) -> Result<bool, String> {
    let (root, sub) = open_parent(path).ok_or_else(|| format!("Invalid registry path: {path}"))?;
    match root.open_subkey(&sub) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

pub fn list_entries() -> Result<Value, String> {
    let entries = ENTRIES
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let bak_path = format!("{}-bak", e.path);
            let exists = reg_key_exists(e.path)?;
            let disabled = reg_key_exists(&bak_path)?;
            let present = exists || disabled;
            let enabled = exists;
            Ok(json!({
                "idx":     i,
                "name":    e.name,
                "desc":    e.desc,
                "path":    e.path,
                "admin":   e.admin,
                "bulk":    e.bulk,
                "present": present,
                "enabled": enabled,
            }))
        })
        .collect::<Result<Vec<Value>, String>>()?;

    Ok(json!({ "entries": entries }))
}

pub fn toggle_entry(path: String, enable: bool) -> Result<String, String> {
    // Only curated entries may be toggled, the path is embedded in a PS
    // script, and renaming arbitrary registry keys is a system-level action.
    if !ENTRIES.iter().any(|e| e.path == path) {
        return Err("Unknown context menu entry".into());
    }
    let bak = format!("{path}-bak");
    let script = if enable {
        format!(
            r#"
if (Test-Path -LiteralPath '{bak}') {{
    Rename-Item -LiteralPath '{bak}' -NewName ('{path}' | Split-Path -Leaf) -Force -ErrorAction Stop
    "Enabled"
}} elseif (Test-Path -LiteralPath '{path}') {{ "Already enabled" }}
else {{ "Key not found" }}
"#
        )
    } else {
        let leaf_bak = format!("{}-bak", path.split('\\').next_back().unwrap_or("key"));
        format!(
            r#"
if (Test-Path -LiteralPath '{path}') {{
    Rename-Item -LiteralPath '{path}' -NewName '{leaf_bak}' -Force -ErrorAction Stop
    "Disabled"
}} elseif (Test-Path -LiteralPath '{bak}') {{ "Already disabled" }}
else {{ "Key not found, may not be installed" }}
"#
        )
    };
    ps::run(&script).map(|s| s.trim().to_string())
}

pub fn disable_all_bloat() -> Result<String, String> {
    let mut disabled = 0usize;
    let mut errors = Vec::<String>::new();

    for e in ENTRIES.iter().filter(|e| e.bulk) {
        match toggle_entry(e.path.to_string(), false) {
            Ok(s) if s == "Disabled" => disabled += 1,
            Ok(_) => {}
            Err(err) => errors.push(format!("{}: {err}", e.name)),
        }
    }

    if errors.is_empty() {
        Ok(format!("{disabled} entries disabled"))
    } else {
        Ok(format!(
            "{disabled} disabled, {} errors: {}",
            errors.len(),
            errors.join("; ")
        ))
    }
}

pub fn enable_all() -> Result<String, String> {
    let mut enabled = 0usize;
    let mut errors = Vec::<String>::new();
    for e in ENTRIES {
        match toggle_entry(e.path.to_string(), true) {
            Ok(s) if s == "Enabled" => enabled += 1,
            Ok(_) => {}
            Err(err) => errors.push(format!("{}: {err}", e.name)),
        }
    }
    if errors.is_empty() {
        Ok(format!("{enabled} entries re-enabled"))
    } else {
        Ok(format!(
            "{enabled} re-enabled, {} errors: {}",
            errors.len(),
            errors.join("; ")
        ))
    }
}
