//! Privacy Center, catalog of Windows privacy tweaks with apply/revert/check.
//! Registry targets are read directly and service checks are batched.

pub(crate) mod controls;
use crate::ps;
use crate::safety;
use controls::State;
use serde_json::{json, Value};

struct PrivacyTweak {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    risk: &'static str,
    apply: &'static str, // PS script
    /// PS expression returning $true when the privacy tweak IS applied.
    check: &'static str,
}

// Helper macro so long registry paths stay readable.
#[allow(unused_macros)]
macro_rules! regget {
    ($path:expr, $name:expr) => {
        concat!(
            "(Get-ItemProperty -Path '",
            $path,
            "' -Name '",
            $name,
            "' -ErrorAction SilentlyContinue).'",
            $name,
            "'"
        )
    };
}

static TWEAKS: &[PrivacyTweak] = &[
    // ── Telemetry ────────────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_telemetry_basic",
        name:        "Set Telemetry to Minimum",
        category:    "Telemetry",
        description: "Sets AllowTelemetry to 1 (Basic), lowest value for Home/Pro. Prevents sending Enhanced/Full diagnostic data.",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'; if(!(Test-Path $p)){New-Item -Path $p -Force|Out-Null}; Set-ItemProperty -Path $p -Name AllowTelemetry -Value 1 -Type DWord; Set-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection' -Name AllowTelemetry -Value 1 -Type DWord -ErrorAction SilentlyContinue"#,
        check:       r#"$v = (Get-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection' -ErrorAction SilentlyContinue).AllowTelemetry; $null -ne $v -and $v -le 1"#,
    },
    PrivacyTweak {
        id:          "prv_diagtrack_off",
        name:        "Disable DiagTrack Service",
        category:    "Telemetry",
        description: "Stops and disables the Connected User Experiences and Telemetry service. Prevents periodic upload of diagnostic data.",
        risk:        "Low",
        apply:       "Stop-Service -Name DiagTrack -Force -ErrorAction SilentlyContinue; Set-Service -Name DiagTrack -StartupType Disabled -ErrorAction SilentlyContinue",
        check:       "(Get-Service -Name DiagTrack -ErrorAction SilentlyContinue).StartType -eq 'Disabled'",
    },
    PrivacyTweak {
        id:          "prv_ceip_off",
        name:        "Disable CEIP (Customer Experience Program)",
        category:    "Telemetry",
        description: "Disables the Customer Experience Improvement Program (SQMClient).",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SOFTWARE\Policies\Microsoft\SQMClient\Windows'; if(!(Test-Path $p)){New-Item -Path $p -Force -ErrorAction SilentlyContinue|Out-Null}; Set-ItemProperty -Path $p -Name CEIPEnable -Value 0 -Type DWord -ErrorAction SilentlyContinue; 'OK'"#,
        check:       "(Get-ItemProperty 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\SQMClient\\Windows' -ErrorAction SilentlyContinue).CEIPEnable -eq 0",
    },
    PrivacyTweak {
        id:          "prv_wer_off",
        name:        "Disable Windows Error Reporting",
        category:    "Telemetry",
        description: "Prevents crash dumps and error reports from being sent to Microsoft.",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting'; Set-ItemProperty -Path $p -Name Disabled -Value 1 -Type DWord; Stop-Service -Name WerSvc -Force -ErrorAction SilentlyContinue; Set-Service -Name WerSvc -StartupType Disabled -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\Windows Error Reporting' -ErrorAction SilentlyContinue).Disabled -eq 1",
    },
    PrivacyTweak {
        id:          "prv_dmwap_off",
        name:        "Disable WAP Push Service",
        category:    "Telemetry",
        description: "Disables dmwappushservice, used for telemetry routing, not needed for normal user applications.",
        risk:        "Low",
        apply:       "Stop-Service -Name dmwappushservice -Force -ErrorAction SilentlyContinue; Set-Service -Name dmwappushservice -StartupType Disabled -ErrorAction SilentlyContinue",
        check:       "(Get-Service -Name dmwappushservice -ErrorAction SilentlyContinue).StartType -eq 'Disabled'",
    },

    // ── Werbung & Personalisierung ────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_startmenu_suggestions_off",
        name:        "Disable Start Menu Suggestions",
        category:    "Advertising",
        description: "Removes app suggestions, sponsored content, and tips from the Start menu.",
        risk:        "Low",
        apply:       r#"$p='HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Set-ItemProperty -Path $p -Name SystemPaneSuggestionsEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue; Set-ItemProperty -Path $p -Name SoftLandingEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue; Set-ItemProperty -Path $p -Name SubscribedContent-338388Enabled -Value 0 -Type DWord -ErrorAction SilentlyContinue; Set-ItemProperty -Path $p -Name SubscribedContent-338389Enabled -Value 0 -Type DWord -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager' -ErrorAction SilentlyContinue).SystemPaneSuggestionsEnabled -eq 0",
    },
    PrivacyTweak {
        id:          "prv_app_launch_tracking_off",
        name:        "Disable App Launch Tracking",
        category:    "Advertising",
        description: "Prevents Windows from tracking launched apps (used for Start menu sorting and advertising).",
        risk:        "Low",
        apply:       r#"$p='HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced'; Set-ItemProperty -Path $p -Name Start_TrackProgs -Value 0 -Type DWord -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced' -ErrorAction SilentlyContinue).Start_TrackProgs -eq 0",
    },

    // ── Suche & Cortana ───────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_bing_search_off",
        name:        "Disable Bing Search in Start Menu",
        category:    "Search",
        description: "Prevents local Start menu searches from being forwarded to Bing / the internet.",
        risk:        "Low",
        apply:       r#"$p='HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Search'; Set-ItemProperty -Path $p -Name BingSearchEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue; Set-ItemProperty -Path $p -Name CortanaConsent -Value 0 -Type DWord -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Search' -ErrorAction SilentlyContinue).BingSearchEnabled -eq 0",
    },
    PrivacyTweak {
        id:          "prv_search_highlights_off",
        name:        "Disable Search Highlights",
        category:    "Search",
        description: "Removes trending and highlighted content from Windows Search.",
        risk:        "Low",
        apply:       r#"$p='HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\SearchSettings'; if(!(Test-Path $p)){New-Item -Path $p -Force|Out-Null}; Set-ItemProperty -Path $p -Name IsDynamicSearchBoxEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\SearchSettings' -ErrorAction SilentlyContinue).IsDynamicSearchBoxEnabled -eq 0",
    },

    // ── Aktivitätsverlauf ─────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_activity_history_off",
        name:        "Disable Activity History",
        category:    "Activity History",
        description: "Disables Activity Feed, publishing, and upload. Prevents saving activities for the Timeline.",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SOFTWARE\Policies\Microsoft\Windows\System'; if(!(Test-Path $p)){New-Item -Path $p -Force|Out-Null}; Set-ItemProperty -Path $p -Name EnableActivityFeed -Value 0 -Type DWord; Set-ItemProperty -Path $p -Name PublishUserActivities -Value 0 -Type DWord; Set-ItemProperty -Path $p -Name UploadUserActivities -Value 0 -Type DWord"#,
        check:       "(Get-ItemProperty 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\System' -ErrorAction SilentlyContinue).EnableActivityFeed -eq 0",
    },

    // ── Eingabe & Handschrift ─────────────────────────────────────────────────

    // ── Standort ──────────────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_location_off",
        name:        "Disable Location Service",
        category:    "Location",
        description: "Disables the Windows Location Service (lfsvc). Apps can no longer retrieve GPS/network location.",
        risk:        "Medium",
        apply:       r#"Stop-Service -Name lfsvc -Force -ErrorAction SilentlyContinue; Set-Service -Name lfsvc -StartupType Disabled -ErrorAction SilentlyContinue; $p='HKLM:\SYSTEM\CurrentControlSet\Services\lfsvc\Service\Configuration'; if(Test-Path $p){ Set-ItemProperty -Path $p -Name Status -Value 0 -Type DWord -ErrorAction SilentlyContinue }"#,
        check:       "(Get-Service -Name lfsvc -ErrorAction SilentlyContinue).StartType -eq 'Disabled'",
    },

    // ── Feedback ──────────────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_feedback_never",
        name:        "Disable Feedback Requests",
        category:    "Feedback",
        description: "Sets feedback frequency to Never, prevents Windows feedback dialogs from appearing.",
        risk:        "Low",
        apply:       r#"$p='HKCU:\SOFTWARE\Microsoft\Siuf\Rules'; if(!(Test-Path $p)){New-Item -Path $p -Force|Out-Null}; Set-ItemProperty -Path $p -Name NumberOfSIUFInPeriod -Value 0 -Type DWord; Remove-ItemProperty -Path $p -Name PeriodInNanoSeconds -ErrorAction SilentlyContinue"#,
        check:       "(Get-ItemProperty 'HKCU:\\SOFTWARE\\Microsoft\\Siuf\\Rules' -ErrorAction SilentlyContinue).NumberOfSIUFInPeriod -eq 0",
    },

    // ── Delivery Optimization ─────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_delivery_opt_off",
        name:        "Disable Delivery Optimization P2P",
        category:    "Network",
        description: "Prevents Windows from uploading update files to other PCs on the internet. Downloads from Microsoft still work.",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization'; if(!(Test-Path $p)){New-Item -Path $p -Force|Out-Null}; Set-ItemProperty -Path $p -Name DODownloadMode -Value 0 -Type DWord"#,
        check:       "(Get-ItemProperty 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\DeliveryOptimization' -ErrorAction SilentlyContinue).DODownloadMode -eq 0",
    },

    // ── Maps ──────────────────────────────────────────────────────────────────
    PrivacyTweak {
        id:          "prv_maps_update_off",
        name:        "Disable Automatic Map Updates",
        category:    "Network",
        description: "Prevents Windows from downloading offline map data in the background.",
        risk:        "Low",
        apply:       r#"$p='HKLM:\SYSTEM\Maps'; if(Test-Path $p){ Set-ItemProperty -Path $p -Name AutoUpdateEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue }"#,
        check:       "(Get-ItemProperty 'HKLM:\\SYSTEM\\Maps' -ErrorAction SilentlyContinue).AutoUpdateEnabled -eq 0",
    },
];

