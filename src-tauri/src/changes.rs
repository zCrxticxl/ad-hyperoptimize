//! "It worked yesterday": what changed on this PC since a given moment.
//!
//! Windows records its own dates for updates, driver installs and most apps,
//! so those show up without any history. Startup entries, settings and previous
//! versions come from snapshots this module keeps in the user's app data. The
//! snapshots are display data only: every undo goes through the journal or the
//! validated command of the affected tool.

use crate::safety::{self, JournalEntry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

const MAX_SNAPSHOTS: usize = 60;
const AUTO_INTERVAL_MS: i64 = 6 * 60 * 60 * 1000;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Item {
    name: String,
    value: String,
    /// Installation time reported by Windows (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    date: Option<i64>,
}

type Section = BTreeMap<String, Item>;

/// A section that could not be read is absent, never empty: an empty one would
/// look as if everything in it had been removed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Snapshot {
    time: i64,
    #[serde(default)]
    good: bool,
    sections: BTreeMap<String, Section>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Event {
    kind: String,
    key: String,
    name: String,
    before: Option<String>,
    after: Option<String>,
    /// The change happened between these two snapshots.
    from: i64,
    to: i64,
    /// Exact time, when Windows or the journal recorded one.
    date: Option<i64>,
    day_only: bool,
    /// False once a later change, including the app's own, replaced this state.
    current: bool,
    details: Vec<String>,
    /// Tweak ids of `details`, so the page can translate the names.
    detail_ids: Vec<String>,
}

const WINDOWS_PS: &str = r#"
$errors = @()
function Ms($d) { ([DateTimeOffset]$d).ToUnixTimeMilliseconds() }
$drivers = $null
try {
    $drivers = @()
    $dev = @(Get-PnpDevice -PresentOnly -ErrorAction Stop |
        Where-Object { $_.Class -in @('Display','Net','MEDIA','Bluetooth','HDC','SCSIAdapter') })
    if ($dev.Count) {
        $props = @{}
        Get-PnpDeviceProperty -InstanceId $dev.InstanceId -KeyName DEVPKEY_Device_InstallDate,DEVPKEY_Device_DriverVersion,DEVPKEY_Device_DriverInfPath -ErrorAction Stop |
            ForEach-Object { $props["$($_.InstanceId)|$($_.KeyName)"] = $_.Data }
        foreach ($d in $dev) {
            $inf = [string]$props["$($d.InstanceId)|DEVPKEY_Device_DriverInfPath"]
            $ver = [string]$props["$($d.InstanceId)|DEVPKEY_Device_DriverVersion"]
            # Inbox drivers change with Windows itself, which is listed as an update.
            if ($inf -notlike 'oem*' -or -not $ver) { continue }
            $date = $props["$($d.InstanceId)|DEVPKEY_Device_InstallDate"]
            $drivers += @{ id=$d.InstanceId; class=[string]$d.Class; name=[string]$d.FriendlyName; version=$ver
                date = if ($date) { Ms $date } else { $null } }
        }
    }
} catch { $drivers = $null; $errors += "drivers: $($_.Exception.Message)" }
$updates = @()
try {
    $searcher = (New-Object -ComObject Microsoft.Update.Session).CreateUpdateSearcher()
    $n = $searcher.GetTotalHistoryCount()
    if ($n -gt 0) {
        foreach ($u in $searcher.QueryHistory(0, [Math]::Min($n, 500))) {
            if ($u.ResultCode -notin @(2,3)) { continue }
            # The update history is stored in UTC without saying so.
            $updates += @{ title=[string]$u.Title; removed=($u.Operation -eq 2)
                date = Ms ([DateTime]::SpecifyKind($u.Date, 'Utc')) }
        }
    }
} catch { $errors += "updates: $($_.Exception.Message)" }
@{ drivers=$drivers; updates=@($updates); errors=@($errors) } | ConvertTo-Json -Depth 4 -Compress
"#;

struct Live {
    snapshot: Snapshot,
    updates: Vec<Event>,
    errors: Vec<String>,
}

fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn rows(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => Vec::new(),
    }
}

/// Defender definitions arrive several times a day and Store packages carry
/// only an ID; neither helps to find a cause.
fn is_routine_update(title: &str) -> bool {
    let store_id = title.split_once('-').is_some_and(|(id, _)| {
        id.len() == 12
            && id
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    });
    store_id
        || ["KB2267602", "KB4052623", "KB890830"]
            .iter()
            .any(|kb| title.contains(kb))
}

