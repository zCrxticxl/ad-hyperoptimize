//! Optional, memory-only trace of commands launched through the process bridge.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_ENTRIES: usize = 64;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub started_at: u64,
    pub command: String,
    pub status: String,
    pub pid: Option<u32>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Default)]
struct Store {
    enabled: bool,
    sequence: u64,
    entries: VecDeque<Entry>,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

fn bounded(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_owned();
    }
    let mut end = limit;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} … [truncated]", &value[..end])
}

impl Store {
    fn trim(&mut self) {
        while self.entries.len() > MAX_ENTRIES
            || serde_json::to_vec(&self.entries).map_or(MAX_BYTES + 1, |v| v.len()) > MAX_BYTES
        {
            if self.entries.pop_front().is_none() {
                break;
            }
        }
    }
}

pub fn enabled() -> bool {
    store().lock().is_ok_and(|s| s.enabled)
}

pub fn configure(enabled: bool) -> Result<(), String> {
    let mut state = store().lock().map_err(|e| e.to_string())?;
    state.enabled = enabled;
    if !enabled {
        state.entries.clear();
    }
    Ok(())
}

pub fn snapshot() -> Result<Vec<Entry>, String> {
    Ok(store()
        .lock()
        .map_err(|e| e.to_string())?
        .entries
        .iter()
        .cloned()
        .collect())
}

pub struct Trace {
    id: Option<String>,
    start: Instant,
}

impl Trace {
    pub fn begin(command: &Command) -> Self {
        let start = Instant::now();
        let id = store().lock().ok().and_then(|mut s| {
            if !s.enabled {
                return None;
            }
            s.sequence += 1;
            let id = format!("process-{}-{}", std::process::id(), s.sequence);
            // Numbered arguments keep their boundaries while scripts retain
            // real line breaks. This is not a reconstructed shell command.
            let command = bounded(
                &format!(
                    "{}\n{}",
                    command.get_program().to_string_lossy(),
                    command
                        .get_args()
                        .enumerate()
                        .map(|(i, arg)| format!("arg[{i}]: {}", arg.to_string_lossy()))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                16 * 1024,
            );
            s.entries.push_back(Entry {
                id: id.clone(),
                started_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                command,
                status: "starting".into(),
                pid: None,
                exit_code: None,
                duration_ms: None,
                error: None,
            });
            s.trim();
            Some(id)
        });
        Self { id, start }
    }

    fn update(&self, update: impl FnOnce(&mut Entry)) {
        if let Ok(mut state) = store().lock() {
            if let Some(entry) = state
                .entries
                .iter_mut()
                .find(|e| Some(&e.id) == self.id.as_ref())
            {
                update(entry);
            }
            state.trim();
        }
    }

    pub fn spawned(&self, pid: u32) {
        self.update(|e| {
            e.pid = Some(pid);
            e.status = "running".into();
        });
    }

    pub fn finish(&self, result: &Result<(std::process::ExitStatus, String, String), String>) {
        self.update(|entry| {
            entry.duration_ms = Some(self.start.elapsed().as_millis() as u64);
            match result {
                Ok((status, _, _)) => {
                    entry.status = if status.success() { "exited" } else { "failed" }.into();
                    entry.exit_code = status.code();
                }
                Err(error) => {
                    entry.status = "failed".into();
                    entry.error = Some(bounded(error, 2048));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn real_process_trace_records_script_pid_exit_and_spawn_failure() {
        configure(true).unwrap();
        let result = crate::ps::run("'activity-trace-fixture-42'");
        assert!(result.unwrap().contains("activity-trace-fixture-42"));
        let entries = snapshot().unwrap();
        let entry = entries
            .iter()
            .find(|e| e.command.contains("activity-trace-fixture-42"))
            .unwrap();
        assert!(entry.command.contains("-Command"));
        assert!(entry.pid.is_some());
        assert_eq!(entry.exit_code, Some(0));
        assert_eq!(entry.status, "exited");
        assert!(entry.duration_ms.is_some());
        let missing =
            std::env::temp_dir().join(format!("adho-no-executable-{}.exe", rand::random::<u64>()));
        assert!(crate::ps::exec(missing.to_str().unwrap(), &[]).is_err());
        let entries = snapshot().unwrap();
        let entry = entries
            .iter()
            .find(|e| {
                e.command
                    .contains(missing.file_name().unwrap().to_str().unwrap())
            })
            .unwrap();
        assert_eq!(entry.status, "failed");
        assert!(entry.pid.is_none());
        assert!(entry.error.is_some());
        configure(false).unwrap();
        assert!(snapshot().unwrap().is_empty());
    }

    #[test]
    fn retention_is_bounded_by_serialized_bytes_and_count() {
        let mut store = Store::default();
        for i in 0..200 {
            store.entries.push_back(Entry {
                id: i.to_string(),
                started_at: 0,
                command: "\0".repeat(16000),
                status: "running".into(),
                pid: None,
                exit_code: None,
                duration_ms: None,
                error: None,
            });
            store.trim();
        }
        assert!(store.entries.len() <= MAX_ENTRIES);
        assert!(serde_json::to_vec(&store.entries).unwrap().len() <= MAX_BYTES);
        assert_eq!(store.entries.back().unwrap().id, "199");
        assert!(bounded("ü日本語".repeat(100).as_str(), 17).ends_with("[truncated]"));
    }
}