/// Privacy items retired from the Privacy Center: (id, reason). They no
/// longer control anything on current Windows, so they cannot be applied. The
/// page lists one only while it is active, so it can be reset; the scan still
/// checks them for that reason. A reset needs the journal entry with the
/// captured original (never a guessed default).
pub static RETIRED: &[(&str, &str)] = &[
    (
        "prv_ceip_off",
        "The Customer Experience Improvement Program (SQM) was replaced by Windows diagnostic data in Windows 10; this policy no longer controls anything. Use 'Set Telemetry to Minimum' instead.",
    ),
    (
        "prv_maps_update_off",
        "Microsoft retired the Windows Maps app; without it there are no offline map updates to stop.",
    ),
];

fn retired_reason(id: &str) -> Option<&'static str> {
    RETIRED.iter().find(|(r, _)| *r == id).map(|(_, why)| *why)
}

/// In the catalog and not retired (the single source other pages point to).
#[cfg(test)]
pub(crate) fn is_offered(id: &str) -> bool {
    controls::contains(id) || (TWEAKS.iter().any(|t| t.id == id) && retired_reason(id).is_none())
}

/// Retired items are listed only while active (so they can be reset);
/// everything else is always listed.
fn listed(id: &str, applied: bool) -> bool {
    retired_reason(id).is_none() || applied
}

