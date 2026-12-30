//! Game Booster, one-click system tuning when launching a game.
//! Kills background bloat, boosts target process, reverts everything after.

use crate::gameprofile::{get_active_plan_guid, resolve_ultimate_plan, PLAN_HIGH_PERFORMANCE};
use crate::ps;
use crate::safety::{self, ChangeItem, JournalEntry};
use crate::tweaks;
use serde_json::{json, Value};

// Processes considered safe to terminate during gaming. Matched by EXACT
// process name (case-insensitive, without ".exe"), never by substring: a
// substring match on "msedge" hit msedgewebview2 (this app's own WebView2),
// and "upc" killed Ubisoft Connect, which Rainbow Six Siege needs to run.
// Game launchers, anti-cheat, and voice/call apps (Discord, Teams, Zoom,
// Skype) are deliberately absent: killing them breaks the game or the
// user's voice chat.
const KILL_CANDIDATES: &[&str] = &[
    "Spotify",
    "OneDrive",
    "GoogleDriveFS",
    "Dropbox",
    "slack",
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "AdobeUpdater",
    "AdobeIPCBroker",
    "Creative Cloud",
    "SearchApp",
    "SearchHost",
    "Widgets",
    "WidgetService",
    "PhoneExperienceHost",
    "YourPhone",
    "WinStore.App",
    "MicrosoftEdgeUpdate",
];

/// Processes that are never terminated, even if a future candidate list or a
/// frontend-supplied PID points at them: this app's WebView2 host, the audio
/// engine, and the anti-cheat services games require.
const PROTECTED_PROCS: &[&str] = &[
    "msedgewebview2",
    "audiodg",
    "BEService",
    "BEService_x64",
    "BEDaisy",
    "vgc",
    "vgtray",
    "vgk",
];

/// True for a process name that must never be killed. EasyAntiCheat ships
/// several executables (EasyAntiCheat, EasyAntiCheat_EOS, …), so it is
/// matched by prefix.
fn is_protected_proc(name: &str) -> bool {
    let base = strip_exe(name);
    base.to_ascii_lowercase().starts_with("easyanticheat")
        || PROTECTED_PROCS.iter().any(|p| p.eq_ignore_ascii_case(base))
}

fn strip_exe(name: &str) -> &str {
    let n = name.trim();
    if n.len() > 4
        && n.get(n.len() - 4..)
            .is_some_and(|s| s.eq_ignore_ascii_case(".exe"))
    {
        &n[..n.len() - 4]
    } else {
        n
    }
}

/// Exact (case-insensitive) candidate match that also honours the protected
/// list.
fn is_kill_candidate(name: &str) -> bool {
    let base = strip_exe(name);
    !is_protected_proc(base) && KILL_CANDIDATES.iter().any(|c| c.eq_ignore_ascii_case(base))
}

pub fn list_background_procs() -> Value {
    let candidates_json = KILL_CANDIDATES
        .iter()
        .map(|s| format!("'{s}'"))
        .collect::<Vec<_>>()
        .join(",");

    // -contains is an exact, case-insensitive equality test (no wildcards).
    let script = format!(
        r#"
$candidates = @({candidates_json})
$procs = Get-Process -ErrorAction SilentlyContinue |
    Where-Object {{ $candidates -contains $_.Name }} |
    Select-Object Id, Name,
        @{{n='started';e={{if ($_.StartTime) {{ $_.StartTime.ToUniversalTime().Ticks.ToString() }}}}}},
        @{{n='memMb';e={{[math]::Round($_.WorkingSet64/1MB,1)}}}}
$procs | ConvertTo-Json -Compress -Depth 2
"#
    );

    let arr = match ps::run_json(&script) {
        Ok(Value::Array(arr)) => arr,
        Ok(v @ Value::Object(_)) => vec![v],
        Ok(_) => vec![],
        Err(e) => return json!({ "procs": [], "error": e }),
    };
    // Defence in depth: re-apply the exact match + protected list in Rust.
    let arr: Vec<Value> = arr
        .into_iter()
        .filter(|p| p["Name"].as_str().is_some_and(is_kill_candidate))
        .collect();
    json!({ "procs": arr })
}

