//! Security & anomaly inspection. Mostly read-only (Defender/firewall/
//! autoruns/hosts surfacing), but unsigned drivers can be disabled or
//! removed directly via pnputil.exe (see disable/enable/remove_unsigned_driver).

use crate::ps;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

fn sec(script: &str) -> Value {
    ps::run_json(script).unwrap_or_else(|e| json!({ "error": e.trim() }))
}

pub fn scan() -> Value {
    type Section = (&'static str, fn() -> Value);
    const SECTIONS: &[Section] = &[
        ("defender", || {
            sec(
            // MAPSReporting (cloud-delivered protection) is a preference, not a
            // status field: it only exists on Get-MpPreference.
            "$s = Get-MpComputerStatus -ErrorAction Stop | Select-Object AMServiceEnabled,RealTimeProtectionEnabled,AntivirusEnabled,AntivirusSignatureLastUpdated,QuickScanEndTime,IsTamperProtected; $s | Add-Member -NotePropertyName MAPSReporting -NotePropertyValue ((Get-MpPreference -ErrorAction SilentlyContinue).MAPSReporting) -Force; $s"
        )
        }),
        ("firewall", || {
            sec(
            // Enabled and the actions are enums (GpoBoolean, Action), which
            // Windows PowerShell's ConvertTo-Json writes as numbers; the UI
            // expects a boolean and readable action names.
            "Get-NetFirewallProfile -ErrorAction Stop | Select-Object Name,@{n='Enabled';e={[string]$_.Enabled -eq 'True'}},@{n='DefaultInboundAction';e={[string]$_.DefaultInboundAction}},@{n='DefaultOutboundAction';e={[string]$_.DefaultOutboundAction}}"
        )
        }),
        ("unsigned_drivers", || unsigned_drivers()),
        ("autoruns", || autoruns()),
        ("hosts", || hosts_entries(false)),
        ("suspicious_processes", || {
            sec(
            // Userland processes running from Temp/AppData\\Local\\Temp, classic persistence red flag.
            "Get-CimInstance Win32_Process -ErrorAction Stop | Where-Object { $_.ExecutablePath -match '\\\\Temp\\\\|\\\\AppData\\\\Local\\\\Temp' } | Select-Object Name,ProcessId,ExecutablePath"
        )
        }),
        ("uac", || {
            sec(
            "Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System' | Select-Object EnableLUA,ConsentPromptBehaviorAdmin"
        )
        }),
        ("secure_boot", || {
            match ps::run("Confirm-SecureBootUEFI -ErrorAction Stop") {
                Ok(s) => json!(s.trim().eq_ignore_ascii_case("true")),
                Err(_) => json!("unavailable (legacy BIOS or non-admin)"),
            }
        }),
    ];
    let results = ps::parallel(SECTIONS, |(_, read)| read());
    let mut out = json!({});
    for ((name, _), result) in SECTIONS.iter().zip(results) {
        out[*name] = result;
    }
    out
}

fn unsigned_drivers() -> Value {
    // Win32_PnPSignedDriver.DeviceID is the PnP *device instance ID* (e.g.
    // "PCI\VEN_10DE&DEV_...\4&1a2b3c4d&0&0008"), unlike driverquery's
    // DeviceName, this uniquely identifies one physical/virtual device, which
    // is required to safely target disable/remove actions at exactly the
    // flagged device and nothing else.
    let script = r#"
Get-CimInstance Win32_PnPSignedDriver -ErrorAction Stop |
    Where-Object { $_.IsSigned -eq $false -and $_.DeviceID } |
    Select-Object DeviceName, DeviceID, Manufacturer, DeviceClass |
    Sort-Object DeviceName
"#;
    let to_item = |d: &Value| {
        json!({
            "device": d["DeviceName"].as_str().unwrap_or("Unknown driver"),
            "manufacturer": d["Manufacturer"].as_str().unwrap_or(""),
            "deviceClass": d["DeviceClass"].as_str().unwrap_or(""),
            "deviceId": d["DeviceID"].as_str().unwrap_or(""),
        })
    };
    match ps::run_json(script) {
        Ok(Value::Array(arr)) => {
            let items: Vec<Value> = arr.iter().map(to_item).collect();
            json!({ "count": items.len(), "items": items })
        }
        Ok(v @ Value::Object(_)) => json!({ "count": 1, "items": [to_item(&v)] }),
        Ok(_) => json!({ "count": 0, "items": [] }),
        Err(e) => json!({ "error": e.trim() }),
    }
}

/// Run pnputil.exe directly (no shell/string interpolation, args go straight
/// to argv, so a device ID containing `&`/`\`/spaces can't break out or
/// inject anything). Treats reboot-pending exit codes as success.
fn pnputil(args: &[&str]) -> Result<String, String> {
    // exec_capture: long timeout + whole-tree kill on timeout; pnputil driver
    // ops (scan/delete) legitimately take minutes.
    let (status, stdout, stderr) = crate::ps::exec_capture("pnputil.exe", args)?;
    let code = status.code().unwrap_or(-1);
    let stdout = stdout.trim().to_string();
    match code {
        0 => Ok(if stdout.is_empty() {
            "Done.".into()
        } else {
            stdout
        }),
        3010 | 1641 => Ok(format!(
            "{} (restart required to finish)",
            if stdout.is_empty() { "Done." } else { &stdout }
        )),
        _ => {
            let stderr = stderr.trim().to_string();
            Err(if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("pnputil exited with code {code}")
            })
        }
    }
}