fn update_events(raw: &Value) -> Vec<Event> {
    rows(raw)
        .into_iter()
        .filter_map(|u| {
            let title = text(&u["title"]);
            let date = u["date"].as_i64()?;
            if title.is_empty() || is_routine_update(&title) {
                return None;
            }
            let removed = u["removed"] == true;
            Some(Event {
                kind: "update".into(),
                key: title.clone(),
                name: title,
                before: removed.then(|| "installed".into()),
                after: (!removed).then(|| "installed".into()),
                from: date,
                to: date,
                date: Some(date),
                day_only: false,
                current: true,
                details: vec![],
                detail_ids: vec![],
            })
        })
        .collect()
}

fn is_version(word: &str) -> bool {
    let w = word.trim_start_matches(['v', 'V']);
    w.contains('.') && w.split('.').all(|p| p.parse::<u64>().is_ok())
}

/// Many installers put the version into the name and use a new registry key
/// per release; without it an update would look like a removal plus an install.
fn app_key(hive: &str, name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| !is_version(w)).collect();
    format!("{hive}|{}", words.join(" ").to_lowercase())
}

fn install_day(s: &str) -> Option<i64> {
    let day = chrono::NaiveDate::parse_from_str(s.trim(), "%Y%m%d").ok()?;
    day.and_hms_opt(0, 0, 0)?
        .and_local_timezone(chrono::Local)
        .earliest()
        .map(|d| d.timestamp_millis())
}

fn app_section(apps: &Value) -> Section {
    let mut out = Section::new();
    for a in rows(apps) {
        let name = text(&a["name"]);
        if name.is_empty() {
            continue;
        }
        let version = text(&a["version"]);
        // InstallDate is a string in the registry, but some setups store a number.
        let date = a["installDate"]
            .as_str()
            .map(str::to_string)
            .or_else(|| a["installDate"].as_i64().map(|n| n.to_string()))
            .and_then(|s| install_day(&s));
        out.entry(app_key(&text(&a["hive"]), &name))
            .and_modify(|i| {
                // Same product twice (x86/x64): one entry, order-independent.
                let mut all: Vec<&str> = i.value.split(", ").chain([version.as_str()]).collect();
                all.sort_unstable();
                all.dedup();
                let joined = all.join(", ");
                i.value = joined;
                i.date = i.date.max(date);
            })
            .or_insert(Item {
                name,
                value: version.clone(),
                date,
            });
    }
    out
}

fn startup_section(items: &Value) -> Section {
    rows(items)
        .into_iter()
        .filter(|i| i["unknown"] != true)
        .map(|i| {
            let (scope, name) = (text(&i["scope"]), i["name"].as_str().unwrap_or(""));
            let on = i["enabled"] == true;
            (
                format!("{scope}|{name}"),
                Item {
                    name: i["label"].as_str().unwrap_or(name).to_string(),
                    value: if on { "on" } else { "off" }.into(),
                    date: None,
                },
            )
        })
        .collect()
}

/// Only states read back from Windows. A status taken from the journal would
/// repeat the app's own entries.
fn setting_section(tweaks: &Value) -> Section {
    rows(tweaks)
        .into_iter()
        .filter(|t| t["statusSource"] == "live" && t["retired"] != true)
        .map(|t| {
            (
                text(&t["id"]),
                Item {
                    name: text(&t["name"]),
                    value: text(&t["status"]),
                    date: None,
                },
            )
        })
        .collect()
}

fn driver_sections(raw: &Value) -> (Section, Section) {
    let (mut gpu, mut other) = (Section::new(), Section::new());
    for d in rows(raw) {
        let target = if d["class"] == "Display" {
            &mut gpu
        } else {
            &mut other
        };
        target.insert(
            text(&d["id"]),
            Item {
                name: text(&d["name"]),
                value: text(&d["version"]),
                date: d["date"].as_i64(),
            },
        );
    }
    (gpu, other)
}