// ── status check ─────────────────────────────────────────────────────────────

// Batch service reads, including the running state. A missing service on
// one Windows edition must not hide the rest of the catalog.
fn status_script() -> String {
    let checks = TWEAKS
        .iter()
        .filter_map(|t| service_target(t.id))
        .map(|svc| {
            format!(
                r#"
try {{
    $s = Get-Service -Name '{svc}' -ErrorAction Stop
    $r['{svc}'] = if ($s.StartType.ToString() -ne 'Disabled') {{ 'pending' }}
        elseif ($s.Status.ToString() -eq 'Stopped') {{ 'applied' }}
        else {{ 'partial' }}
}} catch {{ $r['{svc}'] = 'unreadable' }}"#
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!("$r=@{{}}; {checks}; $r | ConvertTo-Json -Compress")
}

fn check_one_script(t: &PrivacyTweak) -> String {
    format!("$ErrorActionPreference = 'Stop'; [bool]$({})", t.check)
}

fn check_statuses() -> Result<Value, String> {
    let raw = ps::run(&status_script())?;
    serde_json::from_str(raw.trim())
        .map_err(|error| format!("Privacy scan could not be parsed: {error}"))
}

fn holds_tweak_value(current: &Option<safety::RegVal>, expected: Option<u32>) -> bool {
    matches!((current,expected), (Some(safety::RegVal::Dword(v)),Some(w)) if *v == w)
}

fn inspect_targets(
    id: &str,
    services: &Value,
    mut read: impl FnMut(&str, &str, &str) -> Result<Option<safety::RegVal>, String>,
) -> Result<State, String> {
    let mut complete = true;
    let mut changed = false;
    for &(root, path, name) in registry_targets(id) {
        let current = read(root, path, name)?;
        let expected = expected_dword(id, name);
        let matches = holds_tweak_value(&current, expected);
        // An absent period alone is the Windows default, not evidence that
        // the user disabled feedback.
        changed |= matches;
        complete &= matches || (expected.is_none() && current.is_none());
    }
    if let Some(service) = service_target(id) {
        match services[service].as_str() {
            Some("applied") => changed = true,
            Some("partial") => {
                changed = true;
                complete = false;
            }
            Some("pending") => complete = false,
            _ => return Err(format!("Could not read service {service}")),
        }
    }
    Ok(if complete {
        State::Applied
    } else if changed {
        State::Partial
    } else {
        State::Pending
    })
}

// ── public API ────────────────────────────────────────────────────────────────

pub(crate) fn registry_targets(id: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match id {
        "prv_telemetry_basic" => &[
            (
                r"HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                r"AllowTelemetry",
            ),
            (
                r"HKLM",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection",
                r"AllowTelemetry",
            ),
        ],
        "prv_ceip_off" => &[(
            r"HKLM",
            r"SOFTWARE\Policies\Microsoft\SQMClient\Windows",
            r"CEIPEnable",
        )],
        "prv_wer_off" => &[(
            r"HKLM",
            r"SOFTWARE\Microsoft\Windows\Windows Error Reporting",
            r"Disabled",
        )],
        "prv_startmenu_suggestions_off" => &[
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                r"SystemPaneSuggestionsEnabled",
            ),
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                r"SoftLandingEnabled",
            ),
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                r"SubscribedContent-338388Enabled",
            ),
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                r"SubscribedContent-338389Enabled",
            ),
        ],
        "prv_app_launch_tracking_off" => &[(
            r"HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            r"Start_TrackProgs",
        )],
        "prv_bing_search_off" => &[
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Search",
                r"BingSearchEnabled",
            ),
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Search",
                r"CortanaConsent",
            ),
        ],
        "prv_search_highlights_off" => &[(
            r"HKCU",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\SearchSettings",
            r"IsDynamicSearchBoxEnabled",
        )],
        "prv_activity_history_off" => &[
            (
                r"HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                r"EnableActivityFeed",
            ),
            (
                r"HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                r"PublishUserActivities",
            ),
            (
                r"HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                r"UploadUserActivities",
            ),
        ],
        "prv_location_off" => &[(
            r"HKLM",
            r"SYSTEM\CurrentControlSet\Services\lfsvc\Service\Configuration",
            r"Status",
        )],
        "prv_feedback_never" => &[
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Siuf\Rules",
                r"NumberOfSIUFInPeriod",
            ),
            (
                r"HKCU",
                r"SOFTWARE\Microsoft\Siuf\Rules",
                r"PeriodInNanoSeconds",
            ),
        ],
        "prv_delivery_opt_off" => &[(
            r"HKLM",
            r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            r"DODownloadMode",
        )],
        "prv_maps_update_off" => &[(r"HKLM", r"SYSTEM\Maps", r"AutoUpdateEnabled")],
        "prv_diagtrack_off" | "prv_dmwap_off" => &[],
        _ => &[],
    }
}

