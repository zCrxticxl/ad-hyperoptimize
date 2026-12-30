//! App Uninstaller, list installed programs, launch uninstaller, scan/clean leftovers.

use crate::ps;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub fn list_apps() -> Value {
    let script = r#"
$keys = @(
    'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
    'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
)
$seen = @{}
$apps = @()
foreach ($k in $keys) {
    Get-ItemProperty $k -ErrorAction SilentlyContinue |
    Where-Object {
        $_.DisplayName -and $_.DisplayName.Trim() -ne '' -and
        -not $_.SystemComponent -and
        ($_.UninstallString -or $_.QuietUninstallString)
    } | ForEach-Object {
        $dedup = "$($_.PSPath.ToLower().Trim())"
        if (-not $seen[$dedup]) {
            $seen[$dedup] = $true
            $hive = if ($k -like '*HKCU*') { 'HKCU' } else { 'HKLM' }
            $apps += [PSCustomObject]@{
                hive            = $hive
                uninstallKey    = ($_.PSPath -split '::', 2)[-1]
                name            = $_.DisplayName.Trim()
                publisher       = if ($_.Publisher)       { $_.Publisher.Trim() }      else { '' }
                version         = if ($_.DisplayVersion)  { $_.DisplayVersion.Trim() } else { '' }
                installDate     = if ($_.InstallDate)     { $_.InstallDate }            else { '' }
                installLocation = if ($_.InstallLocation) { $_.InstallLocation.Trim() } else { '' }
                uninstallString = if ($_.QuietUninstallString) { $_.QuietUninstallString } else { $_.UninstallString }
                sizeMb          = if ($_.EstimatedSize -gt 0) { [math]::Round($_.EstimatedSize / 1024) } else { 0 }
            }
        }
    }
}
$apps | Sort-Object name | ConvertTo-Json -Compress -Depth 2
"#;
    let apps = match ps::run_json(script) {
        Ok(v @ Value::Array(_)) => v,
        Ok(v @ Value::Object(_)) => json!([v]),
        Ok(Value::Null) => json!([]),
        Ok(_) => return json!({ "error": "Invalid installed-app response" }),
        Err(e) => return json!({ "error": e }),
    };
    remember_app_hives(&apps);
    json!({ "apps": apps })
}

pub fn uninstall_app(uninstall_string: String, from_hkcu: bool) -> Result<String, String> {
    // Wait inside the checked job so closing it cannot kill the uninstaller.
    //
    // Never elevate an HKCU command. Re-read HKLM here: the renderer's hive
    // flag and uninstall string are untrusted input, even after a list scan.
    if from_hkcu {
        return Err("Per-user apps must be uninstalled from Windows Settings > Apps.".into());
    }
    let listed = list_apps();
    let registrations: Vec<_> = listed["apps"]
        .as_array()
        .ok_or("Cannot verify installed applications; uninstall refused")?
        .iter()
        .filter(|app| {
            app["hive"] == "HKLM"
                && app["uninstallString"].as_str() == Some(uninstall_string.as_str())
        })
        .collect();
    if registrations.is_empty() {
        return Err("Uninstaller is not a currently registered machine-wide app.".into());
    }
    let output =
        ps::run_long(&uninstall_script(&uninstall_string)).map_err(|e| e.trim().to_string())?;
    uninstall_result(&uninstall_string, &output, || {
        registrations_removed(
            &registrations,
            |key| crate::tweaks::reg_key_exists("HKLM", key),
            list_apps,
        )
    })
}

fn registrations_removed(
    registrations: &[&Value],
    key_exists: impl Fn(&str) -> Result<bool, String>,
    list: impl FnOnce() -> Value,
) -> Result<bool, String> {
    for app in registrations {
        let key = app["uninstallKey"]
            .as_str()
            .and_then(|key| key.strip_prefix("HKEY_LOCAL_MACHINE\\"))
            .ok_or("Cannot verify the original uninstall registration")?;
        if key_exists(key)? {
            return Ok(false);
        }
    }
    // A repair or update can replace the original registration with a new one.
    removed_from_inventory(registrations, &list())
}

