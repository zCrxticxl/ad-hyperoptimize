//! Process levels: reduce background processes in steps, from "remove bloat"
//! to "ultra performance". The catalog only names what each level contains;
//! every change goes through the existing service, task, startup and tweak
//! code with its journal, so each one can be undone on its own.
//!
//! Services are set to "Disabled" and not stopped: the change is complete
//! after a restart, and undo restores exactly the previous start type.

use crate::safety::{ChangeItem, RegVal};
use crate::{ps, safety, schedtasks, services, startup, tweaks};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use sysinfo::System;

#[derive(Clone, Copy)]
enum Kind {
    Services(&'static [&'static str]),
    Tweak(&'static str),
    TelemetryTasks,
    /// Lets services share processes again, as on PCs with little memory.
    CombineServices,
}

/// Templates of per-user services. They are not listed by the service
/// manager; Microsoft documents their registry `Start` value for this.
const USER_TEMPLATES: &[&str] = &[
    "WpnUserService",
    "CDPUserSvc",
    "cbdhsvc",
    "UnistoreSvc",
    "UserDataSvc",
    "PimIndexMaintenanceSvc",
];

struct Entry {
    id: &'static str,
    /// 1 bloat, 2 balanced, 3 gaming, 4 ultra. A level contains all lower ones.
    level: u8,
    kind: Kind,
}

/// Highest level; 5 is the user's own selection from everything.
const CUSTOM: u8 = 5;

const fn e(id: &'static str, level: u8, kind: Kind) -> Entry {
    Entry { id, level, kind }
}

static CATALOG: &[Entry] = &[
    e(
        "telemetry",
        1,
        Kind::Services(&["DiagTrack", "dmwappushservice"]),
    ),
    e("telemetry_tasks", 1, Kind::TelemetryTasks),
    e("maps", 1, Kind::Services(&["MapsBroker"])),
    e("wallet", 1, Kind::Services(&["WalletService"])),
    e("insider", 1, Kind::Services(&["wisvc"])),
    e("retail_demo", 1, Kind::Services(&["RetailDemo"])),
    e("fax", 1, Kind::Services(&["Fax"])),
    e("remote_registry", 1, Kind::Services(&["RemoteRegistry"])),
    e("media_sharing", 1, Kind::Services(&["WMPNetworkSvc"])),
    e("work_folders", 1, Kind::Services(&["workfolderssvc"])),
    e("widgets", 2, Kind::Tweak("widgets_off")),
    e("edge_background", 2, Kind::Tweak("edge_background_off")),
    e("restart_apps", 2, Kind::Tweak("restart_apps_off")),
    e("edge_preload", 2, Kind::Tweak("edge_prelaunch_off")),
    e("link_tracking", 2, Kind::Services(&["TrkWks"])),
    e("scanner", 2, Kind::Services(&["StiSvc"])),
    e(
        "notifications",
        4,
        Kind::Services(&["WpnService", "WpnUserService"]),
    ),
    e("printing", 4, Kind::Services(&["Spooler"])),
    e("search", 4, Kind::Services(&["WSearch"])),
    e(
        "bluetooth",
        4,
        Kind::Services(&["bthserv", "BTAGService", "BthAvctpSvc"]),
    ),
    e("devices", 4, Kind::Services(&["CDPSvc", "CDPUserSvc"])),
    e("clipboard", 4, Kind::Services(&["cbdhsvc"])),
    e(
        "contacts",
        4,
        Kind::Services(&["UnistoreSvc", "UserDataSvc", "PimIndexMaintenanceSvc"]),
    ),
    e("compatibility", 4, Kind::Services(&["PcaSvc"])),
    e("autoplay", 4, Kind::Services(&["ShellHWDetection"])),
    e("discovery", 4, Kind::Services(&["SSDPSRV"])),
    e("combine_services", 4, Kind::CombineServices),
];

const CONTROL: &str = r"SYSTEM\CurrentControlSet\Control";
const SPLIT: &str = "SvcHostSplitThresholdInKB";

fn service_key(name: &str) -> String {
    format!(r"SYSTEM\CurrentControlSet\Services\{name}")
}

fn entry(id: &str) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| e.id == id)
}

/// Per-user service instances are named `<template>_<logon id>`.
fn template(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((base, id)) if id.len() >= 4 && id.chars().all(|c| c.is_ascii_hexdigit()) => base,
        _ => name,
    }
}

// ── starting on its own ─────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Advice {
    /// Preselected from the balanced level on.
    Suggest,
    /// Only by the user's own choice.
    Choice,
    /// Security, drivers, anti-cheat, VPN, browser updates.
    Never,
}

/// What to do with something that starts with Windows, from its name and
/// command. Unknown programs are never preselected.
fn start_advice(text: &str) -> Advice {
    let text = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&[
        "vanguard",
        "vgtray",
        "easyanticheat",
        "battleye",
        "beservice",
        "faceit",
        "securityhealth",
        "defender",
        "rtkaud",
        "realtek",
        "nvidia",
        "nvcontainer",
        "amdow",
        "vpn",
        "cisco",
        "hyperoptimize",
        "\\driverstore\\",
        "\\amd\\",
        // Browser updaters deliver security fixes.
        "softwareupdate",
        "software update",
        "googleupdat",
        "edgeupdat",
        "operaupdat",
    ]) {
        Advice::Never
    } else if has(&[
        "opera",
        "msedge",
        "chrome",
        "brave",
        "porofessor",
        "overwolf",
        "stats.cc",
        "riotclient",
        "roblox",
        "ollama",
        "epicgameslauncher",
        "eadesktop",
        "ubisoft",
        "battle.net",
        "galaxyclient",
        "spotify",
        "skype",
        "teams",
        "chatgpt",
        "copilot",
    ]) {
        Advice::Suggest
    } else {
        Advice::Choice
    }
}

/// Executable of a command line, quoted or not.
fn exe_of(command: &str) -> &str {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    match command.to_ascii_lowercase().find(".exe") {
        Some(i) => &command[..i + 4],
        None => command,
    }
}

/// Everything third-party that starts by itself. `group` matches the group of
/// its running processes.
fn starters(startup: &Value, tasks: &Value, services_list: &Value, guard: bool) -> Vec<Value> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let rows = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    let mut push = |key: String, kind: &str, label: String, enabled: bool, group: String, a| {
        out.push(json!({
            "key": key, "kind": kind, "label": label, "enabled": enabled, "group": group,
            "advice": match a { Advice::Suggest => "suggest", Advice::Choice => "choice", Advice::Never => "never" },
        }));
    };
    for i in rows(&startup["items"]) {
        let (scope, name, command) = (text(&i["scope"]), text(&i["name"]), text(&i["command"]));
        let label = i["label"].as_str().unwrap_or(&name).to_string();
        let group = match name.split_once('/') {
            Some((family, _)) if scope == startup::STORE_SCOPE => {
                format!(
                    "windowsapps\\{}",
                    family.split('_').next().unwrap_or("").to_lowercase()
                )
            }
            _ => crate::procmgr::program_root(exe_of(&command)),
        };
        let locked = i["locked"].as_bool().unwrap_or(false);
        let advice = if locked {
            Advice::Never
        } else {
            start_advice(&format!("{name} {label} {command}"))
        };
        push(
            format!("startup|{scope}|{name}"),
            "startup",
            label,
            i["enabled"].as_bool().unwrap_or(false),
            group,
            advice,
        );
    }
    for i in rows(&tasks["tasks"]) {
        if i["origin"] != "thirdparty" {
            continue;
        }
        let (path, name, exec) = (text(&i["path"]), text(&i["name"]), text(&i["exec"]));
        // Tasks are mostly one-off jobs: never preselected.
        let advice = match start_advice(&format!("{name} {exec}")) {
            Advice::Never => Advice::Never,
            _ if name.to_lowercase().contains("update") => Advice::Never,
            _ => Advice::Choice,
        };
        push(
            format!("task|{path}|{name}"),
            "task",
            name,
            i["enabled"].as_bool().unwrap_or(false),
            crate::procmgr::program_root(exe_of(&exec)),
            advice,
        );
    }
    for i in rows(&services_list["services"]) {
        if guard
            && (i["protected"] != false || i["path"].as_str().is_none_or(|s| s.trim().is_empty()))
        {
            continue;
        }
        if !guard && i["origin"] != "thirdparty" {
            continue;
        }
        let (name, path) = (text(&i["name"]), text(&i["path"]));
        // Services of the catalog have their own entry.
        if !guard
            && CATALOG
                .iter()
                .any(|e| service_names(e.id).contains(&name.as_str()))
        {
            continue;
        }
        let advice = if services::is_protected_service(&name) {
            Advice::Never
        } else {
            match start_advice(&format!("{name} {path}")) {
                Advice::Never => Advice::Never,
                _ => Advice::Choice,
            }
        };
        push(
            format!("service|{name}"),
            "service",
            text(&i["displayName"]),
            text(&i["startType"]).starts_with("Automatic"),
            crate::procmgr::program_root(exe_of(&path)),
            advice,
        );
    }
    out
}