fn require_device_id(device_id: &str) -> Result<(), String> {
    if device_id.trim().is_empty() {
        Err("Missing device instance ID".into())
    } else {
        Ok(())
    }
}

/// True when `device_id` is one of the unsigned drivers in `scan` (the
/// `unsigned_drivers()` result). The renderer only selects: disabling or
/// removing any other device (e.g. the boot disk controller) is refused.
fn is_flagged_unsigned(scan: &Value, device_id: &str) -> bool {
    scan["items"].as_array().is_some_and(|items| {
        items.iter().any(|d| {
            d["deviceId"]
                .as_str()
                .is_some_and(|id| id.eq_ignore_ascii_case(device_id))
        })
    })
}

fn require_flagged_unsigned(device_id: &str) -> Result<(), String> {
    require_device_id(device_id)?;
    if is_flagged_unsigned(&unsigned_drivers(), device_id) {
        Ok(())
    } else {
        Err("This device is not an unsigned driver in a fresh scan; nothing was changed.".into())
    }
}

/// Reversible: device stays installed but stops loading/binding. Safe first
/// step, can be undone with enable_unsigned_driver.
pub fn disable_unsigned_driver(device_id: String) -> Result<String, String> {
    require_flagged_unsigned(&device_id)?;
    pnputil(&["/disable-device", &device_id])
}

/// Undo for disable_unsigned_driver.
pub fn enable_unsigned_driver(device_id: String) -> Result<String, String> {
    require_device_id(&device_id)?;
    pnputil(&["/enable-device", &device_id])
}

/// Uninstalls the device + driver package. If the hardware is still
/// physically/logically present, Windows PnP will typically re-enumerate and
/// reinstall a driver for it (on its own or after a rescan/reboot), this is
/// the same "repair by reinstall" path Device Manager's own Uninstall-device
/// button uses, not a guaranteed permanent removal.
pub fn remove_unsigned_driver(device_id: String) -> Result<String, String> {
    require_flagged_unsigned(&device_id)?;
    pnputil(&["/remove-device", &device_id])
}

