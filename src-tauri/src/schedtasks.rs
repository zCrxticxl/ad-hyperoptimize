//! Scheduled Tasks Manager.
//! Lists all Windows Scheduled Tasks and lets the user enable/disable them.
//! Includes a curated list of known background/telemetry tasks with descriptions.

use serde_json::{json, Value};
use std::collections::HashMap;

/// (task_path_lowercase, task_name_lowercase) → reason string.
fn bloat_catalog() -> HashMap<(String, String), &'static str> {
    let entries: &[(&str, &str, &str)] = &[
        // Application Experience
        ("\\microsoft\\windows\\application experience\\", "microsoft compatibility appraiser",
            "Sends app compatibility telemetry to Microsoft. Runs daily and generates disk I/O."),
        // Name used by current Windows 11 builds.
        ("\\microsoft\\windows\\application experience\\", "microsoft compatibility appraiser exp",
            "Collects program telemetry for Microsoft and generates disk I/O."),
        ("\\microsoft\\windows\\sustainability\\", "sustainabilitytelemetry",
            "Sends telemetry events about energy use and sustainability features."),
        ("\\microsoft\\windows\\flighting\\featureconfig\\", "usagedatareporting",
            "Regularly reports which Windows features are used."),
        ("\\microsoft\\windows\\application experience\\", "programdataupdater",
            "Updates the appcompat telemetry database, pure data collection for Microsoft."),
        ("\\microsoft\\windows\\application experience\\", "startupapptask",
            "Scans startup programs for Microsoft analysis after login."),
        // CEIP
        ("\\microsoft\\windows\\customer experience improvement program\\", "consolidator",
            "CEIP telemetry: Sends system usage data to Microsoft. Runs hourly."),
        ("\\microsoft\\windows\\customer experience improvement program\\", "usbceip",
            "Sends USB device data as part of the Customer Experience Improvement Program."),
        // Disk
        ("\\microsoft\\windows\\diskfootprint\\", "diagnostics",
            "Profiles disk I/O patterns in the background, generates load with no user benefit."),
        // WinSAT
        ("\\microsoft\\windows\\maintenance\\", "winsat",
            "Windows System Assessment Tool, runs benchmarks in the background and generates CPU/disk load."),
        // Maps
        ("\\microsoft\\windows\\maps\\", "mapsupdatetask",
            "Automatically downloads offline map updates for the Windows Maps app."),
        ("\\microsoft\\windows\\maps\\", "mapstoasttask",
            "Sends notifications from the Windows Maps app."),
        // NetTrace
        ("\\microsoft\\windows\\nettrace\\", "gathernetworkinfo",
            "Collects detailed network diagnostic data, background overhead with no discernible benefit."),
        // WER
        ("\\microsoft\\windows\\windows error reporting\\", "queuereporting",
            "Sends queued error reports to Microsoft. Unnecessary when Windows Error Reporting is disabled."),
        // PushToInstall
        ("\\microsoft\\windows\\pushtoinstall\\", "logincheck",
            "Checks Push-to-Install Store tasks at login, irrelevant for non-enterprise."),
        // Device Census
        ("\\microsoft\\windows\\device information\\", "device",
            "Sends detailed device inventory data to Microsoft (Device Census)."),
        ("\\microsoft\\windows\\device information\\", "device user",
            "Sends user-related device data to Microsoft."),
        // Siuf tasks were removed from Windows 11 25H2; still present on Windows 10 and 24H2.
        ("\\microsoft\\windows\\feedback\\siuf\\", "dmclient",
            "Feedback/telemetry client task (Siuf): uploads user feedback diagnostics in the background."),
        ("\\microsoft\\windows\\feedback\\siuf\\", "dmclientonscenariodownload",
            "Feedback/telemetry client task (Siuf, scenario download): downloads feedback-scenario payloads."),
    ];

    entries
        .iter()
        .map(|(p, n, r)| ((p.to_string(), n.to_string()), *r))
        .collect()
}