pub(crate) fn service_target(id: &str) -> Option<&'static str> {
    match id {
        "prv_diagtrack_off" => Some("DiagTrack"),
        "prv_wer_off" => Some("WerSvc"),
        "prv_dmwap_off" => Some("dmwappushservice"),
        "prv_location_off" => Some("lfsvc"),
        _ => None,
    }
}

fn capture_changes(id: &str) -> Result<Vec<safety::ChangeItem>, String> {
    let mut items = Vec::new();
    if let Some(service) = service_target(id) {
        let state = ps::run(&format!(
            "$s = Get-Service -Name '{service}' -ErrorAction Stop; $s.StartType.ToString(); $s.Status.ToString()"
        ))?;
        let mut lines = state.lines();
        let startup = lines.next().ok_or("Service startup type missing")?.trim();
        let running = lines
            .next()
            .is_some_and(|status| status.trim() == "Running");
        if running {
            items.push(safety::ChangeItem::Command {
                applied: String::new(),
                revert: format!(
                    "powershell -Command Start-Service -Name '{service}' -ErrorAction Stop"
                ),
            });
        }
        items.push(safety::ChangeItem::ServiceStartup {
            service: service.into(),
            prev: startup.into(),
            new: "Disabled".into(),
        });
    }
    for (root, path, name) in registry_targets(id) {
        items.push(safety::ChangeItem::Registry {
            root: (*root).into(),
            path: (*path).into(),
            name: (*name).into(),
            prev: crate::tweaks::reg_read(root, path, name)?,
            // Record the value apply actually writes (some items set 1, not
            // 0). A value apply deletes (expected None) has no RegVal form;
            // it keeps the Dword(0) placeholder, undo only uses `prev`.
            new: safety::RegVal::Dword(expected_dword(id, name).unwrap_or(0)),
        });
    }
    Ok(items)
}