fn collect() -> Live {
    let mut sections = BTreeMap::new();
    let mut errors = Vec::new();
    let mut updates = Vec::new();

    match crate::ps::run_json(WINDOWS_PS) {
        Ok(v) => {
            errors.extend(rows(&v["errors"]).into_iter().map(text));
            errors.extend(v["errors"].as_str().map(str::to_string));
            if !v["drivers"].is_null() {
                let (gpu, other) = driver_sections(&v["drivers"]);
                sections.insert("gpuDriver".to_string(), gpu);
                sections.insert("driver".to_string(), other);
            }
            updates = update_events(&v["updates"]);
        }
        Err(e) => errors.push(format!("Windows: {}", e.trim())),
    }

    let apps = crate::uninstaller::list_apps();
    match apps["error"].as_str() {
        Some(e) => errors.push(format!("apps: {}", e.trim())),
        None => {
            sections.insert("app".to_string(), app_section(&apps["apps"]));
        }
    }

    let startup = crate::startup::list();
    let failed: Vec<String> = rows(&startup["errors"]).into_iter().map(text).collect();
    if failed.is_empty() {
        sections.insert("startup".to_string(), startup_section(&startup["items"]));
    } else {
        errors.extend(failed);
    }

    sections.insert(
        "setting".to_string(),
        setting_section(&crate::tweaks::list_with_status()),
    );

    Live {
        snapshot: Snapshot {
            time: now_ms(),
            good: false,
            sections,
        },
        updates,
        errors,
    }
}

/// Whether appearing or disappearing means anything. An unplugged adapter is
/// not a removed driver, and the tweak catalog changes with app versions.
fn tracks_presence(kind: &str) -> bool {
    matches!(kind, "app" | "startup")
}

/// Snapshots of older versions do not contain Store app startup tasks. Their
/// first appearance is not a change on this PC.
fn newly_tracked(kind: &str, key: &str, old: &Section) -> bool {
    let prefix = format!("{}|", crate::startup::STORE_SCOPE);
    kind == "startup" && key.starts_with(&prefix) && !old.keys().any(|k| k.starts_with(&prefix))
}

fn baseline_index(snaps: &[Snapshot], since: i64) -> usize {
    snaps.iter().rposition(|s| s.time <= since).unwrap_or(0)
}

/// Changes between consecutive snapshots, starting with the last one taken at
/// or before `since`. `snaps` is in chronological order.
fn diff(snaps: &[Snapshot], since: i64) -> Vec<Event> {
    let Some(newest) = snaps.last() else {
        return Vec::new();
    };
    let base = baseline_index(snaps, since);
    let mut events = Vec::new();
    for kind in newest.sections.keys() {
        // A snapshot that could not read this section is skipped, not empty.
        let mut previous = snaps[..=base]
            .iter()
            .rev()
            .find_map(|s| s.sections.get(kind).map(|x| (s.time, x)));
        for snap in &snaps[base + 1..] {
            let Some(current) = snap.sections.get(kind) else {
                continue;
            };
            if let Some((from, old)) = previous {
                let event = |key: &String, name: &str, before, after: Option<String>| Event {
                    current: newest.sections[kind].get(key).map(|i| &i.value) == after.as_ref(),
                    kind: kind.clone(),
                    key: key.clone(),
                    name: name.to_string(),
                    before,
                    after,
                    from,
                    to: snap.time,
                    date: None,
                    day_only: false,
                    details: vec![],
                    detail_ids: vec![],
                };
                for (key, item) in current {
                    match old.get(key) {
                        Some(o) if o.value != item.value => events.push(event(
                            key,
                            &item.name,
                            Some(o.value.clone()),
                            Some(item.value.clone()),
                        )),
                        None if tracks_presence(kind) && !newly_tracked(kind, key, old) => {
                            events.push(event(key, &item.name, None, Some(item.value.clone())))
                        }
                        _ => {}
                    }
                }
                if tracks_presence(kind) {
                    for (key, item) in old.iter().filter(|(k, _)| !current.contains_key(*k)) {
                        events.push(event(key, &item.name, Some(item.value.clone()), None));
                    }
                }
            }
            previous = Some((snap.time, current));
        }
    }
    events
}

fn day_of(ms: i64) -> Option<chrono::NaiveDate> {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms)
        .earliest()
        .map(|d| d.date_naive())
}

