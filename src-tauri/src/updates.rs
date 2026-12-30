//! Update engine.
//!
//! Apps:    winget (built into Windows 10 1809+/11). List + selective or
//!          bulk silent upgrades.
//! Drivers: Windows Update Agent COM API, WHQL-signed drivers straight from
//!          Microsoft. Deliberately NO third-party driver sources: that whole
//!          ecosystem is scamware. GPU drivers get a vendor hint instead,
//!          since vendor packages (NVIDIA/AMD) are newer than WU's.

use crate::ps;
use serde_json::{json, Value};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

// ---------------- apps (winget) ----------------

/// Installed-software info from the registry Uninstall keys, used to enrich
/// winget rows with publisher + install location.
fn registry_apps() -> Vec<Value> {
    let script = r#"
$paths = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
         'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
         'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
Get-ItemProperty $paths -ErrorAction SilentlyContinue |
  Where-Object DisplayName |
  ForEach-Object {
    $loc = $_.InstallLocation
    if (-not $loc -and $_.DisplayIcon) { $loc = Split-Path ($_.DisplayIcon -split ',')[0] -ErrorAction SilentlyContinue }
    @{ name = $_.DisplayName; publisher = $_.Publisher; location = $loc }
  }
"#;
    match ps::run_json(script) {
        Ok(Value::Array(a)) => a,
        Ok(v) if v.is_object() => vec![v],
        _ => vec![],
    }
}

// No package selector or --all: `upgrade --id` installs rather than checks.
const LIST_UPGRADES_ARGS: &[&str] = &[
    "upgrade",
    "--source",
    "winget",
    "--accept-source-agreements",
    "--disable-interactivity",
];

type QueryWaiter<T> = mpsc::Sender<Result<T, String>>;

pub(crate) struct SharedQuery<T> {
    waiters: Mutex<Option<Vec<QueryWaiter<T>>>>,
}

impl<T: Clone> SharedQuery<T> {
    pub(crate) const fn new() -> Self {
        Self {
            waiters: Mutex::new(None),
        }
    }

    // Only the first caller runs WinGet. Later callers receive the same
    // result, including errors, without queuing another source refresh.
    pub(crate) fn run(
        &self,
        timeout: Duration,
        query: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut waiters = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pending) = waiters.as_mut() {
            let (tx, rx) = mpsc::channel();
            pending.push(tx);
            drop(waiters);
            return rx
                .recv_timeout(timeout)
                .map_err(|_| "WinGet query timed out".to_string())?;
        }
        *waiters = Some(Vec::new());
        drop(waiters);
        let result = query();
        let pending = self
            .waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default();
        for waiter in pending {
            let _ = waiter.send(result.clone());
        }
        result
    }
}

pub(crate) fn available_app_updates() -> Result<Vec<Value>, String> {
    static QUERY: SharedQuery<Vec<Value>> = SharedQuery::new();
    QUERY.run(ps::WINGET_QUERY_TIMEOUT, query_upgrades)
}

fn query_upgrades() -> Result<Vec<Value>, String> {
    let deadline = Instant::now() + ps::WINGET_QUERY_TIMEOUT;
    let exe = ps::winget_exe()?;
    let (code, stdout, stderr) = retry_internal_error(|| {
        let (status, stdout, stderr) = ps::exec_capture_with(
            &exe,
            LIST_UPGRADES_ARGS,
            deadline
                .checked_duration_since(Instant::now())
                .ok_or("WinGet query timed out")?,
        )?;
        Ok((status.code().unwrap_or(-1), stdout, stderr))
    })?;
    parse_upgrade_result(code, &stdout, &stderr)
}

/// APPINSTALLER_CLI_ERROR_INTERNAL_ERROR
const INTERNAL_ERROR: i32 = -1978335231;

type QueryOutput = (i32, String, String);