fn validate_inventory(
    parts: &[Value],
    active: Option<&BTreeMap<String, Vec<String>>>,
    known: &[Value],
) -> Result<(), String> {
    if parts.len() < 3 {
        return Err("Missing process level inventory.".into());
    }
    for (part, (field, prefix)) in parts.iter().zip([
        ("items", "startup|"),
        ("tasks", "task|"),
        ("services", "service|"),
    ]) {
        if !part["error"].is_null() {
            return Err(format!("{field}: {}", part["error"]));
        }
        if !part[field].is_array() {
            return Err(format!("Missing {field} inventory."));
        }
        // Local read errors matter only when they could hide an active key
        // from this source. Other readable starters are still usable.
        if !part["errors"].is_null() && !part["errors"].as_array().is_some_and(Vec::is_empty) {
            if let Some(key) = active
                .into_iter()
                .flat_map(|records| records.keys())
                .find(|key| {
                    key.starts_with(prefix) && !known.iter().any(|row| row["key"] == key.as_str())
                })
            {
                return Err(format!(
                    "Incomplete {field} inventory for {key}: {}",
                    part["errors"]
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn collect_starters(
    guard: bool,
    active: Option<&BTreeMap<String, Vec<String>>>,
) -> Result<Vec<Value>, String> {
    let lists = ps::parallel(&[0, 1, 2], |i| match i {
        0 => startup::list(),
        1 => schedtasks::list(),
        _ => services::list(),
    });
    let known = starters(&lists[0], &lists[1], &lists[2], guard);
    validate_inventory(&lists, active, &known)?;
    Ok(known)
}

// ── what this PC uses ───────────────────────────────────────────────────────

const LIVE_PS: &str = r#"
$usage = @{ printer = $null; scanner = $null; bluetooth = $null }
try {
    # Virtual printers print to a file or prompt for one.
    $usage.printer = @(Get-CimInstance Win32_Printer -ErrorAction Stop |
        Where-Object { $_.PortName -notmatch '^(PORTPROMPT:|FILE:|nul:|SHRFAX:|XPSPort:|Microsoft\.)' }).Count -gt 0
} catch {}
try {
    $dev = @(Get-CimInstance Win32_PnPEntity -Filter "PNPClass='Image' OR PNPClass='Bluetooth'" -ErrorAction Stop)
    $usage.scanner = @($dev | Where-Object PNPClass -eq 'Image').Count -gt 0
    $usage.bluetooth = @($dev | Where-Object PNPClass -eq 'Bluetooth').Count -gt 0
} catch {}
$running = @(Get-CimInstance Win32_Service -Filter "State='Running'" -ErrorAction Stop |
    ForEach-Object { [pscustomobject]@{ name = $_.Name; pid = $_.ProcessId; path = "$($_.PathName)"; account = "$($_.StartName)" } })
[pscustomobject]@{ usage = $usage; running = $running } | ConvertTo-Json -Compress -Depth 4
"#;

/// Why an entry is not preselected on this PC: its feature is in use, or
/// whether it is used cannot be told.
fn in_use(id: &str, usage: &Value) -> Option<&'static str> {
    let feature = match id {
        "printing" => "printer",
        "scanner" => "scanner",
        "bluetooth" => "bluetooth",
        "clipboard" => "clipboard",
        "insider" => "insider",
        // Windows offers no reliable way to see whether a phone is linked.
        "devices" => return Some("unknown"),
        _ => return None,
    };
    match usage[feature].as_bool() {
        Some(true) => Some("used"),
        Some(false) => None,
        None => Some("unknown"),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    On,
    Off,
    Absent,
}

fn services_state(names: &[&str]) -> Result<State, String> {
    let mut found = false;
    for name in names {
        match tweaks::reg_read("HKLM", &service_key(name), "Start")? {
            Some(RegVal::Dword(4)) => found = true,
            Some(_) => return Ok(State::On),
            None => {}
        }
    }
    Ok(if found { State::Off } else { State::Absent })
}

/// Value that makes Windows combine services: above the installed memory.
fn combine_value(total_kb: u64) -> Result<u32, String> {
    u32::try_from(total_kb + 1_048_576).map_err(|_| "This PC has too much memory for it.".into())
}

fn total_kb() -> u64 {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.total_memory() / 1024
}

fn combine_state(current: Option<&RegVal>, total_kb: u64) -> State {
    match current {
        Some(RegVal::Dword(v)) if u64::from(*v) > total_kb => State::Off,
        _ => State::On,
    }
}

fn state_of(kind: Kind, tasks: impl FnOnce() -> Value) -> Result<State, String> {
    match kind {
        Kind::Services(names) => services_state(names),
        Kind::Tweak(id) => Ok(match tweaks::status_of(id) {
            Some(("unknown", _)) if id == "restart_apps_off" => {
                return Err("RestartApps could not be read.".into())
            }
            Some(("applied", _)) => State::Off,
            Some(("unsupported", _)) | None => State::Absent,
            _ => State::On,
        }),
        Kind::TelemetryTasks => {
            let list = tasks();
            if let Some(e) = list["error"].as_str() {
                return Err(e.into());
            }
            let known = bloat_tasks(&list);
            Ok(if known.is_empty() {
                State::Absent
            } else if known.iter().any(|t| t["enabled"] == true) {
                State::On
            } else {
                State::Off
            })
        }
        Kind::CombineServices => Ok(combine_state(
            tweaks::reg_read("HKLM", CONTROL, SPLIT)?.as_ref(),
            total_kb(),
        )),
    }
}

fn bloat_tasks(list: &Value) -> Vec<&Value> {
    list["tasks"]
        .as_array()
        .map(|t| t.iter().filter(|t| t["isBloat"] == true).collect())
        .unwrap_or_default()
}

/// Shared-host group of a service: same `-k` group and account.
fn host_group(path: &str, account: &str) -> Option<String> {
    let lower = path.to_lowercase();
    let args = &lower[lower.find("svchost.exe")? + "svchost.exe".len()..];
    let group = args.split("-k").nth(1)?.split_whitespace().next()?;
    Some(format!("{group}|{}", account.to_lowercase()))
}

/// Processes and working set of the running services in `names`, plus the
/// processes named in `extra`. Processes shared with other services stay.
fn cost(names: &[&str], extra: &[&str], running: &[Value], sys: &System) -> (usize, u64) {
    let selected = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(template(name)));
    let mut keep = HashSet::new();
    let mut gone = HashSet::new();
    for s in running {
        let pid = s["pid"].as_u64().unwrap_or(0) as u32;
        if selected(s["name"].as_str().unwrap_or("")) {
            gone.insert(pid);
        } else {
            keep.insert(pid);
        }
    }
    let mut pids: HashSet<u32> = gone
        .difference(&keep)
        .copied()
        .filter(|p| *p != 0)
        .collect();
    pids.extend(
        sys.processes()
            .values()
            .filter(|p| extra.iter().any(|x| p.name().eq_ignore_ascii_case(x)))
            .map(|p| p.pid().as_u32()),
    );
    let mem = pids
        .iter()
        .filter_map(|p| sys.process(sysinfo::Pid::from_u32(*p)))
        .map(|p| p.memory() / 1_048_576)
        .sum();
    (pids.len(), mem)
}

fn counts(sys: &System) -> Value {
    json!({
        "processes": sys.processes().len(),
        "usedMb": sys.used_memory() / 1_048_576,
        "time": chrono::Utc::now().timestamp_millis(),
    })
}

fn snapshot() -> System {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_processes();
    sys
}

fn combined_savings(running: &[Value]) -> usize {
    let hosts: HashSet<u64> = running
        .iter()
        .filter(|s| host_group(s["path"].as_str().unwrap_or(""), "").is_some())
        .filter_map(|s| s["pid"].as_u64())
        .collect();
    let groups: HashSet<String> = running
        .iter()
        .filter_map(|s| {
            host_group(
                s["path"].as_str().unwrap_or(""),
                s["account"].as_str().unwrap_or(""),
            )
        })
        .collect();

    hosts.len().saturating_sub(groups.len())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Savings {
    procs: usize,
    mem_mb: u64,
    service: bool,
    #[serde(default)]
    changed_at: i64,
}

fn savings(entry: &Entry, running: &[Value], sys: &System) -> Savings {
    let (procs, mem_mb) = match entry.kind {
        Kind::Services(names) if entry.id == "search" => cost(
            names,
            &["SearchProtocolHost.exe", "SearchFilterHost.exe"],
            running,
            sys,
        ),
        Kind::Services(names) => cost(names, &[], running, sys),
        Kind::Tweak("widgets_off") => cost(&[], &["Widgets.exe", "WidgetService.exe"], &[], sys),
        Kind::CombineServices => (combined_savings(running), 0),
        _ => (0, 0),
    };
    Savings {
        procs,
        mem_mb,
        service: matches!(entry.kind, Kind::Services(_)),
        changed_at: chrono::Utc::now().timestamp_millis(),
    }
}

pub fn scan() -> Value {
    let parts = ps::parallel(&[0, 1, 2, 3], |i| match i {
        0 => startup::list(),
        1 => schedtasks::list(),
        2 => services::list(),
        _ => ps::run_json(LIVE_PS).unwrap_or_else(|e| json!({ "error": e })),
    });
    let live = &parts[3];
    let mut usage = live["usage"].clone();
    if !usage.is_object() {
        usage = json!({});
    }
    usage["clipboard"] = match tweaks::reg_read(
        "HKCU",
        r"Software\Microsoft\Clipboard",
        "EnableClipboardHistory",
    ) {
        Ok(Some(RegVal::Dword(v))) => json!(v != 0),
        Ok(_) => json!(false),
        Err(_) => Value::Null,
    };
    usage["insider"] = match tweaks::reg_read(
        "HKLM",
        r"SOFTWARE\Microsoft\WindowsSelfHost\Applicability",
        "BranchName",
    ) {
        Ok(Some(RegVal::Str(s))) => json!(!s.trim().is_empty()),
        Ok(_) => json!(false),
        Err(_) => Value::Null,
    };

    let sys = snapshot();
    let running = live["running"].as_array().cloned().unwrap_or_default();
    let mut store = transaction();
    for _ in 0..5 {
        if store.as_ref().err().map(String::as_str) != Some("Another change is still running.") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        store = transaction();
    }
    let store = store.map(|(_lock, s)| s);
    let known = starters(&parts[0], &parts[1], &parts[2], false);
    let inventory_error =
        validate_inventory(&parts, store.as_ref().ok().map(|s| &s.records), &known).err();
    let revision = store
        .as_ref()
        .ok()
        .filter(|_| inventory_error.is_none())
        .map(|s| s.revision(&known));
    let blocked = store.as_ref().is_ok_and(|s| s.widgets_blocked);
    let entries: Vec<Value> = CATALOG
        .iter()
        .map(|entry| {
            let state = state_of(entry.kind, || parts[1].clone());
            let cost = savings(entry, &running, &sys);
            let on = state == Ok(State::On);
            let names = service_names(entry.id);
            let running_service = !names.is_empty() && running.iter().any(|r| {
                let name = template(r["name"].as_str().unwrap_or(""));
                names.iter().any(|n| n.eq_ignore_ascii_case(name))
            });
            json!({
                "id": entry.id,
                "level": entry.level,
                "state": match &state { Ok(State::On) => "on", Ok(State::Off) => "off", Ok(State::Absent) => "absent", Err(_) => "error" },
                "error": state.err(),
                "service": matches!(entry.kind, Kind::Services(_)),
                "restart": !matches!(entry.kind, Kind::TelemetryTasks | Kind::Tweak("edge_prelaunch_off" | "edge_background_off" | "restart_apps_off")),
                "procs": if on {cost.procs} else {0},
                "memMb": if on {cost.mem_mb} else {0},
                "running": running_service,
                "reason": if entry.id == "widgets" && blocked && on {Some("blocked")} else {in_use(entry.id, &usage)},
            })
        })
        .collect();

    let boot = System::boot_time() as i64;
    let (active, store_error) = match store {
        Ok(store) => (
            json!({
                "level": store.level,
                "partialLevel": store.partial_level,
                "keys": store.records.keys().collect::<Vec<_>>(),
                "savings": store.savings,
                "pendingKeys": store.savings.iter().filter(|(k, s)| store.records.contains_key(*k) && s.changed_at / 1000 >= boot)
                    .map(|(k,_)| k).collect::<Vec<_>>(),
                "baseline": store.baseline,
                "result": store.result,
                "uptime": System::uptime(),
                "restartPending": store.pending() && !store.records.is_empty(),
            }),
            None,
        ),
        Err(e) => (json!({ "level": null, "keys": [] }), Some(e)),
    };
    json!({
        "now": counts(&sys),
        "entries": entries,
        "starters": known, "canUndo": store_error.is_none(),
        "active": active, "revision":revision,
        "error": store_error.or(inventory_error).or_else(|| live["error"].as_str().map(str::to_string)),
    })
}

// ── state of the levels ─────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct PendingEntry {
    key: String,
    session: String,
    savings: Option<Savings>,
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    // The top-level view combines machine changes with this account. Other
    // accounts keep their own journal IDs and measurements under their SID.
    #[serde(default)]
    account: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    others: BTreeMap<String, Store>,
    partial_level: Option<u8>,
    in_flight: Option<PendingEntry>,
    level: Option<u8>,
    /// Entry key to the journal entries it created.
    records: BTreeMap<String, Vec<String>>,
    // Older files' one-time "before" is intentionally ignored.
    #[serde(default)]
    savings: BTreeMap<String, Savings>,
    #[serde(default)]
    widgets_blocked: bool,
    baseline: Option<Measurement>,
    result: Option<Measurement>,
    applied_at: Option<i64>,
}

impl Store {
    fn for_account(mut self, journal: &[safety::JournalEntry], sid: &str) -> Result<Self, String> {
        let open: HashMap<_, _> = journal
            .iter()
            .filter(|e| !e.reverted)
            .map(|e| (e.id.as_str(), e))
            .collect();
        let mut others = std::mem::take(&mut self.others);
        let mut records = std::mem::take(&mut self.records);
        let mut savings = std::mem::take(&mut self.savings);
        // Released files have no account field. The journal, including any
        // just-adopted entry, is authoritative even if another user opens first.
        for (key, ids) in &mut records {
            let mut shared = Vec::new();
            for id in ids.drain(..) {
                let Some(e) = open.get(id.as_str()) else {
                    continue;
                };
                if e.user_bound() {
                    let owner = e
                        .owner_sid()
                        .ok_or("Unknown process level recovery account.")?;
                    let account = self.account.get_or_insert_with(|| owner.into());
                    let view = if account == owner {
                        &mut self
                    } else {
                        others.entry(owner.into()).or_default()
                    };
                    view.records.entry(key.clone()).or_default().push(id);
                    if let Some(cost) = savings.remove(key) {
                        view.savings.insert(key.clone(), cost);
                    }
                } else {
                    shared.push(id);
                }
            }
            *ids = shared;
        }
        if let Some(owner) = self.account.take().filter(|owner| owner != sid) {
            let current = others.remove(sid).unwrap_or_default();
            if !self.records.is_empty() {
                others.insert(owner, self);
            }
            self = current;
        }
        self.account = Some(sid.into());
        self.others = others;
        for (key, ids) in records {
            if !ids.is_empty() {
                if let Some(cost) = savings.remove(&key) {
                    self.savings.insert(key.clone(), cost);
                }
                self.records.entry(key).or_default().extend(ids);
            }
        }
        Ok(self)
    }

    // Include the set eligible for automatic restore: a starter returning
    // between preview and apply must not become an unconfirmed reset.
    fn revision(&self, known: &[Value]) -> String {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(self, leaving(&self.records, &[], known)))
                    .expect("serializable level store")
            )
        )
    }

    fn check_preview(&self, revision: Option<&str>, known: &[Value]) -> Result<(), String> {
        if revision != Some(self.revision(known).as_str()) {
            return Err("The saved process level changed. Review the preview again.".into());
        }
        Ok(())
    }

    fn adopt(&mut self, journal: &[safety::JournalEntry], failed: bool) -> bool {
        let Some(pending) = self.in_flight.take() else {
            return false;
        };
        let owned = self.records.values().flatten().cloned().collect();
        let ids = new_changes(journal, &pending.session, &owned);
        if ids.is_empty() {
            return false;
        }
        self.savings.remove(&pending.key);
        if let Some(cost) = pending.savings.filter(|_| !failed) {
            self.savings.insert(pending.key.clone(), cost);
        }
        self.records.entry(pending.key).or_default().extend(ids);
        true
    }

    fn begin_level(&mut self, level: u8) {
        self.level = None;
        self.partial_level = Some(level);
    }

    fn finish_level(&mut self, results: &[Value]) {
        if results.iter().all(|r| r["status"] != "failed") {
            self.level = self.partial_level.take();
        }
    }

    fn pending(&self) -> bool {
        self.applied_at
            .is_some_and(|t| t / 1000 >= System::boot_time() as i64)
    }

    fn keep_baseline(&self) -> bool {
        !self.records.is_empty()
            && self.pending()
            && self.baseline.is_some()
            && self.result.is_none()
    }

    fn end_experiment(&mut self) {
        self.level = None;
        self.partial_level = None;
        self.baseline = None;
        self.result = None;
        self.applied_at = None;
        self.savings.clear();
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Measurement {
    processes: usize,
    svchost: usize,
    used_mb: u64,
    cpu: f32,
    uptime: u64,
    programs: Vec<String>,
}

// The process-level lock allows exactly one sampler. Negative values mean idle or skipped.
static PROGRESS: AtomicI32 = AtomicI32::new(-1);

pub fn progress(skip: bool) -> i32 {
    if skip {
        PROGRESS.store(-1, Ordering::Relaxed);
    }
    PROGRESS.load(Ordering::Relaxed)
}

fn median<T: Ord + Copy>(mut samples: [T; 15]) -> T {
    samples.sort_unstable();
    samples[7]
}

fn outside_cpu(total: f32, own: f32, cores: usize) -> f32 {
    (total - own / cores.max(1) as f32).clamp(0., 100.)
}

fn measure() -> Option<Measurement> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PROGRESS.store(-1, Ordering::Relaxed);
        }
    }
    let _reset = Reset;
    PROGRESS.store(0, Ordering::Relaxed);
    let mut sys = snapshot();
    sys.refresh_cpu();
    let mut processes = [0; 15];
    let mut hosts = [0; 15];
    let mut ram = [0; 15];
    let mut cpu = 0.;
    let start = std::time::Instant::now();
    for i in 0..15 {
        std::thread::sleep(
            std::time::Duration::from_secs(i as u64 + 1).saturating_sub(start.elapsed()),
        );
        if progress(false) < 0 {
            return None;
        }
        sys.refresh_memory();
        sys.refresh_cpu();
        sys.refresh_processes();
        processes[i] = sys.processes().len();
        hosts[i] = sys
            .processes()
            .values()
            .filter(|p| p.name().eq_ignore_ascii_case("svchost.exe"))
            .count();
        ram[i] = sys.used_memory() / 1_048_576;
        let own = sys
            .processes()
            .values()
            .filter(|p| {
                let mut current = *p;
                for _ in 0..16 {
                    if current.pid().as_u32() == std::process::id() {
                        return true;
                    }
                    let Some(parent) = current
                        .parent()
                        .and_then(|id| sys.process(id))
                        .filter(|parent| parent.start_time() <= current.start_time())
                    else {
                        break;
                    };
                    current = parent;
                }
                false
            })
            .map(|p| p.cpu_usage())
            .sum();
        cpu += outside_cpu(sys.global_cpu_info().cpu_usage(), own, sys.cpus().len());
        PROGRESS
            .compare_exchange(i as i32, i as i32 + 1, Ordering::Relaxed, Ordering::Relaxed)
            .ok()?;
    }
    // Use the process page's classification. Save names only, never paths.
    let list = crate::procmgr::list();
    let programs = program_names(list["processes"].as_array()?);
    (progress(false) >= 0).then(|| Measurement {
        processes: median(processes),
        svchost: median(hosts),
        used_mb: median(ram),
        cpu: (cpu / 15. * 10.).round() / 10.,
        uptime: System::uptime(),
        programs,
    })
}

// Match the page's largest root process, independent of CPU sort order.
fn program_names(processes: &[Value]) -> Vec<String> {
    let mut groups: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for p in processes {
        if p["category"] == "program" && p["own"] != true {
            let name = p["name"].as_str().unwrap_or_default();
            let key = p["group"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(name);
            groups.entry(key).or_default().push(p);
        }
    }
    groups
        .into_values()
        .filter_map(|group| {
            let pids: HashSet<_> = group.iter().filter_map(|p| p["pid"].as_u64()).collect();
            let main = group.iter().max_by_key(|p| {
                let child = p["ppid"].as_u64().is_some_and(|id| pids.contains(&id));
                (!child, p["memMb"].as_u64(), p["name"].as_str())
            })?;
            Some(main["name"].as_str()?.to_owned())
        })
        .collect()
}

pub fn measure_after() -> Result<(), String> {
    let (_lock, mut store) = transaction()?;
    if store.pending() || store.baseline.is_none() || store.records.is_empty() {
        return Err("No baseline ready for comparison.".into());
    }
    if let Some(result) = measure() {
        store.result = Some(result);
        save(&store)?;
    }
    Ok(())
}

fn store_path() -> Result<PathBuf, String> {
    safety::state_dir().map(|d| d.join("process-levels.json"))
}

// Lock order: process levels -> engine (inside each change/undo) -> journal.
// Never hold the engine across a call that takes engine_guard. The OS releases
// the file lock on process exit, even if the stable lock file remains.
fn transaction() -> Result<(std::fs::File, Store), String> {
    let lock = crate::transaction::try_lock_at(&safety::state_dir()?.join("process-levels.lock"))?;
    let store = load_at(
        &store_path()?,
        safety::load_journal()?,
        &safety::current_user_sid()?,
    )?;
    Ok((lock, store))
}

fn load_at(
    path: &std::path::Path,
    journal: Vec<safety::JournalEntry>,
    sid: &str,
) -> Result<Store, String> {
    let mut store: Store = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
            format!("The saved process level cannot be read ({e}). Use the change history to undo.")
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Store {
                account: Some(sid.into()),
                ..Store::default()
            })
        }
        Err(e) => return Err(format!("The saved process level cannot be read: {e}")),
    };
    let recovering = store.in_flight.is_some();
    let started = store
        .in_flight
        .as_ref()
        .and_then(|p| p.savings.as_ref())
        .map(|cost| cost.changed_at);
    if store.adopt(&journal, false) {
        store.result = None;
        store.applied_at = Some(started.unwrap_or_else(|| chrono::Utc::now().timestamp_millis()));
    }
    // Changes undone from history no longer count.
    let ids = journal
        .iter()
        .filter(|e| !e.reverted)
        .map(|e| e.id.clone())
        .collect();
    let open = keep_open(&store.records, &ids);
    if open.is_empty() {
        store.end_experiment();
    } else if open != store.records {
        if let Some(level) = store.level {
            store.begin_level(level);
        }
    }
    store.records = open;
    let mut store = store.for_account(&journal, sid)?;
    let visible = keep_open(&store.records, &ids);
    if visible.is_empty() {
        store.end_experiment();
    } else if visible != store.records {
        if let Some(level) = store.level {
            store.begin_level(level);
        }
    }
    store.records = visible;
    store
        .savings
        .retain(|key, _| store.records.contains_key(key));
    if recovering {
        save_at(path, &store)?;
    }
    Ok(store)
}

