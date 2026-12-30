//! Read-only journal drift. Never send a journal command or a registry write to
//! the renderer. Only the dedicated tools can make a new, undoable change.
use crate::recovery::{self, Setting};
use crate::safety::{self, ChangeItem, JournalEntry, RegVal};
use crate::{debloater, proclevels, services, startup};
use serde_json::{json, Value};

fn newest(journal: &[JournalEntry]) -> Vec<(&JournalEntry, &ChangeItem)> {
    let mut selected = Vec::new();
    for entry in journal.iter().rev().filter(|e| e.completed && !e.reverted) {
        for item in entry.items[..recovery::remaining(entry)].iter().rev() {
            if recovery::values(item).is_some()
                && !selected
                    .iter()
                    .any(|&(_, other)| recovery::overlaps(item, other))
            {
                selected.push((entry, item));
            }
        }
    }
    selected
}

fn startup_id(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("startup:")?.split_once(':')
}

// Ignore the FILETIME in StartupApproved and compare effective enabled states.
fn normalize(id: &str, value: Setting) -> Result<Setting, String> {
    let Some((scope, _)) = startup_id(id) else {
        return Ok(value);
    };
    let enabled = if startup::approved_location(scope).is_some() {
        match value {
            Setting::Registry(None) => true,
            Setting::Registry(Some(RegVal::Raw { ty, hex })) if ty == "REG_BINARY" => {
                let byte = hex
                    .get(..2)
                    .and_then(|b| u8::from_str_radix(b, 16).ok())
                    .ok_or("Malformed startup state")?;
                byte & 1 == 0
            }
            _ => return Err("Unknown startup state".into()),
        }
    } else {
        match value {
            Setting::Registry(Some(RegVal::Dword(state @ 0..=4))) => matches!(state, 2 | 4),
            Setting::Registry(None) => return Ok(value),
            _ => return Err("Unknown startup task state".into()),
        }
    };
    Ok(Setting::Task(enabled))
}

fn live(
    id: &str,
    item: &ChangeItem,
    tasks: &recovery::TaskStates,
) -> Result<Option<Setting>, String> {
    if matches!(recovery::values(item), Some((_, Setting::Task(_)))) {
        let key = recovery::resource(item).ok_or("Unknown task")?;
        return tasks
            .get(&key)
            .ok_or("Missing task query")?
            .clone()
            .map(|state| state.map(Setting::Task));
    }
    #[cfg(windows)]
    if let Some((scope, name)) = startup_id(id) {
        if startup::approved_location(scope).is_some() && !startup::source_exists(scope, name)? {
            return Ok(None);
        }
    }
    recovery::read(item).map(Some)
}

// Only offer a single-target action if both the tool id and the typed journal
// target agree. The normal tool commands repeat their checks at apply time.
fn action(id: &str, item: &ChangeItem, target: &Setting, current: &Setting) -> Option<Value> {
    let allowed = |key: String| proclevels::check_key(2, &key).is_ok();
    match (item, target) {
        (ChangeItem::ServiceStartup { service, new, .. }, Setting::Service(_))
            if id == format!("service:{service}")
                && allowed(format!("service|{service}"))
                && services::check_startup_request(service, new).is_ok() =>
        {
            Some(json!({"kind":"service","name":service,"mode":new}))
        }
        (ChangeItem::Command { applied, .. }, Setting::Task(enable)) => {
            let t = recovery::task_command(applied)?;
            (id == format!("task:{}{}", t.path, t.name)
                && allowed(format!("task|{}|{}", t.path, t.name)))
            .then(|| json!({"kind":"task","path":t.path,"name":t.name,"enable":enable}))
        }
        (
            ChangeItem::Registry {
                root, path, name, ..
            },
            Setting::Task(enable),
        ) => {
            let (scope, entry) = startup_id(id)?;
            (crate::statestore::registry_declared(id, root, path, name)
                && allowed(format!("startup|{scope}|{entry}"))
                && !matches!(current, Setting::Registry(Some(RegVal::Dword(3..)))))
            .then(|| json!({"kind":"startup","scope":scope,"name":entry,"enable":enable}))
        }
        _ => None,
    }
}

/// Versions before v1.8.0 did not record the Windows account. Comparing such an
/// entry is read-only and safe; setting it again still needs a known account.
fn comparable(entry: &JournalEntry, authorized: bool) -> bool {
    !entry.untrusted && (authorized || entry.owner_sid().is_none())
}

