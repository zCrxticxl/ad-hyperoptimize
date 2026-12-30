//! Per-game profile auto-switcher.
//! Polls running processes every 3 s; on game detect → applies power plan.
//! On game exit → reverts to the plan that was active before.

use crate::gamedb::{self, Game};
use crate::ps;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use tauri::Emitter;

/// Guards against `start()` spawning more than one polling thread
/// (e.g. if app setup ever runs twice, or a future reload path calls it again).
static STARTED: AtomicBool = AtomicBool::new(false);
static AUTO_LEASE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn profile_lease() -> Result<Option<std::fs::File>, String> {
    if AUTO_LEASE.lock().map_err(|e| e.to_string())?.is_some() {
        return Ok(None);
    }
    let path = crate::safety::state_dir()?.join("game-switcher.lock");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|e| format!("Game profiles are controlled by another app instance, or the ownership lock is unavailable: {e}"))?;
    Ok(Some(file))
}

/// Lock helper that recovers from a poisoned mutex instead of panicking.
/// A panic while some other holder was mutating state must not permanently
/// brick every other command that touches `SwitcherState`.
fn lock(state: &SharedState) -> MutexGuard<'_, SwitcherState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

// ── Power-plan GUIDs ─────────────────────────────────────────────────────────
pub(crate) const PLAN_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub(crate) const PLAN_HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

// ── Shared state ─────────────────────────────────────────────────────────────
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct SwitcherState {
    pub enabled: bool,
    pub default_preset: String, // "performance" | "balanced" | "quality"
    pub active_game: Option<String>, // game id
    pub prev_plan_guid: Option<String>, // power plan before game launched
    #[serde(default)]
    pub suppressed_games: Vec<String>,
}

pub type SharedState = Arc<Mutex<SwitcherState>>;

pub fn new_state() -> SharedState {
    Arc::new(Mutex::new(SwitcherState {
        enabled: false,
        default_preset: "performance".into(),
        active_game: None,
        prev_plan_guid: None,
        suppressed_games: Vec::new(),
    }))
}

// ── Background polling thread ────────────────────────────────────────────────
pub fn start(state: SharedState, app: tauri::AppHandle) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return; // already running, never spawn a second poll loop
    }
    restore_settings(&state);
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(3));

            if !lock(&state).enabled {
                continue;
            }
            let Ok(_guard) = crate::tweaks::power_guard() else {
                continue;
            };
            let (enabled, current_game, preset) = {
                let s = lock(&state);
                (s.enabled, s.active_game.clone(), s.default_preset.clone())
            };
            if !enabled {
                continue;
            }

            let Ok(running) = get_process_names() else {
                continue;
            };
            let suppressed = {
                let mut s = lock(&state);
                s.suppressed_games.retain(|id| {
                    gamedb::get_all().iter().any(|g| {
                        g.id == id.as_str()
                            && g.processes.iter().any(|p| running.contains(&p.to_string()))
                    })
                });
                s.suppressed_games.clone()
            };

            // Detect a known game in the running process list
            let detected = gamedb::get_all().iter().find(|g| {
                !suppressed.iter().any(|id| id == g.id)
                    && g.processes.iter().any(|p| running.contains(&p.to_string()))
            });

            match (detected, current_game) {
                // New game launched
                (Some(game), None) => {
                    let result = apply_power_plan_for_preset(game, &preset, Some(&state));
                    if result.is_ok() {
                        lock(&state).active_game = Some(game.id.to_string());
                    }
                    emit_detected(&app, game, &preset, result);
                }

                // Active game no longer running, revert
                (None, Some(id)) => {
                    let r = revert_power_plan(&state);
                    if r.is_ok() {
                        lock(&state).active_game = None;
                    }
                    let _ = app.emit("game-exited", json!({ "id": id, "error": r.err() }));
                }

                // Different game detected (switched without closing first)
                (Some(game), Some(ref cid)) if game.id != cid.as_str() => {
                    let result = apply_power_plan_for_preset(game, &preset, Some(&state));
                    if result.is_ok() {
                        lock(&state).active_game = Some(game.id.to_string());
                    }
                    emit_detected(&app, game, &preset, result);
                }

                _ => {}
            }
        }
    });
}