fn save(store: &Store) -> Result<(), String> {
    save_at(&store_path()?, store)
}

fn save_at(path: &std::path::Path, store: &Store) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(store).map_err(|e| e.to_string())?;
    safety::write_user_file(path, &body)
}

fn keep_open(
    records: &BTreeMap<String, Vec<String>>,
    open: &HashSet<String>,
) -> BTreeMap<String, Vec<String>> {
    records
        .iter()
        .map(|(key, ids)| {
            let ids: Vec<_> = ids
                .iter()
                .filter(|id| open.contains(*id))
                .cloned()
                .collect();
            (key.clone(), ids)
        })
        .filter(|(_, ids)| !ids.is_empty())
        .collect()
}

// ── apply ───────────────────────────────────────────────────────────────────

/// Refuse keys that are unknown or not part of the chosen level. The page
/// only offers valid ones; this is the check that counts.
pub(crate) fn check_key(level: u8, key: &str) -> Result<(), String> {
    if let Some(entry) = entry(key) {
        return if level == CUSTOM || entry.level <= level {
            Ok(())
        } else {
            Err("This entry is not part of the chosen level.".into())
        };
    }
    let parts: Vec<&str> = key.splitn(3, '|').collect();
    let safe = match parts[..] {
        ["startup", _, name] => start_advice(name) != Advice::Never,
        ["task", path, name] => {
            !path.to_lowercase().starts_with("\\microsoft\\") && start_advice(name) != Advice::Never
        }
        ["service", name] => {
            !services::is_protected_service(name) && start_advice(name) != Advice::Never
        }
        _ => return Err("Unknown entry.".into()),
    };
    if !safe {
        return Err("This is protected and stays on.".into());
    }
    if level < 2 {
        return Err("This entry is not part of the chosen level.".into());
    }
    Ok(())
}

