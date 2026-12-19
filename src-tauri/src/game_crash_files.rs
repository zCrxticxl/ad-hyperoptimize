use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

// BugCheckCode in the fixed DUMP_HEADER32 / DUMP_HEADER64 prefix.
fn bugcheck(header: &[u8]) -> Option<u32> {
    let offset = match header.get(..8)? {
        b"PAGEPAGE" => 40,
        b"PAGEDU64" => 56,
        _ => return None,
    };
    Some(u32::from_le_bytes(
        header.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// Driver filenames present in the dump, not stack analysis or blame.
/// Kernel strings can be byte strings or little-endian UTF-16 at either alignment.
fn driver_names(bytes: &[u8]) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut collect = |data: &mut dyn Iterator<Item = u16>| {
        if names.len() >= 64 {
            return;
        }
        let mut token = Vec::new();
        let mut truncated = false;
        for ch in data.chain(std::iter::once(0)) {
            let c = u8::try_from(ch).unwrap_or(0);
            if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-') {
                if token.len() < 96 {
                    token.push(c.to_ascii_lowercase());
                } else {
                    truncated = true;
                }
            } else {
                if !truncated && token.len() > 4 && token.ends_with(b".sys") {
                    names.insert(String::from_utf8_lossy(&token).into_owned());
                    if names.len() == 64 {
                        break;
                    }
                }
                token.clear();
                truncated = false;
            }
        }
    };
    collect(&mut bytes.iter().map(|&b| u16::from(b)));
    for alignment in [0, 1] {
        let slice = bytes.get(alignment..).unwrap_or_default();
        let (pairs, _) = slice.as_chunks::<2>();
        collect(&mut pairs.iter().copied().map(u16::from_le_bytes));
    }
    names
}

pub fn dumps() -> Result<Vec<Value>, String> {
    let root = Path::new(&crate::ps::windows_dir()).join("Minidump");
    if crate::diskanalyzer::has_reparse_ancestor(&root) {
        return Err("Redirected Minidump directory".into());
    }
    let entries = match std::fs::read_dir(root) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("dmp"))
            && entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            files.push((
                entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .map_err(|e| e.to_string())?,
                path,
            ));
        }
    }
    files.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
    let mut results = Vec::new();
    for (_, path) in files.into_iter().take(20) {
        let mut bytes = Vec::new();
        let read =
            std::fs::File::open(&path).and_then(|f| f.take(1024 * 1024).read_to_end(&mut bytes));
        let code = read.as_ref().ok().and_then(|_| bugcheck(&bytes));
        let drivers = code.map(|_| driver_names(&bytes)).unwrap_or_default();
        results.push(json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),
            "code":code.map(|n|format!("0x{n:08X}")),"drivers":drivers,"error":read.err().map(|e|e.to_string())}));
    }
    Ok(results)
}

#[cfg(windows)]
pub fn mod_logs(game_path: &str) -> Result<Value, String> {
    use std::io::{Seek, SeekFrom};
    use std::os::windows::io::AsRawHandle;
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let root = Path::new(game_path);
    if !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !root.is_absolute()
        || root.components().any(|c| matches!(c, Component::ParentDir))
        || game_path.get(2..).is_none_or(|p| p.contains(':'))
        || !crate::gamestorage::installed_games()
            .iter()
            .any(|g| g.path == game_path)
        || crate::diskanalyzer::has_reparse_ancestor(root)
    {
        return Err("Select a local game directory from the library".into());
    }
    // Fixed locations only. Report counts and timestamps, never raw content
    // from files selected through a user-writable launcher manifest.
    let mut logs = Vec::new();
    for relative in [
        r"ReShade.log",
        r"UE4SS.log",
        r"ue4ss\UE4SS.log",
        r"Binaries\Win64\ReShade.log",
        r"Binaries\Win64\ue4ss\UE4SS.log",
        r"ReLimiter.log",
    ] {
        let path = root.join(relative);
        if crate::diskanalyzer::has_reparse_ancestor(&path) {
            continue;
        }
        let mut file = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        // Check the handle we actually opened before reading any bytes.
        // A junction can be replaced between the ancestor check and open.
        let mut resolved = vec![0u16; 32768];
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                resolved.as_mut_ptr(),
                resolved.len() as u32,
                0,
            )
        } as usize;
        if n == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if n >= resolved.len() {
            return Err("Resolved log path is too long".into());
        }
        let final_path = String::from_utf16_lossy(&resolved[..n]);
        let expected = path.to_string_lossy().replace('/', "\\").to_lowercase();
        if final_path
            .strip_prefix(r"\\?\")
            .is_none_or(|s| s.to_lowercase() != expected)
        {
            return Err("Game log resolves outside its expected location".into());
        }
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            continue;
        }
        file.seek(SeekFrom::Start(meta.len().saturating_sub(65536)))
            .map_err(|e| e.to_string())?;
        let mut tail = Vec::new();
        file.take(65536)
            .read_to_end(&mut tail)
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&tail).to_ascii_lowercase();
        logs.push(json!({"name":relative,"warnings":text.lines().filter(|l|l.contains("warn")).count(),"errors":text.lines().filter(|l|l.contains("error") || l.contains("fatal")).count(),"modified":meta.modified().ok().map(chrono::DateTime::<chrono::Utc>::from)}));
    }
    Ok(json!({"logs":logs}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dump_formats_do_not_share_bugcheck_offsets() {
        let mut buf = [0; 60];
        buf[..8].copy_from_slice(b"PAGEDU64");
        buf[56] = 0x9f;
        buf[40] = 0xaa;
        assert_eq!(bugcheck(&buf), Some(0x9f));
        buf[..8].copy_from_slice(b"PAGEPAGE");
        assert_eq!(bugcheck(&buf), Some(0xaa));
        assert_eq!(bugcheck(&buf[..12]), None);
        buf[..4].copy_from_slice(b"MDMP");
        assert_eq!(bugcheck(&buf), None);
    }

    #[test]
    fn driver_references_are_bounded_and_do_not_include_paths() {
        let mut bytes = b"C:\\drivers\\gpu.SYS\0bad.sys.txt\0".to_vec();
        bytes.extend(
            r"\SystemRoot\System32\drivers\storage.sys"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let names = driver_names(&bytes);
        assert!(names.contains("gpu.sys") && names.contains("storage.sys"));
        assert!(!names.contains("bad.sys") && names.iter().all(|n| !n.contains('\\')));
        let many = (0..100)
            .map(|i| format!("driver_{i}.sys"))
            .collect::<Vec<_>>()
            .join("\0");
        assert_eq!(driver_names(many.as_bytes()).len(), 64);
        assert!(driver_names(format!("{}.sys", "a".repeat(100)).as_bytes()).is_empty());
    }
}