/// Adds the installation dates Windows knows: to the matching snapshot change
/// if there is one, otherwise as a change of its own.
fn merge_dated(events: &mut Vec<Event>, live: &Snapshot, since: i64) {
    for (kind, day_only) in [("gpuDriver", false), ("driver", false), ("app", true)] {
        for (key, item) in live.sections.get(kind).into_iter().flatten() {
            let Some(date) = item.date else { continue };
            let recent = if day_only {
                day_of(date) >= day_of(since)
            } else {
                date >= since
            };
            if !recent || date > live.time {
                continue;
            }
            let known = events
                .iter_mut()
                .filter(|e| e.kind == kind && e.key == *key && e.after.is_some())
                .max_by_key(|e| e.to);
            match known {
                Some(e) => {
                    // Self-updating apps keep their first install date; it only
                    // counts when it falls into the window of this change.
                    let fits = if day_only {
                        day_of(date) >= day_of(e.from) && day_of(date) <= day_of(e.to)
                    } else {
                        date >= e.from && date <= e.to
                    };
                    if fits {
                        e.date = Some(date);
                        e.day_only = day_only;
                    }
                }
                None => events.push(Event {
                    kind: kind.into(),
                    key: key.clone(),
                    name: item.name.clone(),
                    before: None,
                    after: Some(item.value.clone()),
                    from: date,
                    to: date,
                    date: Some(date),
                    day_only,
                    current: true,
                    details: vec![],
                    detail_ids: vec![],
                }),
            }
        }
    }
}

fn entry_time(e: &JournalEntry) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(&e.time)
        .ok()
        .map(|d| d.timestamp_millis())
}

/// The app's own open changes, one event per undoable session.
fn journal_events(journal: &[JournalEntry], since: i64) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for e in journal.iter().filter(|e| !e.reverted) {
        let Some(time) = entry_time(e).filter(|t| *t >= since) else {
            continue;
        };
        let id = crate::recovery::session_id(e);
        if let Some(known) = out.iter_mut().find(|x| x.key == id) {
            known.details.push(e.tweak_name.clone());
            known.detail_ids.push(e.tweak_id.clone());
            continue;
        }
        let label = e.session.as_ref().map(|s| s.label.as_str());
        out.push(Event {
            kind: "journal".into(),
            key: id.to_string(),
            name: label.unwrap_or(&e.tweak_name).to_string(),
            before: None,
            after: None,
            from: time,
            to: time,
            date: Some(time),
            day_only: false,
            current: true,
            details: vec![e.tweak_name.clone()],
            detail_ids: vec![e.tweak_id.clone()],
        });
    }
    out
}

/// Drops snapshot changes the journal already explains.
fn drop_own_changes(events: &mut Vec<Event>, journal: &[JournalEntry]) {
    events.retain(|e| {
        let tweak_id = match e.kind.as_str() {
            "setting" => e.key.clone(),
            "startup" => match e.key.split_once('|') {
                Some((scope, name)) => format!("startup:{scope}:{name}"),
                None => return true,
            },
            _ => return true,
        };
        !journal.iter().any(|j| {
            !j.reverted
                && j.tweak_id == tweak_id
                && entry_time(j).is_some_and(|t| t >= e.from && t <= e.to)
        })
    });
}

fn push_snapshot(snaps: &mut Vec<Snapshot>, new: Snapshot) {
    // While nothing changes, moving the last snapshot forward keeps the
    // "between A and B" range tight without filling the history.
    let n = snaps.len();
    if n >= 2
        && !snaps[n - 1].good
        && snaps[n - 1].sections == new.sections
        && snaps[n - 2].sections == new.sections
    {
        snaps[n - 1] = new;
    } else {
        snaps.push(new);
    }
    if snaps.len() > MAX_SNAPSHOTS {
        snaps.drain(..snaps.len() - MAX_SNAPSHOTS);
    }
}

fn load(path: &Path) -> Result<Vec<Snapshot>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    match serde_json::from_str::<Vec<Snapshot>>(&raw) {
        Ok(mut snaps) => {
            // A clock that was set back must not reorder or hide changes.
            let now = now_ms();
            snaps.retain(|s| s.time <= now);
            snaps.sort_by_key(|s| s.time);
            Ok(snaps)
        }
        Err(e) => {
            // Keep the damaged file and start again instead of failing forever.
            let aside = path.with_extension("corrupt.json");
            std::fs::rename(path, &aside)
                .map_err(|r| format!("history unreadable ({e}) and not movable ({r})"))?;
            Ok(Vec::new())
        }
    }
}