/// Keys to undo when moving to a new selection: only what this page changed.
fn leaving(
    records: &BTreeMap<String, Vec<String>>,
    selected: &[String],
    known: &[Value],
) -> Vec<String> {
    records
        .keys()
        .filter(|k| !selected.contains(k))
        // Preserve uninstalled starters for explicit undo and history.
        .filter(|k| !k.contains('|') || known.iter().any(|row| row["key"] == k.as_str()))
        .cloned()
        .collect()
}

#[derive(Deserialize)]
pub(crate) struct Dependent {
    name: String,
    running: bool,
}
type Dependents = HashMap<String, Vec<Dependent>>;

fn service_start(name: &str) -> Result<Option<u32>, String> {
    match tweaks::reg_read("HKLM", &service_key(name), "Start")? {
        Some(RegVal::Dword(value @ 0..=4)) => Ok(Some(value)),
        None => Ok(None),
        _ => Err(format!("Invalid service start type: {name}")),
    }
}

fn targets(key: &str) -> Vec<&str> {
    match key.strip_prefix("service|") {
        Some(name) => vec![name],
        None => service_names(key).to_vec(),
    }
}

// Order individual services, including those grouped under the same key.
// In a cycle there is no ready service. The live check below still fails closed.
fn ordered_steps<'a>(keys: &'a [String], map: &Dependents) -> Vec<(&'a str, Option<&'a str>)> {
    let mut todo = Vec::new();
    for key in keys {
        let names = targets(key);
        if names.is_empty() {
            todo.push((key.as_str(), None));
        }
        todo.extend(names.into_iter().map(|n| (key.as_str(), Some(n))));
    }
    let mut ordered = Vec::new();
    while !todo.is_empty() {
        let next = todo
            .iter()
            .position(|(_, name)| {
                let Some(deps) = name.and_then(|n| map.get(&n.to_lowercase())) else {
                    return true;
                };
                !deps.iter().any(|d| {
                    todo.iter().any(|(_, n)| {
                        n.is_some_and(|n| {
                            n.eq_ignore_ascii_case(template(&d.name))
                                || n.eq_ignore_ascii_case(&d.name)
                        })
                    })
                })
            })
            .unwrap_or(0);
        ordered.push(todo.remove(next));
    }
    ordered
}