pub fn list_running_games() -> Value {
    // Look for processes that look like games (large working set, GPU user, not system)
    let script = r#"
$procs = Get-Process -ErrorAction SilentlyContinue |
    Where-Object {
        $_.WorkingSet64 -gt 200MB -and
        $_.MainWindowTitle -ne '' -and
        $_.Name -notmatch '^(svchost|explorer|dwm|winlogon|csrss|lsass|services|wininit|audiodg|RuntimeBroker|ShellExperienceHost|SearchIndexer|MsMpEng)$'
    } |
    Select-Object Id, Name, MainWindowTitle,
        @{n='started';e={if ($_.StartTime) { $_.StartTime.ToUniversalTime().Ticks.ToString() }}},
        @{n='memMb';e={[math]::Round($_.WorkingSet64/1MB,0)}},
        @{n='priority';e={$_.PriorityClass.ToString()}}
$procs | ConvertTo-Json -Compress -Depth 2
"#;
    match ps::run_json(script) {
        Ok(Value::Array(arr)) => json!({ "games": arr }),
        Ok(v @ Value::Object(_)) => json!({ "games": [v] }),
        Ok(_) => json!({ "games": [] }),
        Err(e) => json!({ "games": [], "error": e }),
    }
}

#[derive(serde::Deserialize)]
pub struct ProcessTarget {
    pid: u32,
    started: String,
}

fn validate_identity(pid: u32, started: &str) -> Result<(), String> {
    if pid == 0
        || !matches!(started.parse::<i64>(), Ok(1..))
        || !started.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("Invalid process creation time".into());
    }
    Ok(())
}