/// Keep the scan request inside the bounded command lifetime. A nested
/// Start-Process would be killed when the outer command's job closes.
pub fn defender_quick_scan() -> Result<String, String> {
    ps::run_long("Start-MpScan -ScanType QuickScan -ErrorAction Stop")
        .map(|_| {
            "Defender Quick Scan command completed. Check Windows Security for findings.".into()
        })
        .map_err(|error| {
            format!(
                "Defender Quick Scan: {error}. Check Windows Security for the current scan status."
            )
        })
}

fn autoruns() -> Value {
    json!({
        "hklm_run": sec("Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run' -ErrorAction Stop | Select-Object * -ExcludeProperty PS*"),
        "hkcu_run": sec("Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run' -ErrorAction Stop | Select-Object * -ExcludeProperty PS*"),
        "startup_folder": sec("Get-ChildItem ([Environment]::GetFolderPath('Startup')) -ErrorAction Stop | Select-Object Name,FullName"),
        "tasks_nonms": sec("Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\\Microsoft\\*' } | Select-Object -First 60 TaskName,TaskPath,@{n='State';e={$_.State.ToString()}}"),
        "winlogon_shell": sec("Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' | Select-Object Shell,Userinit"),
    })
}

const HO_PREFIX: &str = "# [ADHYPER] ";

/// From the Windows API, never `%WINDIR%`: the elevated app inherits the
/// caller's environment, and a redirected path would make it read and
/// overwrite (through a planted junction) a file of the caller's choice.
fn hosts_path() -> String {
    format!("{}\\drivers\\etc\\hosts", crate::ps::system_dir())
}

fn hosts_digest(content: &str) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(content.as_bytes()))
}

fn hosts_entries(include_document: bool) -> Value {
    match fs::read_to_string(hosts_path()) {
        Ok(s) => {
            let mut active: Vec<String> = Vec::new();
            let mut ho_disabled: Vec<String> = Vec::new();
            for line in s.lines() {
                let t = line.trim();
                if t.starts_with(HO_PREFIX) {
                    ho_disabled.push(t.strip_prefix(HO_PREFIX).unwrap().to_string());
                } else if !t.is_empty() && !t.starts_with('#') {
                    active.push(t.to_string());
                }
            }
            let mut rows = json!({ "active": active, "disabled": ho_disabled });
            if include_document {
                rows["revision"] = Value::String(hosts_digest(&s));
                rows["document"] = Value::String(s);
            }
            rows
        }
        Err(e) => json!({ "error": e.to_string() }),
    }
}

pub fn hosts_list_all() -> Value {
    hosts_entries(true)
}

/// Serializes hosts-file mutations: two concurrent disable/enable calls would
/// otherwise read-modify-write the same file and lose entries.
static HOSTS_LOCK: Mutex<()> = Mutex::new(());

fn edit_hosts(content: &str, action: &str, domain: &str, address: &str) -> Result<String, String> {
    if matches!(action, "remove" | "remove-disabled") {
        // Remove exactly a displayed mapping, including all aliases on that line.
        if domain.is_empty() || domain.starts_with('#') || domain.contains(['\r', '\n']) {
            return Err("Select a hosts mapping.".into());
        }
        let expected = if action == "remove-disabled" {
            format!("{HO_PREFIX}{domain}")
        } else {
            domain.into()
        };
        let mut removed = false;
        let output: String = content
            .split_inclusive('\n')
            .filter(|line| {
                if !removed && line.trim() == expected {
                    removed = true;
                    false
                } else {
                    true
                }
            })
            .collect();
        return if output == content {
            Err("Entry changed or no longer exists.".into())
        } else {
            Ok(output)
        };
    }
    let ip = match action {
        "block" => "0.0.0.0".parse().unwrap(),
        "add" => address
            .parse::<std::net::IpAddr>()
            .map_err(|_| "Invalid IP address.")?,
        _ => return Err("Unknown hosts action.".into()),
    };
    if !crate::network_tools::hostname(domain) || domain.parse::<std::net::IpAddr>().is_ok() {
        return Err("Enter a hostname without a URL, wildcard or spaces.".into());
    }
    if content.lines().any(|line| {
        line.trim()
            .trim_start_matches(HO_PREFIX)
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(1)
            .any(|s| s.eq_ignore_ascii_case(domain))
    }) {
        return Err("This hostname already has a mapping.".into());
    }
    let sep = if !content.is_empty() && !content.ends_with('\n') {
        "\r\n"
    } else {
        ""
    };
    Ok(format!("{content}{sep}{ip}\t{domain}\r\n"))
}