fn removed_from_inventory(original: &[&Value], fresh: &Value) -> Result<bool, String> {
    let current = fresh["apps"]
        .as_array()
        .ok_or("Cannot verify installed applications after uninstall")?;
    for app in original {
        let name = app["name"].as_str().ok_or("Missing application name")?;
        if current.iter().any(|entry| {
            entry["hive"] == app["hive"]
                && entry["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        }) {
            return Ok(false);
        }
    }
    Ok(true)
}

// Chromium's installer returns UNINSTALL_SUCCESSFUL = 19 and
// UNINSTALL_REQUIRES_REBOOT = 29 (chrome/installer/util/util_constants.h).
// Limit that convention to Chromium installer commands and confirm removal
// independently in HKLM.
fn uses_chromium_exit_codes(command: &str) -> bool {
    let lower = command.trim().to_ascii_lowercase();
    let Some(start) = lower.find(" --") else {
        return false;
    };
    let (exe, args) = lower.split_at(start);
    let exe = exe.trim().trim_matches('"');
    let has = |flag: &str| args.split_ascii_whitespace().any(|arg| arg == flag);
    has("--uninstall")
        && ((exe.ends_with(r"\installer\copilot_setup.exe") && has("--mscopilot"))
            || (exe.ends_with(r"\installer\setup.exe")
                && (has("--msedge") || has("--msedgewebview")))
            || (is_versioned_chromium_setup(exe) && has("--system-level")))
}

// Chrome, Brave and other Chromium browsers have no product flag, but share
// the layout <product>\Application\<a.b.c.d>\Installer\setup.exe.
fn is_versioned_chromium_setup(exe: &str) -> bool {
    let mut parts = exe.rsplit('\\');
    parts.next() == Some("setup.exe")
        && parts.next() == Some("installer")
        && parts.next().is_some_and(|version| {
            version.split('.').count() == 4 && version.split('.').all(|n| n.parse::<u32>().is_ok())
        })
        && parts.next() == Some("application")
}

fn uninstall_result(
    command: &str,
    output: &str,
    removed: impl FnOnce() -> Result<bool, String>,
) -> Result<String, String> {
    let code = output
        .trim()
        .parse::<i32>()
        .map_err(|_| "Uninstaller returned no valid exit code")?;
    match code {
        0 => Ok("Uninstaller completed".into()),
        3010 | 1641 => Ok("Uninstaller completed; Windows restart required".into()),
        19 | 29 if uses_chromium_exit_codes(command) => {
            if !removed()? {
                Err(format!("Uninstaller returned exit code {code}, but the app is still registered. Refresh the app list before retrying."))
            } else if code == 29 {
                Ok("Uninstaller completed; Windows restart required".into())
            } else {
                Ok("Uninstaller completed".into())
            }
        }
        _ => Err(format!("Uninstaller failed (exit code {code})")),
    }
}

fn uninstall_script(uninstall_string: &str) -> String {
    let quoted = ps::quote_single(uninstall_string);
    let extra_success = if uses_chromium_exit_codes(uninstall_string) {
        ",19,29"
    } else {
        ""
    };
    format!(
        r#"
$us = {quoted}
if ($us -imatch '^MsiExec') {{
    $args = ($us -ireplace '^MsiExec\.exe\s*','').Trim()
    # Switch /I (install) to /X (uninstall) just in case
    $args = $args -ireplace '^/I','/X'
    $process = Start-Process 'MsiExec.exe' -ArgumentList $args -Wait -PassThru -ErrorAction Stop
}} else {{
    # EXE uninstaller, parse quoted path + args
    if ($us -match '^"(.+?)"\s*(.*)$') {{
        $exe  = $Matches[1]
        $rest = $Matches[2]
        if ($rest) {{
            $process = Start-Process $exe -ArgumentList $rest -Wait -PassThru -ErrorAction Stop
        }} else {{
            $process = Start-Process $exe -Wait -PassThru -ErrorAction Stop
        }}
    }} else {{
        $process = Start-Process 'cmd.exe' -ArgumentList '/C',$us -Wait -PassThru -ErrorAction Stop
    }}
}}
if ($null -eq $process.ExitCode) {{ throw 'Missing uninstaller exit code' }}
if ($process.ExitCode -notin @(0,1641,3010{extra_success})) {{
    [Console]::Error.WriteLine("Uninstaller failed (exit code $($process.ExitCode))")
    exit $process.ExitCode
}}
$process.ExitCode
"#
    )
}

/// Hives each DisplayName (lower-cased) was seen in by [`list_apps`] during
/// this session: `(hklm, hkcu)`. Lets the leftover scan decide whether an
/// app is machine-wide even after its Uninstall key is already gone.
static APP_HIVES: Mutex<Option<HashMap<String, (bool, bool)>>> = Mutex::new(None);

/// Exact leftover paths a backend scan offered. `clean_leftovers` only acts
/// on these, never on arbitrary renderer-supplied paths.
static OFFERED: Mutex<Option<HashMap<String, AppTarget>>> = Mutex::new(None);

fn remember_app_hives(apps: &Value) {
    let Some(arr) = apps.as_array() else { return };
    let mut guard = APP_HIVES.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    let mut installs = INSTALLS.lock().unwrap_or_else(|e| e.into_inner());
    for app in arr {
        let Some(name) = app["name"].as_str() else {
            continue;
        };
        if app["hive"] == "HKLM" {
            let target = AppTarget {
                name: name.into(),
                publisher: app["publisher"].as_str().unwrap_or("").into(),
                location: normalized(app["installLocation"].as_str().unwrap_or("")),
            };
            if !installs.contains(&target) {
                installs.push(target);
            }
        }
        let e = map.entry(name.to_lowercase()).or_insert((false, false));
        match app["hive"].as_str() {
            Some("HKLM") => e.0 = true,
            Some("HKCU") => e.1 = true,
            _ => {}
        }
    }
}

/// HKLM leftovers are only offered for an app whose entry came from HKLM.
/// DisplayName in HKCU is user-writable: a per-user entry named like a
/// machine-wide key ("Microsoft") must never make HKLM\Software\<name>
/// deletable, so any HKCU entry with the same name also disables HKLM.
/// Unknown apps (never listed) get no HKLM leftovers.
fn hklm_leftovers_allowed(hives: Option<(bool, bool)>) -> bool {
    matches!(hives, Some((true, false)))
}

/// Names of shared/system locations directly below `Software` or a
/// user/program data root. A leftover name equal to one of these is never
/// offered, whatever DisplayName an app (possibly a spoofed HKCU entry) has.
const RESERVED_LEFTOVER_NAMES: &[&str] = &[
    "microsoft",
    "classes",
    "policies",
    "clients",
    "wow6432node",
    "registeredapplications",
    "odbc",
    "windows",
    "windows nt",
    "common files",
    "microsoft shared",
    "windowsapps",
    "modifiablewindowsapps",
    "packages",
    "windows defender",
    "windowspowershell",
    "internet explorer",
    "dotnet",
    "reference assemblies",
    "msbuild",
    "pcoptsuite",
];

/// A DisplayName is only usable as a leftover folder/key name when it is a
/// single, literal path component: no separators, no wildcard characters
/// (`* ? [ ]` would be expanded by PowerShell providers), no device/stream
/// syntax, not `.`/`..`, no trailing dot/space (Win32 strips them), and not
/// a reserved shared location.
fn leftover_name_ok(name: &str) -> bool {
    name.chars().count() >= 3
        && name.len() <= 256
        && name.trim() == name
        && !name.ends_with('.')
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\\' | '/' | ':' | '*' | '?' | '[' | ']' | '"' | '<' | '>' | '|'
                )
        })
        && !RESERVED_LEFTOVER_NAMES.contains(&name.to_lowercase().as_str())
}