/// Repeats the read-only query once after a passing internal WinGet error.
fn retry_internal_error(
    mut query: impl FnMut() -> Result<QueryOutput, String>,
) -> Result<QueryOutput, String> {
    let first = query()?;
    if first.0 != INTERNAL_ERROR {
        return Ok(first);
    }
    std::thread::sleep(std::time::Duration::from_secs(1));
    query()
}

fn parse_upgrade_result(code: i32, raw: &str, stderr: &str) -> Result<Vec<Value>, String> {
    // APPINSTALLER_CLI_ERROR_NO_APPLICATIONS_FOUND / UPDATE_NOT_APPLICABLE.
    if matches!(code, -1978335212 | -1978335189) {
        return Ok(Vec::new());
    }
    if code != 0 {
        let hint = if code == 2 && (raw.contains("Internet") || stderr.contains("Internet")) {
            " (check the Internet connection and retry)"
        } else if code == INTERNAL_ERROR {
            " (WinGet internal error; retry the query)"
        } else {
            ""
        };
        return Err(format!(
            "winget exited with {code} (0x{:08X}){hint}: {} {}",
            code as u32,
            raw.trim(),
            stderr.trim()
        ));
    }
    // winget redraws progress with '\r', keep only the final segment per line.
    let lines: Vec<String> = raw
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or("").to_string())
        .collect();

    let is_dash = |l: &str| {
        let t = l.trim();
        t.len() >= 10 && t.chars().all(|c| c == '-')
    };
    let dash_idx = lines
        .iter()
        .position(|l| is_dash(l))
        .ok_or("could not locate winget table")?;
    if dash_idx == 0 {
        return Err("unexpected winget output".into());
    }
    // With --source winget, WinGet can omit the Source column entirely.
    // Only the first table contains ordinary upgrades; later tables can require
    // explicit targeting. Package IDs distinguish rows from translated footers.
    let package_token = |value: &str| {
        value.split_once('.').is_some_and(|(publisher, name)| {
            !publisher.is_empty()
                && !name.is_empty()
                && value.chars().any(|c| c.is_ascii_alphabetic())
                && !value.chars().any(char::is_whitespace)
        })
    };
    let rows: Vec<_> = lines[dash_idx + 1..]
        .iter()
        .take_while(|line| !is_dash(line) && !line.trim().is_empty())
        .filter(|line| line.split_whitespace().any(package_token))
        .map(String::as_str)
        .collect();
    if rows.is_empty() {
        return Err("winget returned a table without recognizable update rows".into());
    }
    // A header word begins a column only if the preceding display cell is a
    // space in every row. Internal words in translated headers are not columns.
    let header = &lines[dash_idx - 1];
    let mut col = 0;
    let mut previous_space = true;
    let mut starts = Vec::new();
    for ch in header.chars() {
        if !ch.is_whitespace()
            && previous_space
            && (col == 0 || rows.iter().all(|row| display_cell_is_space(row, col - 1)))
            && rows
                .iter()
                .any(|row| display_cell(row, col).is_some_and(|c| c != ' '))
        {
            starts.push(col);
        }
        previous_space = ch.is_whitespace();
        col += ch.width().unwrap_or(0);
    }
    let has_source = rows[0].split_whitespace().last() == Some("winget");
    let source_start = if has_source {
        rows[0]
            .rfind("winget")
            .map(|i| rows[0][..i].width())
            .unwrap()
    } else {
        usize::MAX
    };
    if has_source
        && !rows.iter().all(|row| {
            row.split_whitespace().last() == Some("winget")
                && row
                    .rfind("winget")
                    .is_some_and(|i| row[..i].width() == source_start)
        })
    {
        return Err("Inconsistent winget source column".into());
    }
    let mut layouts = Vec::new();
    for (a, &id) in starts.iter().enumerate().skip(1) {
        for (b, &version) in starts.iter().enumerate().skip(a + 1) {
            for &available in starts.iter().skip(b + 1).filter(|&&c| c < source_start) {
                let layout = [0, id, version, available, source_start];
                if rows.iter().all(|row| {
                    let package = display_slice(row, id, version).unwrap_or_default();
                    package_token(&package)
                        && (0..4).all(|i| {
                            display_slice(row, layout[i], layout[i + 1])
                                .is_ok_and(|s| !s.is_empty())
                        })
                }) {
                    layouts.push(layout);
                }
            }
        }
    }
    let [starts] = layouts.as_slice() else {
        return Err("Ambiguous winget columns; update IDs could not be read safely".into());
    };
    let mut apps = Vec::new();
    for row in rows {
        let field = |index| {
            display_slice(
                row,
                starts[index],
                starts.get(index + 1).copied().unwrap_or(usize::MAX),
            )
        };
        let name = field(0)?;
        let id = field(1)?;
        let version = field(2)?;
        let available = field(3)?;
        if name.is_empty()
            || id.is_empty()
            || id.chars().any(char::is_whitespace)
            || version.is_empty()
            || available.is_empty()
            || (has_source && field(4)? != "winget")
            || (!valid_package_id(&id) && !id.contains('…'))
        {
            return Err("Invalid winget update row".into());
        }
        apps.push(json!({
            "name": name,
            "id": id,
            "version": version,
            "available": available,
            "source": "winget",
            // Truncated ids (winget ellipsis) can't be targeted individually.
            "targetable": !id.contains('…'),
        }));
    }
    Ok(apps)
}

