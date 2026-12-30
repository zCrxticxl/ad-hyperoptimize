//! Rule-based analysis engine: turns raw scan data into prioritized,
//! human-readable findings with severity scores and linked tweaks.
//! Deliberately deterministic & explainable, every finding states its
//! evidence. (An LLM hook could be layered on top; nothing here pretends.)
//!
//! Each finding carries a stable `code` + raw `params` alongside the
//! English `title`/`detail`/`recommendation`/`summary` strings. The English
//! strings remain the source of truth for the JSON export and HTML report
//! (report.rs, Rust-side, no i18n). The live Dashboard UI instead localizes
//! via `code`+`params` through src/localize.ts (see `localizeFinding`),
//! so findings/summary now respect the selected UI language there.

use crate::scan::{disk_health, disk_media};
use chrono::Datelike;
use serde_json::{json, Value};

/// WMI returns a single object (not array) when there's only 1 result.
/// This normalizes to a slice of refs so callers don't need to handle both.
fn wmi_arr(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) if !o.contains_key("error") => vec![v],
        _ => vec![],
    }
}

fn volume_letter(value: &Value) -> Option<char> {
    let raw = value.as_str()?;
    let raw = raw.strip_suffix(':').unwrap_or(raw);
    let mut chars = raw.chars();
    let letter = chars.next()?;
    (letter.is_ascii_alphabetic() && chars.next().is_none()).then(|| letter.to_ascii_uppercase())
}

/// Milliseconds since the Unix epoch from a date as Windows PowerShell 5.1's
/// ConvertTo-Json writes it: `/Date(1698765432100)/` (DateTimeOffset adds
/// `+0100`). RFC 3339 strings (other serializers) are accepted too.
fn ps_date_ms(s: &str) -> Option<i64> {
    if let Some(inner) = s
        .trim()
        .strip_prefix("/Date(")
        .and_then(|r| r.strip_suffix(")/"))
    {
        let end = inner[1..]
            .find(['+', '-'])
            .map(|i| i + 1)
            .unwrap_or(inner.len());
        return inner[..end].parse().ok();
    }
    chrono::DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|d| d.timestamp_millis())
}

struct Finding {
    severity: u8, // 1 info, 2 low, 3 medium, 4 high, 5 critical
    code: &'static str,
    title: String,
    detail: String,
    recommendation: String,
    tweak_ids: Vec<&'static str>,
    params: Value,
}

/// Power saver scheme GUID: locale-invariant, unlike the plan name that
/// `powercfg /getactivescheme` prints around it.
const PLAN_POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

/// True when `powercfg /getactivescheme` reports the stock Power saver plan.
fn plan_is_power_saver(raw: &str) -> bool {
    raw.split_whitespace()
        .any(|t| t.eq_ignore_ascii_case(PLAN_POWER_SAVER))
}

fn f(
    severity: u8,
    code: &'static str,
    title: &str,
    detail: String,
    rec: &str,
    tweaks: Vec<&'static str>,
    params: Value,
) -> Finding {
    Finding {
        severity,
        code,
        title: title.into(),
        detail,
        recommendation: rec.into(),
        tweak_ids: tweaks,
        params,
    }
}