/// Include hidden components and apps without an uninstall command. A partial
/// inventory cannot establish that a directory is private to the removed app.
fn leftover_inventory() -> Result<Vec<Value>, String> {
    let script = r#"
$ErrorActionPreference = 'Stop'
$apps = @(foreach ($path in @(
    'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKCU:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
)) {
    if (Test-Path -LiteralPath $path) {
        Get-ChildItem -LiteralPath $path | ForEach-Object {
            $app = Get-ItemProperty -LiteralPath $_.PSPath
            [PSCustomObject]@{
                name = ([string]$app.DisplayName).Trim()
                publisher = ([string]$app.Publisher).Trim()
                installLocation = ([string]$app.InstallLocation).Trim()
            }
        }
    }
})
ConvertTo-Json -InputObject $apps -Compress
"#;
    ps::run_json(script)?
        .as_array()
        .cloned()
        .ok_or_else(|| "Cannot verify installed applications".into())
}

fn normalized(path: &str) -> String {
    path.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn shared_target(apps: &[Value], name: &str, publisher: &str, location: &str) -> bool {
    let name = name.to_lowercase();
    let publisher = publisher.trim().to_lowercase();
    let location = normalized(location);
    let prefix = name.split_whitespace().next();
    apps.iter().any(|a| {
        let other = a["name"].as_str().unwrap_or("").to_lowercase();
        let vendor = a["publisher"].as_str().unwrap_or("").to_lowercase();
        let path = normalized(a["installLocation"].as_str().unwrap_or(""));
        other.starts_with(&name)
            || other.split_whitespace().next() == prefix
            || (!other.is_empty() && name.starts_with(&other))
            || vendor.starts_with(&name)
            || (!vendor.is_empty() && (vendor == publisher || name.starts_with(&vendor)))
            || (!location.is_empty()
                && !path.is_empty()
                && (std::path::Path::new(&path).starts_with(&location)
                    || std::path::Path::new(&location).starts_with(&path)))
    })
}

#[derive(Clone, PartialEq, Eq)]
struct AppTarget {
    name: String,
    publisher: String,
    location: String,
}

static INSTALLS: Mutex<Vec<AppTarget>> = Mutex::new(Vec::new());

fn preserve_folder(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    if !path.is_dir() || crate::diskanalyzer::is_reparse_point(path) {
        return Err("Not a regular directory".into());
    }
    let mut name = path.file_name().ok_or("Missing directory name")?.to_owned();
    name.push(format!(
        ".AD-backup-{}",
        chrono::Local::now().format("%Y%m%d_%H%M%S%6f")
    ));
    let backup = path.with_file_name(name);
    std::fs::rename(path, &backup).map_err(|e| e.to_string())?;
    Ok(backup)
}

pub fn scan_leftovers(app_name: String, publisher: String, install_location: String) -> Value {
    OFFERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .retain(|_, target| !target.name.eq_ignore_ascii_case(app_name.trim()));
    let name = app_name.trim().to_string();
    if !leftover_name_ok(&name) {
        return json!({ "leftovers": [] });
    }

    // Absence must be established by a successful live registry query.
    let apps = match leftover_inventory() {
        Ok(apps) => apps,
        Err(e) => return json!({"error":e}),
    };
    let target = AppTarget {
        name: name.clone(),
        publisher,
        location: normalized(&install_location),
    };
    if shared_target(&apps, &name, &target.publisher, &target.location) {
        return json!({"leftovers":[], "ambiguous":true});
    }
    let hives = APP_HIVES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&name.to_lowercase()).copied());
    let allow_hklm = hklm_leftovers_allowed(hives);

    let mut found: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |kind: &str, path: String| {
        if seen.insert(path.to_lowercase()) {
            found.push(json!({ "type": kind, "path": path }));
        }
    };

    // A folder name alone does not establish ownership. Require the exact
    // machine registration observed before uninstall (never a renderer hint).
    let registered = allow_hklm
        && INSTALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&target);

    // Install location (if it still exists after uninstall) and its leaf is
    // exactly the app name.
    let loc = install_location
        .trim()
        .trim_matches('"')
        .trim_end_matches('\\');
    let loc_path = std::path::Path::new(loc);
    if registered
        && loc.len() > 3
        && leftover_is_under_base(loc)
        && !crate::diskanalyzer::has_reparse_ancestor(loc_path)
        && !crate::diskanalyzer::is_reparse_point(loc_path)
        && loc_path.is_dir()
        && loc_path
            .file_name()
            .is_some_and(|leaf| leaf.to_string_lossy().eq_ignore_ascii_case(&name))
    {
        add("folder", loc.to_string());
    }

    // Registry: exact `Software\<name>` keys via the registry API.
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        let mut bases: Vec<(&str, winreg::HKEY, &str)> =
            vec![("HKCU", HKEY_CURRENT_USER, "Software")];
        if allow_hklm {
            bases.push(("HKLM", HKEY_LOCAL_MACHINE, "Software"));
            bases.push(("HKLM", HKEY_LOCAL_MACHINE, "Software\\WOW6432Node"));
        }
        for (label, hkey, sub) in bases {
            let key = format!("{sub}\\{name}");
            if RegKey::predef(hkey)
                .open_subkey_with_flags(&key, KEY_READ)
                .is_ok()
            {
                add("registry", format!("{label}:\\{key}"));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = allow_hklm;

    // Drop anything clean_leftovers would refuse so the UI only ever offers
    // cleanable leftovers, never a dead-end. The filter mirrors the
    // cleaner's predicate exactly.
    let cleanable: Vec<Value> = found.into_iter().filter(leftover_cleanable).collect();
    {
        let mut offered = OFFERED.lock().unwrap_or_else(|e| e.into_inner());
        let set = offered.get_or_insert_with(HashMap::new);
        for it in &cleanable {
            if let Some(p) = it["path"].as_str() {
                set.insert(p.to_string(), target.clone());
            }
        }
    }
    json!({ "leftovers": cleanable })
}

/// A leftover is only offered when clean_leftovers would accept it: folders
/// must live strictly under a scanned base AND not be a protected system
/// location; registry keys must pass the structural allowlist.
fn leftover_cleanable(it: &serde_json::Value) -> bool {
    let p = it["path"].as_str().unwrap_or("");
    if it["type"].as_str() == Some("folder") {
        leftover_is_under_base(p) && !crate::diskanalyzer::is_protected(std::path::Path::new(p))
    } else {
        leftover_reg_is_safe(p)
    }
}
/// Directory bases the leftover scanner enumerates (see scan_leftovers).
/// clean_leftovers refuses to touch anything outside these. Resolved without
/// the process environment: the elevated app inherits it from the caller, and
/// `ProgramFiles=C:\Users\<other>` would otherwise make another profile's
/// folders deletable. Machine folders come from HKLM (admin-writable), the
/// per-user ones from the known-folder API.
#[cfg(windows)]
fn leftover_bases() -> Vec<std::path::PathBuf> {
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let program_files = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion")
        .ok()
        .map(|k| {
            ["ProgramFilesDir", "ProgramFilesDir (x86)"]
                .iter()
                .filter_map(|v| k.get_value::<String, _>(v).ok())
                .filter(|p| !p.contains('%'))
                .map(std::path::PathBuf::from)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    [dirs::data_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
        .chain(crate::statestore::program_data_dir().ok())
        .chain(program_files)
        .collect()
}

/// Non-Windows builds (unit tests) read the same names from the environment.
#[cfg(not(windows))]
fn leftover_bases() -> Vec<std::path::PathBuf> {
    [
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .map(std::path::PathBuf::from)
    .collect()
}

/// True when `path` is a subdirectory/file strictly below one of the
/// leftover base dirs (never the base itself, never a traversal component).
fn leftover_is_under_base(path: &str) -> bool {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return false;
    }
    if p.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::CurDir
        )
    }) {
        return false;
    }
    leftover_bases()
        .iter()
        .any(|base| p != base.as_path() && p.starts_with(base))
}

/// A registry leftover path is only deletable below the bases the scanner
/// enumerates: `HKCU:\Software\…`, `HKLM:\Software\…` and
/// `HKLM:\Software\WOW6432Node\…` (at least one component below the base).
/// Wildcard characters (`* ? [ ]`) are rejected outright: PowerShell
/// providers would expand them (`Micro*` → `HKLM:\Software\Microsoft`), and
/// the first component below the base must not be a reserved shared key.
fn leftover_reg_is_safe(path: &str) -> bool {
    if path.len() > 1024 || path.contains(['*', '?', '[', ']']) {
        return false;
    }
    let rest = match path
        .strip_prefix("HKCU:\\")
        .or_else(|| path.strip_prefix("HKLM:\\"))
    {
        Some(r) => r,
        None => return false,
    };
    let comps: Vec<&str> = rest.split('\\').collect();
    if comps
        .iter()
        .any(|c| c.is_empty() || *c == "." || *c == ".." || c.chars().any(char::is_control))
    {
        return false;
    }
    if !comps[0].eq_ignore_ascii_case("software") {
        return false;
    }
    let app_idx = if comps
        .get(1)
        .map(|c| c.eq_ignore_ascii_case("wow6432node"))
        .unwrap_or(false)
    {
        2
    } else {
        1
    };
    match comps.get(app_idx) {
        Some(app) => !RESERVED_LEFTOVER_NAMES.contains(&app.to_lowercase().as_str()),
        None => false,
    }
}

/// Split a validated `HKCU:\…` / `HKLM:\…` leftover path into the
/// `(root, key_path)` form the registry API and `reg export` use.
fn split_reg_leftover(path: &str) -> Option<(&'static str, &str)> {
    if let Some(r) = path.strip_prefix("HKCU:\\") {
        Some(("HKCU", r))
    } else {
        path.strip_prefix("HKLM:\\").map(|r| ("HKLM", r))
    }
}

pub fn clean_leftovers(paths: Vec<String>) -> Result<String, String> {
    let installed = leftover_inventory()?;
    let _guard = crate::tweaks::engine_guard()?;
    let mut folders = Vec::new();
    let mut cleaned = 0usize;
    let mut errors = Vec::<String>::new();
    #[cfg(windows)]
    let mut backup: Option<crate::regclean::RegBackup> = None;

    for path in &paths {
        // Only paths a backend scan offered in this session are acted on;
        // the renderer can select among them but never add new ones.
        let offered = OFFERED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|s| s.get(path))
            .is_some_and(|target| {
                !shared_target(
                    &installed,
                    &target.name,
                    &target.publisher,
                    &target.location,
                )
            });
        if !offered {
            errors.push(format!("{path}: not offered by a leftover scan"));
            continue;
        }
        let is_reg = path.starts_with("HKCU:") || path.starts_with("HKLM:");
        if is_reg {
            // Structural allowlist: only keys the leftover scanner itself
            // could have found, no wildcard characters.
            let Some((root, key_path)) =
                split_reg_leftover(path).filter(|_| leftover_reg_is_safe(path))
            else {
                errors.push(format!("{path}: refusing unsafe registry path"));
                continue;
            };
            #[cfg(windows)]
            {
                // Export to the app's regclean backup folder first (same
                // restorable manifest format as the Registry Cleaner); no
                // export, no deletion. The delete goes through the registry
                // API: literal key names, no provider wildcard expansion.
                if backup.is_none() {
                    match crate::regclean::RegBackup::new() {
                        Ok(b) => backup = Some(b),
                        Err(e) => {
                            errors.push(format!("{path}: backup unavailable, skipped ({e})"));
                            continue;
                        }
                    }
                }
                let b = backup.as_mut().expect("backup initialised above");
                let reg_file = match b.export(root, key_path) {
                    Ok(f) => f,
                    Err(e) => {
                        errors.push(format!("{path}: backup failed, skipped ({e})"));
                        continue;
                    }
                };
                match b.remove_key(path, root, key_path, &reg_file) {
                    Ok(()) => {
                        cleaned += 1;
                    }
                    Err(e) => errors.push(format!("{path}: {e}")),
                }
            }
            #[cfg(not(windows))]
            {
                let _ = (root, key_path);
                errors.push(format!("{path}: registry cleanup is Windows only"));
            }
        } else {
            // Filesystem, same allowlist: must live under a scanned base
            // dir, must not be a protected system location, no traversal.
            if !leftover_is_under_base(path)
                || crate::diskanalyzer::is_protected(std::path::Path::new(path))
                || crate::diskanalyzer::has_reparse_ancestor(std::path::Path::new(path))
            {
                errors.push(format!("{path}: refusing unsafe path"));
                continue;
            }
            let p = std::path::Path::new(path);
            match preserve_folder(p) {
                Ok(saved) => {
                    folders.push(saved.display().to_string());
                    cleaned += 1;
                }
                Err(e) => errors.push(format!("{path}: {e}")),
            }
        }
    }

    #[cfg(windows)]
    let backup_note = match backup {
        Some(b) if b.deleted() > 0 => match b.finish() {
            Ok(p) => format!(" (registry backup: {p})"),
            Err(e) => {
                errors.push(format!("registry backup manifest: {e}"));
                String::new()
            }
        },
        _ => String::new(),
    };
    #[cfg(not(windows))]
    let backup_note = String::new();

    let backup_note = if folders.is_empty() {
        backup_note
    } else {
        format!("{backup_note} (folder backups: {})", folders.join(", "))
    };
    if errors.is_empty() {
        Ok(format!("{cleaned} items removed{backup_note}"))
    } else {
        Err(format!(
            "{cleaned} removed, {} failed: {}{backup_note}",
            errors.len(),
            errors.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        hklm_leftovers_allowed, leftover_is_under_base, leftover_name_ok, leftover_reg_is_safe,
        split_reg_leftover,
    };
    use std::path::PathBuf;

    #[test]
    fn rejects_shared_leftovers_and_keeps_private_directory_contents() {
        let shared = |app| super::shared_target(&[app], "Adobe", "Adobe Inc.", r"C:\Apps\Adobe");
        assert!(shared(serde_json::json!({"name":"Adobe Photoshop"})));
        assert!(super::shared_target(
            &[serde_json::json!({"name":"Adobe Photoshop"})],
            "Adobe Acrobat",
            "",
            ""
        ));
        assert!(shared(serde_json::json!({"publisher":"Adobe Inc."})));
        assert!(shared(
            serde_json::json!({"installLocation":"C:/Apps/ADOBE/Reader"})
        ));
        assert!(!shared(
            serde_json::json!({"name":"Example","installLocation":"C:/Apps/Other"})
        ));
        let dir = std::env::temp_dir().join(format!("leftover-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("settings"), "saved").unwrap();
        let saved = super::preserve_folder(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(saved.join("settings")).unwrap(),
            "saved"
        );
        std::fs::remove_file(saved.join("settings")).unwrap();
        std::fs::remove_dir(saved).unwrap();
    }

    #[test]
    fn reg_leftovers_only_below_scanned_bases() {
        assert!(leftover_reg_is_safe(r"HKCU:\Software\MyApp"));
        assert!(leftover_reg_is_safe(r"HKCU:\Software\MyApp\Sub"));
        assert!(leftover_reg_is_safe(r"HKLM:\Software\MyApp"));
        assert!(leftover_reg_is_safe(r"HKLM:\Software\WOW6432Node\MyApp"));
        // bases themselves, never deletable
        assert!(!leftover_reg_is_safe(r"HKCU:\Software"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\WOW6432Node"));
        // wrong hives / prefixes / traversal / empty segments
        assert!(!leftover_reg_is_safe(r"HKCR:\Software\X"));
        assert!(!leftover_reg_is_safe(r"HKEY_LOCAL_MACHINE:\Software\X"));
        assert!(!leftover_reg_is_safe(r"HKCU:\Windows\X"));
        assert!(!leftover_reg_is_safe(r"HKCU:\Software\..\Windows"));
        assert!(!leftover_reg_is_safe(r"HKCU:\Software\MyApp\"));
        assert!(!leftover_reg_is_safe(r"HKCU:\Software\My App\..\System"));
        assert!(!leftover_reg_is_safe(
            &("HKCU:\\Software\\".to_string() + &"A".repeat(1200))
        ));
    }

    #[test]
    fn reg_leftovers_reject_wildcards_and_reserved_keys() {
        // `Micro*` resolved to HKLM:\Software\Microsoft via provider globbing.
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\Micro*"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\Micro?oft"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\[M]icrosoft"));
        assert!(!leftover_reg_is_safe(r"HKCU:\Software\App]"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\Microsoft"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\microsoft\Windows"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\Classes"));
        assert!(!leftover_reg_is_safe(r"HKLM:\Software\Policies"));
        assert!(!leftover_reg_is_safe(
            r"HKLM:\Software\WOW6432Node\Microsoft"
        ));
        assert!(!leftover_reg_is_safe("HKCU:\\Software\\a\u{0}b"));
        assert!(leftover_reg_is_safe(r"HKLM:\Software\Microsoft Edge Tools"));
    }

    #[test]
    fn reg_leftover_split() {
        assert_eq!(
            split_reg_leftover(r"HKCU:\Software\App"),
            Some(("HKCU", r"Software\App"))
        );
        assert_eq!(
            split_reg_leftover(r"HKLM:\Software\WOW6432Node\App"),
            Some(("HKLM", r"Software\WOW6432Node\App"))
        );
        assert_eq!(split_reg_leftover(r"HKCR:\x"), None);
    }

    #[test]
    fn leftover_names_are_single_literal_components() {
        assert!(leftover_name_ok("Discord"));
        assert!(leftover_name_ok("Mozilla Firefox"));
        assert!(leftover_name_ok("Müller Tool"));
        for bad in [
            "",
            "ab",
            "Micro*",
            "App?",
            "[App]",
            r"a\b",
            "a/b",
            "C:x",
            "..",
            "App.",
            " App",
            "App ",
            "Microsoft",
            "WOW6432Node",
            "Common Files",
            "a|b",
            "a\nb",
        ] {
            assert!(!leftover_name_ok(bad), "should reject {bad:?}");
        }
    }

    #[test]
    fn hklm_leftovers_only_for_machine_wide_apps() {
        assert!(hklm_leftovers_allowed(Some((true, false))));
        // A same-named HKCU entry (user-writable) disables HKLM leftovers.
        assert!(!hklm_leftovers_allowed(Some((true, true))));
        assert!(!hklm_leftovers_allowed(Some((false, true))));
        assert!(!hklm_leftovers_allowed(None));
    }

    #[test]
    fn fs_leftovers_only_under_base_dirs() {
        // Linux: bases come from the environment; Windows: from the known
        // folders / HKLM (the environment is ignored there).
        #[cfg(not(windows))]
        let tmp = {
            let base = std::env::temp_dir().join("adho-leftover-test-base");
            std::fs::create_dir_all(&base).unwrap();
            std::env::set_var("LOCALAPPDATA", &base);
            base
        };
        let base = super::leftover_bases()
            .into_iter()
            .next()
            .expect("at least one base");

        assert!(leftover_is_under_base(base.join("MyApp").to_str().unwrap()));
        // the base itself and outside paths are rejected
        assert!(!leftover_is_under_base(base.to_str().unwrap()));
        #[cfg(not(windows))]
        assert!(!leftover_is_under_base("/etc"));
        #[cfg(windows)]
        assert!(!leftover_is_under_base(r"C:\Windows\System32\drivers"));
        let escaped = PathBuf::from(format!("{}\\..\\escape", base.display()));
        assert!(!leftover_is_under_base(escaped.to_str().unwrap()));

        #[cfg(not(windows))]
        {
            std::env::remove_var("LOCALAPPDATA");
            std::fs::remove_dir_all(&tmp).unwrap();
        }
    }
    #[cfg(windows)]
    #[test]
    fn uninstall_waits_and_propagates_completion_codes() {
        for command in [
            r#"MsiExec.exe /I{00000000-0000-0000-0000-000000000000}"#,
            r#""C:\Program Files\Example\uninstall.exe""#,
            r#""C:\Example\uninstall.exe" /quiet"#,
            r#"C:\Example\uninstall.exe /quiet"#,
        ] {
            let mock = r#"
function Start-Process {
    [CmdletBinding()]
    param($FilePath, $ArgumentList, [switch]$Wait, [switch]$PassThru)
    if (-not $Wait -or -not $PassThru) { throw 'Uninstaller must be awaited' }
    [pscustomobject]@{ ExitCode = 0 }
}
"#;
            let output =
                crate::ps::run(&format!("{mock}\n{}", super::uninstall_script(command))).unwrap();
            assert_eq!(
                super::uninstall_result(command, &output, || panic!("unexpected lookup")).unwrap(),
                "Uninstaller completed"
            );
        }
        for (code, ok) in [
            (19, false),
            (1603, false),
            (1602, false),
            (3010, true),
            (1641, true),
        ] {
            let mock =
                format!("function Start-Process {{ [pscustomobject]@{{ ExitCode = {code} }} }}");
            let result = crate::ps::run(&format!(
                "{mock}\n{}",
                super::uninstall_script("example.exe")
            ))
            .and_then(|output| {
                super::uninstall_result("example.exe", &output, || panic!("unexpected lookup"))
            });
            assert_eq!(result.is_ok(), ok, "{code}: {result:?}");
            if ok {
                assert!(result.unwrap().contains("restart required"));
            } else {
                assert_eq!(
                    result.unwrap_err().trim(),
                    format!("Uninstaller failed (exit code {code})")
                );
            }
        }
    }

    #[test]
    fn a_replaced_registration_is_not_a_confirmed_removal() {
        use serde_json::json;
        let old = json!({"name":"Copilot","hive":"HKLM","uninstallKey":"original","version":"1"});
        let replacement =
            json!({"apps":[{"name":"COPILOT","hive":"HKLM","uninstallKey":"new","version":"2"}]});
        assert!(!super::removed_from_inventory(&[&old], &replacement).unwrap());
        assert!(super::removed_from_inventory(
            &[&old],
            &json!({"apps":[{"name":"Microsoft Edge","hive":"HKLM"},{"name":"Copilot","hive":"HKCU"}]})
        )
        .unwrap());
        assert!(super::removed_from_inventory(&[&old], &json!({"error":"denied"})).is_err());
    }

    #[test]
    fn removal_check_reads_every_original_key_and_the_fresh_list() {
        use serde_json::json;
        let app = |key: &str| json!({"name":"Google Chrome","hive":"HKLM","uninstallKey":key});
        let a = app(r"HKEY_LOCAL_MACHINE\SOFTWARE\Uninstall\A");
        let b = app(r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Uninstall\B");
        let empty = || json!({"apps":[]});
        let gone = |_: &str| Ok(false);

        assert!(super::registrations_removed(&[&a, &b], gone, empty).unwrap());
        assert!(!super::registrations_removed(
            &[&a, &b],
            |key| Ok(key == r"SOFTWARE\WOW6432Node\Uninstall\B"),
            || panic!("list is not needed while a key exists"),
        )
        .unwrap());
        assert!(
            !super::registrations_removed(&[&a], gone, || json!({"apps":[b.clone()]})).unwrap()
        );
        assert!(
            super::registrations_removed(&[&a], |_| Err("access denied".into()), empty).is_err()
        );
        assert!(super::registrations_removed(&[&a], gone, || json!({"error":"x"})).is_err());
        let foreign = app(r"HKEY_CURRENT_USER\SOFTWARE\Uninstall\A");
        assert!(super::registrations_removed(&[&foreign], gone, empty).is_err());
    }

    #[test]
    fn chromium_browsers_share_the_confirmed_exit_codes() {
        let chrome = r#""C:\Program Files\Google\Chrome\Application\143.0.7499.41\Installer\setup.exe" --uninstall --channel=stable --system-level --verbose-logging"#;
        for command in [
            chrome,
            r#""C:\Program Files\BraveSoftware\Brave-Browser\Application\143.1.85.111\Installer\setup.exe" --uninstall --system-level"#,
            r#""C:\Program Files (x86)\Microsoft\Edge\Application\159.0.4402.72\Installer\setup.exe" --uninstall --msedge --channel=stable --system-level --verbose-logging"#,
            r#""C:\Program Files (x86)\Microsoft\EdgeWebView\Application\159.0.4402.72\Installer\setup.exe" --uninstall --msedgewebview --system-level --verbose-logging"#,
        ] {
            assert_eq!(
                super::uninstall_result(command, "19", || Ok(true)).unwrap(),
                "Uninstaller completed"
            );
            assert!(super::uninstall_result(command, "29", || Ok(true))
                .unwrap()
                .contains("restart required"));
            for code in ["19", "29"] {
                assert!(super::uninstall_result(command, code, || Ok(false)).is_err());
            }
            assert!(super::uninstall_script(command).contains("@(0,1641,3010,19,29)"));
        }
        for command in [
            chrome.replace("--uninstall", "--install"),
            chrome.replace("--system-level", ""),
            chrome.replace("143.0.7499.41", "current"),
            chrome.replace(r"\Application\", r"\Other\"),
            chrome.replace("setup.exe", "other.exe"),
        ] {
            assert!(
                super::uninstall_result(&command, "19", || panic!("unexpected lookup")).is_err(),
                "{command}"
            );
        }
    }

    #[test]
    fn copilot_exit_19_requires_confirmed_removal() {
        let command = r#""C:\Program Files (x86)\Microsoft\Copilot\Application\159.0.4402.72\Installer\copilot_setup.exe" --uninstall --mscopilot --channel=stable --system-level --verbose-logging"#;
        assert_eq!(
            super::uninstall_result(command, "19\r\n", || Ok(true)).unwrap(),
            "Uninstaller completed"
        );
        assert!(super::uninstall_result(command, "19", || Ok(false))
            .unwrap_err()
            .contains("still registered"));
        assert_eq!(
            super::uninstall_result(command, "19", || Err("access denied".into())).unwrap_err(),
            "access denied"
        );
        for invalid in [
            command.replace("--mscopilot", "--mscopilot-other"),
            command.replace("--mscopilot", "mscopilot"),
            command.replace("--uninstall", "--install"),
            command.replace("copilot_setup.exe", "other.exe"),
        ] {
            assert!(super::uninstall_result(&invalid, "19", || Ok(true)).is_err());
        }
        for code in ["20", "21", "", "invalid"] {
            assert!(
                super::uninstall_result(command, code, || panic!("unexpected lookup")).is_err()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn copilot_uninstaller_code_survives_powershell_without_an_error_dump() {
        let command = r#""C:\Fixture\Installer\copilot_setup.exe" --uninstall --mscopilot"#;
        let mock = r#"
function Start-Process {
    [CmdletBinding()]
    param($FilePath, $ArgumentList, [switch]$Wait, [switch]$PassThru)
    if ($FilePath -ne 'C:\Fixture\Installer\copilot_setup.exe' -or
        $ArgumentList -ne '--uninstall --mscopilot' -or !$Wait -or !$PassThru) {
        throw 'Unexpected uninstall request'
    }
    [pscustomobject]@{ ExitCode = 19 }
}
"#;
        let output =
            crate::ps::run(&format!("{mock}\n{}", super::uninstall_script(command))).unwrap();
        assert_eq!(output.trim(), "19");
        assert_eq!(
            super::uninstall_result(command, &output, || Ok(true)).unwrap(),
            "Uninstaller completed"
        );
    }
}
