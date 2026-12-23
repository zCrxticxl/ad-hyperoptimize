use crate::safety::{ChangeItem, RegVal};
use crate::{file_tools, safety, tweaks};
use serde_json::{json, Value};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const MENU: &str = r"Software\Classes\DesktopBackground\Shell\ADHyper.";
const ALIASES: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\ho-";
const BLOCKS: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\DisallowRun";

pub fn owned_value(path: &str, name: &str) -> bool {
    (path.starts_with(MENU)
        && (name == "MUIVerb" || (name.is_empty() && path.ends_with(r"\command"))))
        || (path.starts_with(ALIASES) && name.is_empty())
        || (path == BLOCKS && name.starts_with("ADHyper."))
}

fn slug(raw: &str) -> Result<String, String> {
    if raw.is_empty()
        || raw.len() > 48
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Use 1 to 48 letters, digits, hyphens or underscores for the name.".into());
    }
    Ok(raw.to_ascii_lowercase())
}
fn executable(target: &str) -> Result<&std::path::Path, String> {
    let path = file_tools::local_path(target)?;
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("Select an existing .exe file.".into());
    }
    Ok(path)
}

fn menu_command(target: &str) -> Result<String, String> {
    let explorer = format!(r#""{}\explorer.exe""#, crate::ps::windows_dir());
    if target.contains(['%', '"']) || target.chars().any(char::is_control) {
        return Err("Target contains an Explorer placeholder or quote.".into());
    }
    if target.starts_with("https://") || target.starts_with("http://") {
        let url = tauri::Url::parse(target).map_err(|e| e.to_string())?;
        if !url.has_host() || !url.username().is_empty() || url.password().is_some() {
            return Err("Enter a web URL without credentials.".into());
        }
        return Ok(format!(r#"{explorer} "{}""#, url.as_str()));
    }
    let path = file_tools::local_path(target)?;
    if path.is_dir() {
        // A trailing backslash would escape the closing command-line quote.
        return Ok(format!(
            r#"{explorer} "{}\.""#,
            target.trim_end_matches(['\\', '/'])
        ));
    }
    executable(target)?;
    Ok(format!(r#""{target}""#))
}

pub fn create(kind: &str, name: &str, target: &str) -> Result<String, String> {
    let id = slug(name)?;
    if kind == "file" {
        return crate::file_launch::block(name, target);
    }
    let rule_id = format!("shell:{kind}:{id}");
    let _guard = tweaks::engine_guard()?;
    let journal = safety::load_current_journal()?;
    if journal.iter().any(|e| !e.reverted && e.tweak_id == rule_id) {
        return Err("A rule already uses this name.".into());
    }
    let mut values = Vec::new();
    match kind {
        "menu" => {
            let path = format!("{MENU}{id}");
            values.push((
                format!(r"{path}\command"),
                String::new(),
                menu_command(target)?,
            ));
            values.push((path, "MUIVerb".into(), name.to_owned()));
        }
        "run" => {
            executable(target)?;
            values.push((format!("{ALIASES}{id}.exe"), String::new(), target.into()));
        }
        "block" => {
            let exe = executable(target)?
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("Missing executable name.")?;
            if exe.eq_ignore_ascii_case("ad-hyperoptimize.exe") {
                return Err("The app must remain available to undo this rule.".into());
            }
            values.push((BLOCKS.to_owned(), format!("ADHyper.{id}"), exe.to_owned()));
        }
        _ => return Err("Unknown rule type.".into()),
    }
    if kind != "block" {
        let parent = if kind == "menu" {
            format!("{MENU}{id}")
        } else {
            format!("{ALIASES}{id}.exe")
        };
        match RegKey::predef(HKEY_CURRENT_USER).open_subkey(parent) {
            Ok(_) => return Err("This Explorer registration already exists.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut items = Vec::new();
    for (path, name, value) in values {
        if tweaks::reg_read("HKCU", &path, &name)?.is_some() {
            return Err("A registry entry already exists; it was preserved.".into());
        }
        items.push(ChangeItem::Registry {
            root: "HKCU".into(),
            path,
            name,
            prev: None,
            new: RegVal::Str(value),
        });
    }
    crate::perftweaks::apply_journaled(&rule_id, &format!("{kind}: {name}"), items)
}

// Remove only our value and now-empty registration keys, atomically. Explorer
// displays an empty verb key even when its MUIVerb and command are absent.
pub fn undo_value(path: &str, name: &str, expected: &str) -> Result<(), String> {
    let mut prune = vec![];
    if path.starts_with(MENU) || path.starts_with(ALIASES) {
        prune.push(path);
        if let Some(parent) = path.strip_suffix(r"\command") {
            prune.push(parent);
        }
    }
    undo_below(
        &RegKey::predef(HKEY_CURRENT_USER),
        path,
        name,
        expected,
        &prune,
    )
    .map_err(|e| e.to_string())
}
fn undo_below(
    root: &RegKey,
    path: &str,
    name: &str,
    expected: &str,
    prune: &[&str],
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use winreg::{
        enums::{KEY_READ, KEY_SET_VALUE, REG_SZ},
        transaction::Transaction,
    };
    let tx = Transaction::new()?;
    match root.open_subkey_transacted_with_flags(path, &tx, KEY_READ | KEY_SET_VALUE) {
        Ok(key) => match key.get_raw_value(name) {
            Ok(value) if value.vtype == REG_SZ && value.to_string() == expected => {
                key.delete_value(name)?
            }
            Ok(_) => {
                return Err(Error::other(
                    "Explorer registration changed externally; it was preserved.",
                ))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    for candidate in prune {
        let info = match root.open_subkey_transacted(candidate, &tx) {
            Ok(key) => key.query_info()?,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if info.values == 0 && info.sub_keys == 0 {
            root.delete_subkey_transacted(candidate, &tx)?;
        }
    }
    tx.commit()
}

pub fn list() -> Result<Value, String> {
    let journal = safety::load_current_journal()?;
    let mut rules: Vec<_> = journal
        .iter()
        .filter(|e| e.tweak_id.starts_with("shell:") && !e.reverted)
        .map(|e| {
            json!({"id":e.id,"name":e.tweak_name,"target":e.items.first().and_then(|v|match v {
            ChangeItem::Registry{new:RegVal::Str(s),..}=>Some(s),_=>None})})
        })
        .collect();
    let key = RegKey::predef(HKEY_CURRENT_USER);
    rules.extend(crate::file_launch::list()?);
    let blocked = match key.open_subkey(BLOCKS) {
        Ok(k) => k
            .enum_values()
            .map(|res| res.map(|(_, v)| v.to_string()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.to_string()),
    };
    Ok(
        json!({"rules":rules,"blocked":blocked,"enabled":tweaks::reg_read("HKCU",crate::tool_policies::EXPLORER,"DisallowRun")?==Some(RegVal::Dword(1))}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_prunes_owned_empty_verb_and_preserves_foreign_values() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let base = format!(r"Software\ADHyperOptimize-Test-{}", rand::random::<u64>());
        let (root, _) = hkcu.create_subkey(&base).unwrap();
        for keep in [false, true] {
            let (key, _) = root.create_subkey(r"verb\command").unwrap();
            key.set_value("", &"owned").unwrap();
            if keep {
                key.set_value("foreign", &"keep").unwrap();
            }
            drop(key);
            undo_below(
                &root,
                r"verb\command",
                "",
                "owned",
                &[r"verb\command", "verb"],
            )
            .unwrap();
            assert_eq!(root.open_subkey("verb").is_ok(), keep);
            if keep {
                assert_eq!(
                    root.open_subkey(r"verb\command")
                        .unwrap()
                        .get_value::<String, _>("foreign")
                        .unwrap(),
                    "keep"
                );
            }
        }
        drop(root);
        hkcu.delete_subkey_all(base).unwrap();
    }
}
