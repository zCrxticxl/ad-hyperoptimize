use crate::{optregistry, tweaks};
use serde::Deserialize;
use std::collections::HashSet;
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    version: u8,
    apply: Vec<String>,
}

fn parse(text: &str) -> Result<Vec<String>, String> {
    let plan: Template =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let catalog = tweaks::catalog();
    let mut seen = HashSet::new();
    if plan.version != 1 || plan.apply.is_empty() || plan.apply.len() > 128 {
        return Err("Expected version 1 and 1 to 128 catalog IDs in apply.".into());
    }
    for id in &plan.apply {
        if !seen.insert(id) || optregistry::is_retired(id) || !catalog.iter().any(|t| t.id == id) {
            return Err(format!("Duplicate, retired or unknown tweak: {id}"));
        }
    }
    Ok(plan.apply)
}

fn execute(path: &str, apply: bool) -> Result<(), String> {
    let mut text = String::new();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Expected a JSON file.".into());
    }
    file.take(65537)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 65536 {
        return Err("Template exceeds 64 KiB.".into());
    }
    let ids = parse(&text)?;
    if !apply {
        println!("{}", serde_json::json!({"valid":true,"apply":ids}));
        return Ok(());
    }
    if !crate::ps::is_admin() {
        return Err("Run --config from an administrator terminal. No changes were made.".into());
    }
    let guard = tweaks::engine_guard()?;
    for id in ids {
        let result = tweaks::apply_locked(&id, &guard)
            .map_err(|e| format!("{id}: {e}. Stopped; previous changes are in Reports."))?;
        println!("{}", serde_json::json!({"id":id,"result":result}));
    }
    Ok(())
}
pub fn dispatch(args: &[String]) -> Option<i32> {
    if !matches!(
        args.first().map(String::as_str),
        Some("--list-tweaks" | "--config" | "--check-config")
    ) {
        return None;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE,
        };
        use windows_sys::Win32::System::Console::*;
        // GUI-subsystem binaries have no console by default. Keep explicitly
        // redirected stdout/stderr intact when attaching to the caller.
        let streams = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| {
            let handle = GetStdHandle(id);
            (
                id,
                handle,
                matches!(GetFileType(handle), FILE_TYPE_PIPE | FILE_TYPE_DISK),
            )
        });
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            for (id, handle, redirected) in streams {
                if redirected {
                    SetStdHandle(id, handle);
                }
            }
        }
    }
    match args.first().map(String::as_str) {
        Some("--list-tweaks") => {
            println!(
                "{}",
                serde_json::json!(tweaks::catalog()
                    .iter()
                    .filter(|t| !optregistry::is_retired(t.id))
                    .map(|t| (t.id, t.name))
                    .collect::<Vec<_>>())
            );
            Some(0)
        }
        Some("--config" | "--check-config") => {
            let result = if args.len() == 2 {
                execute(&args[1], args[0] == "--config")
            } else {
                Err("Expected exactly one JSON file.".into())
            };
            Some(match result {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_entire_plan_before_apply() {
        assert!(parse(r#"{"version":1,"apply":["rtc_utc","repair_cmd"]}"#).is_ok());
        for bad in [
            r#"{"version":1,"apply":["rtc_utc","rtc_utc"]}"#,
            r#"{"version":1,"apply":["bad"]}"#,
            r#"{"version":1,"apply":["rtc_utc"],"command":"calc"}"#,
        ] {
            assert!(parse(bad).is_err());
        }
    }
}