pub fn kill_background(pids: Vec<ProcessTarget>) -> Result<String, String> {
    if pids.is_empty() {
        return Ok("Nothing to kill".into());
    }
    for p in &pids {
        validate_identity(p.pid, &p.started)?;
    }
    let pid_list = pids
        .iter()
        .map(|p| p.pid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let names = ps::run_json(&format!(
        r#"
@({pid_list}) | ForEach-Object {{
    $p = Get-Process -Id $_ -ErrorAction SilentlyContinue
    [pscustomobject]@{{ Id = $_; Name = $(if ($p) {{ $p.Name }} else {{ '' }}) }}
}}
"#
    ))?;
    let rows = match names {
        Value::Array(a) => a,
        v @ Value::Object(_) => vec![v],
        _ => vec![],
    };

    let mut results = Vec::new();
    let mut killed = 0usize;
    for ProcessTarget { pid, started } in &pids {
        let name = rows
            .iter()
            .find(|r| r["Id"].as_u64() == Some(u64::from(*pid)))
            .and_then(|r| r["Name"].as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            results.push(format!("{pid}: not running"));
            continue;
        }
        if is_protected_proc(&name) {
            results.push(format!("{pid} ({name}): refused, protected process"));
            continue;
        }
        if !is_kill_candidate(&name) {
            results.push(format!(
                "{pid} ({name}): refused, not a background candidate"
            ));
            continue;
        }
        // `name` passed is_kill_candidate, so it is one of the constant
        // candidate names (safe to embed in a single-quoted PS string).
        let r = ps::run(&format!(
            "$p = Get-Process -Id {pid} -ErrorAction Stop; if (!$p.Handle) {{ throw 'Cannot open process' }}; if ($p.Name -ne '{name}' -or $p.StartTime.ToUniversalTime().Ticks.ToString() -ne '{started}') {{ throw 'Process changed' }}; $p.Kill()"
        ));
        match r {
            Ok(_) => {
                killed += 1;
                results.push(format!("{pid} ({name}): terminated"));
            }
            Err(e) => results.push(format!("{pid} ({name}): failed: {}", e.trim())),
        }
    }
    Ok(format!(
        "{killed} of {} processes terminated\n{}",
        pids.len(),
        results.join("\n")
    ))
}

fn boost_state_path() -> Result<std::path::PathBuf, String> {
    crate::safety::state_dir().map(|d| d.join("gameboost").join("boost-state.json"))
}

/// Activate `guid` via powercfg; a non-zero exit is a real error.
fn set_active_plan(guid: &str) -> Result<(), String> {
    ps::exec("powercfg.exe", &["/setactive", guid])
        .map(|_| ())
        .map_err(|e| format!("powercfg /setactive {guid} failed: {}", e.trim()))
}

pub fn boost_start(pid: u32, started: String) -> Result<String, String> {
    let _guard = tweaks::power_guard()?;
    boost_start_locked(pid, &started)
}

fn boost_start_locked(pid: u32, started: &str) -> Result<String, String> {
    if !quick_entries()?.is_empty() || crate::gameprofile::has_recovery() {
        return Err(
            "Stop Quick Boosts and revert the game profile before starting a classic boost".into(),
        );
    }
    // A second boost must not overwrite the saved pre-boost state with
    // already-boosted values (the stop would then "restore" the boost).
    if read_boost_state(&boost_state_path()?)?.is_some() {
        return Err("a boost is already active; stop it first".into());
    }

    // Capture the pre-boost state so boost_stop can restore it exactly
    // instead of forcing the hardcoded Balanced plan (H9).
    let prev_plan =
        get_active_plan_guid().ok_or("could not read the active power plan; boost not started")?;
    let sid = safety::current_user_sid()?;
    let prev_toast = read_dword(TOAST_KEY, TOAST_NAME)?;
    let prev_game_mode = read_dword(GAME_BAR_KEY, "AutoGameModeEnabled")?;

    // Power plan: an installed Ultimate Performance scheme if present,
    // otherwise High Performance. A failure here aborts and restores.
    let (target_plan, plan_label) = match resolve_ultimate_plan() {
        Some(g) => (g, "Ultimate Performance"),
        None => (PLAN_HIGH_PERFORMANCE.to_string(), "High Performance"),
    };
    validate_identity(pid, started)?;
    let priority = capture_priority(pid)?;
    check_selection(&priority, pid, started)?;
    let priority_apply = priority_script(&priority, "High", false)?;
    save_boost_state(&json!({
        "sid": sid, "prevPlan": prev_plan, "appliedPlan": target_plan,
        "prevToast": prev_toast, "prevGameMode": prev_game_mode, "priority": priority
    }))?;
    if let Err(e) = set_active_plan(&target_plan) {
        return Err(match boost_stop_locked() {
            Ok(_) => format!("Game boost failed ({e}); settings restored"),
            Err(re) => format!("Game boost failed ({e}); restore incomplete ({re})"),
        });
    }

    let script = format!(
        r#"
$skipped = @()

# Boost target process. Anti-cheat protected games (BattlEye, EAC, Vanguard)
# deny priority changes; that is a skipped step, not a failed boost.
{priority_apply}

# Enable Game Mode
try {{
    Set-ItemProperty 'HKCU:\Software\Microsoft\GameBar' AutoGameModeEnabled 1 -Type DWord -EA Stop
}} catch {{ $skipped += "Game Mode" }}

# Disable notifications
try {{
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings' NOC_GLOBAL_SETTING_TOASTS_ENABLED 0 -Type DWord -EA Stop
}} catch {{ $skipped += "notifications" }}

if ($skipped) {{ "Game boost active for PID {pid} ({plan_label}); skipped: " + ($skipped -join '; ') }}
else {{ "Game boost active for PID {pid} ({plan_label})" }}
"#
    );
    match ps::run(&script) {
        Ok(out) => Ok(out.trim().to_string()),
        Err(e) => Err(match boost_stop_locked() {
            Ok(_) => format!("Game boost failed ({}); settings restored", e.trim()),
            Err(re) => format!(
                "Game boost failed ({}); restore incomplete ({re})",
                e.trim()
            ),
        }),
    }
}

const GAME_BAR_KEY: &str = r"Software\Microsoft\GameBar";

const TOAST_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
const TOAST_NAME: &str = "NOC_GLOBAL_SETTING_TOASTS_ENABLED";

fn check_selection(snapshot: &Value, pid: u32, started: &str) -> Result<(), String> {
    if snapshot["pid"] != pid
        || snapshot["created"] != started
        || !snapshot["priority"].as_str().is_some_and(valid_priority)
    {
        return Err("Process changed; refresh the game list".into());
    }
    Ok(())
}

fn dword(value: Option<safety::RegVal>, name: &str) -> Result<Option<u32>, String> {
    match value {
        None => Ok(None),
        Some(safety::RegVal::Dword(v)) => Ok(Some(v)),
        Some(_) => Err(format!("Unexpected type for {name}")),
    }
}

fn read_dword(path: &str, name: &str) -> Result<Option<u32>, String> {
    dword(tweaks::reg_read("HKCU", path, name)?, name)
}

fn restore_dword(path: &str, name: &str, prev: Option<u32>, applied: u32) -> Result<(), String> {
    if read_dword(path, name)? == prev {
        return Ok(());
    }
    tweaks::revert_item(&ChangeItem::Registry {
        root: "HKCU".into(),
        path: path.into(),
        name: name.into(),
        prev: prev.map(safety::RegVal::Dword),
        new: safety::RegVal::Dword(applied),
    })?;
    if read_dword(path, name)? != prev {
        return Err(format!("Could not restore {name}"));
    }
    Ok(())
}

fn save_boost_state(v: &Value) -> Result<(), String> {
    let path = boost_state_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    safety::write_user_file(&path, v.to_string().as_bytes())
}

struct BoostState {
    priority: Value,
    plan: String,
    applied: Option<String>,
    sid: Option<String>,
    toast: Option<Option<u32>>,
    // Missing in older releases means leave Game Mode alone. Null means delete.
    game_mode: Option<Option<u32>>,
}

fn parse_boost_state(v: &Value) -> Result<BoostState, String> {
    let guid = |v: &Value| {
        v.as_str()
            .filter(|s| ps::is_guid(s))
            .map(str::to_owned)
            .ok_or("Invalid saved power plan")
    };
    let number =
        |v: &Value| serde_json::from_value::<Option<u32>>(v.clone()).map_err(|e| e.to_string());
    let toast = match &v["prevToast"] {
        Value::String(s) => Some(
            s.trim()
                .parse::<u32>()
                .map_err(|_| "Invalid saved notification value")?,
        ),
        n => number(n)?,
    };
    let sid = v
        .get("sid")
        .map(|s| s.as_str().map(str::to_owned).ok_or("Invalid boost owner"))
        .transpose()?;
    let applied = v.get("appliedPlan").map(guid).transpose()?;
    if sid.is_some() != applied.is_some()
        || (sid.is_some()
            && ["prevToast", "prevGameMode", "priority"]
                .iter()
                .any(|k| v.get(k).is_none()))
    {
        return Err("Incomplete boost state".into());
    }
    Ok(BoostState {
        priority: v["priority"].clone(),
        plan: guid(&v["prevPlan"])?,
        applied,
        sid,
        toast: v.get("prevToast").map(|_| toast),
        game_mode: v.get("prevGameMode").map(number).transpose()?,
    })
}

fn read_boost_state(path: &std::path::Path) -> Result<Option<BoostState>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Reading boost state: {e}")),
    };
    parse_boost_state(&serde_json::from_str(&raw).map_err(|e| format!("Invalid boost state: {e}"))?)
        .map(Some)
}