fn tool(id: &str, item: &ChangeItem) -> &'static str {
    match item {
        ChangeItem::ServiceStartup { .. } => "services",
        ChangeItem::Command { applied, .. } if recovery::task_command(applied).is_some() => {
            "schedtasks"
        }
        _ => match id.split(':').next() {
            Some("startup") => "startup",
            Some("privacy") => "privacy",
            Some("gpu") => "gputweaks",
            Some("nvCtrlPanel") => "nvcontrol",
            Some("processLevel" | "permPriority") => "processes",
            Some("perftweaks") => "perftweaks",
            _ => "optimize",
        },
    }
}

fn finding(
    entry: &JournalEntry,
    item: &ChangeItem,
    read: Result<Option<Setting>, String>,
) -> Result<Option<Value>, String> {
    let id = &entry.tweak_id;
    let (before, target) = recovery::values(item).ok_or("Unsupported item")?;
    let target = normalize(id, target)?;
    let raw = read?;
    let current = raw.clone().map(|v| normalize(id, v)).transpose()?;
    // Off means absent here: restart apps by default, and the feedback period
    // because turning feedback off deletes it (the journal holds a placeholder).
    let absent_is_off = id == "restart_apps_off"
        || (id == "privacy:prv_feedback_never"
            && matches!(item, ChangeItem::Registry { name, .. } if name == "PeriodInNanoSeconds"));
    if absent_is_off
        && target == Setting::Registry(Some(RegVal::Dword(0)))
        && current == Some(Setting::Registry(None))
    {
        return Ok(None);
    }
    let (status, retry) = match current.as_ref() {
        Some(now) if now == &target => return Ok(None),
        // Turned off and gone since then: nothing can start any more.
        None | Some(Setting::Registry(None)) if target == Setting::Task(false) => return Ok(None),
        None | Some(Setting::Registry(None)) => ("missing", None),
        Some(Setting::Service(s)) if s == "__ABSENT__" => ("missing", None),
        Some(now) => {
            let decision = recovery::decision(&normalize(id, before)?, &target, now, false);
            (
                decision,
                raw.as_ref().and_then(|v| action(id, item, &target, v)),
            )
        }
    };
    let key = recovery::resource(item).ok_or("Unknown resource")?;
    let detail = match item {
        ChangeItem::Registry { name, .. } if startup_id(id).is_none() => name.as_str(),
        ChangeItem::ServiceStartup { service, .. } => service,
        _ => "",
    };
    Ok(Some(
        json!({"id":format!("{}:{key}",entry.id),"name":entry.tweak_name,"tweak":id,
        "detail":detail,"tool":tool(id,item),"status":status,"target":target,
        "current":current,"action":retry}),
    ))
}

fn returned(name: &str, stamps: &[Option<String>; 2], app: &Value) -> Option<Value> {
    let installed = app["PackageFullName"].is_string() && stamps[0].is_some();
    let provisioned = app["provisioned"] == true && stamps[1].is_some();
    (installed || provisioned).then(|| json!({
        "id":format!("app:{name}:{stamps:?}"),"name":name,"tool":"debloater","status":"returned",
        "current":[installed.then_some(&app["PackageFullName"]),provisioned]
    }))
}

// Process Levels also protects entries by executable, not just by name.
// Consult that inventory only if a finding actually has an action.
fn check_starters(findings: &mut [Value], starters: &[Value]) {
    for row in findings {
        let a = &row["action"];
        let Some(name) = a["name"].as_str() else {
            continue;
        };
        let key = match a["kind"].as_str() {
            Some("startup") => {
                format!("startup|{}|{name}", a["scope"].as_str().unwrap_or_default())
            }
            Some("task") => format!("task|{}|{name}", a["path"].as_str().unwrap_or_default()),
            Some("service") => format!("service|{name}"),
            _ => continue,
        };
        let found = starters.iter().find(|s| s["key"] == key);
        if !found.is_some_and(|s| matches!(s["advice"].as_str(), Some("choice" | "suggest"))) {
            row["action"] = Value::Null;
        }
    }
}

pub(crate) const STALE: &str = "This setting changed again. Review the latest result.";

