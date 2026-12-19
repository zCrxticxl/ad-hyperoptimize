use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Component, Path, Prefix};
use std::sync::{Arc, Mutex};

pub fn local_path(text: &str) -> Result<&Path, String> {
    let path = Path::new(text);
    if path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && !text.get(2..).unwrap_or_default().contains(':')
        && !text
            .contains(|c: char| c.is_control() || matches!(c, '"' | '*' | '?' | '<' | '>' | '|'))
        && !crate::diskanalyzer::has_reparse_ancestor(path)
    {
        Ok(path)
    } else {
        Err("Select an absolute local path without links or device names.".into())
    }
}

#[cfg(windows)]
pub fn lockers(text: &str) -> Result<Value, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::RestartManager::*;
    struct Session(u32);
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe { RmEndSession(self.0) };
        }
    }
    let path = local_path(text)?;
    if !path.is_file() {
        return Err("Select an existing file.".into());
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
    let mut handle = 0;
    let check = |code| {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(code as i32).to_string())
        }
    };
    // The session owns no process handles. Only query affected applications.
    unsafe {
        check(RmStartSession(&mut handle, 0, key.as_mut_ptr()))?;
        let session = Session(handle);
        check(RmRegisterResources(
            session.0,
            1,
            &wide.as_ptr(),
            0,
            null(),
            0,
            null(),
        ))?;
        let mut rows: Vec<RM_PROCESS_INFO> = Vec::new();
        for _ in 0..5 {
            let (mut count, mut needed, mut reasons) = (rows.len() as u32, 0, 0);
            let ptr = if rows.is_empty() {
                null_mut()
            } else {
                rows.as_mut_ptr()
            };
            let code = RmGetList(session.0, &mut needed, &mut count, ptr, &mut reasons);
            if code == ERROR_MORE_DATA && needed <= 16384 {
                rows.resize_with(needed as usize, Default::default);
                continue;
            }
            check(code)?;
            rows.truncate(count as usize);
            return Ok(json!(rows
                .iter()
                .map(|r| {
                    let name = String::from_utf16_lossy(
                        r.strAppName.split(|&c| c == 0).next().unwrap_or_default(),
                    );
                    json!({"pid":r.Process.dwProcessId,"name":name})
                })
                .collect::<Vec<_>>()));
        }
    }
    Err("The process list changed repeatedly. Scan again.".into())
}

#[derive(Default)]
struct Events {
    rows: VecDeque<Value>,
    dropped: usize,
}
impl Events {
    fn push(&mut self, kind: &str, paths: &[std::path::PathBuf], message: Option<String>) {
        if self.rows.len() == 500 {
            self.rows.pop_front();
            self.dropped += 1;
        }
        self.rows.push_back(json!({"time":chrono::Local::now().to_rfc3339(),"kind":kind,"paths":paths,"message":message}));
    }
}
struct Subscription {
    id: u64,
    _watcher: RecommendedWatcher,
    events: Arc<Mutex<Events>>,
}
static WATCH: Mutex<Option<Subscription>> = Mutex::new(None);

pub fn start(path: &str) -> Result<String, String> {
    let path = local_path(path)?;
    if !path.is_dir() {
        return Err("Select an existing directory.".into());
    }
    let mut slot = WATCH.lock().map_err(|e| e.to_string())?;
    let events = Arc::new(Mutex::new(Events::default()));
    let capture = events.clone();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        let Ok(mut log) = capture.lock() else { return };
        match result {
            Ok(event) if event.need_rescan() => log.push(
                "overflow",
                &[],
                Some("Windows lost events; the list is incomplete.".into()),
            ),
            Ok(event) => {
                let kind = match event.kind {
                    EventKind::Create(_) => "create",
                    EventKind::Modify(notify::event::ModifyKind::Name(
                        notify::event::RenameMode::From,
                    )) => "rename-from",
                    EventKind::Modify(notify::event::ModifyKind::Name(
                        notify::event::RenameMode::To,
                    )) => "rename-to",
                    EventKind::Modify(notify::event::ModifyKind::Name(_)) => "rename",
                    EventKind::Modify(_) => "modify",
                    EventKind::Remove(_) => "remove",
                    _ => return,
                };
                log.push(kind, &event.paths, None)
            }
            Err(e) => log.push("error", &[], Some(e.to_string())),
        }
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(path, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
    let id = rand::random();
    *slot = Some(Subscription {
        id,
        _watcher: watcher,
        events,
    });
    Ok(id.to_string())
}

pub fn snapshot(id: &str) -> Result<Value, String> {
    let slot = WATCH.lock().map_err(|e| e.to_string())?;
    let active = slot
        .as_ref()
        .filter(|s| Some(s.id) == id.parse().ok())
        .ok_or("Watch ended.")?;
    let events = active.events.lock().map_err(|e| e.to_string())?;
    Ok(json!({"rows":events.rows,"dropped":events.dropped}))
}
pub fn stop(id: &str) -> Result<Option<Value>, String> {
    let mut slot = WATCH.lock().map_err(|e| e.to_string())?;
    if let Some(sub) = slot.take_if(|s| Some(s.id) == id.parse().ok()) {
        drop(sub._watcher);
        let events = sub.events.lock().map_err(|e| e.to_string())?;
        return Ok(Some(json!({"rows":events.rows,"dropped":events.dropped})));
    }
    Ok(None)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn watches_real_temp_file_and_ignores_stale_stop() {
        let dir = std::env::temp_dir().join(format!("ad-watch-{}", rand::random::<u64>()));
        std::fs::create_dir(&dir).unwrap();
        let old = start(dir.to_str().unwrap()).unwrap();
        let id = start(dir.to_str().unwrap()).unwrap();
        assert!(stop(&old).unwrap().is_none());
        let file = dir.join("sample.txt");
        std::fs::write(&file, b"sample").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let observed = loop {
            if snapshot(&id).unwrap()["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["kind"] == "create" && r["paths"][0] == file.to_string_lossy().as_ref())
            {
                break true;
            }
            if std::time::Instant::now() >= end {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        };
        let last = stop(&id)
            .unwrap()
            .expect("active watch has a final snapshot");
        assert!(last["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "create"));
        assert!(snapshot(&id).is_err());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(observed, "Windows did not report the temporary file");
    }
    #[test]
    fn restart_manager_queries_running_test_image() {
        let rows = lockers(std::env::current_exe().unwrap().to_str().unwrap()).unwrap();
        assert!(rows
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["pid"] == std::process::id()));
    }
}
