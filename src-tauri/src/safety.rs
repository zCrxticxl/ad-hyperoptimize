//! Safety system: restore points, registry export backups, and a persistent
//! change journal that powers per-tweak Undo. Nothing is modified anywhere in
//! the app without a journal entry being written FIRST (write-ahead).

use crate::ps;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static JOURNAL_LOCK: Mutex<()> = Mutex::new(());
static STATE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Only for isolated test subprocesses, before any state initialization.
#[cfg(test)]
pub(crate) fn use_test_state_dir(path: PathBuf) {
    assert!(STATE_DIR.set(path).is_ok());
}

/// Where privileged state lives: the journal, registry backups and state files
/// that undo executes or imports with admin rights. Elevated, that is an
/// admin-only folder under %ProgramData% (see statestore.rs); data left in the
/// user-writable %APPDATA% folder is migrated into it once, validated.
/// Unelevated sessions keep using %APPDATA%: nothing they record can run with
/// more rights than they have, and an elevated session only takes it over via
/// that validation. With the `broker` feature the unelevated UI reads the
/// protected folder instead, which the elevated helper writes. Fails closed: if the protected folder can't be
/// established, privileged operations fail instead of using a writable one.
pub fn state_dir() -> Result<PathBuf, String> {
    static INIT: Mutex<()> = Mutex::new(());
    let _guard = INIT
        .lock()
        .map_err(|e| format!("state initialization: {e}"))?;
    cached_dir(&STATE_DIR, resolve_state_dir)
}

fn cached_dir(
    cache: &OnceLock<PathBuf>,
    resolve: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    if let Some(dir) = cache.get() {
        return Ok(dir.clone());
    }
    let dir = resolve()?;
    Ok(cache.get_or_init(|| dir).clone())
}

fn resolve_state_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    if ps::is_admin() {
        let dir = protected_state_dir()?;
        crate::statestore::ensure_secure_dir(&dir)?;
        let _engine = crate::transaction::lock_at(&dir.join("engine.lock"))?;
        let _journal = crate::transaction::lock_at(&dir.join("journal.lock"))?;
        crate::statestore::migrate_legacy(&app_data_dir(), &dir);
        return Ok(dir);
    }
    // Broker mode: the elevated helper records journal and captured states in
    // the protected folder, so the unelevated UI must read the same folder
    // (Authenticated Users may read it, only SYSTEM/Administrators write) or
    // status, undo and history would not match what was applied. The UI never
    // creates, hardens or migrates it; the broker does that on first use.
    #[cfg(all(windows, feature = "broker"))]
    return protected_state_dir();
    #[allow(unreachable_code)]
    Ok(app_data_dir())
}

#[cfg(windows)]
fn protected_state_dir() -> Result<PathBuf, String> {
    Ok(crate::statestore::program_data_dir()?.join("ADHyperOptimize"))
}

/// Check sibling names only. Never open or migrate quarantined contents.
pub(crate) fn has_quarantined_state() -> bool {
    #[cfg(windows)]
    if let Ok(dir) = protected_state_dir() {
        if let Some(parent) = dir.parent() {
            if let Ok(entries) = fs::read_dir(parent) {
                return entries.flatten().any(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("ADHyperOptimize.untrusted-")
                });
            }
        }
    }
    false
}