pub fn analyze(scan: &Value, security: &Value, cleanup: &Value) -> Value {
    let mut findings: Vec<Finding> = Vec::new();
    let mut incomplete = Vec::new();

    // RAM pressure, use *available* memory (Win32_PerfFormattedData_PerfOS_
    // Memory.AvailableBytes, which includes reclaimable standby cache) instead
    // of FreePhysicalMemory: Windows aggressively caches, so "free" sits near
    // zero on healthy systems and used >85% was a permanent false positive.
    let total_memory = scan["os"]["TotalVisibleMemorySize"]
        .as_u64()
        .filter(|&n| n > 0);
    let available_memory = scan["os"]["AvailableBytes"]
        .as_u64()
        .map(|b| b as f64 / 1024.0)
        .or_else(|| scan["os"]["FreePhysicalMemory"].as_u64().map(|k| k as f64));
    if let (Some(total), Some(avail_kb)) = (total_memory, available_memory) {
        // AvailableBytes (Win32_PerfFormattedData_PerfOS_Memory) is in bytes;
        // FreePhysicalMemory (fallback) is in KB, normalize both to KB.
        let used_pct = 100.0 - (avail_kb / total as f64 * 100.0);
        if used_pct > 85.0 {
            let total_gb = total as f64 / 1_048_576.0;
            findings.push(f(4, "high_mem_pressure", "High memory pressure",
                format!("{used_pct:.0}% of {total_gb:.1} GB RAM in use at scan time. Sustained >85% causes paging and stutter."),
                "Review top memory processes on the Monitor page; close what you do not need while gaming.",
                vec![],
                json!({ "pct": (used_pct).round(), "totalGb": (total_gb * 10.0).round() / 10.0 })));
        }
    } else {
        incomplete.push("memory");
    }

    // System drive nearly full
    let system_volume = volume_letter(&scan["os"]["SystemDrive"]).and_then(|letter| {
        wmi_arr(&scan["volumes"]).into_iter().find_map(|v| {
            if volume_letter(&v["DriveLetter"]) != Some(letter) {
                return None;
            }
            let (size, remaining) = (v["Size"].as_f64()?, v["SizeRemaining"].as_f64()?);
            (size > 0.0 && remaining >= 0.0 && remaining <= size)
                .then(|| (format!("{letter}:"), 100.0 * remaining / size))
        })
    });
    if let Some((drive, free_pct)) = system_volume {
        if free_pct < 10.0 {
            findings.push(f(4, "sys_drive_full", "System drive almost full",
                format!("{drive} has {free_pct:.1}% free. Below ~10% Windows update and paging performance degrade."),
                "Run Cleanup; consider disabling hibernation to reclaim hiberfil.sys.",
                vec!["hibernate_off"],
                json!({ "drive": drive, "freePct": (free_pct * 10.0).round() / 10.0 })));
        }
    } else {
        incomplete.push("systemDrive");
    }

    // HDD as a system disk
    let disks = wmi_arr(&scan["disks"]);
    if disks.is_empty()
        || disks
            .iter()
            .any(|d| matches!(disk_health(&d["HealthStatus"]), None | Some("Unknown")))
    {
        incomplete.push("disks");
    }
    if disks
        .iter()
        .any(|d| disk_media(&d["MediaType"]) == Some("HDD"))
    {
        findings.push(f(3, "mechanical_hdd", "Mechanical HDD detected",
            "An HDD is present. If Windows boots from it, this is the single biggest bottleneck, no software tweak comes close to an SSD upgrade.".into(),
            "If Windows is installed on the HDD, migrating to an SSD helps more than software tweaks. Do NOT disable SysMain on HDD systems.",
            vec![],
            json!({})));
    }

    // SMART health, only concrete Warning/Unhealthy states are flagged;
    // "Unknown" is the normal value on machines/controllers without SMART
    // exposure (virtual disks, some NVMe). Treat it as incomplete, not failing.
    for d in disks {
        if let Some(h) = disk_health(&d["HealthStatus"]) {
            let (sev, code, title) = match h {
                "Unhealthy" => (5, "disk_health_warning", "Disk health warning"),
                "Warning" => (3, "disk_health_warning", "Disk health warning"),
                _ => continue,
            };
            let name = d["FriendlyName"].as_str().unwrap_or("?");
            findings.push(f(
                sev,
                code,
                title,
                format!("'{name}' reports HealthStatus={h}. Back up data NOW."),
                "Back up immediately and check SMART details; plan replacement.",
                vec![],
                json!({ "name": name, "health": h }),
            ));
        }
    }

    // Startup bloat
    if let Some(items) = scan["startup_items"].as_array() {
        if items.len() > 10 {
            findings.push(f(
                3,
                "heavy_startup",
                "Heavy startup load",
                format!(
                    "{} programs launch at login. Each adds boot time and idle RAM.",
                    items.len()
                ),
                // No tweak: startup_delay_off has no proven benefit, and the
                // real fix is disabling entries on the Startup page.
                "Disable nonessential entries on the Startup page.",
                vec![],
                json!({ "count": items.len() }),
            ));
        }
    }

    // Device manager problems
    match scan.get("drivers_problem") {
        None => incomplete.push("deviceProblems"),
        Some(v) if v.get("error").is_some() => incomplete.push("deviceProblems"),
        Some(v) => {
            let devs = wmi_arr(v);
            if !devs.is_empty() {
                findings.push(f(
                    3,
                    "driver_problems",
                    "Devices with driver problems",
                    format!(
                        "{} device(s) report ConfigManager error codes (missing/broken drivers).",
                        devs.len()
                    ),
                    "Open Device Manager and update or reinstall the flagged drivers.",
                    vec![],
                    json!({ "count": devs.len() }),
                ));
            } else if !v.is_null() && !v.is_array() {
                incomplete.push("deviceProblems");
            }
        }
    }

    // Defender / firewall off
    let defender = security["defender"]["RealTimeProtectionEnabled"].as_bool();
    if defender.is_none() {
        incomplete.push("defender");
    }
    if defender == Some(false) {
        findings.push(f(
            5,
            "defender_off",
            "Real-time antivirus protection is OFF",
            "Microsoft Defender real-time protection is disabled and no equivalent appears active."
                .into(),
            "Re-enable real-time protection unless a third-party AV is intentionally handling it.",
            vec![],
            json!({}),
        ));
    }
    let profiles = wmi_arr(&security["firewall"]);
    if profiles.is_empty()
        || profiles
            .iter()
            .any(|p| !p["Enabled"].is_boolean() && !matches!(p["Enabled"].as_i64(), Some(0 | 1)))
    {
        incomplete.push("firewall");
    }
    for p in profiles {
        if p["Enabled"].as_bool() == Some(false) || p["Enabled"].as_i64() == Some(0) {
            let name = p["Name"].as_str().unwrap_or("?");
            findings.push(f(
                4,
                "firewall_disabled",
                "Firewall profile disabled",
                format!("Firewall profile '{name}' is disabled."),
                "Re-enable the firewall profile unless intentionally managed elsewhere.",
                vec![],
                json!({ "name": name }),
            ));
        }
    }

    // Unsigned drivers
    if let Some(c) = security["unsigned_drivers"]["count"].as_u64() {
        if c > 0 {
            findings.push(f(3, "unsigned_drivers", "Unsigned drivers present",
                format!("{c} unsigned driver(s) loaded. Often legacy hardware tools, but a common rootkit vector."),
                "Review the list on the Security page; update or remove unknown ones.",
                vec![],
                json!({ "count": c })));
        }
    } else {
        incomplete.push("unsignedDrivers");
    }

    // Hosts file hijack indicators (security::hosts_entries: active lines).
    if let Some(c) = security["hosts"]["active"]
        .as_array()
        .map(|a| a.len() as u64)
    {
        if c > 5 {
            findings.push(f(3, "hosts_entries", "Non-default hosts file entries",
                format!("{c} active hosts entries. Legit for ad-blocking/dev work; also a classic hijack vector."),
                "Verify each entry on the Security page is one you added.",
                vec![],
                json!({ "count": c })));
        }
    } else {
        incomplete.push("hosts");
    }

    // Processes running from Temp
    if let Some(v) = security
        .get("suspicious_processes")
        .filter(|v| v.get("error").is_none() && (v.is_null() || v.is_object() || v.is_array()))
    {
        let arr = wmi_arr(v);
        if !arr.is_empty() {
            findings.push(f(
                4,
                "temp_processes",
                "Processes executing from Temp directories",
                format!(
                    "{} process(es) run from a Temp folder, unusual for legitimate software.",
                    arr.len()
                ),
                "Investigate these on the Security page; scan with Defender if unrecognized.",
                vec![],
                json!({ "count": arr.len() }),
            ));
        }
    } else {
        incomplete.push("suspiciousProcesses");
    }

    // VBS / Memory Integrity, informational FPS tradeoff
    if let Some(svcs) = scan["vbs"]["SecurityServicesRunning"].as_array() {
        if svcs.iter().any(|v| v.as_i64() == Some(2)) {
            findings.push(f(1, "hvci_active", "Memory Integrity (HVCI) is active",
                "Virtualization-based security with HVCI is running. It is a genuine security protection; in some CPU-bound games it can cost performance.".into(),
                "Consider the security benefit when evaluating game performance.",
                vec![],
                json!({})));
        }
    }

    // Cleanup potential
    if let Some(cats) = cleanup.as_array() {
        // The recycle bin holds the user's own files, not caches.
        let total: u64 = cats
            .iter()
            .filter(|c| c["id"] != "recycle_bin")
            .filter_map(|c| c["bytes"].as_u64())
            .sum();
        if total > 2_000_000_000 {
            let gb = total as f64 / 1e9;
            findings.push(f(
                2,
                "reclaimable_space",
                "Significant reclaimable disk space",
                format!("{gb:.1} GB of caches/temp files can be safely removed."),
                "Run the Cleanup page (review categories first).",
                vec![],
                json!({ "gb": (gb * 10.0).round() / 10.0 }),
            ));
        }
    }

    // Long uptime
    if let Some(last_boot) = scan["os"]["LastBootUpTime"].as_str() {
        if let Some(boot_ms) = ps_date_ms(last_boot) {
            let hours = (chrono::Local::now().timestamp_millis() - boot_ms) / 3_600_000;
            if hours > 168 {
                findings.push(f(2, "long_uptime", "System not rebooted in over 7 days",
                    format!("Last reboot was {hours} hours ago. Long uptimes accumulate memory leaks, pending updates, and degraded performance."),
                    "Reboot regularly, weekly is ideal for a gaming/workstation system.",
                    vec![],
                    json!({ "hours": hours })));
            }
        }
    }

    // Windows too old / no recent hotfixes
    if let Some(hotfixes) = scan["hotfixes_recent"].as_array() {
        if hotfixes.is_empty() {
            findings.push(f(3, "no_updates", "No Windows updates detected",
                "No recent hotfixes found. The system may be missing security patches or feature updates.".into(),
                "Run Windows Update and check for pending updates.",
                vec![],
                json!({})));
        }
    }

    // Power saver only: Balanced boosts quickly on current CPUs (see the
    // optimization registry: High performance gains are usually small).
    if let Some(plan) = scan["power_plan"].as_str() {
        if plan_is_power_saver(plan) {
            let plan_trimmed = plan.trim();
            findings.push(f(2, "suboptimal_power_plan", "Power saver plan active",
                format!("Active power plan: '{plan_trimmed}'. Power saver limits CPU clocks."),
                "On a desktop or while plugged in, switch to Balanced or High performance on the Power Plan page.",
                vec![],
                json!({ "plan": plan_trimmed })));
        }
    }

    // SMART wear / read errors
    {
        let counters = wmi_arr(&scan["smart"]);
        if counters.is_empty()
            || counters
                .iter()
                .any(|s| s["Wear"].as_u64().is_none() || s["ReadErrorsTotal"].as_u64().is_none())
        {
            incomplete.push("smart");
        }
        for s in counters {
            if let Some(wear) = s["Wear"].as_u64().filter(|v| *v > 90) {
                findings.push(f(4, "ssd_wear", "SSD nearing end of life",
                    format!("Drive wear indicator is at {wear}%. NVMe/SSD drives have a limited write endurance, beyond 90% the risk of data loss increases."),
                    "Back up critical data immediately and plan drive replacement.",
                    vec![],
                    json!({ "wear": wear })));
            }
            if let Some(read_err) = s["ReadErrorsTotal"].as_u64().filter(|v| *v > 100) {
                findings.push(f(3, "drive_read_errors", "Drive read errors detected",
                    format!("{read_err} total read errors on a drive. May indicate failing sectors or cable issues."),
                    "Run chkdsk /r and monitor closely; back up data.",
                    vec![],
                    json!({ "count": read_err })));
            }
        }
    }

    // Too many running services
    if let Some(svcs) = scan["services_running"].as_array() {
        if svcs.len() > 150 {
            findings.push(f(2, "many_services", "High number of running background services",
                format!("{} services currently running. Each one uses some RAM; check third-party ones you do not need.", svcs.len()),
                "Review and disable unnecessary services on the Services page.",
                vec![],
                json!({ "count": svcs.len() })));
        }
    }

    // RAM speed low (DDR4 < 2666)
    {
        let speeds: Vec<u64> = wmi_arr(&scan["ram_modules"])
            .into_iter()
            .filter_map(|m| m["ConfiguredClockSpeed"].as_u64())
            .filter(|&s| s > 0)
            .collect();
        if !speeds.is_empty() {
            let avg = speeds.iter().sum::<u64>() / speeds.len() as u64;
            if avg < 2666 {
                findings.push(f(2, "low_ram_speed", "RAM running below DDR4 baseline speed",
                    format!("Average configured RAM speed: {avg} MHz. Modern DDR4 should run at >=2666 MHz; lower speeds bottleneck CPU-bound workloads."),
                    "Check XMP/EXPO is enabled in BIOS, most RAM ships with a default 2133 MHz profile but supports higher speeds.",
                    vec![],
                    json!({ "avg": avg })));
            }
        }
    }

    // GPU driver outdated (> 2 years old)
    for gpu in wmi_arr(&scan["gpu"]) {
        let driver_date = gpu["DriverDate"]
            .as_str()
            .and_then(ps_date_ms)
            .and_then(chrono::DateTime::from_timestamp_millis);
        let Some(date) = driver_date else {
            continue;
        };
        if chrono::Local::now().year() - date.year() >= 2 {
            let date_short = date.format("%Y%m%d").to_string();
            findings.push(f(2, "gpu_driver_old", "GPU driver is over 2 years old",
                format!("GPU driver date: {date_short}. Outdated drivers miss performance optimizations, game-specific fixes, and may cause crashes."),
                "Update GPU drivers from the Drivers page or manufacturer website.",
                vec![],
                json!({ "date": date_short })));
        }
    }

    // Thermal zone high (WMI returns tenths of Kelvin). The ACPI sentinel
    // 0xFFFFFFFF (≈42 749 000 000 °C) is returned on machines without a
    // working sensor, such zones and other physically impossible readings
    // are skipped, never reported as "critical temperature".
    {
        for zone in wmi_arr(&scan["thermal"]) {
            if let Some(temp_raw) = zone["CurrentTemperature"].as_u64() {
                // Valid range: -50 °C to 150 °C → 2230…4230 tenths of Kelvin.
                if temp_raw == 0 || temp_raw > 50000 {
                    continue;
                }
                let celsius = (temp_raw / 10).saturating_sub(273);
                if celsius > 90 {
                    findings.push(f(4, "critical_temp", "Critical CPU/system temperature detected",
                        format!("Thermal zone reports {celsius}\u{00b0}C. Sustained temperatures above 90\u{00b0}C cause thermal throttling and reduce hardware lifespan."),
                        "Clean dust from CPU/case fans, reapply thermal paste, ensure airflow is unobstructed. Check HW Monitor page for details.",
                        vec![],
                        json!({ "celsius": celsius })));
                } else if celsius > 80 {
                    findings.push(f(3, "elevated_temp", "Elevated system temperature",
                        format!("Thermal zone reports {celsius}\u{00b0}C. This is above the ideal operating range and may cause instability under load."),
                        "Check cooling solution. Consider reapplying thermal paste or adding case fans.",
                        vec![],
                        json!({ "celsius": celsius })));
                }
            }
        }
    }

    // Battery health (laptops)
    if let Some(bat) = scan["battery"].as_object() {
        if let Some(charge) = bat.get("EstimatedChargeRemaining").and_then(|v| v.as_u64()) {
            if charge < 20 {
                findings.push(f(2, "battery_low", "Battery critically low",
                    format!("Battery at {charge}%. Running on low battery forces CPU/GPU power limits, causing significant performance drops."),
                    "Plug in the charger or adjust Windows power settings for battery-saving mode.",
                    vec![],
                    json!({ "charge": charge })));
            }
        }
    }

    // Low RAM
    let modules = wmi_arr(&scan["ram_modules"]);
    let installed = modules.iter().try_fold(0u64, |sum, m| {
        sum.checked_add(m["Capacity"].as_u64().filter(|&n| n > 0)?)
    });
    if let Some(total) = installed.filter(|&n| n > 0) {
        let ram_gb = total as f64 / 1_073_741_824.0;
        if ram_gb < 16.0 {
            findings.push(f(2, "low_ram_total", "Low total RAM for modern workloads",
                format!("{ram_gb:.1} GB RAM installed. 16 GB is the practical minimum for gaming + browser + background apps without constant paging."),
                "Consider a RAM upgrade. In the meantime, enable automatic pagefile management to prevent out-of-memory crashes.",
                vec![],
                json!({ "gb": (ram_gb * 10.0).round() / 10.0 })));
        }
    }

    findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let health: i64 = 100
        - findings
            .iter()
            .map(|x| match x.severity {
                5 => 25i64,
                4 => 15,
                3 => 8,
                2 => 3,
                _ => 1,
            })
            .sum::<i64>()
            .min(95);

    // English fallback summary, used by report.rs (no i18n there) and as a
    // safety net if the frontend ever fails to localize. The live Dashboard
    // UI builds its own localized summary from `findings[0].code`/`params`
    // instead of using this string (see src/localize.ts::localizeFinding and
    // Dashboard.tsx).
    let summary = if !incomplete.is_empty() && findings.is_empty() {
        "Analysis incomplete. No health score is available because some checks could not be completed.".to_string()
    } else if findings.is_empty() {
        "No significant issues detected. System configuration looks healthy.".to_string()
    } else {
        let top = &findings[0];
        format!(
            "{}{} issue(s) found. Highest priority: {} -- {}",
            if incomplete.is_empty() {
                ""
            } else {
                "Analysis incomplete. "
            },
            findings.len(),
            top.title,
            top.recommendation,
        )
    };

    // A partial scan can show known deductions, but cannot certify a perfect score.
    let health_score = (incomplete.is_empty() || !findings.is_empty()).then_some(health);

    json!({
        "healthScore": health_score,
        "incompleteSections": incomplete,
        "summary": summary,
        "findings": findings.iter().map(|x| json!({
            "severity": x.severity, "code": x.code, "title": x.title, "detail": x.detail,
            "recommendation": x.recommendation, "tweakIds": x.tweak_ids, "params": x.params,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::{analyze, plan_is_power_saver, ps_date_ms};

    #[test]
    fn installed_memory_excludes_reserved_memory_from_diagnosis() {
        for (modules, low) in [
            (
                json!([{"Capacity":8589934592u64},{"Capacity":8589934592u64}]),
                false,
            ),
            (json!({"Capacity":8589934592u64}), true),
            (json!([]), false),
        ] {
            let out = analyze(
                &json!({"os":{"TotalVisibleMemorySize":16672358},"ram_modules":modules}),
                &json!({}),
                &json!([]),
            );
            assert_eq!(out["findings"].to_string().contains("low_ram_total"), low);
        }
    }

    #[test]
    fn powershell_dates_are_parsed() {
        assert_eq!(ps_date_ms("/Date(1698765432100)/"), Some(1698765432100));
        assert_eq!(
            ps_date_ms("/Date(1698765432100+0100)/"),
            Some(1698765432100)
        );
        assert_eq!(ps_date_ms("/Date(-1000)/"), Some(-1000));
        assert_eq!(ps_date_ms("2023-10-31T15:17:12Z"), Some(1698765432000));
        assert_eq!(ps_date_ms("20231031"), None);
    }

    #[test]
    fn only_power_saver_is_flagged() {
        assert!(plan_is_power_saver(
            "Power Scheme GUID: a1841308-3541-4fab-bc81-f71556f20b4a  (Power saver)"
        ));
        assert!(!plan_is_power_saver(
            "Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)"
        ));
    }

    #[test]
    fn hosts_and_uptime_findings_fire_on_real_shapes() {
        let scan = json!({ "os": { "LastBootUpTime": "/Date(1000)/" } });
        let security = json!({ "hosts": { "active": ["a","b","c","d","e","f"], "disabled": [] } });
        let out = analyze(&scan, &security, &json!([]));
        let codes: Vec<&str> = out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["code"].as_str().unwrap())
            .collect();
        assert!(codes.contains(&"hosts_entries"), "{codes:?}");
        assert!(codes.contains(&"long_uptime"), "{codes:?}");
    }
    use serde_json::json;

    /// A finding's "Fix" button jumps to its tweak, so it may only name tweaks
    /// the engine offers (not retired, not "no proven benefit").
    #[test]
    fn findings_only_link_offerable_tweaks() {
        let scan = json!({
            "startup_items": (0..15).map(|i| json!({ "Name": format!("app{i}") })).collect::<Vec<_>>(),
            "volumes": [{ "DriveLetter": "C", "Size": 100.0, "SizeRemaining": 5.0 }],
        });
        let out = analyze(&scan, &json!({}), &json!({}));
        let findings = out["findings"].as_array().expect("findings");
        let startup = findings
            .iter()
            .find(|f| f["code"] == "heavy_startup")
            .expect("heavy_startup");
        assert!(startup["tweakIds"].as_array().unwrap().is_empty());
        for f in findings {
            for id in f["tweakIds"].as_array().unwrap() {
                let id = id.as_str().unwrap();
                let m = crate::optregistry::meta(id).unwrap_or_else(|| panic!("{id} unknown"));
                assert!(
                    crate::optregistry::offerable(m.evidence),
                    "{id} is not offerable"
                );
                assert!(!crate::optregistry::is_retired(id), "{id} is retired");
            }
        }
    }

    fn security_ok() -> serde_json::Value {
        json!({
            "defender": {"RealTimeProtectionEnabled": true},
            "firewall": {"Name": "Private", "Enabled": true},
            "unsigned_drivers": {"count": 0},
            "hosts": {"active": []},
            "suspicious_processes": null,
        })
    }

    #[test]
    fn singleton_collectors_warn_and_use_the_installed_system_drive() {
        let scan = json!({
            "os": { "SystemDrive": "d:", "TotalVisibleMemorySize": 32_000_000, "FreePhysicalMemory": 16_000_000 },
            "volumes": [
                {"DriveLetter": "C", "Size": 1000, "SizeRemaining": 1},
                {"DriveLetter": "D", "Size": 1000, "SizeRemaining": 15}
            ],
            "disks": {"FriendlyName":"Test SSD", "HealthStatus": 1},
            "smart": {"Wear": 2, "ReadErrorsTotal": 0},
            "drivers_problem": {"ConfigManagerErrorCode":43},
        });
        let result = analyze(&scan, &security_ok(), &json!([]));
        // 3 findings: sys_drive_full (4), disk_health_warning (3), driver_problems (3)
        // Penalty: 15 + 8 + 8 = 31, healthScore = 100 - 31 = 69
        assert_eq!(result["healthScore"], 69);
        assert_eq!(result["incompleteSections"], json!([]));
        let findings = result["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 3);
        // After sorting by severity (descending): sys_drive_full(4), disk_health_warning(3), driver_problems(3)
        assert_eq!(findings[0]["params"], json!({"drive":"D:","freePct":1.5}));
        assert_eq!(findings[1]["code"], "disk_health_warning");
        assert_eq!(findings[2]["code"], "driver_problems");

        let mut single = scan;
        single["volumes"] = single["volumes"][1].clone();
        assert_eq!(analyze(&single, &security_ok(), &json!([])), result);
    }

    #[test]
    fn unreadable_collectors_do_not_return_a_healthy_verdict() {
        let error = json!({"error":"not available"});
        let scan = json!({
            "os":error, "volumes":error, "disks":error, "drivers_problem":error,
        });
        let result = analyze(
            &scan,
            &json!({"defender":error,"firewall":error}),
            &json!([]),
        );
        assert!(result["healthScore"].is_null());
        assert_eq!(result["incompleteSections"].as_array().unwrap().len(), 10);
        assert!(result["summary"]
            .as_str()
            .unwrap()
            .starts_with("Analysis incomplete."));
    }

    #[test]
    fn no_driver_problems_is_not_a_failed_probe_but_other_failures_remain_visible() {
        let mut scan = json!({
            "os": { "SystemDrive": "D:", "TotalVisibleMemorySize": 32_000_000, "FreePhysicalMemory": 16_000_000 },
            "volumes": {"DriveLetter": "D", "Size": 1000, "SizeRemaining": 500},
            "disks": {"FriendlyName":"Test SSD", "HealthStatus":"Healthy"},
            "smart": {"Wear": 2, "ReadErrorsTotal": 0},
            "drivers_problem": null,
        });
        // drivers_problem = null does NOT mark deviceProblems as incomplete (no errors, just no data)
        // HealthStatus="Healthy" is recognized, disks not incomplete
        // No findings, no incomplete sections → healthScore = 100
        assert_eq!(
            analyze(&scan, &security_ok(), &json!([]))["healthScore"],
            100
        );
        for counters in [
            json!({"Wear": null, "ReadErrorsTotal": null}),
            json!({"Wear": 1}),
            json!({"ReadErrorsTotal": 0}),
        ] {
            scan["smart"] = counters;
            let result = analyze(&scan, &security_ok(), &json!([]));
            assert!(result["healthScore"].is_null());
            assert_eq!(result["incompleteSections"], json!(["smart"]));
        }
        let mut partial = security_ok();
        partial["unsigned_drivers"] = json!({"error":"denied"});
        partial["hosts"] = json!({"error":"denied"});
        partial["suspicious_processes"] = json!({"error":"denied"});
        scan["smart"] = json!({"error":"denied"});
        let result = analyze(&scan, &partial, &json!([]));
        assert!(result["healthScore"].is_null());
        assert_eq!(
            result["incompleteSections"],
            json!(["unsignedDrivers", "hosts", "suspiciousProcesses", "smart"])
        );
        partial["suspicious_processes"] = json!({"Name":"one.exe"});
        let result = analyze(&scan, &partial, &json!([]));
        assert_eq!(result["findings"][0]["code"], "temp_processes");
        scan["smart"] = json!({"Wear": 2, "ReadErrorsTotal": 0});
        scan["disks"]["HealthStatus"] = json!(5);
        let result = analyze(&scan, &security_ok(), &json!([]));
        // MSFT_PhysicalDisk reports 5 for unknown health.
        assert!(result["healthScore"].is_null());
        assert_eq!(result["incompleteSections"], json!(["disks"]));
        assert_eq!(result["findings"], json!([]));
        scan["disks"]["HealthStatus"] = json!("Warning");
        scan["volumes"] = json!({"error":"read failed"});
        let result = analyze(&scan, &security_ok(), &json!([]));
        assert_eq!(result["healthScore"], 92);
        assert!(result["summary"]
            .as_str()
            .unwrap()
            .starts_with("Analysis incomplete."));
        assert_eq!(result["incompleteSections"], json!(["systemDrive"]));
        assert_eq!(result["findings"][0]["code"], "disk_health_warning");
    }

    #[test]
    fn physical_disk_numeric_enums_match_windows() {
        let scan =
            json!({"disks": [{"HealthStatus":2,"MediaType":3},{"HealthStatus":0,"MediaType":4}]});
        let result = analyze(&scan, &security_ok(), &json!([]));
        assert_eq!(result["findings"][0]["params"]["health"], "Unhealthy");
        assert_eq!(result["findings"][0]["severity"], 5);
        assert_eq!(result["findings"][1]["code"], "mechanical_hdd");
        assert_eq!(result["healthScore"], 67);
        assert_eq!(crate::scan::disk_media(&json!(4)), Some("SSD"));
        assert_eq!(crate::scan::disk_health(&json!(5)), Some("Unknown"));
    }
}