fn service_step(
    name: &str,
    manual: bool,
    map: &Dependents,
    read: impl Fn(&str) -> Result<Option<u32>, String>,
    change: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    // Manual permits SCM to start the service when needed.
    if matches!(read(name)?, None | Some(4)) {
        return Ok(json!({"alreadySet": true}));
    }
    if manual {
        return change();
    }
    check_dependents(name, map, read)?;
    change()
}

fn check_dependents(
    name: &str,
    map: &Dependents,
    read: impl Fn(&str) -> Result<Option<u32>, String>,
) -> Result<(), String> {
    let mut blocked = Vec::new();
    for dep in map.get(&name.to_lowercase()).into_iter().flatten() {
        let base = template(&dep.name);
        let target = if USER_TEMPLATES.iter().any(|n| n.eq_ignore_ascii_case(base)) {
            base
        } else {
            &dep.name
        };
        // Re-read Start after earlier steps. Automatic and delayed automatic
        // both use 2. A missing or unreadable value is never safe to assume.
        let needed = match read(target) {
            Ok(Some(4)) => false,
            Ok(Some(3)) => dep.running || services::is_protected_service(target),
            _ => true,
        };
        if needed {
            blocked.push(dep.name.as_str());
        }
    }
    if !blocked.is_empty() {
        return Err(format!("Still needed by: {}", blocked.join(", ")));
    }
    Ok(())
}

pub(crate) fn guard_disable(name: &str, map: &Dependents) -> Result<(), String> {
    check_dependents(name, map, service_start)
}

pub(crate) fn configured_dependents(names: &HashSet<String>) -> Result<Dependents, String> {
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let list = names
        .iter()
        .map(|n| format!("'{}'", ps::escape_single(n)))
        .collect::<Vec<_>>()
        .join(",");
    let raw = ps::run_json(&format!(
        r#"$ErrorActionPreference = 'Stop'
$all = @(Get-Service -ErrorAction Stop)
$out = @{{}}
foreach ($n in @({list})) {{
    $out[$n] = @(foreach ($s in $all) {{
        if ($s.Name -eq $n -or $s.Name.StartsWith($n + '_', [StringComparison]::OrdinalIgnoreCase)) {{
            foreach ($dep in $s.get_DependentServices()) {{
                [PSCustomObject]@{{ name = $dep.Name; running = ($dep.get_Status() -eq 'Running') }}
            }}
        }}
    }})
}}
$out | ConvertTo-Json -Compress -Depth 3"#
    ))?;
    parse_dependents(names, raw)
}

fn parse_dependents(names: &HashSet<String>, raw: Value) -> Result<Dependents, String> {
    let error = "Service dependencies could not be read.";
    let map: Dependents = serde_json::from_value(raw).map_err(|_| error)?;
    if names.iter().any(|n| !map.contains_key(n))
        || map.values().flatten().any(|s| s.name.trim().is_empty())
    {
        return Err(error.into());
    }
    Ok(map)
}

fn service_names(key: &str) -> &'static [&'static str] {
    match entry(key).map(|e| e.kind) {
        Some(Kind::Services(n)) => n,
        _ => &[],
    }
}

/// Journal ids of the changes made, and the first error. Both can be set:
/// what was changed before the error stays recorded and can be undone.
type Outcome = (Vec<String>, Option<String>);

fn collect(steps: impl Iterator<Item = Result<Value, String>>) -> Outcome {
    let (mut ids, mut error) = (Vec::new(), None);
    for step in steps {
        match step {
            Ok(v) => ids.extend(v["entryId"].as_str().map(str::to_string)),
            Err(e) => error = error.or(Some(e)),
        }
    }
    (ids, error)
}

fn write_registry(
    id: &str,
    name: &str,
    path: &str,
    value: &str,
    new: u32,
) -> Result<Value, String> {
    let _engine = tweaks::engine_guard()?;
    let item = ChangeItem::Registry {
        root: "HKLM".into(),
        path: path.into(),
        name: value.into(),
        prev: tweaks::reg_read("HKLM", path, value)?,
        new: RegVal::Dword(new),
    };
    let entry_id =
        crate::perftweaks::apply_journaled(&format!("processLevel:{id}"), name, vec![item])?;
    if tweaks::reg_read("HKLM", path, value)? != Some(RegVal::Dword(new)) {
        return Err("Windows did not keep the change.".into());
    }
    Ok(json!({ "entryId": entry_id }))
}

fn apply_entry(entry: &Entry, service: Option<&str>, map: &Dependents) -> Outcome {
    match entry.kind {
        Kind::Services(_) => {
            let n = service.expect("ordered service step");
            collect(std::iter::once(service_step(
                n,
                false,
                map,
                service_start,
                || {
                    if USER_TEMPLATES.contains(&n) {
                        write_registry(
                            entry.id,
                            &format!("Service startup: {n}"),
                            &service_key(n),
                            "Start",
                            4,
                        )
                    } else {
                        services::set_startup_locked(
                            n.into(),
                            "Disabled".into(),
                            None,
                            &tweaks::engine_guard()?,
                        )
                    }
                },
            )))
        }
        Kind::Tweak(id) => collect(std::iter::once(tweaks::apply(id))),
        Kind::TelemetryTasks => {
            let list = schedtasks::list();
            if let Some(e) = list["error"].as_str() {
                return (Vec::new(), Some(e.into()));
            }
            let text = |v: &Value| v.as_str().unwrap_or("").to_string();
            collect(
                bloat_tasks(&list)
                    .into_iter()
                    .filter(|t| t["enabled"] == true)
                    .map(|t| schedtasks::toggle(text(&t["path"]), text(&t["name"]), false)),
            )
        }
        Kind::CombineServices => collect(std::iter::once(combine_value(total_kb()).and_then(
            |value| write_registry(entry.id, "Combine Windows services", CONTROL, SPLIT, value),
        ))),
    }
}

/// Turn off one thing that starts by itself. Services go to "Manual": they no
/// longer start with Windows but their program can still use them.
fn apply_starter(key: &str, known: &[Value], map: &Dependents) -> Outcome {
    let Some(item) = known.iter().find(|s| s["key"] == key) else {
        return (Vec::new(), Some("This entry no longer exists.".into()));
    };
    // Judged again with the full command, which the key does not contain.
    if item["advice"] == "never" {
        return (Vec::new(), Some("This is protected and stays on.".into()));
    }
    let parts: Vec<&str> = key.splitn(3, '|').collect();
    collect(std::iter::once(match parts[..] {
        ["startup", scope, name] => startup::toggle(scope.into(), name.into(), false),
        ["task", path, name] => schedtasks::toggle(path.into(), name.into(), false),
        ["service", name] if item["enabled"] == true => {
            service_step(name, true, map, service_start, || {
                services::set_startup(name.into(), "Manual".into())
            })
        }
        ["service", _] => Ok(json!({ "alreadySet": true })),
        _ => Err("Unknown entry.".into()),
    }))
}

/// Open changes of this run that no entry owns yet. Read from the journal, so
/// a change that was written but then reported an error is included.
fn new_changes(
    journal: &[safety::JournalEntry],
    session: &str,
    known: &HashSet<String>,
) -> Vec<String> {
    journal
        .iter()
        .filter(|e| !e.reverted && !known.contains(&e.id))
        .filter(|e| e.session.as_ref().is_some_and(|s| s.id == session))
        .map(|e| e.id.clone())
        .collect()
}

fn undo_record(ids: &[String]) -> Result<(), String> {
    let failed = crate::recovery::undo_entries(ids)?
        .into_iter()
        .find_map(|r| r["error"].as_str().map(str::to_string));
    failed.map_or(Ok(()), Err)
}