fn display_cell_is_space(value: &str, cell: usize) -> bool {
    display_cell(value, cell) == Some(' ')
}

fn display_cell(value: &str, cell: usize) -> Option<char> {
    let mut column = 0;
    for ch in value.chars() {
        let width = ch.width().unwrap_or(0);
        if (column..column + width).contains(&cell) {
            return Some(ch);
        }
        column += width;
    }
    None
}

fn display_slice(value: &str, start: usize, end: usize) -> Result<String, String> {
    let mut column = 0;
    let mut result = String::new();
    for ch in value.chars() {
        let width = ch.width().unwrap_or(0);
        if column < start && column + width > start || column < end && column + width > end {
            return Err("winget column splits a wide character".into());
        }
        if column >= start && column < end {
            result.push(ch);
        }
        column += width;
    }
    Ok(result.trim().to_string())
}

pub fn scan_app_updates() -> Result<Value, String> {
    let mut apps = available_app_updates()?;
    let reg = registry_apps();
    for app in &mut apps {
        let prefix = app["name"]
            .as_str()
            .unwrap_or("")
            .split('…')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let found = reg.iter().find(|r| {
            let dn = r["name"].as_str().unwrap_or("").to_lowercase();
            prefix.len() >= 3
                && !dn.is_empty()
                && (dn.starts_with(&prefix) || prefix.starts_with(&dn) || dn.contains(&prefix))
        });
        app["publisher"] = found.map(|r| r["publisher"].clone()).unwrap_or(Value::Null);
        app["location"] = found.map(|r| r["location"].clone()).unwrap_or(Value::Null);
    }
    Ok(json!({ "count": apps.len(), "apps": apps }))
}

/// A winget package id as `scan_app_updates` reports it: one token, not an
/// option. The id comes from the renderer and becomes the value of `--id`;
/// `--manifest` or similar must never be parsed as a flag.
fn valid_package_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && !id.starts_with('-')
        && !id.contains('…')
        && !id.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Upgrade one app by exact id, or everything when `id` is None.