pub fn hosts_edit(action: &str, domain: &str, address: &str) -> Result<(), String> {
    mutate_hosts(action, |content| {
        edit_hosts(content, action, domain, address).map(|s| (s, 1))
    })
    .map(|_| ())
}
pub fn hosts_save_document(expected: &str, document: String) -> Result<(), String> {
    mutate_hosts("save", |current| {
        revised_document(current, expected, document)
    })
    .map(|_| ())
}

fn revised_document(
    current: &str,
    expected: &str,
    document: String,
) -> Result<(String, usize), String> {
    if hosts_digest(current) != expected {
        return Err("The hosts file changed since it was opened. Copy your edits and reload the current file.".into());
    }
    if document.contains('\0') {
        return Err("Expected a text hosts file without NUL characters.".into());
    }
    Ok((document, 1))
}
fn mutate_hosts(
    action: &str,
    change: impl FnOnce(&str) -> Result<(String, usize), String>,
) -> Result<usize, String> {
    if !ps::is_admin() {
        return Err("Administrator rights required.".into());
    }
    let _guard = HOSTS_LOCK.lock().map_err(|e| e.to_string())?;
    let root = crate::safety::state_dir()?;
    let _transaction = crate::transaction::lock_at(&root.join("hosts.lock"))?;
    mutate_hosts_at(
        Path::new(&hosts_path()),
        &root.join("hosts"),
        action == "undo",
        change,
    )
}
fn mutate_hosts_at(
    path: &Path,
    root: &Path,
    restoring: bool,
    change: impl FnOnce(&str) -> Result<(String, usize), String>,
) -> Result<usize, String> {
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let revisions = root.join("revisions");
    fs::create_dir_all(&revisions).map_err(|e| e.to_string())?;
    let (revision, updated, count) = if restoring {
        let mut files = Vec::new();
        for entry in fs::read_dir(&revisions).map_err(|e| e.to_string())? {
            let file = entry.map_err(|e| e.to_string())?.path();
            if file.extension().is_some_and(|s| s == "json") {
                files.push(file);
            }
        }
        let revision = files.into_iter().max().ok_or("No hosts edit to undo.")?;
        let record: Value =
            serde_json::from_slice(&fs::read(&revision).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let before = record["before"]
            .as_str()
            .ok_or("Invalid hosts recovery record.")?;
        if content != before && record["after"].as_str() != Some(hosts_digest(&content).as_str()) {
            return Err(
                "The hosts file changed after this edit. External changes were preserved.".into(),
            );
        }
        (revision, before.to_owned(), 1)
    } else {
        let (updated, count) = change(&content)?;
        if content == updated {
            return Ok(0);
        }
        let revision = revisions.join(format!(
            "{}-{}.json",
            chrono::Utc::now().format("%Y%m%d%H%M%S%9f"),
            rand::random::<u64>()
        ));
        let data = serde_json::to_vec(&json!({"before":content,"after":hosts_digest(&updated)}))
            .map_err(|e| e.to_string())?;
        crate::safety::write_user_file(&revision, &data)?;
        (revision, updated, count)
    };
    let backup = root.join("hosts.bak");
    crate::safety::write_user_file(&backup, content.as_bytes())?;
    if fs::read_to_string(path).map_err(|e| e.to_string())? != content {
        if !restoring {
            fs::remove_file(&revision).map_err(|e| e.to_string())?;
        }
        return Err("The hosts file changed; reload it before editing.".into());
    }
    // Replace the file as one unit. A crash cannot leave a truncated hosts
    // file. ReplaceFile preserves the existing Windows file DACL.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        let dest = path;
        let tmp = dest.with_file_name(format!("ad-hosts-{}.tmp", rand::random::<u64>()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let write =
            std::io::Write::write_all(&mut file, updated.as_bytes()).and_then(|_| file.sync_all());
        drop(file);
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let result = write.and_then(|_| {
            if unsafe {
                ReplaceFileW(
                    wide(dest).as_ptr(),
                    wide(&tmp).as_ptr(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                )
            } == 0
            {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
        if let Err(e) = result {
            if tmp.exists() {
                fs::remove_file(tmp).map_err(|x| format!("{e}; temporary file cleanup: {x}"))?;
            }
            return Err(format!(
                "Hosts replacement failed: {e}. Backup: {}",
                backup.display()
            ));
        }
    }
    #[cfg(not(windows))]
    fs::write(path, updated).map_err(|e| format!("{e}; backup: {}", backup.display()))?;
    if restoring {
        fs::remove_file(revision).map_err(|e| e.to_string())?;
    }
    Ok(count)
}

#[cfg(test)]
mod hosts_edit_tests {
    use super::*;
    #[test]
    fn remove_toggle_and_both_undos_share_an_atomic_history() {
        let dir = std::env::temp_dir().join(format!("ad-hosts-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("fixture");
        let state = dir.join("state");
        let initial = "127.0.0.1 one\r\n::1 two\r\n";
        fs::write(&file, initial).unwrap();
        mutate_hosts_at(&file, &state, false, |s| {
            edit_hosts(s, "remove", "::1 two", "").map(|v| (v, 1))
        })
        .unwrap();
        mutate_hosts_at(&file, &state, false, |s| {
            Ok(toggle_lines(s, &["127.0.0.1 one".into()], false))
        })
        .unwrap();
        let disabled = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{disabled}# externally edited")).unwrap();
        assert!(mutate_hosts_at(&file, &state, true, |_| unreachable!()).is_err());
        fs::write(&file, disabled).unwrap();
        for expected in ["127.0.0.1 one\r\n", initial] {
            mutate_hosts_at(&file, &state, true, |_| unreachable!()).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), expected);
        }
        let revision = hosts_digest(initial);
        let raw = "# manually edited\r\n::1 two second-alias\r\n";
        mutate_hosts_at(&file, &state, false, |s| {
            revised_document(s, &revision, raw.into())
        })
        .unwrap();
        assert!(mutate_hosts_at(&file, &state, false, |s| revised_document(
            s,
            &revision,
            String::new()
        ))
        .is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), raw);
        mutate_hosts_at(&file, &state, true, |_| unreachable!()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), initial);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn hosts_edit_preserves_other_aliases_comments_and_disabled_lines() {
        let original =
            "# preserve\n127.0.0.1\tone two # aliases\n# [ADHYPER] 127.0.0.1\tone two # aliases\n";
        assert!(edit_hosts(original, "add", "Two", "::1").is_err());
        assert!(edit_hosts(original, "block", "a\nb", "").is_err());
        let added = edit_hosts(original, "add", "dev.example", "::1").unwrap();
        assert_eq!(added, format!("{original}::1\tdev.example\r\n"));
        let removed = edit_hosts(&added, "remove", "127.0.0.1\tone two # aliases", "").unwrap();
        assert!(removed.starts_with("# preserve\n# [ADHYPER] "));
        assert!(edit_hosts(
            &removed,
            "remove-disabled",
            "127.0.0.1\tone two # aliases",
            ""
        )
        .unwrap()
        .ends_with("::1\tdev.example\r\n"));
    }
}

pub fn hosts_disable_entries(entries: Vec<String>) -> Result<String, String> {
    mutate_hosts("disable", |s| Ok(toggle_lines(s, &entries, false)))
        .map(|n| format!("Disabled {n} host entries"))
}

pub fn hosts_enable_entries(entries: Vec<String>) -> Result<String, String> {
    mutate_hosts("enable", |s| Ok(toggle_lines(s, &entries, true)))
        .map(|n| format!("Enabled {n} host entries"))
}

fn toggle_lines(content: &str, entries: &[String], enable: bool) -> (String, usize) {
    let selected: std::collections::HashSet<_> = entries
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .collect();
    let mut count = 0;
    let mut output = String::new();
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if enable
            && trimmed
                .strip_prefix(HO_PREFIX)
                .is_some_and(|s| selected.contains(s.trim()))
        {
            output.push_str(&line.replacen(HO_PREFIX, "", 1));
            count += 1;
        } else if !enable && selected.contains(trimmed.trim_end()) {
            output.push_str(HO_PREFIX);
            output.push_str(line);
            count += 1;
        } else {
            output.push_str(line);
        }
    }
    (output, count)
}

// ── Scheduled task disable/enable ─────────────────────────────────────────────
// Delegates to schedtasks::toggle so this entry point gets the same admin
// check, validation (quotes, wildcards, typographic quotes) and journal-
// backed undo instead of a second, weaker implementation.

pub fn disable_scheduled_task(task_path: String, task_name: String) -> Result<String, String> {
    crate::schedtasks::toggle(task_path, task_name, false).map(|_| "OK".to_string())
}

pub fn enable_scheduled_task(task_path: String, task_name: String) -> Result<String, String> {
    crate::schedtasks::toggle(task_path, task_name, true).map(|_| "OK".to_string())
}

// ── Defender toggles ──────────────────────────────────────────────────────────

/// Tamper Protection locks Defender settings: Set-MpPreference then fails
/// with an obscure Win32 error. Detect it up front so the user gets an
/// actionable message instead. An unknown protection state is not permission
/// to weaken it.
fn tamper_protection_active() -> Result<bool, String> {
    let value = ps::run("(Get-MpComputerStatus -ErrorAction Stop).IsTamperProtected")?;
    parse_ps_bool(&value).ok_or_else(|| "Could not determine Tamper Protection status.".into())
}

fn ensure_defender_unlocked() -> Result<(), String> {
    if tamper_protection_active()? {
        return Err(
            "Windows Tamper Protection blocks this Defender change. Nothing was changed. \
             Check Windows Security or your organization's security policy."
                .into(),
        );
    }
    Ok(())
}

/// Apply a Defender preference change with a write-ahead journal entry whose
/// revert restores the value captured before the change.
fn journaled_defender_change(
    tweak_id: &str,
    tweak_name: &str,
    apply: &str,
    revert: &str,
    done_msg: &str,
    verify: impl FnOnce() -> Result<bool, String>,
) -> Result<String, String> {
    use crate::safety::{self, ChangeItem, JournalEntry};
    let entry_id = safety::append_entry(JournalEntry {
        id: format!(
            "{tweak_id}-{}",
            chrono::Local::now().format("%Y%m%d%H%M%S%6f")
        ),
        tweak_id: tweak_id.into(),
        tweak_name: tweak_name.into(),
        origin: None,
        session: None,
        time: chrono::Local::now().to_rfc3339(),
        items: vec![ChangeItem::Command {
            applied: format!("powershell -Command {apply}"),
            revert: format!("powershell -Command {revert}"),
        }],
        reverted: false,
        backup_files: vec![],
        completed: false,
        attempted: 1,
        reverted_items: 0,
        untrusted: false,
    })?;
    let result = verify_defender_change(ps::run(apply), verify());
    safety::with_journal(|entries| {
        let entry = entries
            .iter_mut()
            .find(|e| e.id == entry_id)
            .ok_or("Defender journal entry missing")?;
        entry.completed = result.is_ok();
        // A timeout or failed readback can occur AFTER the preference changed.
        // Keep the write-ahead restore record open instead of discarding undo.
        Ok(())
    })?;
    result.map(|_| done_msg.to_string())
}

fn verify_defender_change(
    applied: Result<String, String>,
    readback: Result<bool, String>,
) -> Result<(), String> {
    match (applied, readback) {
        (Ok(_), Ok(true)) => Ok(()),
        (Ok(_), Ok(false)) => Err("Defender did not retain the requested preference. The restore record remains available.".into()),
        (Ok(_), Err(error)) => Err(format!("Could not verify Defender preference: {error}. The restore record remains available.")),
        (Err(error), Ok(_)) => Err(format!("{error}. The restore record remains available because the command may have changed the preference.")),
        (Err(error), Err(read_error)) => Err(format!("{error}. Readback also failed: {read_error}. The restore record remains available.")),
    }
}

/// Parse the captured DisableRealtimeMonitoring preference.
fn parse_ps_bool(s: &str) -> Option<bool> {
    match s.trim() {
        t if t.eq_ignore_ascii_case("true") => Some(true),
        t if t.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

/// Parse the captured MAPSReporting preference (0 = off, 1 = basic,
/// 2 = advanced). Only these values are ever written back.
fn parse_maps_reporting(s: &str) -> Option<u8> {
    match s.trim() {
        "0" => Some(0),
        "1" => Some(1),
        "2" => Some(2),
        _ => None,
    }
}

pub fn defender_set_realtime(enabled: bool) -> Result<String, String> {
    if !ps::is_admin() {
        return Err("Administrator rights required to change Defender preferences.".into());
    }
    let _engine = crate::tweaks::engine_guard()?;
    if !enabled {
        ensure_defender_unlocked()?;
    }
    let prev_disabled = parse_ps_bool(&ps::run(
        "(Get-MpPreference -ErrorAction Stop).DisableRealtimeMonitoring",
    )?)
    .ok_or("could not read the current Real-Time Protection setting; nothing changed")?;
    let msg = if enabled {
        "Real-Time Protection preference enabled. Windows Security shows the effective protection status."
    } else {
        "Real-Time Protection preference disabled. Windows Security shows the effective protection status."
    };
    if prev_disabled != enabled {
        // Already in the requested state; nothing to change or journal.
        return Ok(msg.into());
    }
    let ps_bool = |b: bool| if b { "$true" } else { "$false" };
    journaled_defender_change(
        "defenderRealtime",
        if enabled {
            "Defender: Real-Time Protection on"
        } else {
            "Defender: Real-Time Protection off"
        },
        &format!(
            "Set-MpPreference -DisableRealtimeMonitoring {} -ErrorAction Stop",
            ps_bool(!enabled)
        ),
        &format!(
            "Set-MpPreference -DisableRealtimeMonitoring {} -ErrorAction Stop",
            ps_bool(prev_disabled)
        ),
        msg,
        || {
            let value = ps::run("(Get-MpPreference -ErrorAction Stop).DisableRealtimeMonitoring")?;
            parse_ps_bool(&value)
                .map(|disabled| disabled != enabled)
                .ok_or_else(|| "Unknown Real-Time Protection preference".into())
        },
    )
}

pub fn defender_set_cloud(enabled: bool) -> Result<String, String> {
    if !ps::is_admin() {
        return Err("Administrator rights required to change Defender preferences.".into());
    }
    let _engine = crate::tweaks::engine_guard()?;
    if !enabled {
        ensure_defender_unlocked()?;
    }
    let prev = parse_maps_reporting(&ps::run(
        "(Get-MpPreference -ErrorAction Stop).MAPSReporting",
    )?)
    .ok_or("could not read the current Cloud Protection setting; nothing changed")?;
    let msg = if enabled {
        "Cloud Protection enabled"
    } else {
        "Cloud Protection disabled"
    };
    // Already in the requested state. Enabling keeps a user's existing
    // non-zero level (basic stays basic).
    if (prev != 0) == enabled {
        return Ok(msg.into());
    }
    let val = if enabled { 2 } else { 0 };
    journaled_defender_change(
        "defenderCloud",
        if enabled {
            "Defender: Cloud Protection on"
        } else {
            "Defender: Cloud Protection off"
        },
        &format!("Set-MpPreference -MAPSReporting {val} -ErrorAction Stop"),
        // Restores the captured level instead of a hardcoded 2.
        &format!("Set-MpPreference -MAPSReporting {prev} -ErrorAction Stop"),
        msg,
        || {
            let value = ps::run("(Get-MpPreference -ErrorAction Stop).MAPSReporting")?;
            parse_maps_reporting(&value)
                .map(|level| level == val)
                .ok_or_else(|| "Unknown Cloud Protection preference".into())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defender_change_requires_successful_matching_readback() {
        assert!(verify_defender_change(Ok(String::new()), Ok(true)).is_ok());
        for (applied, readback) in [
            (Ok(String::new()), Ok(false)),
            (Ok(String::new()), Err("readback failed".into())),
            (Err("timeout after mutation".into()), Ok(true)),
            (Err("timeout after mutation".into()), Ok(false)),
            (
                Err("timeout after mutation".into()),
                Err("unavailable".into()),
            ),
        ] {
            let error = verify_defender_change(applied, readback).unwrap_err();
            assert!(error.contains("restore record remains available"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn defender_journal_child() {
        let Some(dir) = std::env::var_os("AD_TEST_DEFENDER_JOURNAL_DIR") else {
            return;
        };
        crate::safety::use_test_state_dir(dir.into());
        for (id, command, matches) in [
            ("readback-mismatch", "'inert fixture'", false),
            ("command-failed", "throw 'fixture failure'", true),
            ("verified", "'inert fixture'", true),
        ] {
            let result = journaled_defender_change(
                id,
                "inert journal fixture",
                command,
                "'inert restore fixture'",
                "verified",
                || Ok(matches),
            );
            let entries = crate::safety::load_journal().unwrap();
            let entry = entries.iter().find(|entry| entry.tweak_id == id).unwrap();
            assert!(!entry.reverted, "ambiguous outcomes must retain undo");
            assert_eq!(entry.attempted, 1);
            assert_eq!(entry.items.len(), 1);
            assert_eq!(entry.completed, id == "verified");
            assert_eq!(result.is_ok(), id == "verified");
        }
    }

    #[cfg(windows)]
    #[test]
    fn defender_failures_keep_durable_restore_record() {
        let dir = std::env::temp_dir()
            .join("opencode")
            .join(format!("defender-journal-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "security::tests::defender_journal_child"])
            .env("AD_TEST_DEFENDER_JOURNAL_DIR", &dir)
            .output()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn only_scanned_unsigned_devices_can_be_targeted() {
        let scan = json!({ "count": 1, "items": [
            { "device": "X", "deviceId": "ROOT\\LEGACY_X\\0000" }
        ]});
        assert!(is_flagged_unsigned(&scan, "ROOT\\LEGACY_X\\0000"));
        assert!(is_flagged_unsigned(&scan, "root\\legacy_x\\0000"));
        assert!(!is_flagged_unsigned(&scan, "PCI\\VEN_144D&DEV_A80A\\4&2"));
        assert!(!is_flagged_unsigned(
            &json!({ "error": "x" }),
            "ROOT\\LEGACY_X\\0000"
        ));
    }

    #[test]
    fn parses_captured_defender_values() {
        assert_eq!(parse_ps_bool("True\r\n"), Some(true));
        assert_eq!(parse_ps_bool("false"), Some(false));
        assert_eq!(parse_ps_bool(""), None);
        assert_eq!(parse_maps_reporting("1\n"), Some(1));
        assert_eq!(parse_maps_reporting("2"), Some(2));
        assert_eq!(parse_maps_reporting("3"), None);
        assert_eq!(parse_maps_reporting("0; calc"), None);
    }
}