/// Apply a selection. With `replace` it becomes the active level: entries this
/// page changed earlier and that are no longer selected are undone first.
/// Without it the entries are added to what is already active.
pub fn apply(
    level: u8,
    keys: Vec<String>,
    replace: bool,
    revision: Option<String>,
) -> Result<Value, String> {
    if !(1..=CUSTOM).contains(&level) {
        return Err("Unknown level.".into());
    }
    if !ps::is_admin() {
        return Err("Changing background processes requires administrator rights.".into());
    }
    for key in &keys {
        check_key(level, key)?;
    }
    let (_lock, mut store) = transaction()?;
    let known = if replace || keys.iter().any(|k| k.contains('|')) {
        collect_starters(false, replace.then_some(&store.records))?
    } else {
        Vec::new()
    };
    if replace {
        store.check_preview(revision.as_deref(), &known)?;
    }
    let label = format!("Process level: {level}");
    let _session = crate::recovery::SessionScope::new(&label);
    let session = crate::recovery::current_session(&label).id;
    if replace {
        store.begin_level(level);
    }
    let mut baseline = (replace && !store.keep_baseline()).then(measure);
    let mut first_change = true;
    let mut mark_change = |s: &mut Store| {
        if first_change {
            if let Some(sample) = baseline.take() {
                s.baseline = sample;
            }
            if !replace && !s.keep_baseline() {
                s.baseline = None;
            }
            s.result = None;
            s.applied_at = Some(chrono::Utc::now().timestamp_millis());
            first_change = false;
        }
    };
    let live = if keys.iter().any(|k| entry(k).is_some()) {
        ps::run_json(LIVE_PS).ok()
    } else {
        None
    };
    let sys = snapshot();
    save(&store)?;

    let mut results = Vec::new();
    if replace {
        for key in leaving(&store.records, &keys, &known) {
            results.push(match undo_record(&store.records[&key]) {
                Ok(()) => {
                    mark_change(&mut store);
                    store.records.remove(&key);
                    store.savings.remove(&key);
                    save(&store)?;
                    json!({ "key": key, "status": "restored" })
                }
                Err(e) => json!({ "key": key, "status": "failed", "error": e }),
            });
        }
    }

    let selected = keys
        .iter()
        .filter(|k| entry(k).is_some() || known.iter().any(|s| s["key"] == k.as_str()))
        .flat_map(|k| targets(k))
        .map(str::to_lowercase)
        .collect();
    let dependencies = configured_dependents(&selected);
    let empty = HashMap::new();
    let map = dependencies.as_ref().unwrap_or(&empty);
    let mut outcomes = BTreeMap::new();
    for (key, service) in ordered_steps(&keys, map) {
        let (changed, error) = outcomes.entry(key).or_insert((false, None));
        if let (Some(_), Err(e)) = (service, &dependencies) {
            *error = Some(e.clone());
            continue;
        }
        let cost = match entry(key) {
            Some(e) => live
                .as_ref()
                .and_then(|v| v["running"].as_array())
                .map(|r| savings(e, r, &sys)),
            None => Some(Savings {
                procs: 0,
                mem_mb: 0,
                service: false,
                changed_at: chrono::Utc::now().timestamp_millis(),
            }),
        };
        store.in_flight = Some(PendingEntry {
            key: key.into(),
            session: session.clone(),
            savings: cost,
        });
        save(&store)?;
        let (_, failure) = match entry(key) {
            Some(e) if service.is_none() => match state_of(e.kind, schedtasks::list) {
                Ok(State::Off) => (Vec::new(), None),
                Err(err) => (Vec::new(), Some(err)),
                _ => apply_entry(e, service, map),
            },
            Some(e) => apply_entry(e, service, map),
            None => apply_starter(key, &known, map),
        };
        *error = error.take().or(failure);
        if store.adopt(&safety::load_journal()?, error.is_some()) {
            mark_change(&mut store);
            *changed = true;
        }
        if *changed && error.is_some() {
            store.savings.remove(key);
        }
        if key == "widgets" && error.as_deref().is_some_and(|e| e.contains("UCPD")) {
            store.widgets_blocked = true;
        }
        save(&store)?;
    }
    for key in &keys {
        let Some((changed, error)) = outcomes.remove(key.as_str()) else {
            continue;
        };
        results.push(match error {
            Some(e) => json!({ "key": key, "status": "failed", "error": e, "partial": changed }),
            None if changed => json!({ "key": key, "status": "changed" }),
            None => json!({ "key": key, "status": "already" }),
        });
    }
    if store.records.is_empty() {
        store.end_experiment();
    } else if replace {
        store.finish_level(&results);
    }
    save(&store)?;
    Ok(json!({ "results": results }))
}