fn expected_dword(id: &str, name: &str) -> Option<u32> {
    if id == "prv_feedback_never" && name == "PeriodInNanoSeconds" {
        return None;
    }
    if id == "prv_telemetry_basic" || id == "prv_wer_off" {
        Some(1)
    } else {
        Some(0)
    }
}

fn verify_applied(t: &PrivacyTweak) -> Result<(), String> {
    if !check_one(t)? {
        return Err(format!(
            "Privacy setting {} did not reach the requested state",
            t.id
        ));
    }
    for (root, path, name) in registry_targets(t.id) {
        let current = crate::tweaks::reg_read(root, path, name)?;
        let expected = expected_dword(t.id, name);
        let matches = match (current, expected) {
            (Some(safety::RegVal::Dword(value)), Some(want)) => value == want,
            (None, None) => true,
            _ => false,
        };
        if !matches {
            return Err(format!(
                "Privacy registry value not updated: {root}/{path}/{name}"
            ));
        }
    }
    if let Some(service) = service_target(t.id) {
        let result = ps::run(&format!(
            "$s = Get-Service -Name '{service}' -ErrorAction Stop; $s.StartType.ToString(); $s.Status.ToString()"
        ))?;
        let mut lines = result.lines();
        if lines.next().is_none_or(|mode| mode.trim() != "Disabled")
            || lines.next().is_none_or(|status| status.trim() != "Stopped")
        {
            return Err(format!("Privacy service {service} is still active"));
        }
    }
    Ok(())
}

fn check_one(t: &PrivacyTweak) -> Result<bool, String> {
    let output = ps::run(&check_one_script(t))?;
    match output.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("Unexpected privacy status for {}: {other}", t.id)),
    }
}

pub fn scan() -> Value {
    let statuses = match check_statuses() {
        Ok(statuses) => statuses,
        Err(error) => return json!({ "error": error, "tweaks": [], "applied": 0, "total": 0 }),
    };
    let journal = match safety::load_current_journal() {
        Ok(entries) => entries,
        Err(error) => return json!({ "error": error, "tweaks": [], "applied": 0, "total": 0 }),
    };
    let mut tweaks = match controls::rows(&journal) {
        Ok(rows) => rows,
        Err(error) => return json!({ "error": error, "tweaks": [], "applied": 0, "total": 0 }),
    };
    let mut retired = Vec::new();
    for t in TWEAKS {
        let state = inspect_targets(t.id, &statuses, crate::tweaks::reg_read);
        let applied = matches!(state, Ok(State::Applied));
        let partial = matches!(state, Ok(State::Partial));
        let captured = journal
            .iter()
            .any(|entry| entry.tweak_id == format!("privacy:{}", t.id) && !entry.reverted);
        if !listed(t.id, applied || partial || captured) {
            continue;
        }
        let entry = json!({
            "id":          t.id,
            "name":        t.name,
            "category":    t.category,
            "description": t.description,
            "risk":        t.risk,
            "applied":     applied,
            "partial": partial,
            "captured": captured,
            "blocked": state.is_err().then_some("unreadable"),
            "canRevert": captured || ((applied || partial) && (retired_reason(t.id).is_none() || !retired_reset_targets(t.id).is_empty())),
            "retired":     retired_reason(t.id).is_some(),
            "retiredReason": retired_reason(t.id),
        });
        if retired_reason(t.id).is_some() {
            retired.push(entry);
        } else {
            tweaks.push(entry);
        }
    }
    let applied = tweaks
        .iter()
        .filter(|t| t["applied"].as_bool().unwrap_or(false))
        .count();
    // Retired items are reported separately: they are not part of the
    // catalog score and have no apply action.
    let total = tweaks.iter().filter(|t| t["blocked"].is_null()).count();
    json!({ "tweaks": tweaks, "retired": retired, "applied": applied, "total": total })
}