pub fn list() -> Value {
    let catalog = bloat_catalog();

    let script = r#"
# One connection to the task service; Get-ScheduledTaskInfo would ask again
# for every single task.
$service = New-Object -ComObject Schedule.Service -ErrorAction Stop
$service.Connect()
$states = @('Unknown', 'Disabled', 'Queued', 'Ready', 'Running')
$folders = New-Object System.Collections.Queue
$folders.Enqueue($service.GetFolder('\'))
$tasks = while ($folders.Count) {
    $folder = $folders.Dequeue()
    try { foreach ($f in $folder.GetFolders(0)) { $folders.Enqueue($f) } } catch { }
    $path = $folder.Path.TrimEnd('\') + '\'
    # 1 = include hidden tasks
    foreach ($t in $folder.GetTasks(1)) {
        $created = $null; $lastRun = $null; $nextRun = $null; $author = ""; $exec = ""
        try {
            $info = $t.Definition.RegistrationInfo
            $author = "$($info.Author)"
            if ($info.Date) { $created = [datetime]::Parse($info.Date).ToUniversalTime().ToString("o") }
        } catch { }
        # "Never" is reported as a date in 1899 or 1999.
        try { if ($t.LastRunTime.Year -gt 1999) { $lastRun = $t.LastRunTime.ToUniversalTime().ToString("o") } } catch { }
        try { if ($t.NextRunTime.Year -gt 1999) { $nextRun = $t.NextRunTime.ToUniversalTime().ToString("o") } } catch { }
        try { $exec = "$($t.Definition.Actions.Item(1).Path)" } catch { }
        [PSCustomObject]@{
            Path    = $path
            Name    = $t.Name
            State   = $states[$t.State]
            Author  = $author
            Created = $created
            LastRun = $lastRun
            NextRun = $nextRun
            Exec    = $exec
        }
    }
}
$tasks | ConvertTo-Json -Compress -Depth 2
"#;

    let raw = match crate::ps::run(script) {
        Ok(s) => s,
        Err(e) => return json!({ "error": e, "tasks": [] }),
    };

    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return json!({ "tasks": [] });
    }

    let parsed: Vec<Value> = match serde_json::from_str(trimmed) {
        Ok(Value::Array(v)) => v,
        Ok(single @ Value::Object(_)) => vec![single],
        _ => return json!({ "error": "parse error", "tasks": [] }),
    };

    let tasks: Vec<Value> = parsed
        .into_iter()
        .filter_map(|t| {
            let path = t["Path"].as_str()?.to_string();
            let name = t["Name"].as_str()?.to_string();
            let state = t["State"].as_str().unwrap_or("Unknown").to_string();
            let key = (path.to_lowercase(), name.to_lowercase());
            let reason = catalog.get(&key).copied().unwrap_or("");
            let is_bloat = !reason.is_empty();
            let enabled = matches!(state.as_str(), "Ready" | "Running" | "Queued");
            // All inbox Windows tasks live under \Microsoft\; anything else
            // (vendor folders or root-level entries) is third-party installed.
            let origin = if path.to_lowercase().starts_with("\\microsoft\\") {
                "windows"
            } else {
                "thirdparty"
            };
            Some(json!({
                "path":    path,
                "name":    name,
                "state":   state,
                "enabled": enabled,
                "isBloat": is_bloat,
                "reason":  reason,
                "origin":  origin,
                "author":  t["Author"].as_str().unwrap_or(""),
                "created": t["Created"].as_str(),
                "lastRun": t["LastRun"].as_str(),
                "nextRun": t["NextRun"].as_str(),
                "exec":    t["Exec"].as_str().unwrap_or(""),
            }))
        })
        .collect();

    let bloat_count = tasks
        .iter()
        .filter(|t| t["isBloat"].as_bool().unwrap_or(false))
        .count();
    json!({ "tasks": tasks, "bloatCount": bloat_count })
}

/// Validate a task path or name that is embedded in single-quoted PS strings.
/// Rejects quote/expansion characters (is_safe_ident), wildcards, and the
/// typographic quotes U+2018..=U+201F, which PowerShell's tokenizer treats as
/// real quote delimiters (a name containing U+2019 would otherwise close the
/// surrounding '...' literal and inject script).
pub(crate) fn is_valid_task_ident(s: &str) -> bool {
    crate::ps::is_safe_ident(s)
        && !s.contains(['*', '?', '[', ']'])
        && !s.chars().any(|c| ('\u{2018}'..='\u{201F}').contains(&c))
}

pub fn toggle(path: String, name: String, enable: bool) -> Result<Value, String> {
    toggle_locked(path, name, enable, &crate::tweaks::engine_guard()?)
}

pub(crate) fn toggle_locked(
    path: String,
    name: String,
    enable: bool,
    _engine: &crate::tweaks::EngineGuard,
) -> Result<Value, String> {
    if !crate::ps::is_admin() {
        return Err("Changing scheduled tasks requires administrator rights.".into());
    }
    // Path/name are embedded in single-quoted PS strings and come from the
    // renderer, reject anything that could terminate the quotes.
    // Task paths/names never contain wildcards; blocking them here keeps
    // wildcard-expanding cmdlets (Test-Path, schtasks quoting) safe.
    if !is_valid_task_ident(&path) || !is_valid_task_ident(&name) {
        return Err("Invalid task path or name".into());
    }
    let query = format!(
        "(Get-ScheduledTask -TaskPath '{path}' -TaskName '{name}' -ErrorAction Stop).State.ToString()"
    );
    let previous = crate::ps::run(&query)?;
    let previously_enabled = previous.trim() != "Disabled";
    if previously_enabled == enable {
        return Ok(json!({ "name": name, "path": path, "enabled": enable, "alreadySet": true }));
    }
    let action = if enable {
        "Enable-ScheduledTask"
    } else {
        "Disable-ScheduledTask"
    };
    let undo = if enable {
        "Disable-ScheduledTask"
    } else {
        "Enable-ScheduledTask"
    };
    let apply_script =
        format!("{action} -TaskPath '{path}' -TaskName '{name}' -ErrorAction Stop | Out-Null");
    let revert_script = format!(
        "powershell -Command {undo} -TaskPath '{path}' -TaskName '{name}' -ErrorAction Stop | Out-Null"
    );
    let entry_id = crate::safety::append_entry(crate::safety::JournalEntry {
        id: format!("task-{}", chrono::Local::now().format("%Y%m%d%H%M%S%6f")),
        tweak_id: format!("task:{path}{name}"),
        tweak_name: format!("Scheduled task: {name}"),
        origin: None,
        session: None,
        time: chrono::Local::now().to_rfc3339(),
        items: vec![crate::safety::ChangeItem::Command {
            applied: format!("powershell -Command {apply_script}"),
            revert: revert_script,
        }],
        reverted: false,
        backup_files: vec![],
        completed: false,
        attempted: 1,
        reverted_items: 0,
        untrusted: false,
    })?;
    let result = crate::ps::run(&apply_script).and_then(|_| {
        let state = crate::ps::run(&query)?;
        if (state.trim() != "Disabled") == enable {
            Ok(())
        } else {
            Err(format!("Scheduled task {name} did not change state"))
        }
    });
    if let Err(error) = result {
        // Typical: access denied for tasks owned by SYSTEM/TrustedInstaller.
        // Unchanged state: close the entry (nothing to undo, nothing
        // unfinished); otherwise restore the previous state.
        let unchanged = crate::ps::run(&query)
            .is_ok_and(|now| (now.trim() != "Disabled") == previously_enabled);
        let closed = if unchanged {
            crate::safety::with_journal(|entries| {
                if let Some(entry) = entries.iter_mut().find(|entry| entry.id == entry_id) {
                    entry.reverted = true;
                }
                Ok(())
            })
            .map(|_| ())
        } else {
            crate::tweaks::revert_entry_locked(&entry_id, _engine).map(|_| ())
        };
        return Err(match closed {
            Ok(()) => format!("The task was not changed: {error}"),
            Err(re) => format!(
                "The task change failed: {error}; restoring it was incomplete ({re}); restore token: {entry_id}"
            ),
        });
    }
    crate::safety::with_journal(|entries| {
        let entry = entries
            .iter_mut()
            .find(|entry| entry.id == entry_id)
            .ok_or("Scheduled task journal entry missing")?;
        entry.completed = true;
        Ok(())
    })?;
    Ok(json!({ "name": name, "path": path, "enabled": enable, "entryId": entry_id }))
}

#[cfg(test)]
mod tests {
    use super::{bloat_catalog, is_valid_task_ident};

    #[test]
    fn task_ident_rejects_quotes_wildcards_and_smart_quotes() {
        assert!(is_valid_task_ident("\\Microsoft\\Windows\\Maps\\"));
        assert!(is_valid_task_ident("MapsUpdateTask"));
        for bad in [
            "a'b",
            "a\"b",
            "a$b",
            "a`b",
            "a*b",
            "a?b",
            "a[b",
            "a]b",
            "",
            "a\u{2018}b",
            "a\u{2019}; calc; \u{2018}b",
            "a\u{201A}b",
            "a\u{201B}b",
            "a\u{201C}b",
            "a\u{201D}b",
            "a\u{201E}b",
            "a\u{201F}b",
        ] {
            assert!(!is_valid_task_ident(bad), "{bad:?}");
        }
        assert!(is_valid_task_ident("a\u{2014}b"));
    }

    #[test]
    fn both_names_of_the_compatibility_appraiser_are_known() {
        let catalog = bloat_catalog();
        for name in [
            "microsoft compatibility appraiser",
            "microsoft compatibility appraiser exp",
        ] {
            let key = (
                "\\microsoft\\windows\\application experience\\".to_string(),
                name.to_string(),
            );
            assert!(catalog.contains_key(&key), "{name}");
        }
    }

    #[test]
    fn update_and_license_tasks_are_not_bloat_candidates() {
        let names = [
            "scheduled start",
            "automatic app update",
            "license validation",
            "licenseacquisition",
            "automatic-device-join",
        ];
        assert!(!bloat_catalog()
            .keys()
            .any(|(_, name)| names.contains(&name.as_str())));
    }
}