fn verify(row: &Value, expected: &Value) -> Result<(), String> {
    if row["action"].is_null() || row["current"] != *expected {
        return Err(STALE.into());
    }
    Ok(())
}

pub fn again(id: &str, expected: &Value) -> Result<Value, String> {
    let engine = crate::tweaks::engine_guard()?;
    let journal = safety::load_current_journal()?;
    let (entry, item) = newest(&journal)
        .into_iter()
        .find(|(e, i)| recovery::resource(i).is_some_and(|key| format!("{}:{key}", e.id) == id))
        .ok_or(STALE)?;
    if entry.untrusted {
        return Err(STALE.into());
    }
    entry.authorize()?;
    let starters = proclevels::collect_starters(true, None)?;
    if let ChangeItem::ServiceStartup { service, new, .. } = item {
        services::check_startup_request(service, new)?;
        if new == "Disabled" {
            let map = proclevels::configured_dependents(&[service.to_lowercase()].into())?;
            proclevels::guard_disable(service, &map)?;
        }
    }
    let mut row = finding(
        entry,
        item,
        live(&entry.tweak_id, item, &recovery::task_states([item])),
    )?
    .ok_or(STALE)?;
    check_starters(std::slice::from_mut(&mut row), &starters);
    verify(&row, expected)?;
    let a = &row["action"];
    let name = a["name"].as_str().ok_or(STALE)?.to_owned();
    match a["kind"].as_str() {
        Some("service") => services::set_startup_locked(
            name,
            a["mode"].as_str().ok_or(STALE)?.into(),
            Some(expected["value"].as_str().ok_or(STALE)?),
            &engine,
        ),
        Some("task") => crate::schedtasks::toggle_locked(
            a["path"].as_str().ok_or(STALE)?.into(),
            name,
            a["enable"].as_bool().ok_or(STALE)?,
            &engine,
        ),
        Some("startup") => startup::toggle_locked(
            a["scope"].as_str().ok_or(STALE)?.into(),
            name,
            a["enable"].as_bool().ok_or(STALE)?,
            &engine,
        ),
        _ => Err(STALE.into()),
    }
}