/// Silent, license-accepting. Can run for many minutes, async command.
pub fn update_apps(id: Option<String>) -> Result<Value, String> {
    if id.as_deref().is_some_and(|pkg| !valid_package_id(pkg)) {
        return Err("Invalid package id".into());
    }
    let mut args: Vec<String> = vec!["upgrade".into()];
    match &id {
        Some(pkg) => {
            args.push("--id".into());
            args.push(pkg.clone());
            args.push("--exact".into());
        }
        None => args.push("--all".into()),
    }
    // Only the community winget source: never resolve an id against
    // msstore or a user-added source.
    args.push("--source".into());
    args.push("winget".into());
    // --disable-interactivity suppresses UAC on some packages → omit for per-app updates.
    let extra: &[&str] = if id.is_some() {
        &[
            "--silent",
            "--accept-source-agreements",
            "--accept-package-agreements",
        ]
    } else {
        &[
            "--silent",
            "--accept-source-agreements",
            "--accept-package-agreements",
            "--disable-interactivity",
        ]
    };
    args.extend(extra.iter().map(|s| s.to_string()));
    let argrefs: Vec<&str> = args.iter().map(String::as_str).collect();

    // winget writes errors to stdout (not stderr), exec_capture returns the
    // status + both streams, and enforces the long timeout + tree kill so a
    // hung installer can never wedge the command or leak children.
    let (status, stdout, stderr) = ps::exec_capture(&ps::winget_exe()?, &argrefs)?;
    let stdout = stdout
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("\n");

    if !status.success() {
        // Extract last meaningful lines from stdout as the error message
        let mut err_lines: Vec<String> = stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .rev()
            .take(6)
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !stderr.trim().is_empty() {
            err_lines.push(stderr.trim().to_string());
        }
        let msg = if err_lines.is_empty() {
            format!("winget exited with code {}", status)
        } else {
            err_lines.join("\n")
        };
        return Err(msg);
    }

    let tail: String = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    Ok(json!({ "ok": true, "log": tail }))
}

// ---------------- drivers (Windows Update Agent) ----------------

/// Search Windows Update for missing driver updates (read-only).
pub fn scan_driver_updates() -> Value {
    let script = r#"
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
try {
  $result = $searcher.Search("IsInstalled=0 and Type='Driver'")
  $result.Updates | ForEach-Object {
    @{ id = $_.Identity.UpdateID
       title = $_.Title
       driverModel = $_.DriverModel
       manufacturer = $_.DriverManufacturer
       verDate = if ($_.DriverVerDate) { $_.DriverVerDate.ToString('yyyy-MM-dd') } else { $null }
       downloaded = $_.IsDownloaded
       sizeMb = [math]::Round($_.MaxDownloadSize/1MB,1) }
  }
} catch { @{ error = $_.Exception.Message } }
"#;
    match ps::run_json_long(script) {
        Ok(Value::Null) => json!({ "count": 0, "drivers": [] }),
        Ok(v) => {
            let arr = if v.is_array() {
                v.as_array().unwrap().clone()
            } else {
                vec![v]
            };
            if arr.len() == 1 && arr[0].get("error").is_some() {
                return json!({ "error": arr[0]["error"] });
            }
            json!({ "count": arr.len(), "drivers": arr })
        }
        Err(e) => json!({ "error": e.trim() }),
    }
}

/// PowerShell array literal of the selected update ids. Ids come from the
/// page, so only plain GUIDs are accepted.
fn update_id_list(ids: &[String]) -> Result<String, String> {
    if ids.is_empty() {
        return Err("Select at least one driver.".into());
    }
    if !ids.iter().all(|id| ps::is_guid(id)) {
        return Err("Invalid driver selection.".into());
    }
    Ok(ids
        .iter()
        .map(|id| format!("'{id}'"))
        .collect::<Vec<_>>()
        .join(","))
}

/// Download + install the selected WU driver updates. Admin required.
/// Returns per-update result codes and whether a reboot is needed.
pub fn install_driver_updates(ids: Vec<String>) -> Result<Value, String> {
    let selected = update_id_list(&ids)?;
    if !ps::is_admin() {
        return Err(
            "Driver installation needs administrator rights. Restart the app as admin.".into(),
        );
    }
    // Driver installs have no journal undo: a restore point (or a recent one
    // Windows keeps instead) is required before anything is installed.
    crate::safety::create_restore_point("AD HyperOptimize: driver updates")
        .map_err(|e| format!("No restore point was created ({e}); no driver was installed."))?;
    let script = format!("$selected = @({selected})\n{INSTALL_DRIVERS_PS}");
    ps::run_json_long(&script)
}