fn save(path: &Path, snaps: &[Snapshot]) -> Result<(), String> {
    let raw = serde_json::to_vec(snaps).map_err(|e| e.to_string())?;
    safety::write_user_file(path, &raw)
}

fn history_path() -> std::path::PathBuf {
    safety::app_data_dir().join("change_snapshots.json")
}

fn guard() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes a snapshot now and lists everything that changed since `since`.
pub fn report(since: i64) -> Result<Value, String> {
    let _guard = guard();
    if since <= 0 || since > now_ms() {
        return Err("Invalid start time".into());
    }
    let path = history_path();
    let mut snaps = load(&path)?;
    let mut live = collect();
    push_snapshot(&mut snaps, live.snapshot.clone());
    if let Err(e) = save(&path, &snaps) {
        live.errors.push(e);
    }

    let mut events = diff(&snaps, since);
    match safety::load_current_journal() {
        Ok(journal) => {
            drop_own_changes(&mut events, &journal);
            events.extend(journal_events(&journal, since));
        }
        Err(e) => live.errors.push(e),
    }
    merge_dated(&mut events, &live.snapshot, since);
    events.extend(
        live.updates
            .into_iter()
            .filter(|e| e.date.is_some_and(|d| d >= since)),
    );
    events.sort_by_key(|e| std::cmp::Reverse(e.date.unwrap_or(e.to)));

    let good: Vec<i64> = snaps.iter().filter(|s| s.good).map(|s| s.time).collect();
    Ok(json!({
        "events": events, "good": good, "trackedSince": snaps[0].time, "errors": live.errors,
    }))
}

/// Remembers the current state as one that works.
pub fn mark_good() -> Result<i64, String> {
    let _guard = guard();
    let path = history_path();
    let mut snaps = load(&path)?;
    let mut snapshot = collect().snapshot;
    snapshot.good = true;
    let time = snapshot.time;
    push_snapshot(&mut snaps, snapshot);
    save(&path, &snaps)?;
    Ok(time)
}