pub fn apply(id: String) -> Result<Value, String> {
    if controls::contains(&id) {
        return controls::apply(&id);
    }
    if retired_reason(&id).is_some() {
        return Err(format!(
            "'{id}' was retired because it no longer has any effect. Only reset is still available."
        ));
    }
    let t = TWEAKS
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| format!("Unknown tweak: {id}"))?;
    // Write-ahead journal so privacy tweaks participate in the app-wide Undo
    // (the audit flagged these as mutating without any journal entry).
    let changes = capture_changes(&id)?;
    let entry_id = safety::append_entry(safety::JournalEntry {
        id: format!(
            "privacy-{id}-{}",
            chrono::Local::now().format("%Y%m%d%H%M%S%6f")
        ),
        tweak_id: format!("privacy:{id}"),
        tweak_name: t.name.to_string(),
        origin: None,
        session: None,
        time: chrono::Local::now().to_rfc3339(),
        items: changes,
        reverted: false,
        backup_files: vec![],
        completed: false,
        attempted: 0,
        reverted_items: 0,
        untrusted: false,
    })?;
    safety::with_journal(|entries| {
        if let Some(entry) = entries.iter_mut().find(|entry| entry.id == entry_id) {
            entry.attempted = entry.items.len();
        }
        Ok(())
    })?;
    // The script may have changed some values before failing (or verify
    // found them wrong): restore the captured originals, like the tweak
    // engine does, instead of leaving an open half-applied entry.
    if let Err(e) = ps::run_settled(t.apply).and_then(|_| verify_applied(t)) {
        return match crate::tweaks::revert_entry(&entry_id) {
            Ok(_) => Err(format!("{e}; all changes were rolled back")),
            Err(re) => Err(format!(
                "{e}; rollback incomplete ({re}); restore token: {entry_id}"
            )),
        };
    }
    safety::with_journal(|j| {
        if let Some(en) = j.iter_mut().find(|en| en.id == entry_id) {
            en.completed = true;
        }
        Ok(())
    })?;
    Ok(json!({ "ok": true, "id": id, "entryId": entry_id }))
}

pub fn revert(id: String) -> Result<Value, String> {
    if controls::contains(&id) {
        return controls::revert(&id);
    }
    let Some(t) = TWEAKS.iter().find(|t| t.id == id) else {
        return Err(format!("Unknown tweak: {id}"));
    };
    let entry = safety::load_current_journal()?
        .into_iter()
        .rev()
        .find(|entry| entry.tweak_id == format!("privacy:{id}") && !entry.reverted);
    if let Some(entry) = entry {
        crate::tweaks::revert_entry(&entry.id)?;
        return Ok(json!({ "ok": true, "id": id, "entryId": entry.id }));
    }
    if retired_reason(&id).is_none() {
        return reset_to_windows_defaults(t);
    }
    reset_retired_without_journal(t)
}

/// Windows default of a privacy value: `None` = absent (policies "not
/// configured", settings Windows fills in itself), `Some(v)` = that DWORD.
fn windows_default(path: &str, name: &str) -> Option<Option<u32>> {
    let p = path.to_ascii_lowercase();
    if p.starts_with("software\\policies\\") || p.contains("\\policies\\datacollection") {
        return Some(None);
    }
    Some(match name {
        "Disabled" if p.ends_with("windows error reporting") => None,
        "Enabled" if p.ends_with("advertisinginfo") => Some(1),
        "TailoredExperiencesWithDiagnosticDataEnabled" => Some(1),
        "SystemPaneSuggestionsEnabled"
        | "SoftLandingEnabled"
        | "SubscribedContent-338388Enabled"
        | "SubscribedContent-338389Enabled"
        | "SubscribedContent-338393Enabled" => Some(1),
        "Start_TrackProgs" => Some(1),
        "BingSearchEnabled" | "CortanaConsent" => None,
        "IsDynamicSearchBoxEnabled" => Some(1),
        "RestrictImplicitInkCollection" | "RestrictImplicitTextCollection" => Some(0),
        "HarvestContacts" => Some(1),
        "Status" if p.ends_with("lfsvc\\service\\configuration") => Some(1),
        "NumberOfSIUFInPeriod" | "PeriodInNanoSeconds" => None,
        "AutoUpdateEnabled" => Some(1),
        _ => return None,
    })
}

/// Windows default start type of the services privacy items disable.
fn service_default(service: &str) -> Option<&'static str> {
    match service {
        "DiagTrack" => Some("Automatic"),
        "WerSvc" | "dmwappushservice" | "lfsvc" => Some("Manual"),
        _ => None,
    }
}