pub fn boost_active() -> bool {
    boost_state_path()
        .and_then(|p| p.try_exists().map_err(|e| e.to_string()))
        .unwrap_or(true)
}

pub fn boost_stop() -> Result<String, String> {
    let _guard = tweaks::power_guard()?;
    boost_stop_locked()
}

fn check_owner(owner: Option<&str>, current: &str) -> Result<(), String> {
    if owner.is_some_and(|s| s != current) {
        return Err(
            "Sign in with the Windows account that started this boost to restore it".into(),
        );
    }
    Ok(())
}

fn restore_plan(applied: Option<&str>, active: &str) -> bool {
    applied.is_none_or(|a| a.eq_ignore_ascii_case(active))
}

fn boost_stop_locked() -> Result<String, String> {
    let path = boost_state_path()?;
    let Some(state) = read_boost_state(&path)? else {
        return Ok("No active game boost; nothing to restore".into());
    };
    check_owner(state.sid.as_deref(), &safety::current_user_sid()?)?;
    let active = get_active_plan_guid().ok_or("Cannot read active power plan")?;
    let mut notes = Vec::new();
    if state.sid.is_none() {
        notes.push("legacy backup: original account and applied plan could not be verified");
    }
    let priority = &state.priority;
    let priority_result = if priority.get("created").is_some() {
        let script = priority_script(
            priority,
            priority["priority"].as_str().unwrap_or_default(),
            true,
        )?;
        ps::run(&script)
    } else if state.sid.is_some() {
        return Err("Missing process identity".into());
    } else {
        notes.push("priority skipped: no saved process identity");
        Ok(String::new())
    };
    if restore_plan(state.applied.as_deref(), &active) {
        if !active.eq_ignore_ascii_case(&state.plan) {
            set_active_plan(&state.plan)?;
        }
    } else {
        notes.push("kept manually selected power plan");
    }
    if let Some(prev) = state.toast {
        restore_dword(TOAST_KEY, TOAST_NAME, prev, 0)?;
    } else {
        notes.push("notifications skipped: no saved value");
    }
    if let Some(prev) = state.game_mode {
        restore_dword(GAME_BAR_KEY, "AutoGameModeEnabled", prev, 1)?;
    }
    priority_result?;
    std::fs::remove_file(path).map_err(|e| format!("Removing boost state: {e}"))?;
    Ok(if notes.is_empty() {
        "Game boost stopped, settings restored".into()
    } else {
        format!("Game boost stopped: {}", notes.join("; "))
    })
}