pub fn app_data_dir() -> PathBuf {
    // Under elevation the CWD can be System32; a "." fallback would silently
    // relocate the whole journal/backup pipeline there. Fall back to
    // %APPDATA%, then the home directory, then temp — all guaranteed writable.
    let base = dirs::data_dir()
        .or_else(|| std::env::var("APPDATA").ok().map(PathBuf::from))
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir);
    let p = base.join("PCOptSuite");
    if let Err(e) = fs::create_dir_all(p.join("backups"))
        .map_err(|e| e.to_string())
        .and_then(|_| fs::create_dir_all(p.join("reports")).map_err(|e| e.to_string()))
    {
        eprintln!(
            "ad-hyperoptimize: cannot create data dir {}: {e}",
            p.display()
        );
    }
    p
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind")]
pub enum ChangeItem {
    QuickPower {
        owner: String,
    },
    Registry {
        root: String, // "HKLM" | "HKCU"
        path: String,
        name: String,
        prev: Option<RegVal>, // None = value did not exist
        new: RegVal,
    },
    ServiceStartup {
        service: String,
        prev: String, // Automatic | Manual | Disabled
        new: String,
    },
    Command {
        applied: String, // command that was run
        revert: String,  // command that undoes it
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "t", content = "v")]
pub enum RegVal {
    Dword(u32),
    Str(String),
    /// Faithful capture of an exotic registry type (REG_BINARY, REG_QWORD,
    /// REG_EXPAND_SZ, REG_MULTI_SZ, …). `ty` mirrors the winreg RegType name,
    /// `hex` is the raw little-endian payload. Only ever produced by capture
    /// and only ever written back verbatim, so undo preserves the original
    /// representation instead of degrading it to REG_SZ or deletion.
    Raw {
        ty: String,
        hex: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct JournalEntry {
    pub id: String, // unique entry id
    pub tweak_id: String,
    pub tweak_name: String,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<crate::recovery::Session>,
    pub time: String,
    pub items: Vec<ChangeItem>,
    pub reverted: bool,
    pub backup_files: Vec<String>,
    /// False between the write-ahead append and full apply success. An
    /// interrupted apply must never count as "applied" in the UI.
    #[serde(default = "default_completed")]
    pub completed: bool,
    /// How many items apply actually attempted (crash safety: undo only
    /// touches what was attempted). usize::MAX = legacy/unknown = all.
    #[serde(default = "default_all_attempted")]
    pub attempted: usize,
    /// How many items (counted from the END of items) a partial revert has
    /// already restored, so a retry resumes exactly where it stopped.
    #[serde(default)]
    pub reverted_items: usize,
    /// Set when the entry was migrated from the user-writable legacy folder
    /// and one of its revert commands is not a shape this app generates: those
    /// commands are never run automatically (see statestore.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untrusted: bool,
}

pub(crate) fn current_user_sid() -> Result<String, String> {
    static SID: std::sync::OnceLock<Result<String, String>> = std::sync::OnceLock::new();
    SID.get_or_init(|| {
        ps::run("[Security.Principal.WindowsIdentity]::GetCurrent().User.Value").and_then(|s| {
            let sid = s.trim();
            if sid.starts_with("S-1-")
                && sid
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == 'S' || c == '-')
            {
                Ok(sid.to_string())
            } else {
                Err("Cannot identify the Windows account for recovery".into())
            }
        })
    })
    .clone()
}

impl JournalEntry {
    pub(crate) fn user_bound(&self) -> bool {
        self.items.iter().any(|item| match item {
            ChangeItem::Registry { root, .. } => root.eq_ignore_ascii_case("HKCU"),
            // Restricted direct machine commands generated by the catalog have
            // known scope. Migration still validates their command shapes.
            ChangeItem::Command { applied, revert } => {
                !machine_command(applied) || !machine_command(revert)
            }
            _ => false,
        })
    }

    pub(crate) fn owner_sid(&self) -> Option<&str> {
        self.session.as_ref().and_then(|s| s.user_sid.as_deref())
    }

    pub(crate) fn visible_to(&self, sid: &str) -> bool {
        // Only proven per-user-only records are independent across accounts.
        // Keep opaque and mixed records visible so "foreign" cannot turn into
        // "no history" and trigger a machine-wide default-reset fallback.
        let user_only = !self.items.is_empty() && self.items.iter().all(|item|
            matches!(item, ChangeItem::Registry { root, .. } if root.eq_ignore_ascii_case("HKCU")));
        !user_only || self.owner_sid().is_none_or(|owner| owner == sid)
    }

    pub(crate) fn authorize_for(&self, sid: &str) -> Result<(), String> {
        if !self.user_bound() || self.owner_sid() == Some(sid) {
            Ok(())
        } else if self.owner_sid().is_none() {
            Err("Recovery account is unknown for this legacy user-sensitive change".into())
        } else {
            Err("This change belongs to another Windows account".into())
        }
    }

    pub(crate) fn authorize(&self) -> Result<(), String> {
        if !self.user_bound() {
            return Ok(());
        }
        self.authorize_for(&current_user_sid()?)
    }
}

fn machine_command(command: &str) -> bool {
    let executable = command.split_whitespace().next().unwrap_or("");
    matches!(executable, "bcdedit" | "powercfg")
        && command
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '/' | '-' | '_' | '{' | '}'))
}

fn default_completed() -> bool {
    true
}
fn default_all_attempted() -> usize {
    usize::MAX
}

fn journal_path() -> Result<PathBuf, String> {
    Ok(state_dir()?.join("journal.json"))
}