/// Undo single entries, or everything this page changed.
pub fn undo(keys: Option<Vec<String>>) -> Result<Value, String> {
    if !ps::is_admin() {
        return Err("Administrator rights required for recovery".into());
    }
    let (_lock, mut store) = transaction()?;
    let keys = keys.unwrap_or_else(|| store.records.keys().cloned().collect());
    let mut results = Vec::new();
    for key in keys {
        let Some(ids) = store.records.get(&key) else {
            continue;
        };
        results.push(match undo_record(ids) {
            Ok(()) => {
                store.records.remove(&key);
                store.savings.remove(&key);
                if let Some(level) = store.level {
                    store.begin_level(level);
                }
                if !store.keep_baseline() {
                    store.baseline = None;
                }
                store.result = None;
                store.applied_at = Some(chrono::Utc::now().timestamp_millis());
                json!({ "key": key, "status": "restored" })
            }
            Err(e) => json!({ "key": key, "status": "failed", "error": e }),
        });
    }
    if store.records.is_empty() {
        store.end_experiment();
    }
    save(&store)?;
    Ok(json!({ "results": results }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_requires_the_same_saved_records() {
        let mut s = Store::default();
        let rev = s.revision(&[]);
        assert!(s.check_preview(None, &[]).is_err());
        assert!(s.check_preview(Some(&rev), &[]).is_ok());
        s.records.insert("widgets".into(), vec!["other".into()]);
        assert!(s.check_preview(Some(&rev), &[]).is_err());
    }

    #[test]
    fn old_counts_are_not_a_baseline() {
        let store: Store = serde_json::from_value(
            json!({"level":4,"records":{"widgets":["id"]},"before":{"processes":329}}),
        )
        .unwrap();
        assert!(store.baseline.is_none() && store.savings.is_empty());
        assert_eq!(store.records["widgets"], ["id"]);
        assert!(serde_json::to_value(store).unwrap().get("before").is_none());
    }

    #[test]
    fn preserve_only_pending_unmeasured_experiment() {
        let sample = || Measurement {
            processes: 100,
            svchost: 20,
            used_mb: 5000,
            cpu: 2.,
            uptime: 3600,
            programs: vec![],
        };
        let mut store = Store {
            applied_at: Some(chrono::Utc::now().timestamp_millis()),
            baseline: Some(sample()),
            ..Store::default()
        };
        assert!(!store.keep_baseline());
        store.records.insert("widgets".into(), vec!["id".into()]);
        assert!(store.keep_baseline());
        store.result = Some(sample());
        assert!(!store.keep_baseline());
        store.result = None;
        store.applied_at = Some(1);
        assert!(!store.keep_baseline());
        store.end_experiment();
        assert!(store.baseline.is_none() && store.result.is_none());
    }

    #[test]
    fn measurements_ignore_scan_cpu_and_outliers() {
        assert_eq!(outside_cpu(30., 108., 4), 3.);
        assert_eq!(outside_cpu(1., 108., 4), 0.);
        assert_eq!(median([1, 100, 2, 2, 2, 3, 2, 2, 2, 2, 2, 1, 1, 1, 400]), 2);
    }

    #[test]
    fn report_uses_program_roots_without_own_tree_or_services() {
        let rows = json!([
            {"category":"program","group":"foo","pid":2,"ppid":1,"name":"helper.exe","memMb":800},
            {"category":"program","group":"foo","pid":1,"name":"foo.exe","memMb":100},
            {"category":"program","own":true,"name":"scan.exe"},
            {"category":"service","name":"svchost.exe"}
        ]);
        assert_eq!(program_names(rows.as_array().unwrap()), ["foo.exe"]);
    }

    fn names(kind: Kind) -> &'static [&'static str] {
        match kind {
            Kind::Services(n) => n,
            _ => &[],
        }
    }

    #[test]
    fn no_level_contains_a_protected_service() {
        for entry in CATALOG {
            for name in names(entry.kind) {
                assert!(!services::is_protected_service(name), "{name}");
            }
        }
        // Left out on purpose: no benefit, or Microsoft advises against it.
        let all: Vec<_> = CATALOG.iter().flat_map(|e| names(e.kind)).collect();
        for name in [
            "SysMain",
            "Themes",
            "LanmanServer",
            "WerSvc",
            "HvHost",
            "RasMan",
            "XblAuthManager",
        ] {
            assert!(!all.iter().any(|n| n.eq_ignore_ascii_case(name)), "{name}");
        }
    }

    #[test]
    fn levels_build_on_each_other() {
        let mut ids: Vec<_> = CATALOG.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
        for entry in CATALOG {
            assert!((1..=4).contains(&entry.level));
            for level in 1..=CUSTOM {
                let allowed = level == CUSTOM || level >= entry.level;
                assert_eq!(check_key(level, entry.id).is_ok(), allowed, "{}", entry.id);
            }
        }
        // Printing, search and combined services only from ultra on.
        for id in ["printing", "search", "notifications", "combine_services"] {
            assert!(check_key(3, id).is_err(), "{id}");
            assert!(check_key(4, id).is_ok(), "{id}");
        }
    }

    #[test]
    fn protected_starters_are_refused() {
        for key in [
            "startup|hklm_run|Riot Vanguard",
            "startup|hklm_run|SecurityHealth",
            "startup|hkcu_run|BraveSoftware Update",
            "startup|hklm_run|Cisco Secure Client",
            "service|vgc",
            "service|EasyAntiCheat_EOS",
            "service|WinDefend",
            r"task|\Microsoft\Windows\UpdateOrchestrator\|Schedule Scan",
            "nonsense",
            "service",
            "",
        ] {
            assert!(check_key(CUSTOM, key).is_err(), "{key}");
        }
        assert!(check_key(2, "startup|hkcu_run|Opera GX Stable").is_ok());
        assert!(check_key(1, "startup|hkcu_run|Opera GX Stable").is_err());
    }

    #[test]
    fn unknown_programs_are_never_preselected() {
        assert_eq!(start_advice("My Backup Tool"), Advice::Choice);
        assert_eq!(start_advice("Discord"), Advice::Choice);
        assert_eq!(start_advice("Medal"), Advice::Choice);
        assert_eq!(start_advice("RiotClient"), Advice::Suggest);
        assert_eq!(start_advice("Riot Vanguard"), Advice::Never);
        assert_eq!(
            start_advice(r"DTS C:\Windows\System32\DriverStore\FileRepository\dts\a.exe"),
            Advice::Never
        );
    }

    #[test]
    fn used_or_unknown_features_are_not_preselected() {
        let usage = json!({ "printer": true, "scanner": false, "bluetooth": null });
        assert_eq!(in_use("printing", &usage), Some("used"));
        assert_eq!(in_use("scanner", &usage), None);
        assert_eq!(in_use("bluetooth", &usage), Some("unknown"));
        assert_eq!(in_use("devices", &usage), Some("unknown"));
        assert_eq!(in_use("notifications", &usage), None);
        assert_eq!(in_use("printing", &json!({})), Some("unknown"));
    }

    #[test]
    fn a_lower_level_only_undoes_own_changes() {
        let records = BTreeMap::from([
            ("printing".to_string(), vec!["a".to_string()]),
            ("maps".to_string(), vec!["b".to_string()]),
        ]);
        assert_eq!(leaving(&records, &["maps".into()], &[]), ["printing"]);
        // "search" was already off before: no record, so nothing to undo.
        assert!(!leaving(&records, &[], &[]).contains(&"search".to_string()));
        // Undone from the history in the meantime.
        let open = HashSet::from(["b".to_string()]);
        assert_eq!(
            keep_open(&records, &open).keys().collect::<Vec<_>>(),
            ["maps"]
        );
    }

    #[test]
    fn a_partial_failure_keeps_what_was_changed() {
        let (ids, error) = collect(
            [
                Ok(json!({ "entryId": "a" })),
                Err("denied".to_string()),
                Ok(json!({ "alreadySet": true })),
                Ok(json!({ "entryId": "b" })),
            ]
            .into_iter(),
        );
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(error.as_deref(), Some("denied"));
    }

    #[test]
    fn changes_of_this_run_are_found_even_after_an_error() {
        let make = |id: &str, session: &str, reverted: bool| -> safety::JournalEntry {
            serde_json::from_value(json!({ "id": id, "tweak_id": "t", "tweak_name": "t",
                "time": "t", "items": [], "reverted": reverted, "backup_files": [],
                "session": { "id": session, "label": "l" } }))
            .unwrap()
        };
        let journal = vec![
            make("other", "s0", false),
            make("owned", "s1", false),
            make("rolled-back", "s1", true),
            make("new", "s1", false),
        ];
        let known = HashSet::from(["owned".to_string()]);
        assert_eq!(new_changes(&journal, "s1", &known), ["new"]);
    }

    #[test]
    fn failed_dependents_block_disabling_even_within_one_entry() {
        let running = |name: &str| {
            vec![Dependent {
                name: name.into(),
                running: true,
            }]
        };
        let map = HashMap::from([
            ("unistoresvc".into(), running("UserDataSvc_8a999")),
            ("userdatasvc".into(), running("Helper")),
            ("helper".into(), running("Other")),
        ]);
        let keys = ["contacts".into(), "service|Helper".into()];
        let order: Vec<_> = ordered_steps(&keys, &map)
            .into_iter()
            .filter_map(|(_, n)| n)
            .collect();
        assert_eq!(
            order,
            [
                "PimIndexMaintenanceSvc",
                "Helper",
                "UserDataSvc",
                "UnistoreSvc"
            ]
        );
        assert_eq!(
            check_dependents("Helper", &map, |_| Ok(Some(2))).unwrap_err(),
            "Still needed by: Other"
        );
        let on = |_: &str| Ok(Some(2));
        let change = || Ok(json!({}));
        assert!(service_step("Helper", true, &map, on, change).is_ok());
        assert_eq!(
            service_step("UserDataSvc", false, &map, on, change).unwrap_err(),
            "Still needed by: Helper"
        );
        assert_eq!(
            service_step("UnistoreSvc", false, &map, on, change).unwrap_err(),
            "Still needed by: UserDataSvc_8a999"
        );
        assert!(service_step(
            "UnistoreSvc",
            false,
            &map,
            |n| Ok(Some(if n == "UserDataSvc" { 4 } else { 2 })),
            change
        )
        .is_ok());
    }

    #[test]
    fn guard_requires_service_inventory_with_protection_and_executable() {
        let inventory =
            |s: Value| starters(&Value::Null, &Value::Null, &json!({"services":[s]}), true);
        assert!(
            inventory(json!({"name":"Example","origin":"thirdparty","path":"example.exe"}))
                .is_empty()
        );
        assert!(
            inventory(json!({"name":"Example","origin":"thirdparty","protected":false})).is_empty()
        );
        assert_eq!(
            inventory(
                json!({"name":"Example","origin":"windows","path":"example.exe","protected":false})
            )
            .len(),
            1
        );
    }

    #[test]
    fn missing_service_is_empty_but_incomplete_dependency_reads_fail() {
        let names = HashSet::from(["example".into()]);
        assert!(parse_dependents(&names, json!({"example":[]})).is_ok());
        for v in [
            json!({}),
            json!({"example":null}),
            json!({"example":[null]}),
        ] {
            assert!(parse_dependents(&names, v).is_err());
        }
    }

    #[test]
    fn dependent_start_and_running_state_control_disabling() {
        for (name, running, start, blocked) in [
            ("upnphost", false, Ok(Some(3)), false),
            ("upnphost", true, Ok(Some(3)), true),
            ("Automatic", false, Ok(Some(2)), true),
            ("AutomaticDelayedStart", false, Ok(Some(2)), true),
            ("RpcSs", false, Ok(Some(3)), true),
            ("RpcSs", true, Ok(Some(4)), false),
            ("Helper", false, Ok(Some(4)), false),
            ("Helper", true, Ok(Some(4)), false),
            ("Helper", false, Ok(None), true),
            ("Helper", false, Err("denied".to_owned()), true),
        ] {
            let map = parse_dependents(
                &["base".into()].into(),
                json!({"base":[{"name":name, "running":running}]}),
            )
            .unwrap();
            assert_eq!(
                check_dependents("Base", &map, |_| start.clone()).is_err(),
                blocked,
                "{name} {running} {start:?}"
            );
        }
    }

    #[test]
    fn incomplete_inventory_cannot_be_used_for_replacement() {
        let ok = [
            json!({"items":[], "errors":[]}),
            json!({"tasks":[]}),
            json!({"services":[]}),
        ];
        assert!(validate_inventory(&ok, None, &[]).is_ok());
        for i in 0..3 {
            let mut bad = ok.clone();
            bad[i]["error"] = json!("failed");
            assert!(validate_inventory(&bad, None, &[]).is_err());
            bad[i] = Value::Null;
            assert!(validate_inventory(&bad, None, &[]).is_err());
        }
        let mut partial = ok;
        partial[0]["errors"] = json!(["unreadable"]);
        let mut store = Store::default();
        assert!(validate_inventory(&partial, None, &[]).is_ok());
        store
            .records
            .insert("service|Example".into(), vec!["id".into()]);
        assert!(validate_inventory(&partial, Some(&store.records), &[]).is_ok());
        store
            .records
            .insert("startup|hkcu_run|Example".into(), vec!["start".into()]);
        assert!(validate_inventory(&partial, Some(&store.records), &[]).is_err());
        let present = [json!({"key":"startup|hkcu_run|Example"})];
        assert!(validate_inventory(&partial, Some(&store.records), &present).is_ok());
    }

    #[test]
    fn uninstalled_starter_is_preserved_and_cannot_reappear_as_an_unconfirmed_reset() {
        let key = "startup|hkcu_run|Gone";
        let mut store = Store::default();
        store.records.insert(key.into(), vec!["journal-id".into()]);
        store.records.insert("maps".into(), vec!["other".into()]);
        let parts = [
            json!({"items":[],"errors":[]}),
            json!({"tasks":[]}),
            json!({"services":[]}),
        ];
        assert!(validate_inventory(&parts, Some(&store.records), &[]).is_ok());
        let rev = store.revision(&[]);
        for key in leaving(&store.records, &[], &[]) {
            store.records.remove(&key);
        }
        assert_eq!(store.records[key], ["journal-id"]);
        let returning = [json!({"key":key})];
        assert_eq!(leaving(&store.records, &[], &returning), [key]);
        store.records.insert("maps".into(), vec!["other".into()]);
        assert!(store.check_preview(Some(&rev), &[]).is_ok());
        assert!(store.check_preview(Some(&rev), &returning).is_err());
    }

    #[test]
    fn unreadable_service_is_a_partial_failure() {
        let (ids, error) = collect(["Good", "Bad"].into_iter().map(|name| {
            service_step(
                name,
                false,
                &HashMap::new(),
                |n| {
                    if n == "Bad" {
                        Err("Start unreadable".into())
                    } else {
                        Ok(Some(2))
                    }
                },
                || Ok(json!({"entryId": name})),
            )
        }));
        assert_eq!(ids, ["Good"]);
        assert_eq!(error.as_deref(), Some("Start unreadable"));
    }

    #[test]
    fn legacy_machine_only_level_keeps_its_level_and_records() {
        let path =
            std::env::temp_dir().join(format!("legacy-machine-{}.json", rand::random::<u128>()));
        std::fs::write(
            &path,
            br#"{"level":4,"records":{"printing":["machine"],"maps":["other"]}}"#,
        )
        .unwrap();
        let journal = ["machine", "other"].into_iter().map(|id| serde_json::from_value(json!({
            "id":id,"tweak_id":"t","tweak_name":"t","time":"t","backup_files":[],"reverted":false,
            "items":[{"kind":"Registry","root":"HKLM","path":"x","name":"y","prev":null,"new":{"t":"Dword","v":1}}]
        })).unwrap()).collect();
        let store = load_at(&path, journal, "A").unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(store.level, Some(4));
        assert_eq!(store.records["printing"], ["machine"]);
        assert_eq!(store.records["maps"], ["other"]);
    }

    #[test]
    fn legacy_level_survives_another_account_applying_and_undoing_the_same_key() {
        let dir = std::env::temp_dir().join(format!("level-sids-{}", rand::random::<u128>()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("fixture.json");
        std::fs::write(&path, br#"{"level":4,"records":{"printing":["machine"],"clipboard":["a"]},"savings":{"clipboard":{"procs":1,"memMb":12,"service":false}}}"#).unwrap();
        let journal = || {
            [("machine","HKLM","A"), ("a","HKCU","A"), ("b","HKCU","B")].into_iter().map(|(id,root,owner)| {
            serde_json::from_value(json!({
                "id":id, "tweak_id":"t", "tweak_name":"t", "time":"t", "backup_files":[],
                "items":[{"kind":"Registry","root":root,"path":"x","name":"y","prev":null,"new":{"t":"Dword","v":1}}],
                "reverted":false, "session":{"id":id,"label":"level","user_sid":owner}
            })).unwrap()
        }).collect()
        };
        let mut b = load_at(&path, journal(), "B").unwrap();
        assert_eq!(b.records["printing"], ["machine"]);
        assert!(!b.records.contains_key("clipboard") && b.savings.is_empty());
        b.records.insert("clipboard".into(), vec!["b".into()]);
        save_at(&path, &b).unwrap();
        let a = load_at(&path, journal(), "A").unwrap();
        assert_eq!(a.level, Some(4));
        assert_eq!(a.records["clipboard"], ["a"]);
        assert_eq!(a.savings["clipboard"].mem_mb, 12);
        save_at(&path, &a).unwrap();
        let mut b = load_at(&path, journal(), "B").unwrap();
        assert_eq!(b.records.remove("clipboard").unwrap(), ["b"]);
        save_at(&path, &b).unwrap();
        assert_eq!(
            load_at(&path, journal(), "A").unwrap().records["clipboard"],
            ["a"]
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn interrupted_entry_recovers_only_unowned_open_changes_in_its_session() {
        let saved = json!({"records":{"maps":["owned"]}, "partial_level":4,
            "in_flight":{"key":"printing","session":"ours","savings":{"procs":1,"memMb":12,"service":true}}});
        let dir = std::env::temp_dir().join(format!("levels-{}", rand::random::<u128>()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("levels.json");
        let log = dir.join("journal.json");
        let pending: Store = serde_json::from_value(saved).unwrap();
        save_at(&path, &pending).unwrap();
        let journal = ["other", "owned", "closed", "orphan"].map(|id| {
            let session = if id == "other" { "theirs" } else { "ours" };
            serde_json::from_value(json!({
                "id":id, "tweak_id":"t", "tweak_name":"t", "time":"t", "items":[], "backup_files":[],
                "reverted":id=="closed", "session":{"id":session,"label":"level"}
            })).unwrap()
        });
        safety::save_journal_at(&log, &journal).unwrap();
        // Simulate exit before the record save. Reopening must persist recovery.
        let reload = || load_at(&path, safety::load_journal_at(&log).unwrap(), "A").unwrap();
        let store = reload();
        assert_eq!(store.records["printing"], ["orphan"]);
        assert_eq!(store.savings["printing"].mem_mb, 12);
        assert_eq!(leaving(&store.records, &["maps".into()], &[]), ["printing"]);
        assert_eq!(reload().records, store.records);
        let persisted: Store = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(persisted.in_flight.is_none());
        assert_eq!(persisted.records, store.records);
        save_at(&path, &pending).unwrap();
        let empty = load_at(&path, vec![], "A").unwrap();
        assert!(empty.in_flight.is_none() && empty.records.is_empty());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(log).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn failed_downgrade_keeps_undo_without_an_active_level() {
        let mut s: Store =
            serde_json::from_value(json!({"level":4,"records":{"printing":["id"]}})).unwrap();
        s.begin_level(1);
        s.finish_level(&[json!({"status":"failed"}), json!({"status":"changed"})]);
        assert_eq!(s.level, None);
        assert_eq!(s.partial_level, Some(1));
        assert_eq!(s.records["printing"], ["id"]);
        s.finish_level(&[json!({"status":"restored"})]);
        assert_eq!(s.level, Some(1));
        assert_eq!(s.partial_level, None);
    }

    #[test]
    fn store_lock_rejects_contention_and_reuses_stale_file() {
        let path = std::env::temp_dir().join(format!("levels-{}.lock", rand::random::<u128>()));
        let held = crate::transaction::try_lock_at(&path).unwrap();
        assert_eq!(
            crate::transaction::try_lock_at(&path).unwrap_err(),
            "Another change is still running."
        );
        drop(held);
        drop(crate::transaction::try_lock_at(&path).unwrap());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn combining_needs_a_value_above_the_installed_memory() {
        let total = 32_562_536;
        let value = combine_value(total).unwrap();
        assert_eq!(
            combine_state(Some(&RegVal::Dword(value)), total),
            State::Off
        );
        assert_eq!(
            combine_state(Some(&RegVal::Dword(0x38_0000)), total),
            State::On
        );
        assert_eq!(combine_state(None, total), State::On);
        assert!(combine_value(u64::from(u32::MAX)).is_err());
    }

    #[test]
    fn names_and_commands_are_parsed() {
        assert_eq!(template("CDPUserSvc_8a999"), "CDPUserSvc");
        assert_eq!(template("EasyAntiCheat_EOS"), "EasyAntiCheat_EOS");
        assert_eq!(template("Spooler"), "Spooler");
        assert_eq!(exe_of(r#""C:\a b\x.exe" --y"#), r"C:\a b\x.exe");
        assert_eq!(exe_of(r"C:\a b\x.EXE -s"), r"C:\a b\x.EXE");
        assert_eq!(
            host_group(
                r"C:\WINDOWS\system32\svchost.exe -k NetSvcs -p -s Foo",
                "LocalSystem"
            ),
            Some("netsvcs|localsystem".into())
        );
        assert_eq!(host_group(r"C:\x\spoolsv.exe", "LocalSystem"), None);
    }

    #[test]
    fn shared_service_processes_are_not_counted_as_saved() {
        let sys = System::new();
        let running = [
            json!({ "name": "A", "pid": 10 }),
            json!({ "name": "B", "pid": 10 }),
            json!({ "name": "C_1234f", "pid": 11 }),
        ];
        assert_eq!(cost(&["A"], &[], &running, &sys).0, 0);
        assert_eq!(cost(&["A", "B"], &[], &running, &sys).0, 1);
        assert_eq!(cost(&["C"], &[], &running, &sys).0, 1);
    }

    /// Prints the real scan, read-only:
    /// `cargo test --locked -- --ignored --nocapture process_levels_live`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn process_levels_live() {
        let started = std::time::Instant::now();
        let scan = scan();
        println!(
            "{} ms, error {}",
            started.elapsed().as_millis(),
            scan["error"]
        );
        println!("now {} active {}", scan["now"], scan["active"]);
        for e in scan["entries"].as_array().unwrap() {
            println!(
                "{} L{} {} procs={} mem={} reason={} {}",
                e["id"], e["level"], e["state"], e["procs"], e["memMb"], e["reason"], e["error"]
            );
        }
        for s in scan["starters"].as_array().unwrap() {
            println!(
                "{} {} on={} [{}]",
                s["advice"], s["key"], s["enabled"], s["group"]
            );
        }
        let list = crate::procmgr::list();
        let mut groups: BTreeMap<(String, String), usize> = BTreeMap::new();
        for p in list["processes"].as_array().unwrap() {
            let t = |k: &str| p[k].as_str().unwrap().to_string();
            *groups
                .entry((format!("{} {}", t("category"), t("close")), t("group")))
                .or_default() += 1;
        }
        for ((kind, group), n) in groups {
            println!("{n}x {kind} {group}");
        }
    }
}