// ── Quick Boost, one-click safe combo with journal-backed undo ─────────────
// Unlike boost_start/boost_stop above (one-way apply, hardcoded global
// revert), every change Quick Boost makes is captured as a ChangeItem before
// it is applied, written to the same write-ahead journal the rest of the app
// uses (safety.rs / tweaks.rs), and returned to the caller as a single
// "restore token" (the journal entry id). That token undoes exactly this
// invocation via `tweaks::revert_entry`, so boosting two different games at
// once still gives each one its own independent undo.
//
// Deliberately NOT part of Quick Boost (removed after audit):
// - CPU affinity to "the first half of logical CPUs": on SMT CPUs that
//   halves the real cores, on hybrid CPUs it can drop P-cores.
// - HAGS toggle: needs a reboot to take effect and persists; it belongs to
//   the `hags_on` catalog tweak.
// - Killing overlays/background apps: non-reversible, and it used to run
//   unconditionally. quick_boost_start has no option to opt in, so the step
//   is gone; the user can still kill selected apps via kill_background.

/// Wrap a PowerShell expression so it runs as an executable command line -
/// `tweaks::apply_item` executes Command items via run_cmdline. run_cmdline
/// detects the `powershell … -Command <expr>` form and runs `<expr>` as a
/// single `-Command` argument (via ps::run), so `$`/quotes/spacing inside
/// stay literal script text.
fn ps_expr(expr: String) -> String {
    format!("powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command {expr}")
}

/// Only the exact identity-guarded shape emitted by this version may restore
/// a process priority. A PID in a legacy journal cannot identify today's process.
pub(crate) fn safe_quick_revert(item: &ChangeItem) -> bool {
    match item {
        ChangeItem::QuickPower { .. } => true,
        ChangeItem::Command { applied, revert } => {
            if applied == &format!("powercfg /setactive {PLAN_HIGH_PERFORMANCE}") {
                return revert
                    .strip_prefix("powercfg /setactive ")
                    .is_some_and(ps::is_guid);
            }
            let prefix = ps_expr("Get-Process -Id ".into());
            let Some(rest) = revert.strip_prefix(&prefix) else {
                return false;
            };
            let Some((pid, rest)) = rest.split_once(" -ErrorAction SilentlyContinue | ForEach-Object { if ($_.StartTime.ToUniversalTime().Ticks.ToString() -eq '") else { return false };
            let Some((created, rest)) = rest.split_once("') { $_.PriorityClass = '") else {
                return false;
            };
            let Some(priority) = rest.strip_suffix("' } }") else {
                return false;
            };
            pid.parse::<u32>().is_ok_and(|p| p > 0)
                && !created.is_empty()
                && created.bytes().all(|b| b.is_ascii_digit())
                && valid_priority(priority)
        }
        _ => false,
    }
}

/// Recognize a legacy PID-only step solely to retire it without execution.
pub(crate) fn legacy_priority(item: &ChangeItem) -> bool {
    let ChangeItem::Command { revert, .. } = item else {
        return false;
    };
    let Some(rest) = revert
        .strip_prefix(&ps_expr("Get-Process -Id ".into()))
        .or_else(|| revert.strip_prefix("powershell -Command Get-Process -Id "))
    else {
        return false;
    };
    let Some((pid, rest)) = rest.split_once(" | ForEach-Object { $_.PriorityClass = '") else {
        return false;
    };
    let pid = pid
        .strip_suffix(" -ErrorAction SilentlyContinue")
        .unwrap_or(pid);
    pid.parse::<u32>().is_ok_and(|n| n > 0) && rest.strip_suffix("' }").is_some_and(valid_priority)
}

fn capture_priority(pid: u32) -> Result<Value, String> {
    ps::run_json(&format!("$p = Get-Process -Id {pid} -EA Stop; @{{ pid = $p.Id; created = $p.StartTime.ToUniversalTime().Ticks.ToString(); priority = $p.PriorityClass.ToString() }} | ConvertTo-Json -Compress"))
}

fn priority_script(v: &Value, target: &str, restoring: bool) -> Result<String, String> {
    let pid = v["pid"]
        .as_u64()
        .filter(|p| *p <= u32::MAX as u64)
        .ok_or("Invalid process id")?;
    let created = v["created"].as_str().ok_or("Missing process identity")?;
    if validate_identity(pid as u32, created).is_err() || !valid_priority(target) {
        return Err("Invalid priority snapshot".into());
    }
    if restoring {
        // An anti-cheat denies the handle, but then the boost was denied too
        // and the priority never changed: nothing to restore.
        Ok(format!("$p = Get-Process -Id {pid} -EA SilentlyContinue; if ($p -and $p.PriorityClass -ne '{target}') {{ if (!$p.Handle) {{ throw 'Cannot open process' }}; if ($p.StartTime.ToUniversalTime().Ticks.ToString() -eq '{created}') {{ $p.PriorityClass = '{target}' }} }}"))
    } else {
        Ok(format!(
            r#"$p = Get-Process -Id {pid} -EA Stop
$handle = $p.Handle
if ($p.StartTime.ToUniversalTime().Ticks.ToString() -ne '{created}') {{ throw 'Process changed' }}
try {{
    if (!$handle) {{ throw 'Cannot open process' }}
    $p.PriorityClass = '{target}'
}} catch {{ $skipped += "priority ($($_.Exception.Message))" }}"#
        ))
    }
}