/// Background snapshot shortly after the app started, at most every six hours.
pub fn auto_snapshot() -> Result<(), String> {
    let _guard = guard();
    let path = history_path();
    let mut snaps = load(&path)?;
    if snaps
        .last()
        .is_some_and(|s| now_ms() - s.time < AUTO_INTERVAL_MS)
    {
        return Ok(());
    }
    push_snapshot(&mut snaps, collect().snapshot);
    save(&path, &snaps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, value: &str, date: Option<i64>) -> Item {
        Item {
            name: name.into(),
            value: value.into(),
            date,
        }
    }

    fn snap(time: i64, sections: &[(&str, &[(&str, &str)])]) -> Snapshot {
        Snapshot {
            time,
            good: false,
            sections: sections
                .iter()
                .map(|(kind, items)| {
                    let items = items
                        .iter()
                        .map(|(k, v)| (k.to_string(), item(k, v, None)))
                        .collect();
                    (kind.to_string(), items)
                })
                .collect(),
        }
    }

    fn brief(events: &[Event]) -> Vec<(&str, &str, Option<&str>, Option<&str>)> {
        events
            .iter()
            .map(|e| {
                (
                    e.kind.as_str(),
                    e.key.as_str(),
                    e.before.as_deref(),
                    e.after.as_deref(),
                )
            })
            .collect()
    }

    fn journal(id: &str, tweak: &str, time: i64, reverted: bool) -> JournalEntry {
        let time = chrono::DateTime::from_timestamp_millis(time)
            .unwrap()
            .to_rfc3339();
        serde_json::from_value(json!({
            "id": id, "tweak_id": tweak, "tweak_name": tweak, "time": time,
            "items": [], "reverted": reverted, "backup_files": [],
        }))
        .unwrap()
    }

    #[test]
    fn diff_starts_at_the_last_snapshot_before_the_chosen_time() {
        let snaps = [
            snap(10, &[("startup", &[("a", "on")])]),
            snap(20, &[("startup", &[("a", "off")])]),
            snap(30, &[("startup", &[("a", "off"), ("b", "on")])]),
            snap(40, &[("startup", &[("b", "on")])]),
        ];
        let events = diff(&snaps, 25);
        assert_eq!(
            brief(&events),
            [
                ("startup", "b", None, Some("on")),
                ("startup", "a", Some("off"), None)
            ]
        );
        assert_eq!((events[0].from, events[0].to), (20, 30));
        // Older than the history: everything recorded is shown.
        assert_eq!(diff(&snaps, 5).len(), 3);
        assert!(diff(&snaps, 40).is_empty());
        assert!(diff(&[], 5).is_empty());
    }

    #[test]
    fn an_unreadable_section_is_not_a_removal() {
        let snaps = [
            snap(10, &[("app", &[("x", "1")])]),
            snap(20, &[]),
            snap(30, &[("app", &[("x", "2")])]),
        ];
        let events = diff(&snaps, 10);
        assert_eq!(brief(&events), [("app", "x", Some("1"), Some("2"))]);
        assert_eq!((events[0].from, events[0].to), (10, 30));
        // The baseline itself may be the unreadable one.
        assert_eq!(diff(&snaps, 20).len(), 1);
    }

    #[test]
    fn unplugged_devices_and_catalog_changes_are_ignored() {
        let snaps = [
            snap(
                10,
                &[
                    ("driver", &[("usb", "1")]),
                    ("setting", &[("old", "applied")]),
                ],
            ),
            snap(
                20,
                &[
                    ("driver", &[("net", "1")]),
                    ("setting", &[("new", "applied")]),
                ],
            ),
        ];
        assert!(diff(&snaps, 10).is_empty());
    }

    #[test]
    fn windows_dates_complete_a_change_or_stand_alone() {
        let mut live = snap(100, &[("gpuDriver", &[]), ("driver", &[])]);
        let gpu = live.sections.get_mut("gpuDriver").unwrap();
        gpu.insert("gpu".into(), item("GPU", "2", Some(60)));
        let other = live.sections.get_mut("driver").unwrap();
        other.insert("net".into(), item("LAN", "5", Some(70)));
        other.insert("old".into(), item("Audio", "1", Some(20)));

        let mut events = diff(
            &[snap(50, &[("gpuDriver", &[("gpu", "1")])]), live.clone()],
            50,
        );
        merge_dated(&mut events, &live, 50);
        assert_eq!(
            brief(&events),
            [
                ("gpuDriver", "gpu", Some("1"), Some("2")),
                ("driver", "net", None, Some("5"))
            ]
        );
        assert_eq!(events[0].date, Some(60));
    }

    #[test]
    fn the_first_install_date_is_not_the_date_of_a_later_self_update() {
        const DAY: i64 = 86_400_000;
        let since = 1_790_000_000_000;
        let mut live = snap(since + 10 * DAY, &[("app", &[])]);
        let apps = live.sections.get_mut("app").unwrap();
        apps.insert("b".into(), item("Browser", "2", Some(since + DAY)));
        let before = snap(since + 8 * DAY, &[("app", &[("b", "1")])]);
        let mut events = diff(&[before, live.clone()], since);
        merge_dated(&mut events, &live, since);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].date, None);
    }

    #[test]
    fn routine_updates_are_hidden_and_uninstalls_kept() {
        let raw = json!([
            {"title":"Security Intelligence-Update – KB2267602 (Version 1.4)","date":1,"removed":false},
            {"title":"9NRZT3Q9R3DL-Microsoft.WindowsAppRuntime.2","date":2,"removed":false},
            {"title":"2026-12 Sicherheitsupdate (KB5143579) (26300.10251)","date":3,"removed":false},
            {"title":"2026-12 Sicherheitsupdate (KB5135566)","date":4,"removed":true},
        ]);
        let events = update_events(&raw);
        assert_eq!(events.len(), 2);
        assert!(events[0].after.is_some() && events[0].before.is_none());
        assert!(events[1].after.is_none() && events[1].before.is_some());
    }

    #[test]
    fn an_app_update_with_a_version_in_its_name_is_one_change() {
        let old = json!([{"name":"7-Zip 24.08 (x64)","version":"24.08","hive":"HKLM","installDate":"20261201"}]);
        let new = json!([{"name":"7-Zip 25.01 (x64)","version":"25.01","hive":"HKLM","installDate":20261220}]);
        let (old, new) = (app_section(&old), app_section(&new));
        assert_eq!(old.keys().next(), new.keys().next());
        assert!(new.values().next().unwrap().date > old.values().next().unwrap().date);

        let twice = |a: &str, b: &str| {
            app_section(&json!([
                {"name":"Runtime","version":a,"hive":"HKLM"}, {"name":"Runtime","version":b,"hive":"HKLM"}
            ]))
        };
        assert_eq!(twice("1", "2"), twice("2", "1"));
    }

    #[test]
    fn own_changes_appear_once_and_undone_ones_not_at_all() {
        let j = [
            journal("e1", "hags_on", 15, false),
            journal("e2", "startup:hkcu_run:Discord", 16, false),
            journal("e3", "game_mode_on", 17, true),
            journal("e4", "early", 5, false),
        ];
        let mut events = diff(
            &[
                snap(
                    10,
                    &[
                        (
                            "setting",
                            &[("hags_on", "x"), ("game_mode_on", "x"), ("other", "x")],
                        ),
                        ("startup", &[("hkcu_run|Discord", "on")]),
                    ],
                ),
                snap(
                    20,
                    &[
                        (
                            "setting",
                            &[("hags_on", "y"), ("game_mode_on", "y"), ("other", "y")],
                        ),
                        ("startup", &[("hkcu_run|Discord", "off")]),
                    ],
                ),
            ],
            10,
        );
        drop_own_changes(&mut events, &j);
        let keys: Vec<_> = events.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["game_mode_on", "other"]);
        let own: Vec<_> = journal_events(&j, 10).into_iter().map(|e| e.key).collect();
        assert_eq!(own, ["e1", "e2"]);
    }

    #[test]
    fn a_change_the_app_reversed_is_no_longer_current() {
        let state = |t, v| snap(t, &[("startup", &[("hkcu_run|Discord", v)])]);
        let mut events = diff(&[state(10, "on"), state(20, "off"), state(30, "on")], 10);
        drop_own_changes(
            &mut events,
            &[journal("e", "startup:hkcu_run:Discord", 25, false)],
        );
        assert_eq!(events.len(), 1);
        assert!(!events[0].current);
        assert!(diff(&[state(10, "on"), state(20, "off")], 10)[0].current);
    }

    #[test]
    fn unchanged_snapshots_do_not_fill_the_history() {
        let mut snaps = Vec::new();
        for t in 1..=5 {
            push_snapshot(&mut snaps, snap(t, &[("app", &[("x", "1")])]));
        }
        assert_eq!(snaps.iter().map(|s| s.time).collect::<Vec<_>>(), [1, 5]);
        snaps[1].good = true;
        push_snapshot(&mut snaps, snap(6, &[("app", &[("x", "1")])]));
        assert!(snaps[1].good && snaps.len() == 3);
        for t in 10..200 {
            push_snapshot(&mut snaps, snap(t, &[("app", &[("x", &t.to_string())])]));
        }
        assert_eq!(snaps.len(), MAX_SNAPSHOTS);
        assert_eq!(snaps.last().unwrap().time, 199);
    }

    #[test]
    fn a_damaged_history_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("adho-changes-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("change_snapshots.json");
        assert!(load(&path).unwrap().is_empty());
        let snaps = vec![snap(1, &[("app", &[("x", "1")])])];
        save(&path, &snaps).unwrap();
        assert_eq!(load(&path).unwrap(), snaps);
        std::fs::write(&path, "{broken").unwrap();
        assert!(load(&path).unwrap().is_empty());
        let aside = std::fs::read_to_string(dir.join("change_snapshots.corrupt.json")).unwrap();
        assert_eq!(aside, "{broken");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Read-only against the real system: `cargo test -- --ignored live_change`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_change_collection_reads_every_section() {
        let started = std::time::Instant::now();
        let live = collect();
        println!("{:?}, errors: {:?}", started.elapsed(), live.errors);
        for (kind, section) in &live.snapshot.sections {
            println!("{kind}: {}", section.len());
        }
        println!("updates: {}", live.updates.len());
        assert!(live.errors.is_empty(), "{:?}", live.errors);
        assert_eq!(live.snapshot.sections.len(), 5);
        let month = live.snapshot.time - 30 * 86_400_000;
        let mut events = Vec::new();
        merge_dated(&mut events, &live.snapshot, month);
        for e in events.iter().filter(|e| e.kind != "app") {
            println!("{} {} {:?} {:?}", e.kind, e.name, e.after, e.date);
        }
    }
}