/// Undo without a saved previous state (applied by another tool or an older
/// version): values that still hold what this item writes go back to the
/// Windows default after the key is exported, a disabled service gets its
/// default start type, and the result is read back.
fn reset_to_windows_defaults(t: &PrivacyTweak) -> Result<Value, String> {
    let _engine = crate::tweaks::engine_guard()?;
    // Preflight every target before the first write, including for partial resets.
    let services = if service_target(t.id).is_some() {
        check_statuses()?
    } else {
        Value::Null
    };
    if inspect_targets(t.id, &services, crate::tweaks::reg_read)? == State::Pending {
        return Err(format!("{} is not active, nothing to undo", t.id));
    }
    let mut backups = Vec::new();
    for (root, path, name) in registry_targets(t.id) {
        let current = crate::tweaks::reg_read(root, path, name)?;
        if !holds_tweak_value(&current, expected_dword(t.id, name)) {
            continue;
        }
        let default = windows_default(path, name)
            .ok_or_else(|| format!("no known Windows default for {root}\\{path}\\{name}"))?;
        backups.push(safety::backup_registry_key(root, path)?);
        let item = safety::ChangeItem::Registry {
            root: (*root).into(),
            path: (*path).into(),
            name: (*name).into(),
            prev: default.map(safety::RegVal::Dword),
            new: safety::RegVal::Dword(0),
        };
        crate::tweaks::revert_item(&item)?;
    }
    if let Some(service) = service_target(t.id) {
        let start = ps::run(&format!(
            "(Get-Service -Name '{service}' -ErrorAction Stop).StartType.ToString()"
        ))?;
        if start.trim() == "Disabled" {
            let default = service_default(service)
                .ok_or_else(|| format!("no known Windows default for service {service}"))?;
            crate::tweaks::apply_item(&safety::ChangeItem::ServiceStartup {
                service: service.into(),
                prev: String::new(),
                new: default.into(),
            })?;
        }
    }
    let services = if service_target(t.id).is_some() {
        check_statuses()?
    } else {
        Value::Null
    };
    if inspect_targets(t.id, &services, crate::tweaks::reg_read)? != State::Pending {
        return Err(format!(
            "{} is still active after the reset: a policy or another tool sets it again.",
            t.id
        ));
    }
    Ok(json!({ "ok": true, "id": t.id, "backups": backups, "windowsDefault": true }))
}

/// Registry values a journal-less reset of a retired item removes. Only values
/// that still hold exactly what the item writes are touched.
fn retired_reset_targets(id: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    if retired_reason(id).is_some() {
        registry_targets(id)
    } else {
        &[]
    }
}