const INSTALL_DRIVERS_PS: &str = r#"
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$result = $searcher.Search("IsInstalled=0 and Type='Driver'")
$wanted = @($result.Updates | Where-Object { $selected -contains $_.Identity.UpdateID })
if ($wanted.Count -eq 0) {
  @{ installed = 0; rebootRequired = $false; overall = 'NothingToDo'; results = @() }
} else {
$coll = New-Object -ComObject Microsoft.Update.UpdateColl
foreach ($u in $wanted) {
  if (-not $u.EulaAccepted) { $u.AcceptEula() | Out-Null }
  $coll.Add($u) | Out-Null
}
$downloader = $session.CreateUpdateDownloader(); $downloader.Updates = $coll
$downloader.Download() | Out-Null
$installer = $session.CreateUpdateInstaller(); $installer.Updates = $coll
$ir = $installer.Install()
$codes = @('NotStarted','InProgress','Succeeded','SucceededWithErrors','Failed','Aborted')
$results = @()
for ($i = 0; $i -lt $coll.Count; $i++) {
  $results += @{ title = $coll.Item($i).Title; result = $codes[$ir.GetUpdateResult($i).ResultCode] }
}
@{ installed = @($results | Where-Object { $_.result -eq 'Succeeded' }).Count; rebootRequired = [bool]$ir.RebootRequired; overall = $codes[$ir.ResultCode]; results = $results }
}
"#;