pub fn load_journal() -> Result<Vec<JournalEntry>, String> {
    load_journal_at(&journal_path()?)
}

/// Lookup view only. Persistence always uses the complete machine journal.
pub(crate) fn load_current_journal() -> Result<Vec<JournalEntry>, String> {
    let sid = current_user_sid()?;
    Ok(load_journal()?
        .into_iter()
        .filter(|e| e.visible_to(&sid))
        .collect())
}

pub(crate) fn load_journal_at(p: &Path) -> Result<Vec<JournalEntry>, String> {
    if !p.exists() {
        return Ok(Vec::new());
    }
    // A broken or unreadable journal must never be silently replaced by an
    // empty one: the next save would destroy the recovery history.
    let s = fs::read_to_string(p).map_err(|e| format!("journal read: {e}"))?;
    serde_json::from_str(&s).map_err(|e| format!("journal parse: {e}"))
}

pub fn save_journal(j: &[JournalEntry]) -> Result<(), String> {
    save_journal_at(&journal_path()?, j)
}

pub(crate) fn save_journal_at(p: &Path, j: &[JournalEntry]) -> Result<(), String> {
    let tmp = p.with_extension("json.tmp");
    fs::write(
        &tmp,
        serde_json::to_string_pretty(j).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(&tmp, p).map_err(|e| e.to_string()) // atomic-ish swap
}

/// Serializes every journal read-modify-write pair (apply, revert, undo,
/// appends). Without this, two near-simultaneous commands could interleave
/// load→modify→save and silently drop entries.
pub fn with_journal<R>(
    f: impl FnOnce(&mut Vec<JournalEntry>) -> Result<R, String>,
) -> Result<R, String> {
    let _g = JOURNAL_LOCK
        .lock()
        .map_err(|e| format!("journal lock: {e}"))?;
    let _file = crate::transaction::lock_at(&state_dir()?.join("journal.lock"))?;
    let mut j = load_journal()?;
    let r = f(&mut j);
    save_journal(&j)?;
    r
}

/// Appends an entry and returns the ACTUAL stored id: collisions (two applies
/// of the same tweak within one second) get a numeric suffix so every entry
/// keeps an unambiguous restore token. The journal is pruned on append so it
/// stays bounded: beyond 500 entries the oldest already-reverted ones are
/// dropped first; entries with undo state are never dropped.
pub fn append_entry(mut entry: JournalEntry) -> Result<String, String> {
    let mut session = crate::recovery::current_session(&entry.tweak_name);
    let sid = current_user_sid()?;
    session.user_sid = Some(sid.clone());
    entry.session = Some(session);
    with_journal(|j| {
        for previous in j.iter().filter(|e| {
            e.tweak_id == entry.tweak_id
                && !e.reverted
                && (e.completed || e.attempted > 0)
                && e.visible_to(&sid)
        }) {
            previous.authorize_for(&sid)?;
        }
        let mut id = entry.id.clone();
        let mut n = 1;
        while j.iter().any(|e| e.id == id) {
            n += 1;
            id = format!("{}-{n}", entry.id);
        }
        let mut owned = entry;
        owned.id = id.clone();
        j.push(owned);

        const MAX_ENTRIES: usize = 500;
        if j.len() > MAX_ENTRIES {
            // Oldest-first, but only fully reverted AND completed entries are
            // expendable; open undo state always survives.
            let mut reverted_idx: Vec<usize> = j
                .iter()
                .enumerate()
                .filter(|(_, e)| e.reverted && e.completed)
                .map(|(i, _)| i)
                .collect();
            reverted_idx.sort_unstable();
            let excess = j.len() - MAX_ENTRIES;
            let drop: std::collections::HashSet<usize> =
                reverted_idx.into_iter().take(excess).collect();
            if drop.len() == excess {
                let mut i = 0;
                j.retain(|_| {
                    let keep = !drop.contains(&i);
                    i += 1;
                    keep
                });
            }
        }
        Ok(id)
    })
}

/// File-name prefix of the `.reg` backups of one key.
fn backup_prefix(root: &str, path: &str) -> String {
    format!("{root}_{}_", path.replace(['\\', '/'], "_"))
}

/// True for `<prefix><YYYYMMDD-HHMMSS>.reg` of exactly this key. A plain
/// prefix match also hit backups of subkeys (`Key\Sub` → `Key_Sub_…`), and
/// force-revert then imported the wrong key.
#[cfg(test)]
fn is_backup_of(file_name: &str, root: &str, path: &str) -> bool {
    file_name
        .strip_prefix(&backup_prefix(root, path))
        .and_then(|rest| rest.strip_suffix(".reg"))
        .is_some_and(|ts| {
            let b = ts.as_bytes();
            b.len() == 15
                && b[8] == b'-'
                && b.iter()
                    .enumerate()
                    .all(|(i, c)| i == 8 || c.is_ascii_digit())
        })
}

/// Writes a file in the user-writable data folder (`app_data_dir`). This
/// process may be elevated while any process of the user can change that
/// folder: a junction in the path or a link at the file name would redirect
/// a plain `fs::write` to a file of their choice. Links in the path are
/// refused; the content goes to a new temp file that then replaces the
/// target by rename, which swaps the directory entry instead of following a
/// planted link or hard link.
pub fn write_user_file(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    if crate::diskanalyzer::has_reparse_ancestor(path) {
        return Err(format!(
            "refusing to write {}: a folder in the path is a link",
            path.display()
        ));
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp); // a stale temp file or link, never followed
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(content))
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// Export a registry key with reg.exe before touching it. Returns backup path.
pub fn backup_registry_key(root: &str, path: &str) -> Result<String, String> {
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dir = state_dir()?.join("backups");
    fs::create_dir_all(&dir).map_err(|e| format!("creating backup folder: {e}"))?;
    let file = dir.join(format!("{}{ts}.reg", backup_prefix(root, path)));
    let full = format!("{root}\\{path}");
    ps::exec("reg.exe", &["export", &full, &file.to_string_lossy(), "/y"])?;
    Ok(file.to_string_lossy().into_owned())
}

/// Create a System Restore point. Requires admin; Windows throttles creation
/// to one per 24h by default, surface that as a warning, not a failure.
#[derive(Debug, PartialEq, Eq)]
enum RestorePointOutcome {
    Created { sequence_number: u32 },
    CoveredByRecent { sequence_number: u32 },
    Missing,
}

struct RestorePointObservation {
    before_sequence: Option<u32>,
    after_sequence: Option<u32>,
    after_description: Option<String>,
    recent_point_exists: bool,
}

fn classify_restore_point(
    observation: &RestorePointObservation,
    description: &str,
) -> RestorePointOutcome {
    match observation.after_sequence {
        Some(sequence_number)
            if Some(sequence_number) != observation.before_sequence
                && observation.after_description.as_deref() == Some(description) =>
        {
            RestorePointOutcome::Created { sequence_number }
        }
        Some(sequence_number)
            if Some(sequence_number) == observation.before_sequence
                && observation.recent_point_exists =>
        {
            RestorePointOutcome::CoveredByRecent { sequence_number }
        }
        _ => RestorePointOutcome::Missing,
    }
}

fn newest_restore_point() -> Result<(Option<u32>, Option<String>, bool), String> {
    let value = ps::run_json(
        "$p = Get-ComputerRestorePoint -ErrorAction Stop | Sort-Object SequenceNumber -Descending | Select-Object -First 1; \
         if ($p) { \
           $recent = try { [Management.ManagementDateTimeConverter]::ToDateTime($p.CreationTime) -ge (Get-Date).AddHours(-24) } catch { $false }; \
           [PSCustomObject]@{ sequence = [uint32]$p.SequenceNumber; description = [string]$p.Description; recent = [bool]$recent } \
         } else { [PSCustomObject]@{ sequence = $null; description = $null; recent = $false } }",
    )?;
    let sequence = value["sequence"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok());
    let description = value["description"].as_str().map(str::to_owned);
    let recent = value["recent"].as_bool().unwrap_or(false);
    Ok((sequence, description, recent))
}

pub fn create_restore_point(description: &str) -> Result<String, String> {
    if !ps::is_admin() {
        return Err(
            "Administrator rights required for restore points. Restart the app as admin.".into(),
        );
    }
    let before_sequence = newest_restore_point()?.0;
    // PowerShell doubles '' inside single-quoted strings; stripping changed
    // the user's description text.
    let desc = ps::escape_single(description);
    let result = ps::run(&format!(
        "Checkpoint-Computer -Description '{desc}' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop; 'OK'"
    ));
    if let Err(e) = &result {
        if !e.contains("1440") && !e.to_lowercase().contains("already been created") {
            return Err(e.clone());
        }
    }
    let (after_sequence, after_description, recent_point_exists) = newest_restore_point()?;
    let observation = RestorePointObservation {
        before_sequence,
        after_sequence,
        after_description,
        recent_point_exists,
    };
    match classify_restore_point(&observation, description) {
        RestorePointOutcome::Created { .. } => Ok("Restore point created.".into()),
        RestorePointOutcome::CoveredByRecent { .. } => Ok(
            "Windows limits restore points to one per 24h; an existing recent point covers you."
                .into(),
        ),
        RestorePointOutcome::Missing => {
            Err("Windows did not create a restore point, and no recent point was found.".into())
        }
    }
}

pub fn list_restore_points() -> serde_json::Value {
    match ps::run_json("Get-ComputerRestorePoint -ErrorAction Stop | Select-Object SequenceNumber,Description,RestorePointType,CreationTime") {
        // No restore points: no output, which parses as null.
        Ok(serde_json::Value::Null) => serde_json::json!([]),
        Ok(v) => v,
        Err(e) => serde_json::json!({ "error": e.trim() }),
    }
}

/// Delete a restore point by sequence number.
///
/// Uses SRRemoveRestorePoint for the selected sequence, never a shadow-copy
/// age heuristic or a nonexistent WMI deletion method.
pub fn delete_restore_point(sequence_number: u32) -> Result<String, String> {
    if !ps::is_admin() {
        return Err("Administrator rights required.".into());
    }
    let script = format!(
        r#"
$rp = Get-ComputerRestorePoint | Where-Object {{ $_.SequenceNumber -eq {sequence_number} }}
if (-not $rp) {{ throw "Restore point {sequence_number} not found" }}
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class RestorePointNative {{
    [DllImport("srclient.dll", ExactSpelling = true)]
    public static extern uint SRRemoveRestorePoint(uint sequence);
}}
'@
$result = [RestorePointNative]::SRRemoveRestorePoint({sequence_number})
if ($result -ne 0) {{ throw "SRRemoveRestorePoint failed (code $result)" }}
"Deleted restore point {sequence_number}"
"#
    );
    ps::run(&script).map(|s| s.trim().to_string())
}

/// Open Windows System Restore UI (rstrui.exe) for interactive restore.
pub fn launch_rstrui() -> Result<String, String> {
    std::process::Command::new(
        std::path::Path::new(&ps::windows_dir())
            .join("System32")
            .join("rstrui.exe"),
    )
    .spawn()
    .map(|_| "Opened System Restore".into())
    .map_err(|e| format!("System Restore: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn failed_state_lookup_is_retryable() {
        let cache = std::sync::OnceLock::new();
        assert!(super::cached_dir(&cache, || Err("timeout".into())).is_err());
        assert!(super::cached_dir(&cache, || Ok("secure".into())).is_ok());
        assert!(super::cached_dir(&cache, || panic!()).is_ok());
    }

    use super::{classify_restore_point, RestorePointObservation, RestorePointOutcome};

    #[test]
    fn user_files_are_replaced_not_appended() {
        let dir = std::env::temp_dir().join(format!("adho-userfile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bench_history.json");
        super::write_user_file(&f, b"first").unwrap();
        super::write_user_file(&f, b"2").unwrap();
        let content = std::fs::read_to_string(&f).unwrap();
        let leftovers = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(content, "2");
        assert_eq!(leftovers, 1, "temp file left behind");
    }

    #[test]
    fn backups_match_their_own_key_only() {
        let key = r"SOFTWARE\Policies\Microsoft\Windows\Windows Search";
        let own = "HKLM_SOFTWARE_Policies_Microsoft_Windows_Windows Search_20261024-101500.reg";
        assert!(super::is_backup_of(own, "HKLM", key));
        // Subkey backup shares the prefix.
        assert!(!super::is_backup_of(
            "HKLM_SOFTWARE_Policies_Microsoft_Windows_Windows Search_Sub_20261024-101500.reg",
            "HKLM",
            key
        ));
        assert!(!super::is_backup_of(own, "HKCU", key));
        assert!(!super::is_backup_of(
            "HKLM_SOFTWARE_Policies_Microsoft_Windows_Windows Search_20261024-101500.txt",
            "HKLM",
            key
        ));
        // The name written by backup_registry_key is recognised.
        let written = format!("{}20261024-101500.reg", super::backup_prefix("HKLM", key));
        assert!(super::is_backup_of(&written, "HKLM", key));
    }

    #[test]
    fn classifies_created_restore_point_when_matching_sequence_changes() {
        let observation = RestorePointObservation {
            before_sequence: Some(41),
            after_sequence: Some(42),
            after_description: Some("AD HyperOptimize".into()),
            recent_point_exists: true,
        };

        let outcome = classify_restore_point(&observation, "AD HyperOptimize");

        assert_eq!(
            outcome,
            RestorePointOutcome::Created {
                sequence_number: 42
            }
        );
    }

    #[test]
    fn classifies_first_matching_restore_point_as_created() {
        let observation = RestorePointObservation {
            before_sequence: None,
            after_sequence: Some(1),
            after_description: Some("AD HyperOptimize".into()),
            recent_point_exists: true,
        };

        let outcome = classify_restore_point(&observation, "AD HyperOptimize");

        assert_eq!(outcome, RestorePointOutcome::Created { sequence_number: 1 });
    }

    #[test]
    fn classifies_unchanged_recent_restore_point_as_throttled() {
        let observation = RestorePointObservation {
            before_sequence: Some(42),
            after_sequence: Some(42),
            after_description: Some("Windows Update".into()),
            recent_point_exists: true,
        };

        let outcome = classify_restore_point(&observation, "AD HyperOptimize");

        assert_eq!(
            outcome,
            RestorePointOutcome::CoveredByRecent {
                sequence_number: 42
            }
        );
    }

    #[test]
    fn classifies_unchanged_stale_restore_point_as_missing() {
        let observation = RestorePointObservation {
            before_sequence: Some(42),
            after_sequence: Some(42),
            after_description: Some("Old restore point".into()),
            recent_point_exists: false,
        };

        let outcome = classify_restore_point(&observation, "AD HyperOptimize");

        assert_eq!(outcome, RestorePointOutcome::Missing);
    }

    #[test]
    fn rejects_sequence_change_from_unrelated_restore_point() {
        let observation = RestorePointObservation {
            before_sequence: Some(42),
            after_sequence: Some(43),
            after_description: Some("Another application".into()),
            recent_point_exists: true,
        };

        let outcome = classify_restore_point(&observation, "AD HyperOptimize");

        assert_eq!(outcome, RestorePointOutcome::Missing);
    }
    #[test]
    fn recovery_ownership_is_user_specific_but_machine_state_is_shared() {
        let mut entry: super::JournalEntry = serde_json::from_value(serde_json::json!({
            "id":"a", "tweak_id":"same", "tweak_name":"test", "time":"now",
            "items":[{"kind":"Registry","root":"HKCU","path":"test","name":"value","prev":null,"new":{"t":"Dword","v":1}}],
            "reverted":false, "backup_files":[]
        })).unwrap();
        assert!(entry.authorize_for("A").is_err());
        assert!(
            entry.visible_to("A"),
            "legacy records must not silently lose their baseline"
        );
        let mut session = crate::recovery::current_session("test");
        session.user_sid = Some("A".into());
        entry.session = Some(session);
        assert!(entry.authorize_for("A").is_ok());
        assert!(entry.authorize_for("B").is_err());
        assert!(!entry.visible_to("B"));
        if let super::ChangeItem::Registry { root, .. } = &mut entry.items[0] {
            *root = "HKLM".into();
        }
        assert!(entry.authorize_for("B").is_ok());
        entry.session = None;
        assert!(
            entry.authorize_for("B").is_ok(),
            "legacy machine-only records remain reversible"
        );
        entry.items.push(super::ChangeItem::Command {
            applied: "bcdedit /set {current} testsigning off".into(),
            revert: "bcdedit /set {current} testsigning on".into(),
        });
        assert!(entry.authorize_for("B").is_ok());
        assert!(!super::machine_command("powercfg /h off; reg add HKCU"));
        entry.items.push(super::ChangeItem::Command {
            applied: "opaque".into(),
            revert: "opaque".into(),
        });
        assert!(
            entry.authorize_for("B").is_err(),
            "opaque commands cannot be assumed machine-only"
        );
        entry.session = Some(crate::recovery::Session {
            id: "session".into(),
            label: "test".into(),
            user_sid: Some("A".into()),
        });
        assert!(
            entry.visible_to("B"),
            "foreign machine state must block default-reset fallback"
        );
        assert!(entry.authorize_for("B").is_err());
    }
}