fn valid_priority(s: &str) -> bool {
    matches!(
        s,
        "Normal" | "Idle" | "BelowNormal" | "AboveNormal" | "High" | "RealTime"
    )
}

/// Apply the safe Quick Boost combo to the process identified by `pid` and
/// `started`: HIGH priority (when the process allows it) and the High
/// Performance power plan. Snapshots everything into one journal entry first;
/// returns its id as the restore token plus any skipped steps.
pub fn quick_boost_start(pid: u32, started: String) -> Result<Value, String> {
    let _guard = tweaks::power_guard()?;
    if boost_active() || crate::gameprofile::has_recovery() {
        return Err("Stop the classic boost and revert the game profile before Quick Boost".into());
    }
    if quick_entries()?
        .iter()
        .any(|e| e.id.starts_with(&format!("quickBoost-{pid}-")))
    {
        return Err("This process already has a recoverable Quick Boost; undo it first".into());
    }
    let mut skipped: Vec<String> = Vec::new();

    // ---- snapshot current state ----
    // Anti-cheat protected games (BattlEye, EAC, Vanguard) deny reading or
    // changing the priority class. Probe with a no-op write of the current
    // value: if that is denied, the priority step is skipped instead of
    // failing (and rolling back) the whole boost.
    validate_identity(pid, &started)?;
    // Only an inaccessible priority is optional. A stale selection must never
    // change the machine-wide power plan.
    let captured_priority = ps::run(&format!(
        "$p = Get-Process -Id {pid} -ErrorAction Stop; if ($p.StartTime.ToUniversalTime().Ticks.ToString() -ne '{started}') {{ throw 'Process changed' }}; try {{ $c = $p.PriorityClass; $p.PriorityClass = $c; $c.ToString() }} catch {{ 'denied' }}"
    ))?;
    let prev_priority = match captured_priority.trim() {
        p if valid_priority(p) => Some(p),
        "denied" => {
            skipped.push("priority (access denied, likely anti-cheat protected)".into());
            None
        }
        _ => return Err("Could not verify process priority".into()),
    };

    let owner = format!(
        "quick-{}-{}",
        pid,
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );

    // ---- build reversible items (write-ahead, nothing applied yet) ----
    // Command items are executed via tweaks::apply_item → run_cmdline, which
    // spawns the first whitespace token as an executable. PowerShell
    // expressions must therefore be wrapped in a powershell.exe invocation
    // (the expression is one -Command argument, so quotes/$ stay literal).
    // All items use -EA Stop: a step that cannot actually be performed fails
    // the boost with rollback instead of silently recording "applied".
    let mut items = Vec::new();
    if let Some(prev_priority) = &prev_priority {
        items.push(ChangeItem::Command {
            applied: ps_expr(format!(
                "$p = Get-Process -Id {pid} -ErrorAction Stop; if ($p.StartTime.ToUniversalTime().Ticks.ToString() -ne '{started}') {{ throw 'Process changed' }}; $p.PriorityClass = 'High'"
            )),
            revert: ps_expr(format!(
                "Get-Process -Id {pid} -ErrorAction SilentlyContinue | ForEach-Object {{ if ($_.StartTime.ToUniversalTime().Ticks.ToString() -eq '{started}') {{ $_.PriorityClass = '{prev_priority}' }} }}"
            )),
        });
    }
    items.push(ChangeItem::QuickPower { owner });

    // ---- write-ahead journal entry; its id is the restore token ----
    let entry_id = format!(
        "quickBoost-{pid}-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S")
    );
    let entry_id = safety::append_entry(JournalEntry {
        id: entry_id,
        tweak_id: "quickBoost".into(),
        tweak_name: format!("Quick Boost ({pid})"),
        origin: None,
        session: None,
        time: chrono::Local::now().to_rfc3339(),
        items: items.clone(),
        reverted: false,
        backup_files: vec![],
        completed: false,
        attempted: 0,
        reverted_items: 0,
        untrusted: false,
    })?;

    // ---- apply; roll back whatever already succeeded if one step fails ----
    // The write-ahead entry is marked reverted so the UI never offers an undo
    // for a boost that failed and was rolled back (mirrors tweaks::apply).
    // The failing action itself is rolled back too: a killed command can have
    // partially mutated already.
    for (idx, item) in items.iter().enumerate() {
        safety::with_journal(|j| {
            let entry = j
                .iter_mut()
                .find(|entry| entry.id == entry_id)
                .ok_or("journal entry missing")?;
            entry.attempted = idx + 1;
            Ok(())
        })?;
        if let Err(e) = tweaks::apply_item(item) {
            return match tweaks::rollback_entry_items(&entry_id, &items[..=idx]) {
                Ok(()) => Err(format!("Quick Boost failed ({e}); changes rolled back")),
                Err(re) => Err(format!(
                    "Quick Boost failed ({e}); rollback incomplete ({re}); restore token: {entry_id}"
                )),
            };
        }
    }

    safety::with_journal(|j| {
        let entry = j
            .iter_mut()
            .find(|entry| entry.id == entry_id)
            .ok_or("journal entry missing")?;
        entry.completed = true;
        Ok(())
    })?;

    Ok(json!({
        "restoreToken": entry_id,
        "pid": pid,
        // Kept for frontend compatibility; Quick Boost no longer kills
        // anything (see the comment above).
        "killedBackground": Vec::<String>::new(),
        "skipped": skipped,
    }))
}