pub fn scan() -> Result<Value, String> {
    let journal = safety::load_current_journal()?;
    let items = newest(&journal);
    let tasks = recovery::task_states(
        items
            .iter()
            .filter(|(e, _)| comparable(e, e.authorize().is_ok()))
            .map(|(_, i)| *i),
    );
    let mut findings = Vec::new();
    let mut unreadable: Vec<Value> = Vec::new();
    for (entry, item) in items {
        let authorized = entry.authorize().is_ok();
        let row = if comparable(entry, authorized) {
            finding(entry, item, live(&entry.tweak_id, item, &tasks))
        } else {
            Err("Not comparable".into())
        };
        match row {
            Ok(Some(mut row)) => {
                if !authorized {
                    row["action"] = Value::Null;
                }
                findings.push(row);
            }
            Ok(None) => (),
            Err(_) => {
                // One change can hold several values; name it once.
                let failed = json!({"name":entry.tweak_name,"tweak":entry.tweak_id});
                if !unreadable.contains(&failed) {
                    unreadable.push(failed);
                }
            }
        }
    }
    if findings.iter().any(|row| !row["action"].is_null()) {
        check_starters(&mut findings, &proclevels::collect_starters(true, None)?);
        let disables = findings
            .iter()
            .filter(|r| r["action"]["mode"] == "Disabled")
            .filter_map(|r| r["action"]["name"].as_str().map(str::to_lowercase))
            .collect();
        let deps = proclevels::configured_dependents(&disables);
        for row in &mut findings {
            let action = &row["action"];
            if action["mode"] == "Disabled"
                && !deps.as_ref().is_ok_and(|map| {
                    action["name"]
                        .as_str()
                        .is_some_and(|name| proclevels::guard_disable(name, map).is_ok())
                })
            {
                row["action"] = Value::Null;
            }
        }
    }
    let apps = || -> Result<Vec<Value>, String> {
        let records = debloater::removals()?;
        if records.is_empty() {
            return Ok(Vec::new());
        }
        let inventory = debloater::list_uwp();
        if let Some(error) = inventory["error"].as_str() {
            return Err(error.into());
        }
        let rows = inventory["apps"]
            .as_array()
            .ok_or("Missing app inventory")?;
        Ok(rows
            .iter()
            .filter_map(|app| {
                let name = app["Name"].as_str()?;
                returned(name, records.get(name)?, app)
            })
            .collect())
    };
    let app_error = match apps() {
        Ok(rows) => {
            findings.extend(rows);
            false
        }
        Err(_) => true,
    };
    Ok(json!({"findings":findings,"unreadable":unreadable,"appError":app_error}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: &str, name: &str) -> JournalEntry {
        serde_json::from_value(json!({
            "id":id,"tweak_id":format!("service:{name}"),"tweak_name":name,"time":"",
            "items":[{"kind":"ServiceStartup","service":name,"prev":"Manual","new":"Disabled"}],
            "reverted":false,"backup_files":[]
        }))
        .unwrap()
    }

    #[test]
    fn newest_successful_open_target_wins() {
        let mut entries = vec![
            service("old", "Example"),
            service("new", "EXAMPLE"),
            service("closed", "Example"),
            service("failed", "Example"),
            service("partial", "Example"),
        ];
        entries[2].reverted = true;
        entries[3].completed = false;
        entries[4].reverted_items = 1;
        let rows = newest(&entries);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0.id, "new");
    }

    #[test]
    fn drift_missing_and_unreadable_are_distinct() {
        let e = service("one", "Example");
        let check =
            |v: &str| finding(&e, &e.items[0], Ok(Some(Setting::Service(v.into())))).unwrap();
        assert!(check("Disabled").is_none());
        assert_eq!(check("Manual").unwrap()["status"], "alreadyOriginal");
        assert_eq!(check("Automatic").unwrap()["status"], "conflict");
        assert_eq!(check("__ABSENT__").unwrap()["status"], "missing");
        assert!(check("__ABSENT__").unwrap()["action"].is_null());
        assert!(finding(&e, &e.items[0], Err("denied".into())).is_err());
    }

    #[test]
    fn actions_require_known_matching_ids_and_unprotected_targets() {
        let retry = |e: &JournalEntry| {
            finding(e, &e.items[0], Ok(Some(Setting::Service("Manual".into()))))
                .unwrap()
                .unwrap()["action"]
                .clone()
        };
        let mut e = service("one", "Example");
        assert_eq!(retry(&e)["kind"], "service");
        e.tweak_id = "unknown".into();
        assert!(retry(&e).is_null());
        assert!(retry(&service("two", "vgc")).is_null());
    }

    #[test]
    fn executable_protection_and_unknown_starters_remove_the_action() {
        let mut findings = [
            json!({"action":{"kind":"startup","scope":"hkcu_run","name":"Example"}}),
            json!({"action":{"kind":"task","path":"folder","name":"Missing"}}),
        ];
        check_starters(
            &mut findings,
            &[json!({"key":"startup|hkcu_run|Example","advice":"never"})],
        );
        assert!(findings.iter().all(|row| row["action"].is_null()));
    }

    #[test]
    fn guard_requires_current_value_and_known_service_protection() {
        let e = service("one", "Example");
        let row = finding(&e, &e.items[0], Ok(Some(Setting::Service("Manual".into()))))
            .unwrap()
            .unwrap();
        assert!(verify(&row, &json!(Setting::Service("Automatic".into()))).is_err());
        for inventory in [
            vec![],
            vec![json!({"key":"service|Example"})],
            vec![json!({"key":"service|Example","advice":"never"})],
        ] {
            let mut r = row.clone();
            check_starters(std::slice::from_mut(&mut r), &inventory);
            assert!(verify(&r, &row["current"]).is_err());
        }
    }

    #[test]
    fn only_known_values_are_off_when_absent() {
        let mut e = service("one", "Example");
        for (id, name, d) in [
            ("restart_apps_off", "RestartApps", 0),
            ("edge_background_off", "BackgroundModeEnabled", 0),
            ("start_sites_off", "HideRecommendedPersonalizedSites", 1),
            ("privacy:prv_feedback_never", "PeriodInNanoSeconds", 0),
            ("privacy:prv_feedback_never", "NumberOfSIUFInPeriod", 0),
        ] {
            e.tweak_id = id.into();
            let item = ChangeItem::Registry {
                root: "HKCU".into(),
                path: "test".into(),
                name: name.into(),
                prev: None,
                new: RegVal::Dword(d),
            };
            assert_eq!(
                finding(&e, &item, Ok(Some(Setting::Registry(None))))
                    .unwrap()
                    .is_none(),
                matches!(name, "RestartApps" | "PeriodInNanoSeconds")
            );
        }
    }

    #[test]
    fn missing_task_is_distinct_from_a_failed_query() {
        let mut entry = service("one", "Example");
        entry.tweak_id = r"task:\Vendor\Example".into();
        let cmd = |verb: &str| {
            format!(
                r"powershell -Command {verb}-ScheduledTask -TaskPath '\Vendor\' -TaskName 'Example' -ErrorAction Stop | Out-Null"
            )
        };
        let item = ChangeItem::Command {
            applied: cmd("Disable"),
            revert: cmd("Enable"),
        };
        let check = |state| {
            let tasks = recovery::TaskStates::from([(recovery::resource(&item).unwrap(), state)]);
            finding(&entry, &item, live(&entry.tweak_id, &item, &tasks))
        };
        assert!(check(Ok(None)).unwrap().is_none());
        assert_eq!(
            check(Ok(Some(true))).unwrap().unwrap()["action"]["kind"],
            "task"
        );
        assert!(check(Err("access denied".into())).is_err());
    }

    #[test]
    fn a_missing_task_that_was_turned_on_is_reported() {
        let mut entry = service("one", "Example");
        entry.tweak_id = r"task:\Vendor\Example".into();
        let cmd = |verb: &str| {
            format!(
                r"powershell -Command {verb}-ScheduledTask -TaskPath '\Vendor\' -TaskName 'Example' -ErrorAction Stop | Out-Null"
            )
        };
        let item = ChangeItem::Command {
            applied: cmd("Enable"),
            revert: cmd("Disable"),
        };
        let row = finding(&entry, &item, Ok(None)).unwrap().unwrap();
        assert_eq!(row["status"], "missing");
    }

    #[test]
    fn changes_without_a_recorded_account_are_compared_but_foreign_ones_are_not() {
        let mut entry = service("one", "Example");
        assert!(comparable(&entry, false));
        entry.session =
            serde_json::from_value(json!({"id":"s","label":"","user_sid":"S-1-5-21-1"})).unwrap();
        assert!(comparable(&entry, true));
        assert!(!comparable(&entry, false));
        entry.session = None;
        entry.untrusted = true;
        assert!(!comparable(&entry, true));
    }

    /// Read-only, on the real history: `-- --ignored --nocapture guard_live`.
    #[test]
    #[ignore]
    fn guard_live() {
        let report = scan().unwrap();
        for row in report["findings"].as_array().unwrap() {
            println!(
                "{} | {} | {} | {} -> {} | {}",
                row["status"],
                row["name"],
                row["detail"],
                row["target"],
                row["current"],
                row["action"]
            );
        }
        println!("unreadable {}", report["unreadable"]);
    }

    #[test]
    fn a_disabled_startup_entry_that_is_gone_needs_no_attention() {
        let mut entry = service("one", "Example");
        entry.tweak_id = "startup:uwp:Example".into();
        let item = ChangeItem::Registry {
            root: "HKCU".into(),
            path: "test".into(),
            name: "State".into(),
            prev: Some(RegVal::Dword(2)),
            new: RegVal::Dword(1),
        };
        let check = |state| finding(&entry, &item, Ok(Some(Setting::Registry(state)))).unwrap();
        assert!(check(None).is_none());
        assert_eq!(
            check(Some(RegVal::Dword(2))).unwrap()["status"],
            "alreadyOriginal"
        );
    }

    #[test]
    fn startup_timestamps_do_not_change_enabled_state() {
        let state = |hex: &str| {
            normalize(
                "startup:hkcu_run:Example",
                Setting::Registry(Some(RegVal::Raw {
                    ty: "REG_BINARY".into(),
                    hex: hex.into(),
                })),
            )
            .unwrap()
        };
        assert_eq!(state("03000000aa"), state("03000000bb"));
        assert_ne!(state("02000000aa"), state("03000000aa"));
    }

    #[test]
    fn only_a_removed_scope_can_return() {
        let stamps = [Some("time".into()), None];
        assert!(returned("App", &stamps, &json!({"provisioned":true})).is_none());
        assert!(returned("App", &stamps, &json!({"PackageFullName":"App_2"})).is_some());
    }
}