fn emit_detected(
    app: &tauri::AppHandle,
    game: &Game,
    preset: &str,
    result: Result<String, String>,
) {
    let (plan, error) = match result {
        Ok(label) => (label, None),
        Err(e) => (plan_label_for_preset(game, preset).to_string(), Some(e)),
    };
    let _ = app.emit(
        "game-detected",
        json!({
            "id": game.id, "name": game.name,
            "preset": preset,
            "powerPlan": plan,
            "error": error,
        }),
    );
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// Return all games in the database.
pub fn cmd_game_list() -> Value {
    json!(gamedb::get_all())
}

/// Return current switcher status.
pub fn cmd_game_switcher_status(state: &SharedState) -> Value {
    let s = lock(state);
    json!({
        "enabled":       s.enabled,
        "defaultPreset": s.default_preset,
        "activeGame":    s.active_game,
        "canRevert": has_recovery(),
    })
}

/// Enable/disable auto-switcher and optionally change default preset.
pub fn cmd_game_switcher_configure(
    state: &SharedState,
    enabled: bool,
    default_preset: String,
) -> Value {
    let _guard = match crate::tweaks::power_guard() {
        Ok(g) => g,
        Err(e) => return json!({ "error": e }),
    };
    let lease = match profile_lease() {
        Ok(lease) => lease,
        Err(e) => return json!({ "error": e }),
    };
    if enabled {
        if let Some(lease) = lease {
            *AUTO_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(lease);
        }
    }
    let saved = settings_path().and_then(|p| save_settings(&p, enabled, &default_preset));
    if let Err(e) = configure_state(state, enabled, default_preset, || revert_power_plan(state)) {
        return json!({ "error": e });
    }
    if !enabled {
        *AUTO_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if let Err(e) = saved {
        return json!({ "error": format!("Active now, but the setting could not be saved: {e}") });
    }
    json!({ "ok": true })
}

// ── Saved settings ───────────────────────────────────────────────────────────

fn settings_path() -> Result<std::path::PathBuf, String> {
    crate::safety::state_dir().map(|d| d.join("gameprofile").join("settings.json"))
}

fn save_settings(path: &std::path::Path, enabled: bool, preset: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = json!({ "enabled": enabled, "defaultPreset": preset }).to_string();
    crate::safety::write_user_file(path, body.as_bytes())
}

/// None when nothing usable was saved; the defaults apply then.
fn load_settings(path: &std::path::Path) -> Option<(bool, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let preset = v["defaultPreset"].as_str()?;
    matches!(preset, "performance" | "balanced" | "quality")
        .then(|| (v["enabled"] == true, preset.to_string()))
}

fn restore_settings(state: &SharedState) {
    let Some((enabled, preset)) = settings_path().ok().and_then(|p| load_settings(&p)) else {
        return;
    };
    lock(state).default_preset = preset;
    if !enabled {
        return;
    }
    // Another running instance may already control the switcher.
    match profile_lease() {
        Ok(lease) => {
            if let Some(lease) = lease {
                *AUTO_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(lease);
            }
            lock(state).enabled = true;
        }
        Err(e) => eprintln!("game profile switcher stays off: {e}"),
    }
}

fn configure_state(
    state: &SharedState,
    enabled: bool,
    default_preset: String,
    restore: impl FnOnce() -> Result<Option<String>, String>,
) -> Result<(), String> {
    let auto_owned = {
        let mut s = lock(state);
        s.enabled = enabled;
        s.default_preset = default_preset;
        s.active_game.is_some()
    };
    if !enabled && auto_owned {
        restore()?;
        lock(state).active_game = None;
    }
    Ok(())
}

/// Manually apply a preset for a specific game. The plan active before the
/// first manual/automatic apply is recorded (and persisted) so revert restores
/// the user's real plan rather than a guessed Balanced.
pub fn cmd_game_apply_preset(game_id: String, preset: String) -> Value {
    let _guard = match crate::tweaks::power_guard() {
        Ok(g) => g,
        Err(e) => return json!({ "error": e }),
    };
    let _lease = match profile_lease() {
        Ok(lease) => lease,
        Err(e) => return json!({ "error": e }),
    };
    match gamedb::get_all().iter().find(|g| g.id == game_id.as_str()) {
        None => json!({ "error": format!("Unknown game: {game_id}") }),
        Some(game) => match apply_power_plan_for_preset(game, &preset, None) {
            Ok(label) => json!({ "ok": true, "powerPlan": label, "game": game.name }),
            Err(e) => json!({ "ok": false, "error": e, "game": game.name }),
        },
    }
}

/// Manually revert to the power plan that was active before the preset was
/// applied. With nothing recorded this is an honest no-op.
pub fn cmd_game_revert(state: &SharedState) -> Value {
    let _guard = match crate::tweaks::power_guard() {
        Ok(g) => g,
        Err(e) => return json!({ "error": e }),
    };
    let _lease = match profile_lease() {
        Ok(lease) => lease,
        Err(e) => return json!({ "error": e }),
    };
    let running = match get_process_names() {
        Ok(r) => r,
        Err(_) => {
            // Recovery must remain possible even if tasklist is unavailable.
            // Disable automatic reapply when suppression cannot be established.
            lock(state).enabled = false;
            Vec::new()
        }
    };
    lock(state).suppressed_games = gamedb::get_all()
        .iter()
        .filter(|g| g.processes.iter().any(|p| running.contains(&p.to_string())))
        .map(|g| g.id.to_string())
        .collect();
    let r = revert_power_plan(state);
    let mut s = lock(state);
    if r.is_ok() {
        s.active_game = None;
        if !s.enabled {
            *AUTO_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
    match r {
        Ok(Some(guid)) => json!({ "ok": true, "restoredPlan": guid }),
        Ok(None) => {
            json!({ "ok": true, "note": "no previous power plan recorded; nothing to revert" })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

// ── Internal helpers ─────────────────────────────────────────────────────────

fn get_process_names() -> Result<Vec<String>, String> {
    let out = ps::exec("tasklist.exe", &["/fo", "csv", "/nh"])?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let first = if let Some(stripped) = line.strip_prefix('"') {
                // tasklist /fo csv quotes fields containing commas
                stripped.split('"').next()
            } else {
                line.split(',').next()
            };
            first.map(|s| s.trim_matches('"').to_lowercase())
        })
        .collect())
}

pub(crate) fn get_active_plan_guid() -> Option<String> {
    let out = ps::run("powercfg /getactivescheme").ok()?;
    // Output: "Power Scheme GUID: xxxxxxxx-xxxx-... (Name)", the header is
    // localized; the GUID itself is not.
    out.split_whitespace()
        .find(|s| ps::is_guid(s))
        .map(|s| s.to_string())
}

/// All scheme GUIDs listed by `powercfg /list` (header/names are localized,
/// GUIDs are not).
fn parse_listed_guids(out: &str) -> Vec<String> {
    out.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '*')
        .filter(|t| ps::is_guid(t))
        .map(|t| t.to_ascii_lowercase())
        .collect()
}

/// Pick an installed Ultimate Performance scheme. `registry` holds
/// `guid|FriendlyName` lines from HKLM\...\Power\User\PowerSchemes. The
/// FriendlyName of every Ultimate scheme (the hidden template e9a42b02… and
/// each `-duplicatescheme` copy, which gets its own GUID) is the
/// locale-independent resource reference `@…\powrprof.dll,-19,…`. Only a
/// scheme that `powercfg /list` actually lists is installed/activatable.
fn pick_ultimate(listed: &[String], registry: &str) -> Option<String> {
    registry.lines().find_map(|line| {
        let (guid, friendly) = line.trim().split_once('|')?;
        let guid = guid.trim().to_ascii_lowercase();
        let is_ultimate = friendly.to_ascii_lowercase().contains("powrprof.dll,-19,");
        (ps::is_guid(&guid) && is_ultimate && listed.contains(&guid)).then_some(guid)
    })
}

/// GUID of an installed Ultimate Performance scheme, or None when the user
/// has never provisioned one (the template GUID itself is not activatable).
pub(crate) fn resolve_ultimate_plan() -> Option<String> {
    let listed = parse_listed_guids(&ps::exec("powercfg.exe", &["/list"]).ok()?);
    let registry = ps::run(
        "Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Power\\User\\PowerSchemes' -ErrorAction SilentlyContinue | ForEach-Object { $_.PSChildName + '|' + (Get-ItemProperty -LiteralPath $_.PSPath -ErrorAction SilentlyContinue).FriendlyName }",
    )
    .ok()?;
    pick_ultimate(&listed, &registry)
}

fn set_power_plan(guid: &str) -> Result<(), String> {
    ps::exec("powercfg.exe", &["/setactive", guid])
        .map(|_| ())
        .map_err(|e| format!("powercfg /setactive {guid} failed: {}", e.trim()))
}

fn battery_status(count: &str) -> Result<bool, String> {
    count
        .trim()
        .parse::<u32>()
        .map(|n| n > 0)
        .map_err(|_| "Cannot determine battery status".into())
}

fn has_battery() -> Result<bool, String> {
    static BATTERY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if let Some(b) = BATTERY.get() {
        return Ok(*b);
    }
    let b = battery_status(&ps::run(
        "@(Get-CimInstance Win32_Battery -ErrorAction Stop).Count",
    )?)?;
    Ok(*BATTERY.get_or_init(|| b))
}

const BATTERY_NOTE: &str = "unchanged (battery device: game profiles do not switch the power plan)";

fn apply_power_plan_for_preset(
    game: &Game,
    preset: &str,
    state: Option<&SharedState>,
) -> Result<String, String> {
    ensure_no_boost()?;
    if has_battery()? {
        return Ok(BATTERY_NOTE.into());
    }
    let (guid, label) = match plan_label_for_preset(game, preset) {
        "ultimate" => match resolve_ultimate_plan() {
            Some(g) => (g, "ultimate".to_string()),
            None => (
                PLAN_HIGH_PERFORMANCE.to_string(),
                "high_performance (Ultimate Performance is not installed)".to_string(),
            ),
        },
        "high_performance" => (PLAN_HIGH_PERFORMANCE.to_string(), "high_performance".into()),
        _ => (PLAN_BALANCED.to_string(), "balanced".into()),
    };
    let active = get_active_plan_guid().ok_or("Could not read the active power plan")?;
    let prev = match load_prev_record()? {
        Some((g, applied)) if !record_is_stale(applied.as_deref(), Some(&active)) => g,
        _ => active.clone(),
    };
    write_prev_record(&prev, Some(&guid))?;
    if let Err(e) = set_power_plan(&guid) {
        let now = get_active_plan_guid()
            .ok_or_else(|| format!("{e}; cannot verify active plan, recovery retained"))?;
        match failed_switch_record(&prev, &active, &guid, &now) {
            None => clear_prev_plan()?,
            Some(plan) => write_prev_record(&prev, Some(plan))?,
        }
        return Err(e);
    }
    if let Some(state) = state {
        lock(state).prev_plan_guid = Some(prev);
    }
    Ok(label)
}

// Preserve an earlier profile when a second switch failed. An unrelated
// active plan belongs to the user and must never be undone.
fn failed_switch_record<'a>(
    prev: &str,
    before: &'a str,
    target: &'a str,
    now: &str,
) -> Option<&'a str> {
    if now.eq_ignore_ascii_case(prev) {
        None
    } else if now.eq_ignore_ascii_case(target) {
        Some(target)
    } else if now.eq_ignore_ascii_case(before) {
        Some(before)
    } else {
        None
    }
}

// ── Previous-plan persistence ────────────────────────────────────────────────
// The plan active before the first game apply is written to disk, so a crash
// or restart while a game plan is active never strands the user on High
// Performance: revert reads it back.

fn prev_plan_path() -> Result<std::path::PathBuf, String> {
    crate::safety::state_dir().map(|d| d.join("gameprofile").join("prev-plan.txt"))
}

/// The record is `<previous plan>` or `<previous plan>|<plan the app applied>`.
/// Knowing the applied plan lets a stale record be detected: if the active
/// plan is no longer the one the app set, the user changed it since, and
/// restoring the old record would silently override their choice.
fn load_prev_record() -> Result<Option<(String, Option<String>)>, String> {
    match std::fs::read_to_string(prev_plan_path()?) {
        Ok(raw) => parse_prev_record(&raw)
            .map(Some)
            .ok_or_else(|| "Invalid game-profile recovery record".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Reading game-profile recovery: {e}")),
    }
}

fn parse_prev_record(raw: &str) -> Option<(String, Option<String>)> {
    let mut parts = raw.trim().splitn(2, '|');
    let prev = parts.next()?.trim().to_string();
    if !ps::is_guid(&prev) {
        return None;
    }
    let applied = match parts.next() {
        Some(a) if ps::is_guid(a.trim()) => Some(a.trim().to_owned()),
        Some(_) => return None,
        None => None,
    };
    Some((prev, applied))
}

fn write_prev_record(prev: &str, applied: Option<&str>) -> Result<(), String> {
    let path = prev_plan_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = match applied {
        Some(a) => format!("{prev}|{a}"),
        None => prev.to_string(),
    };
    crate::safety::write_user_file(&path, body.as_bytes())
}

/// True when a record exists whose applied plan is no longer active.
fn record_is_stale(applied: Option<&str>, active: Option<&str>) -> bool {
    matches!((applied, active), (Some(a), Some(now)) if !a.eq_ignore_ascii_case(now))
}

fn clear_prev_plan() -> Result<(), String> {
    match std::fs::remove_file(prev_plan_path()?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Removing game-profile recovery: {e}")),
    }
}

pub(crate) fn has_recovery() -> bool {
    prev_plan_path()
        .and_then(|p| p.try_exists().map_err(|e| e.to_string()))
        .unwrap_or(true)
}

fn ensure_no_boost() -> Result<(), String> {
    if crate::gameboost::boost_active() || !crate::gameboost::quick_entries()?.is_empty() {
        return Err("Stop active boosts before applying a game profile".into());
    }
    Ok(())
}

/// Restore the recorded previous plan. Ok(None) when nothing was recorded, or
/// when the user switched plans after the app's apply (their choice wins).
/// The record is only cleared after the restore succeeded.
fn revert_power_plan(state: &SharedState) -> Result<Option<String>, String> {
    let record = load_prev_record()?;
    let result = restore_record(
        record,
        get_active_plan_guid().as_deref(),
        set_power_plan,
        clear_prev_plan,
    )?;
    lock(state).prev_plan_guid = None;
    Ok(result)
}

fn restore_record(
    record: Option<(String, Option<String>)>,
    active: Option<&str>,
    set_plan: impl FnOnce(&str) -> Result<(), String>,
    clear: impl FnOnce() -> Result<(), String>,
) -> Result<Option<String>, String> {
    if let Some((_, applied)) = &record {
        active.ok_or("Cannot read active power plan")?;
        if record_is_stale(applied.as_deref(), active) {
            clear()?;
            return Ok(None);
        }
    }
    // Disk is authoritative: another app instance may already have restored it.
    let recorded = record.map(|(g, _)| g);
    let Some(guid) = recorded else {
        return Ok(None);
    };
    set_plan(&guid)?;
    clear()?;
    Ok(Some(guid))
}

fn plan_label_for_preset(game: &Game, preset: &str) -> &'static str {
    match preset {
        "balanced" => game.presets.balanced.power_plan,
        "quality" => game.presets.quality.power_plan,
        _ => game.presets.performance.power_plan,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switcher_settings_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("ad-switcher-{}", rand::random::<u64>()));
        let path = dir.join("gameprofile").join("settings.json");
        assert_eq!(load_settings(&path), None);
        save_settings(&path, true, "quality").unwrap();
        assert_eq!(load_settings(&path), Some((true, "quality".into())));
        save_settings(&path, false, "balanced").unwrap();
        assert_eq!(load_settings(&path), Some((false, "balanced".into())));
        std::fs::write(&path, r#"{"enabled":true,"defaultPreset":"x"}"#).unwrap();
        assert_eq!(load_settings(&path), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disabling_auto_switcher_preserves_recovery_on_failure_and_retries() {
        let state = new_state();
        lock(&state).enabled = true;
        lock(&state).active_game = Some("game".into());
        assert!(configure_state(&state, false, "balanced".into(), || Err(
            "restore failed".into()
        ))
        .is_err());
        assert!(!lock(&state).enabled);
        assert_eq!(lock(&state).active_game.as_deref(), Some("game"));
        configure_state(&state, false, "balanced".into(), || {
            Ok(Some(PLAN_BALANCED.into()))
        })
        .unwrap();
        assert!(lock(&state).active_game.is_none());
        configure_state(&state, false, "balanced".into(), || {
            panic!("no active auto profile to restore")
        })
        .unwrap();
    }

    #[test]
    fn restore_respects_manual_changes_and_does_not_clear_failed_recovery() {
        let record = || Some((PLAN_BALANCED.into(), Some(PLAN_HIGH_PERFORMANCE.into())));
        assert!(restore_record(
            record(),
            Some(PLAN_HIGH_PERFORMANCE),
            |_| Err("powercfg failed".into()),
            || panic!("must retain record")
        )
        .is_err());
        assert!(restore_record(
            record(),
            Some(PLAN_HIGH_PERFORMANCE),
            |_| Ok(()),
            || Err("cannot remove record".into())
        )
        .is_err());
        assert_eq!(
            restore_record(
                record(),
                Some(PLAN_BALANCED),
                |_| panic!("manual plan wins"),
                || Ok(())
            )
            .unwrap(),
            None
        );
        assert_eq!(
            restore_record(
                None,
                Some(PLAN_HIGH_PERFORMANCE),
                |_| panic!("no record"),
                || panic!("no record")
            )
            .unwrap(),
            None
        );
        assert_eq!(
            restore_record(
                record(),
                Some(PLAN_HIGH_PERFORMANCE),
                |guid| {
                    assert_eq!(guid, PLAN_BALANCED);
                    Ok(())
                },
                || Ok(())
            )
            .unwrap(),
            Some(PLAN_BALANCED.into())
        );
    }

    const LIST_DE: &str = "Bestehende Energieschemen (* Aktiv)\n-----------------------------------\nGUID des Energieschemas: 381b4222-f694-41f0-9685-ff5bb260df2e  (Ausbalanciert)\nGUID des Energieschemas: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (Höchstleistung) *\nGUID des Energieschemas: d1a87a2d-32c1-4791-aad7-5902b0d8a2d5  (Ultimative Leistung)\n";

    const REGISTRY: &str = "381b4222-f694-41f0-9685-ff5bb260df2e|@C:\\WINDOWS\\system32\\powrprof.dll,-15,Balanced\n8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c|@C:\\WINDOWS\\system32\\powrprof.dll,-13,High performance\nd1a87a2d-32c1-4791-aad7-5902b0d8a2d5|@C:\\WINDOWS\\system32\\powrprof.dll,-19,Ultimate Performance\ne9a42b02-d5df-448d-aa00-03f14749eb61|@C:\\WINDOWS\\system32\\powrprof.dll,-19,Ultimate Performance\n";

    #[test]
    fn failed_switch_preserves_only_owned_changes() {
        assert_eq!(failed_switch_record("a", "a", "b", "a"), None);
        assert_eq!(failed_switch_record("a", "b", "c", "b"), Some("b"));
        assert_eq!(failed_switch_record("a", "b", "c", "c"), Some("c"));
        assert_eq!(failed_switch_record("a", "b", "c", "d"), None);
        assert!(parse_prev_record(&format!("{PLAN_BALANCED}|bad")).is_none());
    }

    #[test]
    fn unknown_battery_is_not_desktop() {
        assert!(battery_status("").is_err());
        assert!(!battery_status("0").unwrap());
        assert!(battery_status("1").unwrap());
    }

    #[test]
    fn prev_record_parsing_and_staleness() {
        let hp = PLAN_HIGH_PERFORMANCE;
        let bal = PLAN_BALANCED;
        assert_eq!(parse_prev_record(bal), Some((bal.to_string(), None)));
        assert_eq!(
            parse_prev_record(&format!(
                "{bal}|{hp}
"
            )),
            Some((bal.to_string(), Some(hp.to_string())))
        );
        assert_eq!(parse_prev_record("garbage"), None);
        // The app's plan is still active: not stale, restore is correct.
        assert!(!record_is_stale(Some(hp), Some(hp)));
        // The user switched plans after the apply: stale, do not restore.
        assert!(record_is_stale(Some(hp), Some(bal)));
        // Legacy record without the applied plan: keep previous behavior.
        assert!(!record_is_stale(None, Some(bal)));
    }

    #[test]
    fn parses_guids_from_localized_list() {
        let g = parse_listed_guids(LIST_DE);
        assert_eq!(g.len(), 3);
        assert!(g.contains(&PLAN_HIGH_PERFORMANCE.to_string()));
    }

    #[test]
    fn picks_installed_ultimate_copy_not_template() {
        let listed = parse_listed_guids(LIST_DE);
        assert_eq!(
            pick_ultimate(&listed, REGISTRY).as_deref(),
            Some("d1a87a2d-32c1-4791-aad7-5902b0d8a2d5")
        );
    }

    #[test]
    fn no_ultimate_when_only_template_exists() {
        let listed = vec![PLAN_BALANCED.to_string(), PLAN_HIGH_PERFORMANCE.to_string()];
        assert_eq!(pick_ultimate(&listed, REGISTRY), None);
        assert_eq!(pick_ultimate(&listed, "garbage|x\n|\n"), None);
    }
}