pub fn quick_entries() -> Result<Vec<JournalEntry>, String> {
    Ok(safety::load_current_journal()?
        .into_iter()
        .filter(|e| e.tweak_id == "quickBoost" && !e.reverted)
        .collect())
}

pub fn stop_all() -> Result<String, String> {
    let mut errors = Vec::new();
    let mut message = "All boosts stopped".to_string();
    match boost_stop() {
        Ok(s) if s.starts_with("Game boost stopped:") => message = s,
        Ok(_) => {}
        Err(e) => errors.push(e),
    }
    for entry in quick_entries()? {
        if let Err(e) = quick_boost_revert(entry.id) {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(message)
    } else {
        Err(errors.join("; "))
    }
}

/// Undo a single Quick Boost invocation via its restore token.
pub fn quick_boost_revert(restore_token: String) -> Result<Value, String> {
    tweaks::revert_entry(&restore_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_pid_only_undo_is_refused_and_identity_check_must_be_exact() {
        let command = |script: &str| ChangeItem::Command {
            applied: String::new(),
            revert: ps_expr(script.into()),
        };
        assert!(!safe_quick_revert(&command("Get-Process -Id 42 -ErrorAction SilentlyContinue | ForEach-Object { $_.PriorityClass = 'Normal' }")));
        assert!(legacy_priority(&command("Get-Process -Id 42 -ErrorAction SilentlyContinue | ForEach-Object { $_.PriorityClass = 'Normal' }")));
        assert!(!legacy_priority(&command(
            "Get-Process -Id 42 | ForEach-Object { $_.PriorityClass = 'Normal' }; exit"
        )));
        let safe = "Get-Process -Id 42 -ErrorAction SilentlyContinue | ForEach-Object { if ($_.StartTime.ToUniversalTime().Ticks.ToString() -eq '123456') { $_.PriorityClass = 'Normal' } }";
        assert!(safe_quick_revert(&command(safe)));
        assert!(!safe_quick_revert(&command(&format!("{safe}; exit"))));
        assert!(!safe_quick_revert(&command(&safe.replace("123456", "abc"))));
        assert!(!safe_quick_revert(&command(
            &safe.replace("Normal", "Normal'; exit; '")
        )));
    }

    #[test]
    fn priority_restore_requires_creation_identity_and_valid_target() {
        let snapshot = json!({ "pid": 42, "created": "123456789012345678", "priority": "Normal" });
        let script = priority_script(&snapshot, "Normal", true).unwrap();
        assert!(script
            .contains("StartTime.ToUniversalTime().Ticks.ToString() -eq '123456789012345678'"));
        assert!(script.contains("SilentlyContinue"));
        assert!(
            script.find("-ne 'Normal'").unwrap() < script.find("Cannot open process").unwrap(),
            "an unchanged priority needs no process handle"
        );
        let apply = priority_script(&snapshot, "High", false).unwrap();
        assert!(apply.find("$p.Handle").unwrap() < apply.find("$p.StartTime").unwrap());
        assert!(
            apply.find("throw 'Process changed'").unwrap()
                < apply.find("$p.PriorityClass").unwrap()
        );
        assert!(priority_script(&snapshot, "Normal'; exit", true).is_err());
        assert!(priority_script(&json!({"pid": 42}), "Normal", true).is_err());
        assert!(
            parse_boost_state(&json!({"prevPlan": PLAN_HIGH_PERFORMANCE}))
                .unwrap()
                .priority
                .is_null()
        );
    }

    #[test]
    fn candidates_match_exactly_not_by_substring() {
        assert!(is_kill_candidate("msedge"));
        assert!(is_kill_candidate("MSEDGE.exe"));
        assert!(is_kill_candidate("Spotify"));
        assert!(!is_kill_candidate("msedgewebview2"));
        assert!(!is_kill_candidate("chromedriver"));
        assert!(!is_kill_candidate("upc"));
        assert!(!is_kill_candidate("UplayWebCore"));
        assert!(!is_kill_candidate("Discord"));
        assert!(!is_kill_candidate("EpicGamesLauncher"));
        assert!(!is_kill_candidate("GalaxyClient"));
        assert!(!is_kill_candidate("Teams"));
        assert!(!is_kill_candidate(""));
    }

    #[test]
    fn protected_processes_are_never_candidates() {
        for p in [
            "msedgewebview2",
            "audiodg.exe",
            "BEService",
            "BEDaisy",
            "EasyAntiCheat",
            "EasyAntiCheat_EOS.exe",
            "vgc",
            "vgtray",
        ] {
            assert!(is_protected_proc(p), "{p} must be protected");
            assert!(!is_kill_candidate(p), "{p} must not be killable");
        }
        for c in KILL_CANDIDATES {
            assert!(!is_protected_proc(c), "{c} overlaps the protected list");
        }
    }

    #[test]
    fn candidate_names_are_safe_to_embed() {
        for c in KILL_CANDIDATES {
            assert!(crate::ps::is_safe_ident(c), "{c}");
        }
    }

    #[test]
    fn strip_exe_handles_case_and_short_names() {
        assert_eq!(strip_exe("äabc"), "äabc");
        assert_eq!(strip_exe("Game.EXE"), "Game");
        assert_eq!(strip_exe("game.exe"), "game");
        assert_eq!(strip_exe(".exe"), ".exe");
        assert_eq!(strip_exe("vgc"), "vgc");
    }

    #[test]
    fn boost_state_keeps_absent_and_legacy_game_mode_apart() {
        let st = |v: Value| parse_boost_state(&v).unwrap().game_mode;
        // Written by an older version: Game Mode is left alone on stop.
        assert_eq!(st(json!({ "prevPlan": PLAN_HIGH_PERFORMANCE })), None);
        // The value did not exist before the boost: it is removed again.
        assert_eq!(
            st(json!({ "prevPlan": PLAN_HIGH_PERFORMANCE, "prevGameMode": null })),
            Some(None)
        );
        assert_eq!(
            st(json!({ "prevPlan": PLAN_HIGH_PERFORMANCE, "prevGameMode": 0 })),
            Some(Some(0))
        );
    }

    #[test]
    fn snapshot_rejects_reuse_and_bad_input() {
        let s = json!({"pid":42,"created":"321","priority":"Normal"});
        assert!(check_selection(&s, 42, "123").is_err());
        assert!(check_selection(&s, 42, "321").is_ok());
        assert!(validate_identity(42, "1';exit").is_err());
        assert!(validate_identity(0, "1").is_err());
    }

    #[test]
    fn recovery_owner_plan_and_typed_values() {
        assert!(check_owner(Some("A"), "B").is_err());
        assert!(check_owner(None, "B").is_ok());
        assert!(!restore_plan(Some("A"), "B"));
        assert!(restore_plan(None, "B"));
        assert!(dword(Some(safety::RegVal::Str("1".into())), TOAST_NAME).is_err());
        let legacy = |toast: &str| {
            parse_boost_state(&json!({"prevPlan":PLAN_HIGH_PERFORMANCE,"prevToast":toast}))
        };
        assert_eq!(legacy("1").unwrap().toast, Some(Some(1)));
        assert!(legacy("bad").is_err());
    }

    #[test]
    fn unreadable_recovery_is_retained() {
        let path = std::env::temp_dir().join(format!("boost-test-{}.json", std::process::id()));
        std::fs::write(&path, "{").unwrap();
        assert!(read_boost_state(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
        std::fs::remove_file(&path).unwrap();
        assert!(read_boost_state(&path).unwrap().is_none());
    }

    #[test]
    fn priority_whitelist() {
        assert!(valid_priority("High"));
        assert!(valid_priority("Idle"));
        assert!(!valid_priority("High'; rm"));
        assert!(!valid_priority(""));
    }
}