/// A retired item cannot be re-applied to get a journal entry, so without one
/// it would stay forever. Its values have no effect on current Windows; the
/// value is removed (for a policy, "not configured" is the Windows default by
/// definition) after exporting the key, and the result is read back.
fn reset_retired_without_journal(t: &PrivacyTweak) -> Result<Value, String> {
    let mut backups = Vec::new();
    for (root, path, name) in retired_reset_targets(t.id) {
        let current = crate::tweaks::reg_read(root, path, name)?;
        let want = expected_dword(t.id, name);
        let holds_tweak_value = matches!(
            (&current, want),
            (Some(safety::RegVal::Dword(v)), Some(w)) if *v == w
        );
        if !holds_tweak_value {
            continue;
        }
        backups.push(safety::backup_registry_key(root, path)?);
        let key = format!("{root}\\{path}");
        ps::exec("reg.exe", &["delete", &key, "/v", name, "/f"])
            .map_err(|e| format!("Removing {key}\\{name} failed: {}", e.trim()))?;
    }
    if check_one(t)? {
        return Err(format!(
            "{} is still active after the reset: a policy or another tool sets it again.",
            t.id
        ));
    }
    Ok(json!({ "ok": true, "id": t.id, "backups": backups }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_privacy_value_has_a_windows_default() {
        for t in super::TWEAKS {
            for (root, path, name) in super::registry_targets(t.id) {
                assert!(
                    super::windows_default(path, name).is_some(),
                    "{}: {root}\\{path}\\{name}",
                    t.id
                );
            }
            if let Some(svc) = super::service_target(t.id) {
                assert!(super::service_default(svc).is_some(), "{svc}");
            }
        }
    }

    use super::{expected_dword, listed, registry_targets, service_target, RETIRED, TWEAKS};

    /// Regression: a statement-list check inside `[bool]( )` made the whole
    /// scan script unparsable, so the Privacy Center showed a parser error.
    /// Only parses the generated scripts (nothing is executed).
    #[cfg(windows)]
    #[test]
    fn generated_status_scripts_parse() {
        let mut scripts = vec![super::status_script()];
        scripts.extend(TWEAKS.iter().map(super::check_one_script));
        for script in scripts {
            let out = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "$t = $null; $e = $null; \
                     [void][System.Management.Automation.Language.Parser]::ParseInput($env:ADHO_SCRIPT, [ref]$t, [ref]$e); \
                     $e.Count",
                ])
                .env("ADHO_SCRIPT", &script)
                .output()
                .unwrap();
            let errors = String::from_utf8_lossy(&out.stdout).trim().to_string();
            assert_eq!(errors, "0", "script does not parse: {script}");
        }
    }

    #[test]
    fn telemetry_check_requires_the_value_to_exist() {
        let t = TWEAKS
            .iter()
            .find(|t| t.id == "prv_telemetry_basic")
            .unwrap();
        // `$null -le 1` is $true in PowerShell; a missing value must not
        // count as applied.
        assert!(t.check.contains("$null -ne $v"));
    }

    #[test]
    fn reset_preserves_custom_feedback_period() {
        let expected = expected_dword("prv_feedback_never", "PeriodInNanoSeconds");
        assert!(!super::holds_tweak_value(
            &Some(crate::safety::RegVal::Dword(42)),
            expected
        ));
        assert!(!super::holds_tweak_value(&None, expected));
    }

    #[test]
    fn legacy_status_checks_all_registry_and_service_targets() {
        use super::{inspect_targets, State};
        use crate::safety::RegVal::Dword;
        use serde_json::json;
        for id in [
            "prv_startmenu_suggestions_off",
            "prv_activity_history_off",
            "prv_bing_search_off",
            "prv_telemetry_basic",
        ] {
            let targets = registry_targets(id);
            for missing in targets {
                assert_eq!(
                    inspect_targets(id, &json!({}), |r, p, n| Ok(if &(r, p, n) == missing {
                        None
                    } else {
                        expected_dword(id, n).map(Dword)
                    }))
                    .unwrap(),
                    State::Partial
                );
            }
            assert_eq!(
                inspect_targets(id, &json!({}), |_, _, n| Ok(
                    expected_dword(id, n).map(Dword)
                ))
                .unwrap(),
                State::Applied
            );
        }
        assert_eq!(
            inspect_targets("prv_feedback_never", &json!({}), |_, _, _| Ok(None)).unwrap(),
            State::Pending
        );
        assert_eq!(
            inspect_targets("prv_wer_off", &json!({"WerSvc":"partial"}), |_, _, _| Ok(
                Some(Dword(1))
            ))
            .unwrap(),
            State::Partial
        );
        assert!(
            inspect_targets("prv_bing_search_off", &json!({}), |_, _, _| Err(
                "denied".into()
            ))
            .is_err()
        );
    }

    #[test]
    fn journal_records_the_value_apply_writes() {
        for (_, _, name) in registry_targets("prv_telemetry_basic") {
            assert_eq!(expected_dword("prv_telemetry_basic", name), Some(1));
        }
    }

    #[test]
    fn every_privacy_tweak_has_an_exact_undo_target() {
        for tweak in TWEAKS {
            assert!(
                !registry_targets(tweak.id).is_empty() || service_target(tweak.id).is_some(),
                "missing snapshot targets for {}",
                tweak.id
            );
        }
    }

    #[test]
    fn retired_items_exist_and_keep_an_exact_undo_target() {
        for (id, reason) in RETIRED {
            assert!(TWEAKS.iter().any(|t| t.id == *id), "{id} not in catalog");
            assert!(!registry_targets(id).is_empty(), "{id} has no undo target");
            assert!(!reason.is_empty());
        }
    }

    #[test]
    fn retired_items_are_listed_only_while_active() {
        assert!(!listed("prv_ceip_off", false));
        assert!(listed("prv_ceip_off", true));
        assert!(!listed("prv_maps_update_off", false));
        assert!(listed("prv_telemetry_basic", false));
        assert!(listed("prv_telemetry_basic", true));
    }

    #[test]
    fn journal_less_reset_only_for_retired_items() {
        for (id, _) in RETIRED {
            assert!(!super::retired_reset_targets(id).is_empty(), "{id}");
        }
        assert!(super::retired_reset_targets("prv_telemetry_basic").is_empty());
        assert!(super::retired_reset_targets("prv_adid_off").is_empty());
    }

    #[test]
    fn retired_items_cannot_be_applied() {
        for (id, _) in RETIRED {
            let err = super::apply(id.to_string()).unwrap_err();
            assert!(err.contains("retired"), "{id}: {err}");
        }
    }
}
