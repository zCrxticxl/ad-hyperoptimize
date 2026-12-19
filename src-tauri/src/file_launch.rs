use crate::{diskanalyzer, file_tools, ps, safety, tweaks};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Record {
    name: String,
    target: String,
    identity: String,
}

fn target(text: &str) -> Result<String, String> {
    let path = file_tools::local_path(text)?;
    if diskanalyzer::is_protected(path)
        || !path.is_file()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err(
            "Select a personal executable outside protected Windows and application directories."
                .into(),
        );
    }
    let canonical = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    if std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| e.to_string())?
        == canonical
    {
        return Err("AD HyperOptimize must remain available for undo.".into());
    }
    diskanalyzer::strip_verbatim_prefix(&canonical).ok_or("Expected a local drive.".into())
}
fn permission(mode: &str, file: &str, identity: &str) -> Result<String, String> {
    ps::run(&format!(
        "$mode={};$target={};$expected={}\n{}",
        ps::quote_single(mode),
        ps::quote_single(file),
        ps::quote_single(identity),
        include_str!("file_launch.ps1")
    ))
    .map(|s| s.trim().into())
}
fn root() -> Result<PathBuf, String> {
    Ok(safety::state_dir()?.join(format!("launch-{}", safety::current_user_sid()?)))
}
fn read(path: &Path) -> Result<Record, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
pub fn block(name: &str, text: &str) -> Result<String, String> {
    if !ps::is_admin() {
        return Err("Use an administrator window to save a protected recovery record.".into());
    }
    let _guard = tweaks::engine_guard()?;
    let file = target(text)?;
    let identity = permission("inspect", &file, "")?;
    let dir = root()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|s| s == "json") && read(&path)?.identity == identity {
            return Err("A recovery record for this file already exists.".into());
        }
    }
    let id = rand::random::<u64>().to_string();
    let path = dir.join(format!("{id}.json"));
    let data = serde_json::to_vec(&Record {
        name: name.into(),
        target: file.clone(),
        identity: identity.clone(),
    })
    .map_err(|e| e.to_string())?;
    safety::write_user_file(&path, &data)?;
    permission("block", &file, &identity)
        .map_err(|e| format!("{e}; the recovery record remains available under Explorer."))?;
    Ok(id)
}
pub fn restore(id: &str, moved: Option<&str>) -> Result<(), String> {
    if !ps::is_admin() {
        return Err("Administrator rights required.".into());
    }
    let id = id.parse::<u64>().map_err(|_| "Invalid recovery ID.")?;
    let _guard = tweaks::engine_guard()?;
    let path = root()?.join(format!("{id}.json"));
    let record = read(&path)?;
    // Admission restrictions apply to new blocks. A renamed file can still
    // be released: the opened handle must match the captured ID and owner.
    let path_on_disk = file_tools::local_path(moved.unwrap_or(&record.target))?;
    let canonical = std::fs::canonicalize(path_on_disk).map_err(|e| e.to_string())?;
    let name = diskanalyzer::strip_verbatim_prefix(&canonical).ok_or("Expected a local drive.")?;
    permission("restore", &name, &record.identity)?;
    std::fs::remove_file(path).map_err(|e| e.to_string())
}
pub fn list() -> Result<Vec<Value>, String> {
    let files = match std::fs::read_dir(root()?) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut records = vec![];
    for file in files {
        let path = file.map_err(|e| e.to_string())?.path();
        if path.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let record = read(&path)?;
        records.push(json!({"id":path.file_stem().and_then(|s|s.to_str()),"name":record.name,"target":record.target,"fileBlock":true}));
    }
    Ok(records)
}