/// Detect GPU vendor for the "get your GPU driver from the vendor" hint.
pub fn gpu_vendor_hint() -> Value {
    let gpus =
        ps::run("(Get-CimInstance Win32_VideoController).Name -join ', '").unwrap_or_default();
    let g = gpus.to_lowercase();
    let (vendor, url) = if g.contains("nvidia") {
        ("NVIDIA", "https://www.nvidia.com/Download/index.aspx")
    } else if g.contains("amd") || g.contains("radeon") {
        ("AMD", "https://www.amd.com/en/support")
    } else if g.contains("intel") || g.contains("arc") {
        (
            "Intel",
            "https://www.intel.com/content/www/us/en/download-center/home.html",
        )
    } else {
        ("unknown", "")
    };
    json!({ "gpus": gpus.trim(), "vendor": vendor, "url": url })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_queries_share_results_and_bound_waits() {
        let query = SharedQuery::new();
        std::thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let query = &query;
            let leader = scope.spawn(move || {
                query.run(Duration::ZERO, || {
                    tx.send(()).unwrap();
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while query.waiters.lock().unwrap().as_ref().unwrap().len() < 2 {
                        assert!(Instant::now() < deadline);
                        std::thread::yield_now();
                    }
                    Ok(vec![json!("shared")])
                })
            });
            rx.recv().unwrap();
            assert!(query.run(Duration::ZERO, || panic!()).is_err());
            let shared = query.run(Duration::from_secs(5), || panic!());
            assert_eq!(shared.unwrap(), leader.join().unwrap().unwrap());
        });
        assert!(query.run(Duration::ZERO, || Ok(vec![])).unwrap().is_empty());
    }

    #[test]
    fn driver_selection_accepts_only_update_ids() {
        let id = "381b4222-f694-41f0-9685-ff5bb260df2e".to_string();
        assert_eq!(
            update_id_list(&[id.clone(), id.clone()]).unwrap(),
            format!("'{id}','{id}'")
        );
        assert!(update_id_list(&[]).is_err());
        assert!(update_id_list(&[id, "x'; calc; '".into()]).is_err());
    }

    fn table(header: [&str; 5], rows: &[[&str; 5]]) -> String {
        let widths: Vec<_> = (0..5)
            .map(|i| {
                rows.iter()
                    .map(|r| r[i].width())
                    .chain([header[i].width()])
                    .max()
                    .unwrap()
            })
            .collect();
        let line = |row: &[&str; 5]| {
            row.iter()
                .enumerate()
                .map(|(i, cell)| {
                    format!(
                        "{cell}{}",
                        " ".repeat(if i < 4 {
                            widths[i] - cell.width() + 1
                        } else {
                            0
                        })
                    )
                })
                .collect::<String>()
        };
        format!(
            "{}\n{}\n{}\n",
            line(&header),
            "-".repeat(widths.iter().sum::<usize>() + 4),
            rows.iter().map(line).collect::<Vec<_>>().join("\n")
        )
    }

    #[test]
    fn checks_never_select_an_upgrade_to_install() {
        assert_eq!(LIST_UPGRADES_ARGS[0], "upgrade");
        for mutation in ["--id", "--all", "--name", "--query"] {
            assert!(!LIST_UPGRADES_ARGS.contains(&mutation));
        }
        assert!(LIST_UPGRADES_ARGS
            .windows(2)
            .any(|a| a == ["--source", "winget"]));
    }

    #[test]
    fn source_filtered_winget_output_has_no_source_column() {
        let output = "Name       ID                   Version Verfügbar\n\
-------------------------------------------------\n\
GridCraft  ArtCraft.GridCraft   0.9.0   0.16.0\n\
OBS Studio OBSProject.OBSStudio 32.2.2  33.0.0\n\
Syncthing  Syncthing.Syncthing  2.1.5   2.1.7\n\
WordCraft  ArtCraft.WordCraft   0.7.0   0.18.1\n\
5 Aktualisierungen verfügbar.\n\n\
Für die folgenden Pakete ist eine explizite Zielgruppenadressierung erforderlich:\n\
Name       ID                   Version Verfügbar\n\
-------------------------------------------------\n\
Other      Vendor.Explicit      1.0     2.0\n";
        let apps = parse_upgrade_result(0, output, "").unwrap();
        assert_eq!(apps.len(), 4);
        assert_eq!(apps[1]["id"], "OBSProject.OBSStudio");
        assert_eq!(apps[1]["version"], "32.2.2");
        assert_eq!(apps[1]["available"], "33.0.0");
        assert_eq!(apps[1]["source"], "winget");
        let output = table(
            [
                "Nom du logiciel",
                "Identifiant",
                "Version installee",
                "Disponible",
                "",
            ],
            &[
                [
                    "编辑器 中文",
                    "Vendor.Editor",
                    "1.0 preview",
                    "2.0 beta",
                    "",
                ],
                ["Other", "Vendor.Other", "3.0", "4.0", ""],
            ],
        );
        assert_eq!(
            parse_upgrade_result(0, &output, "").unwrap()[0]["available"],
            "2.0 beta"
        );
    }

    #[test]
    fn only_an_internal_error_is_queried_again_and_only_once() {
        for (codes, calls, last) in [
            (vec![INTERNAL_ERROR, 0], 2, 0),
            (vec![INTERNAL_ERROR, INTERNAL_ERROR, 0], 2, INTERNAL_ERROR),
            (vec![2, 0], 1, 2),
        ] {
            let mut n = 0;
            let result = retry_internal_error(|| {
                n += 1;
                Ok((codes[n - 1], String::new(), String::new()))
            });
            assert_eq!((n, result.unwrap().0), (calls, last));
        }
    }

    #[test]
    fn internal_winget_failure_is_not_no_updates() {
        let error = parse_upgrade_result(-1978335231, "", "").unwrap_err();
        assert!(error.contains("0x8A150001"));
        assert!(error.contains("internal error"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Read-only query of installed packages and the WinGet source"]
    fn live_winget_upgrade_listing_parses() {
        let apps = available_app_updates().unwrap();
        println!("Parsed {} available app updates", apps.len());
        assert!(apps
            .iter()
            .all(|app| app["id"].as_str().is_some_and(valid_package_id)
                || app["targetable"] == false));
    }

    #[test]
    fn localized_headers_and_wide_names_do_not_shift_ids() {
        let output = table(
            [
                "Nom du logiciel",
                "Identifiant",
                "Version installee",
                "Disponible",
                "Source",
            ],
            &[
                ["编辑器 中文", "Vendor.Editor", "1.0", "2.0", "winget"],
                [
                    "A normal application",
                    "Vendor.App",
                    "Unknown",
                    "3.2",
                    "winget",
                ],
            ],
        );
        let apps = parse_upgrade_result(0, &output, "").unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0]["name"], "编辑器 中文");
        assert_eq!(apps[0]["id"], "Vendor.Editor");
        assert_eq!(apps[0]["version"], "1.0");
        assert_eq!(apps[0]["available"], "2.0");
        assert_eq!(apps[1]["id"], "Vendor.App");
        assert_eq!(apps[1]["version"], "Unknown");
    }

    #[test]
    fn no_updates_is_empty_but_tool_errors_are_not() {
        assert!(parse_upgrade_result(2, "", "Internet unavailable").is_err());
        for code in [-1978335212, -1978335189] {
            assert!(parse_upgrade_result(code, "Keine Aktualisierung", "")
                .unwrap()
                .is_empty());
        }
        assert!(parse_upgrade_result(5, "", "Access denied")
            .unwrap_err()
            .contains("Access denied"));
        assert!(parse_upgrade_result(0, "unexpected output", "").is_err());
        let output = table(
            ["名称", "ID", "版本", "可用", "源"],
            &[["应用程序", "Vendor.App", "1.0", "2.0", "winget"]],
        );
        assert_eq!(
            parse_upgrade_result(0, &output, "").unwrap()[0]["id"],
            "Vendor.App"
        );
    }

    #[test]
    fn version_spaces_cannot_become_package_ids() {
        let output = table(
            ["Name", "Id", "Version", "Available", "Source"],
            &[
                ["Example", "Vendor.App", "1.0 preview", "2.0 beta", "winget"],
                [
                    "第二个",
                    "Vendor.Other",
                    "3.0",
                    "4.0 release candidate",
                    "winget",
                ],
            ],
        );
        let apps = parse_upgrade_result(0, &output, "").unwrap();
        assert_eq!(apps[0]["id"], "Vendor.App");
        assert_eq!(apps[0]["version"], "1.0 preview");
        assert_eq!(apps[0]["available"], "2.0 beta");
        assert_eq!(apps[1]["id"], "Vendor.Other");
        assert_eq!(apps[1]["available"], "4.0 release candidate");
    }

    #[test]
    fn single_localized_row_can_share_spaces_with_the_header() {
        let output = table(
            [
                "Nom du logiciel",
                "Identifiant",
                "Version installee",
                "Disponible",
                "Source",
            ],
            &[["App du test", "Vendor.App", "1.0", "2.0", "winget"]],
        );
        let apps = parse_upgrade_result(0, &output, "").unwrap();
        assert_eq!(apps[0]["name"], "App du test");
        assert_eq!(apps[0]["id"], "Vendor.App");
    }

    #[test]
    fn package_ids_cannot_be_options() {
        for ok in [
            "Mozilla.Firefox",
            "Valve.Steam",
            r"ARP\Machine\X64\{1D8E6291-B0D5-35EC-8441-6616F567A0F7}",
            "9NBLGGH4NNS1",
        ] {
            assert!(valid_package_id(ok), "{ok}");
        }
        for bad in ["", "--manifest", "-h", "a b", "Mozilla.Fire…", "a\nb"] {
            assert!(!valid_package_id(bad), "{bad:?}");
        }
    }
}
