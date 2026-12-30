//! Disk Analyzer: largest files + folders, duplicate detection, temp-file age.
//! All filesystem walks are iterative (no recursion) to avoid stack overflow.

use crate::cleanup::safe_delete::ApprovedRoot;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
#[cfg(not(windows))]
use std::io::Write as _;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::Emitter as _;

// ── constants ───────────────────────────────────────────────────────────────

/// Directory names (lower-case) that are always skipped during walks.
const SKIP_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "winsxs", // Windows component store, huge, untouchable
    "softwaredistribution",
    ".git",
    "node_modules",
    "target", // Rust build artifacts
    "__pycache__",
    ".cargo",
];

/// Minimum file size for duplicate detection (100 KB, hashing tiny files wastes time).
const DUP_MIN_BYTES: u64 = 100 * 1024;

/// Maximum files to walk per drive scan (safety valve for drives with millions of files).
const MAX_FILES: usize = 400_000;

// Duplicate cleanup is for user files, not Windows or installed application
// internals. Prune these trees before enumeration or hashing.
const DUP_SKIP_DIRS: &[&str] = &[
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "recovery",
    "efi",
    "boot",
    "config.msi",
    "perflogs",
    "pcoptsuite",
    "$windows.~bt",
    "$windows.~ws",
];

// ── internal types ──────────────────────────────────────────────────────────

struct FileInfo {
    path: PathBuf,
    name: String,
    size: u64,
    ext: String,
    modified: u64, // Unix secs
}

// ── helpers ─────────────────────────────────────────────────────────────────

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn metadata_is_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x0000_0400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

pub fn fmt_size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Iterative BFS walk. Skips symlinks and SKIP_DIRS.
#[cfg(windows)]
pub(crate) fn is_reparse_point(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    p.symlink_metadata()
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}
#[cfg(not(windows))]
pub(crate) fn is_reparse_point(_p: &Path) -> bool {
    false
}

pub(crate) fn has_reparse_ancestor(path: &Path) -> bool {
    path.ancestors().any(is_reparse_point)
}

#[derive(Default)]
struct DuplicateWalk {
    files: Vec<(PathBuf, u64)>,
    scanned: usize,
    capped: bool,
    skipped_errors: u64,
    excluded_entries: u64,
}

fn duplicate_name_excluded(name: &str) -> bool {
    DUP_SKIP_DIRS
        .iter()
        .chain(SKIP_DIRS)
        .any(|excluded| name.eq_ignore_ascii_case(excluded))
}

fn duplicate_root_excluded(path: &Path) -> bool {
    path.to_string_lossy()
        .split(['\\', '/'])
        .any(duplicate_name_excluded)
        || is_windows_scan_path(path)
}

fn is_windows_scan_path(path: &Path) -> bool {
    let path = path.to_string_lossy().replace('/', "\\").to_uppercase();
    let windows = crate::ps::windows_dir()
        .trim_end_matches('\\')
        .to_uppercase();
    path == windows || path.starts_with(&format!("{windows}\\"))
}

fn is_system_metadata(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x0000_0004 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn walk_duplicates(root: &Path) -> Result<DuplicateWalk, String> {
    let mut stack = vec![root.to_path_buf()];
    let mut out = DuplicateWalk::default();

    'walk: while let Some(dir) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(error) if dir == root => return Err(format!("{}: {error}", root.display())),
            Err(_) => {
                out.skipped_errors += 1;
                continue;
            }
        };
        for entry in rd {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    out.skipped_errors += 1;
                    continue;
                }
            };
            if duplicate_name_excluded(&entry.file_name().to_string_lossy()) {
                out.excluded_entries += 1;
                continue;
            }
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => {
                    out.skipped_errors += 1;
                    continue;
                }
            };
            if metadata_is_reparse_point(&meta) || is_system_metadata(&meta) {
                out.excluded_entries += 1;
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                if is_windows_scan_path(&path) {
                    out.excluded_entries += 1;
                } else {
                    stack.push(path);
                }
            } else if meta.is_file() {
                if out.scanned >= MAX_FILES {
                    out.capped = true;
                    break 'walk;
                }
                out.scanned += 1;
                if meta.len() >= DUP_MIN_BYTES {
                    out.files.push((path, meta.len()));
                }
            }
        }
    }
    Ok(out)
}

/// Bytes sampled at each end before the full SHA-256 comparison.
const DUP_PREFIX_BYTES: u64 = 64 * 1024;

fn hash_duplicate_file(path: &Path, size: u64, sample: bool) -> std::io::Result<(String, u64)> {
    let mut file = open_pinned_file(path, false)?;
    if !sample {
        check_duplicate_file(&file)?;
    }
    hash_open_file(&mut file, size, sample)
}

/// Stable identity for ordinary local files, independent of their names.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) struct FileIdentity {
    volume: u64,
    index: u64,
    // File IDs may be reused after deletion. A stable creation stamp is
    // additional evidence that the file at the logged path is the same one.
    creation: Option<(u64, u32)>,
}

fn creation_stamp(file: &std::fs::File) -> Option<(u64, u32)> {
    let t = file
        .metadata()
        .ok()?
        .created()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?;
    Some((t.as_secs(), t.subsec_nanos()))
}

#[cfg(windows)]
fn identity_and_links(file: &std::fs::File) -> io::Result<(FileIdentity, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The borrowed OS handle and writable info live across the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        FileIdentity {
            volume: u64::from(info.dwVolumeSerialNumber),
            index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            creation: creation_stamp(file),
        },
        u64::from(info.nNumberOfLinks),
    ))
}

#[cfg(unix)]
fn identity_and_links(file: &std::fs::File) -> io::Result<(FileIdentity, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((
        FileIdentity {
            volume: meta.dev(),
            index: meta.ino(),
            creation: creation_stamp(file),
        },
        meta.nlink(),
    ))
}

#[cfg(not(any(windows, unix)))]
fn identity_and_links(_file: &std::fs::File) -> io::Result<(FileIdentity, u64)> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "file identity unavailable",
    ))
}

pub(crate) fn file_identity(path: &Path) -> io::Result<FileIdentity> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || metadata_is_reparse_point(&meta) || has_reparse_ancestor(path) {
        return Err(io::Error::other("not a plain local file"));
    }
    identity_and_links(&std::fs::File::open(path)?).map(|(id, _)| id)
}

#[cfg(windows)]
fn path_from_handle(file: &std::fs::File) -> io::Result<PathBuf> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16; 32_768];
    let len = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
    };
    if len == 0 || len as usize >= buf.len() {
        return Err(io::Error::other("cannot identify opened file path"));
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize]));
    strip_verbatim_prefix(&path)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("not a local file"))
}

/// Atomic rename without replacing a file that appears at the destination.
#[cfg(windows)]
pub(crate) fn rename_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| -> io::Result<Vec<u16>> {
        let mut path: Vec<u16> = p.as_os_str().encode_wide().collect();
        if path.len() >= 248 && path.get(1) == Some(&(b':' as u16)) && p.is_absolute() {
            let mut verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
            verbatim.extend(path.into_iter().map(|unit| {
                if unit == b'/' as u16 {
                    b'\\' as u16
                } else {
                    unit
                }
            }));
            path = verbatim;
        }
        if path.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "NUL in move path",
            ));
        }
        path.push(0);
        Ok(path)
    };
    let src = wide(src)?;
    let dst = wide(dst)?;
    // Neither MOVEFILE_REPLACE_EXISTING nor MOVEFILE_COPY_ALLOWED.
    if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub(crate) fn rename_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    // Non-Windows is used for isolated tests; production uses the atomic
    // native no-replace API above.
    if dst.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "target exists",
        ));
    }
    std::fs::rename(src, dst)
}

// ── file operations ─────────────────────────────────────────────────────────

/// True when a path must never be deleted/moved by the disk analyzer.
///
/// Paths produced by the scan are absolute `X:\…` paths without `.`/`..`
/// segments. Everything else, relative paths, drive-relative paths, `..`
/// traversal, system roots, the app's own data directory and whole user
/// profiles, is rejected. String-based so it behaves identically on Linux
/// (unit tests) and Windows (runtime).
pub(crate) fn is_protected(path: &Path) -> bool {
    is_protected_inner(path, false)
}

/// Destination-side variant: allows bare drive roots (`D:\`) because the UI
/// offers them as move targets, but still rejects every protected location.
fn is_protected_dest(path: &Path) -> bool {
    is_protected_inner(path, true)
}

fn is_protected_inner(path: &Path, allow_root: bool) -> bool {
    // The string check alone is bypassable by aliases that resolve to a
    // protected location (junctions/symlinks, 8.3 names, case/normalisation
    // tricks). When the path exists, resolve it to its canonical long path
    // and check that too; the canonical form already expands 8.3 aliases, so
    // legitimate names like `Report~1.docx` are not refused. A path that
    // does not exist cannot be resolved, so 8.3-looking segments are refused.
    match std::fs::canonicalize(path) {
        Ok(canon) => match strip_verbatim_prefix(&canon) {
            Some(c) => {
                is_protected_str(path, allow_root, false)
                    || is_protected_str(Path::new(&c), allow_root, false)
            }
            None => true, // resolves to a UNC/device path, never a scan target
        },
        Err(_) => is_protected_str(path, allow_root, true),
    }
}

/// `std::fs::canonicalize` returns `\\?\C:\…` on Windows; strip it back to
/// `C:\…`. `\\?\UNC\…` and other verbatim device forms yield `None`.
pub(crate) fn strip_verbatim_prefix(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.len() >= 2 && rest.as_bytes()[1] == b':' => Some(rest.to_string()),
        Some(_) => None,
        None => Some(s.into_owned()),
    }
}

fn is_protected_str(path: &Path, allow_root: bool, reject_short_names: bool) -> bool {
    let raw = path.to_string_lossy().replace('/', "\\");

    // `.` / `..` segments never come from the scanner.
    if raw.split('\\').any(|seg| seg == ".." || seg == ".") {
        return true;
    }

    // NTFS stream / attribute syntax (`C:\Windows::$INDEX_ALLOCATION`,
    // `file:stream`): no `:` may follow the drive letter.
    if raw.char_indices().any(|(i, c)| c == ':' && i != 1) {
        return true;
    }

    // 8.3 short names (`C:\PROGRA~1`, `C:\WINDOW~1`) alias long names the
    // prefix list below would otherwise miss. Only applied to paths that
    // could not be canonicalized (see is_protected_inner).
    if reject_short_names
        && raw.split('\\').any(|seg| {
            let b = seg.as_bytes();
            b.windows(2).any(|w| w[0] == b'~' && w[1].is_ascii_digit())
        })
    {
        return true;
    }

    // Win32 silently strips trailing dots/spaces from every path component
    // ("C:\Windows " opens C:\Windows). Normalize so such forms cannot
    // bypass the checks below.
    let norm: String = raw
        .split('\\')
        .map(|seg| seg.trim_end_matches([' ', '.']))
        .collect::<Vec<_>>()
        .join("\\");
    let norm_upper = norm.to_uppercase();

    // Only absolute drive paths (`X:\…`) are acceptable; anything else is
    // relative or drive-relative and cannot come from a scan.
    let b = norm.as_bytes();
    let is_abs_win = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    if !is_abs_win {
        return true;
    }
    if b.len() == 3 {
        return !allow_root; // bare drive root (C:\)
    }

    // System-critical + app-owned locations (prefix match on the path
    // relative to the drive root, case-insensitive).
    const PROTECTED_PREFIXES: &[&str] = &[
        "\\WINDOWS",             // system32, winsxs, …
        "\\PROGRAM FILES",       // covers "Program Files\…"
        "\\PROGRAM FILES (X86)", // covers "Program Files (x86)\…"
        "\\PROGRAMDATA",
        "\\$RECYCLE.BIN",
        "\\SYSTEM VOLUME INFORMATION",
        "\\PERFLOGS",
        "\\RECOVERY",
        "\\WINDOWS.OLD",
        "\\EFI",
        "\\BOOT",
        "\\CONFIG.MSI",
        "\\PCOPTSUITE", // journal / cache / backups, never self-delete
    ];
    // `X:\…` → keep the backslash: index 2 is `\`, so [2..] is `\…`.
    let rest = &norm_upper[2..];
    if PROTECTED_PREFIXES
        .iter()
        .any(|p| rest == *p || rest.starts_with(&format!("{p}\\").to_string()))
    {
        return true;
    }

    // Whole user profiles and their data roots: `\Users`, `\Users\<name>`,
    // `\Users\<name>\AppData`, `…\AppData\Roaming|Local|LocalLow`, deleting
    // any of these is never a scan-level action, yet the folder scan
    // surfaces exactly these roots. Deeper paths (e.g. Temp files) stay
    // user-controllable.
    let comps: Vec<&str> = norm[3..].split('\\').filter(|s| !s.is_empty()).collect();
    if comps.is_empty() {
        return true;
    }
    if comps.len() == 1 && comps[0].eq_ignore_ascii_case("users") {
        return true;
    }
    if comps.len() == 2 && comps[0].eq_ignore_ascii_case("users") {
        return true;
    }
    if comps.len() >= 3
        && comps[0].eq_ignore_ascii_case("users")
        && comps[2].eq_ignore_ascii_case("appdata")
        && (comps.len() == 3
            || (comps.len() == 4
                && matches!(
                    comps[3].to_uppercase().as_str(),
                    "ROAMING" | "LOCAL" | "LOCALLOW"
                )))
    {
        return true;
    }
    // The app's own data dir lives under `\Users\<name>\AppData\…\PCOptSuite`
    // (Roaming/Local), never self-delete journal, cache or backups.
    if comps[0].eq_ignore_ascii_case("users")
        && comps.iter().any(|c| c.eq_ignore_ascii_case("pcoptsuite"))
    {
        return true;
    }

    false
}

// A drive root has no replaceable parent. Other directories must stay open
// without delete sharing until the operation finishes.
pub(crate) fn pin_directory(dir: &Path) -> Result<Option<ApprovedRoot>, String> {
    if dir.parent().is_none() && dir.is_absolute() {
        return Ok(None);
    }
    ApprovedRoot::open(dir).map(Some)
}

fn pin_parent(path: &Path) -> Result<Option<ApprovedRoot>, String> {
    pin_directory(path.parent().ok_or("missing parent directory")?)
}

pub(crate) fn create_pinned_directory(dir: &Path) -> Result<Option<ApprovedRoot>, String> {
    let mut missing = Vec::new();
    let mut parent = dir;
    while !parent.try_exists().map_err(|e| e.to_string())? {
        missing.push(parent);
        parent = parent.parent().ok_or("missing drive root")?;
    }
    if missing.is_empty() {
        return pin_directory(dir);
    }
    let mut guard = if parent.parent().is_some() {
        Some(ApprovedRoot::for_creation(parent)?)
    } else {
        None
    };
    for next in missing.into_iter().rev() {
        std::fs::create_dir(next).map_err(|e| format!("creating {}: {e}", next.display()))?;
        // The next guard covers the whole chain before the old one is dropped.
        guard = Some(ApprovedRoot::for_creation(next)?);
    }
    // Windows must open the target directory for writing during a rename.
    // Retain the no-delete pin across the transition to write sharing.
    let ready = pin_directory(dir)?;
    drop(guard);
    Ok(ready)
}

// Keep the full-width identity opaque across the JavaScript round trip.
// A legacy path alone must never authorize deletion.
#[derive(Serialize, Deserialize)]
struct DeleteTarget {
    path: PathBuf,
    folder: bool,
    identity: FileIdentity,
}

fn open_target(path: &Path, folder: bool, delete: bool) -> io::Result<std::fs::File> {
    if !folder {
        return open_pinned_file(path, delete);
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .access_mode(0x8000_0000 | if delete { DELETE } else { 0 })
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(windows))]
    let _ = delete;
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if metadata_is_reparse_point(&meta) || !meta.is_dir() {
        return Err(io::Error::other("item type changed or is a link"));
    }
    Ok(file)
}

fn delete_target(path: &Path, folder: bool) -> Option<String> {
    let file = open_target(path, folder, false).ok()?;
    let identity = identity_and_links(&file).ok()?.0;
    serde_json::to_string(&DeleteTarget {
        path: path.into(),
        folder,
        identity,
    })
    .ok()
}

fn delete_verified(target: &DeleteTarget) -> io::Result<()> {
    let path = &target.path;
    let metadata = path.symlink_metadata()?;
    if metadata.is_dir() != target.folder {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "item type changed since scan",
        ));
    }
    let file = open_target(path, target.folder, true)?;
    if identity_and_links(&file)?.0 != target.identity {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "item or drive changed since scan",
        ));
    }
    if target.folder {
        // Keep the verified directory pinned without delete/write sharing
        // while clearing its children. Delete the directory by handle too.
        for child in std::fs::read_dir(path)? {
            let child = child?;
            if child.file_type()?.is_dir() {
                std::fs::remove_dir_all(child.path())?;
            } else {
                std::fs::remove_file(child.path())?;
            }
        }
        #[cfg(not(windows))]
        return std::fs::remove_dir(path);
    }
    remove_pinned(&file, path)
}

pub fn delete_items(targets: Vec<String>) -> Value {
    let mut deleted = 0u32;
    let mut errors: Vec<String> = Vec::new();

    let mut changed = Vec::new();
    for encoded in targets {
        let Ok(target) = serde_json::from_str::<DeleteTarget>(&encoded) else {
            errors.push("Missing scan identity. Scan again.".into());
            continue;
        };
        let p = target.path.as_path();
        let raw = p.display();
        if is_protected(p) {
            errors.push(format!("{raw}: path is protected"));
            continue;
        }
        if has_reparse_ancestor(p) {
            errors.push(format!(
                "{raw}: refusing to delete a symlink/junction — delete its target explicitly instead"
            ));
            continue;
        }
        let res = pin_parent(p).and_then(|_parent| {
            if is_protected(p) || has_reparse_ancestor(p) {
                return Err("path changed during deletion".to_string());
            }
            delete_verified(&target).map_err(|e| {
                if e.kind() == io::ErrorKind::InvalidData {
                    changed.push(raw.to_string());
                }
                format!("Deletion refused or incomplete. Scan again. {e}")
            })
        });
        match res {
            Ok(_) => deleted += 1,
            Err(e) => errors.push(format!("{}: {}", raw, e)),
        }
    }

    json!({
        "deleted": deleted,
        "changed": changed,
        "failed":  errors.len(),
        "errors":  errors,
    })
}

/// Copy a single file, creating parent directories as needed.
#[cfg(windows)]
fn copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn CopyFileExW(
            source: *const u16,
            destination: *const u16,
            progress: *const std::ffi::c_void,
            data: *mut std::ffi::c_void,
            cancel: *mut i32,
            flags: u32,
        ) -> i32;
    }
    let wide = |path: &Path| -> std::io::Result<Vec<u16>> {
        let mut value: Vec<u16> = path.as_os_str().encode_wide().collect();
        if value.contains(&0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "NUL in copy path",
            ));
        }
        value.push(0);
        Ok(value)
    };
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let source = wide(src)?;
    let destination = wide(dst)?;
    // Preserve NTFS streams and attributes. Never overwrite an existing file
    // or follow an existing destination symlink, even a dangling one.
    let ok = unsafe {
        CopyFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0x1 | 0x800,
        )
    };
    if ok == 0 {
        // A failed native copy can leave a partial file. Do not remove a path
        // whose ownership is uncertain; the source remains intact.
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut input = std::fs::File::open(src)?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)?;
    let result = std::io::copy(&mut input, &mut output).and_then(|_| output.flush());
    if result.is_err() {
        drop(output);
        let _ = std::fs::remove_file(dst);
    }
    result.map(|_| ())
}

#[cfg(windows)]
fn stream_layout(file: &std::fs::File) -> io::Result<Vec<(Vec<u8>, u64)>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileStreamInfo, GetFileInformationByHandleEx, GetVolumeInformationByHandleW,
    };
    let h = file.as_raw_handle();
    let mut fs_flags = 0;
    if unsafe {
        GetVolumeInformationByHandleW(
            h,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut fs_flags,
            std::ptr::null_mut(),
            0,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
    if fs_flags & FILE_NAMED_STREAMS == 0 {
        return Ok(vec![(unnamed_stream_name(), file.metadata()?.len())]);
    }
    // FILE_STREAM_INFO: next offset, UTF-16 name byte length, two 64-bit
    // sizes, then the name. An unsupported/oversized query fails closed.
    let mut buffer = [0u64; 1024];
    if unsafe {
        GetFileInformationByHandleEx(
            h,
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), std::mem::size_of_val(&buffer))
    };
    parse_stream_layout(bytes)
}

#[cfg(any(windows, test))]
fn unnamed_stream_name() -> Vec<u8> {
    "::$DATA"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(any(windows, test))]
fn parse_stream_layout(mut bytes: &[u8]) -> io::Result<Vec<(Vec<u8>, u64)>> {
    let malformed = || io::Error::other("invalid file stream information");
    let mut streams = Vec::new();
    loop {
        let header = bytes.get(..24).ok_or_else(malformed)?;
        let next = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let len_with_header = len.checked_add(24).ok_or_else(malformed)?;
        if len == 0 || !len.is_multiple_of(2) || (next != 0 && next < len_with_header) {
            return Err(malformed());
        }
        let size = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let name = bytes
            .get(24..len_with_header)
            .ok_or_else(malformed)?
            .to_vec();
        streams.push((name, size));
        if next == 0 {
            break;
        }
        bytes = bytes.get(next..).ok_or_else(malformed)?;
    }
    streams.sort_unstable();
    Ok(streams)
}

// Delete through the exact handle opened for verification. A path-based
// delete would conflict with our own sharing mode and could target a replacement.
#[cfg(windows)]
fn remove_pinned(file: &std::fs::File, _path: &Path) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO,
    };
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // Both the borrowed handle and the disposition buffer live through the call.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn remove_pinned(file: &std::fs::File, path: &Path) -> io::Result<()> {
    if file_identity(path)? != identity_and_links(file)?.0 {
        return Err(io::Error::other("file changed before removal"));
    }
    std::fs::remove_file(path)
}

/// Move a list of paths to dest_dir. Handles cross-drive (copy+delete fallback).
pub fn move_items(paths: Vec<String>, dest_dir: String) -> Value {
    let dest_root = PathBuf::from(&dest_dir);
    if is_protected_dest(&dest_root) {
        return json!({
            "moved": 0,
            "failed": paths.len(),
            "errors": paths.iter().map(|p| format!("{p}: destination is protected")).collect::<Vec<_>>(),
        });
    }
    let mut moved = 0u32;
    let mut errors: Vec<String> = Vec::new();

    for raw in &paths {
        let src = PathBuf::from(raw);
        if is_protected(&src) {
            errors.push(format!("{raw}: path is protected"));
            continue;
        }
        let Some(fname) = src.file_name() else {
            continue;
        };
        let dst = dest_root.join(fname);

        if has_reparse_ancestor(&src) || has_reparse_ancestor(&dst) {
            errors.push(format!(
                "{raw}: refusing to move through a symlink/junction"
            ));
            continue;
        }
        if src.is_dir() {
            if let Ok(source) = src.canonicalize() {
                if dest_root
                    .ancestors()
                    .find_map(|ancestor| ancestor.canonicalize().ok())
                    .is_some_and(|ancestor| ancestor.starts_with(&source))
                {
                    errors.push(format!("{raw}: destination is inside the source"));
                    continue;
                }
            }
        }
        let _source_parent = match pin_parent(&src) {
            Ok(guard) => guard,
            Err(e) => {
                errors.push(format!("{raw}: {e}"));
                continue;
            }
        };
        // Validate the destination before creating it: a rejected move must
        // not leave directories inside the source or beyond a junction.
        let _destination = match create_pinned_directory(&dest_root) {
            Ok(guard) => guard,
            Err(e) => {
                errors.push(format!("{raw}: {e}"));
                continue;
            }
        };
        if is_protected(&src)
            || is_protected(&dst)
            || has_reparse_ancestor(&src)
            || has_reparse_ancestor(&dst)
        {
            errors.push(format!("{raw}: move path is protected or redirected"));
            continue;
        }
        if dst.symlink_metadata().is_ok() {
            errors.push(format!("{raw}: destination already exists"));
            continue;
        }

        // Atomic rename without replace, with cross-drive safety
        let res = finish_move(&src, &dst, rename_no_replace(&src, &dst));

        match res {
            Ok(_) => moved += 1,
            Err(e) => errors.push(format!("{}: {e}", raw)),
        }
    }

    json!({
        "moved":  moved,
        "failed": errors.len(),
        "errors": errors,
    })
}

fn finish_move(source: &Path, destination: &Path, rename: io::Result<()>) -> io::Result<()> {
    match rename {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            if source.is_dir() {
                return Err(io::Error::new(io::ErrorKind::Unsupported,
                    "Cross-drive folder move refused; use Explorer or copy the folder and verify it before deleting the source."));
            }
            // Do not delete the source on copy failure. Pin it while copying
            // on Windows and check identity/size/time again before removal.
            let original = open_pinned_file(source, false)?;
            let (identity, _) = identity_and_links(&original)?;
            let before = original.metadata()?;
            #[cfg(windows)]
            let original_streams = stream_layout(&original)?;
            copy_file(source, destination)?;
            drop(original);
            let remove_original = (|| {
                let mut copied = open_pinned_file(destination, false)?;
                let mut current = open_pinned_file(source, true)?;
                let after = current.metadata()?;
                if identity_and_links(&current)?.0 != identity
                    || before.len() != after.len()
                    || before.modified()? != after.modified()?
                    || copied.metadata()?.len() != before.len()
                {
                    return Err(io::Error::other("source or destination changed"));
                }
                #[cfg(windows)]
                if stream_layout(&current)? != original_streams
                    || stream_layout(&copied)? != original_streams
                {
                    return Err(io::Error::other(
                        "destination does not preserve the source data streams",
                    ));
                }
                // Size and timestamps alone cannot establish that the copy is intact.
                let mut left = vec![0; 1024 * 1024];
                let mut right = vec![0; left.len()];
                loop {
                    let n = current.read(&mut left)?;
                    if n == 0 {
                        break;
                    }
                    copied.read_exact(&mut right[..n])?;
                    if left[..n] != right[..n] {
                        return Err(io::Error::other("destination content differs"));
                    }
                }
                remove_pinned(&current, source)
            })();
            remove_original.map_err(|error| {
                io::Error::other(format!(
                    "Copied to {}, original not removed: {error}",
                    destination.display()
                ))
            })
        }
        result => result,
    }
}

// ── public API ──────────────────────────────────────────────────────────────

/// List all filesystem drives with usage stats.
pub fn drives() -> Value {
    let script = r#"
Get-PSDrive -PSProvider FileSystem -ErrorAction Stop |
  Where-Object { $_.Root -ne $null -and $_.Root.Trim() -ne '' } |
  ForEach-Object {
    [PSCustomObject]@{
      Name  = $_.Name
      Root  = $_.Root
      Used  = if($_.Used  -ne $null){[long]$_.Used }else{0}
      Free  = if($_.Free  -ne $null){[long]$_.Free }else{0}
    }
  } | ConvertTo-Json -Compress
"#;
    let raw = match crate::ps::run(script) {
        Ok(raw) => raw,
        Err(error) => return json!({ "drives": [], "error": error }),
    };
    let parsed: Vec<Value> = match serde_json::from_str(raw.trim()) {
        Ok(Value::Array(v)) => v,
        Ok(o @ Value::Object(_)) => vec![o],
        Ok(Value::Null) if raw.trim() == "null" => return json!({ "drives": [] }),
        _ if raw.trim().is_empty() => return json!({ "drives": [] }),
        _ => return json!({ "drives": [], "error": "Invalid drive inventory response" }),
    };
    let list: Vec<Value> = parsed
        .into_iter()
        .map(|d| {
            let used = d["Used"].as_i64().unwrap_or(0).max(0) as u64;
            let free = d["Free"].as_i64().unwrap_or(0).max(0) as u64;
            let total = used + free;
            json!({
                "name":    d["Name"],
                "root":    d["Root"],
                "used":    used,
                "free":    free,
                "total":   total,
                "pct":     if total > 0 { (used as f64 / total as f64 * 100.0) as u32 } else { 0 },
                "usedFmt": fmt_size(used),
                "freeFmt": fmt_size(free),
                "totFmt":  fmt_size(total),
            })
        })
        .collect();
    json!({ "drives": list })
}

/// Duplicate cleanup is separate from the generic file/folder actions. A
/// stale scan never authorizes removing the only live matching copy.
#[derive(Deserialize)]
pub struct DuplicateDeletionGroup {
    hash: String,
    size: u64,
    keep: Vec<String>,
    remove: Vec<String>,
}

fn duplicate_action_blocked(path: &Path) -> bool {
    is_protected(path) || duplicate_root_excluded(path) || has_reparse_ancestor(path)
}

fn verify_duplicate(
    path: &Path,
    group: &DuplicateDeletionGroup,
    delete: bool,
    blocked: &dyn Fn(&Path) -> bool,
) -> io::Result<(std::fs::File, FileIdentity)> {
    if blocked(path) {
        return Err(io::Error::other("file is excluded from duplicate cleanup"));
    }
    let mut f = open_pinned_file(path, delete)?;
    #[cfg(windows)]
    if blocked(&path_from_handle(&f)?) {
        return Err(io::Error::other(
            "opened file is excluded from duplicate cleanup",
        ));
    }
    let id = check_duplicate_file(&f)?;
    let (actual, _) = hash_open_file(&mut f, group.size, false)?;
    if actual != group.hash {
        return Err(io::Error::other("file content changed since the scan"));
    }
    Ok((f, id))
}

fn open_pinned_file(path: &Path, delete: bool) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let access = 0x8000_0000 | if delete { 0x0001_0000 } else { 0 }; // GENERIC_READ | optional DELETE
        options
            .access_mode(access)
            .share_mode(0x1)
            .custom_flags(0x0020_0000); // FILE_SHARE_READ | OPEN_REPARSE_POINT
    }
    #[cfg(not(windows))]
    let _ = delete;
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || metadata_is_reparse_point(&meta) {
        return Err(io::Error::other(
            "not a plain file or type changed since scan",
        ));
    }
    Ok(file)
}

fn check_duplicate_file(file: &std::fs::File) -> io::Result<FileIdentity> {
    let (id, links) = identity_and_links(file)?;
    if links != 1 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "hard-linked files are not treated as reclaimable copies",
        ));
    }
    #[cfg(windows)]
    if stream_layout(file)? != [(unnamed_stream_name(), file.metadata()?.len())] {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "file has named or unverifiable data streams",
        ));
    }
    Ok(id)
}

fn hash_open_file(f: &mut std::fs::File, size: u64, sample: bool) -> io::Result<(String, u64)> {
    f.seek(SeekFrom::Start(0))?;
    let before = f.metadata()?;
    if !before.is_file() || before.len() != size || is_system_metadata(&before) {
        return Err(io::Error::other("File changed or is excluded"));
    }
    let mut h = Sha256::new();
    if sample {
        let length = size.min(DUP_PREFIX_BYTES) as usize;
        let mut buf = vec![0u8; length];
        f.read_exact(&mut buf)?;
        h.update(&buf);
        if size > DUP_PREFIX_BYTES {
            f.seek(SeekFrom::Start(size - DUP_PREFIX_BYTES))?;
            f.read_exact(&mut buf)?;
            h.update(&buf);
        }
    } else {
        let mut buf = vec![0u8; 1024 * 1024];
        let mut remaining = size;
        while remaining > 0 {
            let length = remaining.min(buf.len() as u64) as usize;
            f.read_exact(&mut buf[..length])?;
            h.update(&buf[..length]);
            remaining -= length as u64;
        }
    }
    let after = f.metadata()?;
    if after.len() != size || before.modified()? != after.modified()? {
        return Err(io::Error::other("File changed while hashing"));
    }
    Ok((format!("{:x}", h.finalize()), modified_secs(&after)))
}

fn delete_duplicates_with(
    groups: Vec<DuplicateDeletionGroup>,
    blocked: &dyn Fn(&Path) -> bool,
) -> Value {
    // A caller cannot nominate a file as a keeper if it will also be removed
    // by this batch, including through a case variant of the same path.
    let key = |p: &str| p.replace('/', "\\").to_lowercase();
    let removing: HashSet<_> = groups
        .iter()
        .flat_map(|g| g.remove.iter())
        .map(|p| key(p))
        .collect();
    let mut deleted = 0usize;
    let mut errors = Vec::new();
    for group in &groups {
        let valid_hash =
            group.hash.len() == 64 && group.hash.bytes().all(|c| c.is_ascii_hexdigit());
        let keeper = if valid_hash && group.size >= DUP_MIN_BYTES {
            group
                .keep
                .iter()
                .filter(|p| !removing.contains(&key(p)))
                .find_map(|p| {
                    verify_duplicate(Path::new(p), group, false, blocked)
                        .ok()
                        .map(|(file, id)| (Path::new(p), file, id))
                })
        } else {
            None
        };
        // Deny writes and deletion of the retained copy for the entire group.
        let Some((keeper_path, _keeper_file, keeper_id)) = keeper else {
            errors.extend(
                group
                    .remove
                    .iter()
                    .map(|p| format!("{p}: no unchanged copy to keep; scan again")),
            );
            continue;
        };
        for raw in &group.remove {
            let path = Path::new(raw);
            let attempt = (|| {
                if file_identity(keeper_path).ok() != Some(keeper_id) {
                    return Err(io::Error::other(
                        "retained copy is no longer at its checked path",
                    ));
                }
                let (file, id) = verify_duplicate(path, group, true, blocked)?;
                if id == keeper_id {
                    return Err(io::Error::other("matches the file to keep"));
                }
                remove_pinned(&file, path)
            })();
            match attempt {
                Ok(()) => deleted += 1,
                Err(error) => errors.push(format!("{raw}: {error}")),
            }
        }
    }
    json!({"deleted": deleted, "failed": errors.len(), "errors": errors})
}

pub fn delete_duplicates(groups: Vec<DuplicateDeletionGroup>) -> Value {
    delete_duplicates_with(groups, &duplicate_action_blocked)
}

// ── helpers for scan_largest ────────────────────────────────────────────────

fn build_top_files(files: &[FileInfo], limit: usize) -> Vec<Value> {
    if limit == 0 {
        return Vec::new();
    }
    let mut refs: Vec<&FileInfo> = files.iter().collect();
    if limit < refs.len() {
        refs.select_nth_unstable_by_key(limit, |r| std::cmp::Reverse(r.size));
        refs.truncate(limit);
    }
    refs.sort_unstable_by_key(|r| std::cmp::Reverse(r.size));
    refs.iter()
        .take(limit)
        .map(|f| {
            json!({
                "path":     f.path.to_string_lossy(),
                "deleteTarget": delete_target(&f.path, false),
                "name":     f.name,
                "size":     f.size,
                "sizeFmt":  fmt_size(f.size),
                "ext":      f.ext,
                "modified": f.modified,
            })
        })
        .collect()
}

fn build_largest_result(files: &[FileInfo], root: &Path, limit: usize) -> Value {
    let total_size: u64 = files.iter().map(|f| f.size).sum();
    let file_count: usize = files.len();
    let top_files = build_top_files(files, limit);

    // Aggregate siblings first, then visit ancestors once per populated
    // directory rather than once per file.
    let mut direct_sizes: HashMap<&Path, u64> = HashMap::new();
    for f in files {
        if let Some(parent) = f.path.parent() {
            *direct_sizes.entry(parent).or_insert(0) += f.size;
        }
    }
    let mut dir_sizes: HashMap<PathBuf, u64> = HashMap::new();
    for (parent, size) in direct_sizes {
        for dir in parent.ancestors().take_while(|dir| dir.starts_with(root)) {
            *dir_sizes.entry(dir.to_path_buf()).or_insert(0) += size;
        }
    }
    let mut dir_vec: Vec<(&PathBuf, u64)> = dir_sizes
        .iter()
        .filter(|(p, _)| **p != root && p.starts_with(root))
        .map(|(p, &s)| (p, s))
        .collect();
    if dir_vec.len() > 20 {
        dir_vec.select_nth_unstable_by_key(20, |d| std::cmp::Reverse(d.1));
        dir_vec.truncate(20);
    }
    dir_vec.sort_unstable_by_key(|d| std::cmp::Reverse(d.1));
    let top_folders: Vec<Value> = dir_vec.iter().take(20).map(|(p, size)| {
        let name = p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.to_string_lossy().into_owned());
        let rel = p.strip_prefix(root)
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_else(|_| p.to_string_lossy().into_owned());
        json!({
            "path":    p.to_string_lossy(),
            "deleteTarget": delete_target(p, true),
            "name":    name,
            "relPath": rel,
            "size":    *size,
            "sizeFmt": fmt_size(*size),
            "pct":     if total_size > 0 { (*size as f64 / total_size as f64 * 100.0) as u32 } else { 0 },
        })
    }).collect();

    json!({
        "files":        top_files,
        "folders":      top_folders,
        "fileCount":    file_count,
        "totalSize":    total_size,
        "totalSizeFmt": fmt_size(total_size),
        "capped":       file_count >= MAX_FILES,
    })
}

/// Walk a path, stream partial results via Tauri events every ~1.5 s,
/// and return the full top-N largest files + top-20 largest folders.
pub fn scan_largest(path: String, limit: usize, app: Option<tauri::AppHandle>) -> Value {
    use std::time::Instant;

    let root = PathBuf::from(&path);
    let mut stack: Vec<PathBuf> = vec![root.clone()];
    let mut files: Vec<FileInfo> = Vec::new();
    let mut last_emit = Instant::now();
    let mut skipped_errors = 0u64;
    let mut excluded_entries = 0u64;

    'walk: while let Some(dir) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(error) if dir == root => {
                return json!({ "error": format!("{}: {error}", root.display()) })
            }
            Err(_) => {
                skipped_errors += 1;
                continue;
            }
        };
        for entry in rd {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    skipped_errors += 1;
                    continue;
                }
            };
            // Reuse Windows enumeration metadata; never follow junctions.
            let Ok(meta) = entry.metadata() else {
                skipped_errors += 1;
                continue;
            };
            let fpath = entry.path();
            let lname = fpath
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if SKIP_DIRS.iter().any(|&s| lname == s) {
                excluded_entries += 1;
                continue;
            }

            // Enumeration can classify a junction as a symlink rather than
            // a directory. Count it as excluded in either representation.
            if meta.file_type().is_symlink() {
                excluded_entries += 1;
                continue;
            }
            if meta.is_dir() {
                // A junction can report is_dir() too, and
                // descending into it double-counts sizes or loops forever
                // (a junction to an ancestor; MAX_FILES only counts files).
                if !metadata_is_reparse_point(&meta) {
                    stack.push(fpath);
                } else {
                    excluded_entries += 1;
                }
            } else if meta.is_file() {
                if files.len() >= MAX_FILES {
                    break 'walk;
                }
                let name = fpath
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let ext = fpath
                    .extension()
                    .map(|e| e.to_string_lossy().to_uppercase().to_owned())
                    .unwrap_or_default();
                files.push(FileInfo {
                    path: fpath,
                    name,
                    size: meta.len(),
                    ext,
                    modified: modified_secs(&meta),
                });

                // Stream partial results every 1.5 s
                if let Some(ref handle) = app {
                    if last_emit.elapsed().as_millis() >= 1500 {
                        let partial = build_top_files(&files, limit);
                        let _ = handle.emit(
                            "disk-scan-progress",
                            json!({
                                "scanned": files.len(),
                                "files":   partial,
                                "done":    false,
                            }),
                        );
                        last_emit = Instant::now();
                    }
                }
            }
        }
    }

    let mut result = build_largest_result(&files, &root, limit);
    result["skippedErrors"] = json!(skipped_errors);
    result["excludedEntries"] = json!(excluded_entries);

    // Final event so frontend knows scan is complete
    if let Some(ref handle) = app {
        let _ = handle.emit(
            "disk-scan-progress",
            json!({
                "scanned": files.len(),
                "done":    true,
            }),
        );
    }

    result
}

/// Find duplicates only in user-data trees, never system/application internals.
pub fn scan_duplicates(path: String) -> Value {
    let input = Path::new(&path);
    let root = match std::fs::canonicalize(input) {
        Ok(root) => match strip_verbatim_prefix(&root) {
            Some(root) => PathBuf::from(root),
            None => return json!({ "error": "Unsupported duplicate scan path" }),
        },
        Err(error) => return json!({ "error": format!("{path}: {error}") }),
    };
    let metadata = match root.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) => return json!({ "error": format!("{path}: {error}") }),
    };
    // Drive roots may carry SYSTEM themselves; their children are filtered.
    // A directly requested system directory must follow the same rule as a
    // directory encountered during traversal.
    if root.parent().is_some() && is_system_metadata(&metadata) {
        return json!({ "error": "System-attributed folders are excluded from duplicate scans" });
    }
    if duplicate_root_excluded(input)
        || duplicate_root_excluded(&root)
        || has_reparse_ancestor(input)
    {
        return json!({ "error": "System, application and linked folders are excluded from duplicate scans" });
    }
    scan_duplicates_in(&root)
}

fn scan_duplicates_in(root: &Path) -> Value {
    let walked = match walk_duplicates(root) {
        Ok(walked) => walked,
        Err(error) => return json!({ "error": error }),
    };
    // Bound concurrent disk reads independently of CPU count and concurrent
    // requests. A many-core CPU must not create dozens of competing readers.
    static POOL: std::sync::OnceLock<Result<rayon::ThreadPool, String>> =
        std::sync::OnceLock::new();
    let pool = match POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(pool) => pool,
        Err(error) => return json!({ "error": format!("Duplicate scan worker pool: {error}") }),
    };
    let hash_errors = std::sync::atomic::AtomicU64::new(0);
    let hash_exclusions = std::sync::atomic::AtomicU64::new(0);

    // Group by size, skip tiny files
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (path, size) in walked.files {
        by_size.entry(size).or_default().push(path);
    }

    // Keep only size groups with 2+ files
    let candidates: Vec<(u64, Vec<PathBuf>)> =
        by_size.into_iter().filter(|(_, v)| v.len() >= 2).collect();

    // Flatten to (path, size) for rayon parallel hashing
    let flat: Vec<(PathBuf, u64)> = candidates
        .iter()
        .flat_map(|(sz, paths)| paths.iter().map(move |p| (p.clone(), *sz)))
        .collect();
    let total_checked = flat.len();

    // Pass 1: sample both ends. Files with identical headers but different
    // tails must not trigger gigabytes of unnecessary full-file reads.
    let prefixed: Vec<(String, PathBuf, u64)> = pool.install(|| {
        flat.par_iter()
            .filter_map(
                |(path, size)| match hash_duplicate_file(path, *size, true) {
                    Ok((h, _)) => Some((h, path.clone(), *size)),
                    Err(_) => {
                        hash_errors.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        None
                    }
                },
            )
            .collect()
    });
    let mut by_prefix: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    for (h, path, size) in prefixed {
        by_prefix.entry((size, h)).or_default().push(path);
    }
    let collisions: Vec<(String, PathBuf, u64)> = by_prefix
        .into_iter()
        .filter(|(_, v)| v.len() >= 2)
        .flat_map(|((size, h), v)| v.into_iter().map(move |p| (h.clone(), p, size)))
        .collect();

    let fully_hashed = collisions.len();
    // Samples only reject candidates. Every reported duplicate still needs
    // a full SHA-256 match, including the unsampled middle of large files.
    let hashed: Vec<(String, PathBuf, u64, u64)> = pool.install(|| {
        collisions
            .par_iter()
            .filter_map(
                |(_, path, size)| match hash_duplicate_file(path, *size, false) {
                    Ok((h, modified)) => Some((h, path.clone(), *size, modified)),
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                        hash_exclusions.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        None
                    }
                    Err(_) => {
                        hash_errors.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        None
                    }
                },
            )
            .collect()
    });

    // Group by (size, full hash); value = (path, size, modified)
    type DupFiles = Vec<(PathBuf, u64, u64)>;
    let mut by_hash: HashMap<(u64, String), DupFiles> = HashMap::new();
    for (hash, path, size, modified) in hashed {
        by_hash
            .entry((size, hash))
            .or_default()
            .push((path, size, modified));
    }

    // Build output groups (2+ files = real duplicates)
    let mut groups: Vec<Value> = by_hash
        .into_iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|((_, hash), files)| {
            let size   = files[0].1;
            let wasted = size * (files.len() as u64 - 1);
            // Sort: oldest first (original), newest last (likely the copy)
            let mut sorted = files;
            sorted.sort_by_key(|(_, _, m)| *m);
            let file_list: Vec<Value> = sorted.iter().map(|(p, _, m)| json!({
                "path":     p.to_string_lossy(),
                "name":     p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "modified": m,
            })).collect();
            json!({
                "hash":       hash,
                "size":       size,
                "sizeFmt":    fmt_size(size),
                "count":      sorted.len(),
                "wasted":     wasted,
                "wastedFmt":  fmt_size(wasted),
                "files":      file_list,
            })
        })
        .collect();

    groups.sort_unstable_by(|a, b| {
        b["wasted"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["wasted"].as_u64().unwrap_or(0))
    });

    let total_wasted: u64 = groups
        .iter()
        .map(|g| g["wasted"].as_u64().unwrap_or(0))
        .sum();

    json!({
        "groups":          groups,
        "totalWasted":     total_wasted,
        "totalWastedFmt":  fmt_size(total_wasted),
        "checked":         total_checked,
        "fullHashCandidates": fully_hashed,
        "scanned":         walked.scanned,
        "capped":          walked.capped,
        "skippedErrors":   walked.skipped_errors + hash_errors.load(std::sync::atomic::Ordering::Relaxed),
        "excludedEntries": walked.excluded_entries + hash_exclusions.load(std::sync::atomic::Ordering::Relaxed),
    })
}

/// Temp-file age breakdown across all known temp directories.
pub fn scan_temp_age() -> Value {
    let dirs: Vec<PathBuf> = [
        std::env::var("TEMP").ok(),
        std::env::var("TMP").ok(),
        Some(format!("{}\\Temp", crate::ps::windows_dir())),
    ]
    .into_iter()
    .flatten()
    .map(PathBuf::from)
    .collect::<std::collections::HashSet<_>>() // dedup (TEMP and TMP often same)
    .into_iter()
    .collect();

    scan_temp_dirs(&dirs)
}

fn scan_temp_dirs(dirs: &[PathBuf]) -> Value {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    const BUCKETS: &[(&str, u64)] = &[
        ("Today (<24h)", 86_400),
        ("This Week (<7d)", 7 * 86_400),
        ("This Month (<30d)", 30 * 86_400),
        ("This Year (<365d)", 365 * 86_400),
        ("Older than 1 Year", u64::MAX),
    ];

    let mut counts = vec![0u64; BUCKETS.len()];
    let mut sizes = vec![0u64; BUCKETS.len()];
    let mut errors = Vec::new();

    for dir in dirs {
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(error) => {
                errors.push(format!("{}: {error}", dir.display()));
                continue;
            }
        };
        for entry in rd {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    errors.push(format!("{}: {error}", dir.display()));
                    continue;
                }
            };
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(error) => {
                    errors.push(format!("{}: {error}", entry.path().display()));
                    continue;
                }
            };
            if !meta.is_file() {
                continue;
            }
            let age = now.saturating_sub(modified_secs(&meta));
            let sz = meta.len();
            for (i, (_, thresh)) in BUCKETS.iter().enumerate() {
                if age < *thresh {
                    counts[i] += 1;
                    sizes[i] += sz;
                    break;
                }
            }
        }
    }

    let total_count: u64 = counts.iter().sum();
    let total_size: u64 = sizes.iter().sum();

    let buckets: Vec<Value> = BUCKETS.iter().enumerate().map(|(i, (label, _))| json!({
        "label":   label,
        "count":   counts[i],
        "size":    sizes[i],
        "sizeFmt": fmt_size(sizes[i]),
        "pct":     if total_count > 0 { (counts[i] as f64 / total_count as f64 * 100.0) as u32 } else { 0 },
    })).collect();

    json!({
        "buckets":        buckets,
        "totalCount":     total_count,
        "totalSize":      total_size,
        "totalSizeFmt":   fmt_size(total_size),
        "dirs":           dirs.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "errors":         errors,
    })
}

#[cfg(test)]
mod tests {

    use super::{is_protected, is_protected_dest};
    use std::path::Path;

    #[test]
    fn duplicate_cleanup_requires_live_matching_files_and_the_full_scan_hash() {
        let root = std::env::temp_dir().join(format!("adho-cleanup-{}", rand::random::<u64>()));
        std::fs::create_dir(&root).unwrap();
        let a = root.join("a.bin");
        let b = root.join("b.bin");
        let bytes = vec![7; 128 * 1024];
        std::fs::write(&a, &bytes).unwrap();
        std::fs::write(&b, &bytes).unwrap();
        let scan = super::scan_duplicates_in(&root);
        let hash = scan["groups"][0]["hash"].as_str().unwrap();
        assert_eq!(hash.len(), 64);
        let delete = |hash: &str| {
            super::delete_duplicates_with(
                vec![super::DuplicateDeletionGroup {
                    hash: hash.into(),
                    size: bytes.len() as u64,
                    keep: vec![a.to_string_lossy().into_owned()],
                    remove: vec![b.to_string_lossy().into_owned()],
                }],
                &|_| false,
            )
        };
        assert_eq!(delete(&hash[..16])["deleted"], 0);
        std::fs::remove_file(&a).unwrap();
        assert_eq!(delete(hash)["failed"], 1);
        assert!(b.exists());
        std::fs::write(&a, vec![8; bytes.len()]).unwrap();
        assert_eq!(delete(hash)["failed"], 1);
        std::fs::write(&a, &bytes).unwrap();
        std::fs::write(&b, vec![9; bytes.len()]).unwrap();
        assert_eq!(delete(hash)["failed"], 1);
        std::fs::write(&b, &bytes).unwrap();
        assert_eq!(delete(hash)["deleted"], 1);
        assert!(!b.exists());
        assert_eq!(std::fs::read(a).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hardlinks_are_excluded_from_duplicate_groups() {
        let root = std::env::temp_dir().join(format!("adho-links-{}", rand::random::<u64>()));
        std::fs::create_dir(&root).unwrap();
        let a = root.join("a.bin");
        std::fs::write(&a, vec![7; 128 * 1024]).unwrap();
        std::fs::hard_link(&a, root.join("b.bin")).unwrap();
        let scan = super::scan_duplicates_in(&root);
        assert_eq!(scan["groups"], serde_json::json!([]));
        assert_eq!(scan["excludedEntries"], 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cross_drive_copy_removes_only_a_verified_source() {
        let root = std::env::temp_dir().join(format!("adho-move-{}", rand::random::<u64>()));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("source");
        let target = root.join("target");
        let move_file = || {
            super::finish_move(
                &source,
                &target,
                Err(std::io::ErrorKind::CrossesDevices.into()),
            )
        };
        std::fs::write(&source, "original").unwrap();
        std::fs::write(&target, "occupied").unwrap();
        assert!(move_file().is_err());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "original");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "occupied");
        std::fs::remove_file(&target).unwrap();
        move_file().unwrap();
        assert!(!source.exists());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicates_exclude_system_and_application_trees() {
        let root = std::env::temp_dir().join(format!("adho-dupes-scope-{}", rand::random::<u64>()));
        for folder in [
            "Documents",
            "Windows/System32",
            "Program Files/Vendor",
            "ProgramData/Vendor",
            "Users/Test/AppData/Local",
        ] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            for name in ["a.bin", "b.bin"] {
                std::fs::write(dir.join(name), vec![7u8; 128 * 1024]).unwrap();
            }
        }
        // Exercise traversal with an isolated fixture inside the test runner's
        // temp directory (normally under AppData, rejected by the public API).
        let result = super::scan_duplicates_in(&root);
        let rejected =
            super::scan_duplicates(root.join("Windows/System32").to_string_lossy().into_owned());
        assert!(rejected["error"].as_str().unwrap().contains("excluded"));
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(result["checked"], 2);
        assert_eq!(result["groups"].as_array().unwrap().len(), 1);
        assert_eq!(result["groups"][0]["count"], 2);
        assert_eq!(result["excludedEntries"], 4);
    }

    #[test]
    fn duplicate_scan_errors_are_not_empty_successes() {
        let root =
            std::env::temp_dir().join(format!("adho-dupes-missing-{}", rand::random::<u64>()));
        let result = super::scan_duplicates(root.to_string_lossy().into_owned());
        assert!(result["error"].is_string());
    }

    #[test]
    #[ignore = "manual duplicate benchmark; writes 128 MiB of fixture data"]
    fn duplicate_benchmark() {
        let root = std::env::temp_dir().join(format!("adho-dupes-bench-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        let mut content = vec![0u8; 8 * 1024 * 1024];
        for i in 0..16 {
            *content.last_mut().unwrap() = if i == 15 { 0 } else { i };
            std::fs::write(root.join(format!("{i}.bin")), &content).unwrap();
        }
        for run in 1..=3 {
            let start = std::time::Instant::now();
            let result = super::scan_duplicates_in(&root);
            println!("duplicate benchmark run {run}: {:?}", start.elapsed());
            assert_eq!(result["checked"], 16);
            assert_eq!(result["groups"].as_array().unwrap().len(), 1);
            assert_eq!(result["groups"][0]["count"], 2);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "manual disk scan benchmark; creates 12000 fixture files"]
    fn scan_benchmark() {
        let root = std::env::temp_dir().join(format!("adho-scan-bench-{}", rand::random::<u64>()));
        for directory in 0..120 {
            let dir = root.join(format!("group-{}/nested/leaf-{directory}", directory / 10));
            std::fs::create_dir_all(&dir).unwrap();
            for file in 0..100 {
                std::fs::write(dir.join(format!("{file}.bin")), [0u8; 128]).unwrap();
            }
        }
        for run in 1..=3 {
            let start = std::time::Instant::now();
            let result = super::scan_largest(root.to_string_lossy().into_owned(), 50, None);
            println!("scan benchmark run {run}: {:?}", start.elapsed());
            assert_eq!(result["fileCount"], 12_000);
            assert_eq!(result["totalSize"], 12_000 * 128);
            assert_eq!(result["skippedErrors"], 0);
            assert_eq!(result["files"].as_array().unwrap().len(), 50);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn duplicate_samples_never_replace_full_content_verification() {
        let root =
            std::env::temp_dir().join(format!("adho-dupes-sample-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        let mut content = vec![0u8; 256 * 1024];
        std::fs::write(root.join("a.bin"), &content).unwrap();
        std::fs::write(root.join("b.bin"), &content).unwrap();
        content[128 * 1024] = 7;
        std::fs::write(root.join("middle-diff.bin"), &content).unwrap();
        content[128 * 1024] = 0;
        *content.last_mut().unwrap() = 7;
        std::fs::write(root.join("tail-diff.bin"), &content).unwrap();
        let result = super::scan_duplicates_in(&root);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(result["checked"], 4);
        assert_eq!(result["fullHashCandidates"], 3);
        assert_eq!(result["groups"].as_array().unwrap().len(), 1);
        assert_eq!(result["groups"][0]["count"], 2);
        let names: Vec<_> = result["groups"][0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"a.bin"));
        assert!(names.contains(&"b.bin"));
        assert_eq!(result["skippedErrors"], 0);
    }

    #[test]
    fn duplicate_roots_cannot_bypass_scope_with_case_or_nested_paths() {
        for path in [
            r"C:\WINDOWS\System32",
            r"C:\Program Files\Vendor",
            r"C:\Users\Test\AppData\Local",
            r"D:\backup\Windows\System32",
            r"C:\ProgramData",
            r"C:\Recovery",
            r"C:\PCOptSuite\journal",
        ] {
            assert!(super::duplicate_root_excluded(Path::new(path)), "{path}");
        }
        for path in [
            r"C:\",
            r"D:\Photos",
            r"C:\Users\Test\Documents",
            r"C:\Users\Test\Downloads",
        ] {
            assert!(!super::duplicate_root_excluded(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn duplicate_hash_rejects_size_changes_and_missing_files() {
        let root =
            std::env::temp_dir().join(format!("adho-dupes-change-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("file.bin");
        std::fs::write(&path, [0u8; 12]).unwrap();
        for sample in [true, false] {
            assert!(super::hash_duplicate_file(&path, 15, sample).is_err());
            assert!(super::hash_duplicate_file(&root.join("missing"), 12, sample).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn duplicate_scan_excludes_system_attribute_files() {
        use std::io::Write as _;
        use std::os::windows::fs::OpenOptionsExt;

        let root =
            std::env::temp_dir().join(format!("adho-dupes-system-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        let content = vec![7u8; 128 * 1024];
        std::fs::write(root.join("a.bin"), &content).unwrap();
        std::fs::write(root.join("b.bin"), &content).unwrap();
        let system_path = root.join("system.bin");
        let mut system_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(0x4)
            .open(&system_path)
            .unwrap();
        system_file.write_all(&content).unwrap();
        drop(system_file);
        assert!(super::is_system_metadata(
            &std::fs::metadata(&system_path).unwrap()
        ));
        assert!(super::hash_duplicate_file(&system_path, content.len() as u64, true).is_err());
        let system_dir = root.join("marked");
        std::fs::create_dir(&system_dir).unwrap();
        std::fs::write(system_dir.join("copy.bin"), &content).unwrap();
        let attrib = Path::new(&crate::ps::system_dir()).join("attrib.exe");
        assert!(std::process::Command::new(&attrib)
            .arg("+s")
            .arg(&system_dir)
            .status()
            .unwrap()
            .success());
        let rejected = super::scan_duplicates(system_dir.to_string_lossy().into_owned());
        let result = super::scan_duplicates_in(&root);
        assert!(std::process::Command::new(&attrib)
            .arg("-s")
            .arg(&system_dir)
            .status()
            .unwrap()
            .success());
        std::fs::remove_dir_all(root).unwrap();
        assert!(rejected["error"]
            .as_str()
            .unwrap()
            .contains("System-attributed"));
        assert_eq!(result["checked"], 2);
        assert_eq!(result["groups"][0]["count"], 2);
        assert_eq!(result["excludedEntries"], 2);
    }

    #[cfg(windows)]
    #[test]
    fn copy_preserves_named_streams_and_never_overwrites() {
        let root =
            std::env::temp_dir().join(format!("adho-copy-streams-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.txt");
        let destination = root.join("destination.txt");
        std::fs::write(&source, "content").unwrap();
        std::fs::write(root.join("source.txt:metadata"), "named stream").unwrap();
        super::copy_file(&source, &destination).unwrap();
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "content");
        assert_eq!(
            std::fs::read_to_string(root.join("destination.txt:metadata")).unwrap(),
            "named stream"
        );
        std::fs::write(&source, "changed").unwrap();
        assert!(super::copy_file(&source, &destination).is_err());
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "content");
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "changed");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn temp_scan_discloses_failed_roots_and_keeps_readable_results() {
        let root =
            std::env::temp_dir().join(format!("adho-temp-coverage-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("example.tmp"), "12345").unwrap();
        let result = super::scan_temp_dirs(&[root.clone(), root.join("missing")]);
        assert_eq!(result["totalCount"], 1);
        assert_eq!(result["totalSize"], 5);
        assert_eq!(result["errors"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn largest_folders_include_ancestors_without_direct_files() {
        let root = Path::new("scan-root");
        let file = |relative: &str, size| super::FileInfo {
            path: root.join(relative),
            name: relative.into(),
            size,
            ext: String::new(),
            modified: 0,
        };
        let files = vec![
            file("A/B/C/deep.bin", 100),
            file("A/direct.bin", 20),
            file("D/other.bin", 7),
        ];
        let result = super::build_largest_result(&files, root, 50);
        let folders = result["folders"].as_array().unwrap();
        for (relative, size) in [("A", 120), ("A/B", 100), ("A/B/C", 100), ("D", 7)] {
            let path = root.join(relative).to_string_lossy().into_owned();
            assert_eq!(
                folders.iter().find(|f| f["path"] == path).unwrap()["size"],
                size
            );
        }
        assert_eq!(result["totalSize"], 127);
        assert_eq!(result["fileCount"], 3);
    }

    #[test]
    fn largest_selection_matches_full_sort_for_all_limits() {
        let root = Path::new("scan-root");
        let files: Vec<_> = (0..257)
            .map(|i| super::FileInfo {
                path: root.join(format!("group-{}/nested/{i}.bin", i % 31)),
                name: format!("{i}.bin"),
                size: (i * 73 % 101) as u64,
                ext: "BIN".into(),
                modified: i as u64,
            })
            .collect();
        let mut expected_sizes: Vec<_> = files.iter().map(|f| f.size).collect();
        expected_sizes.sort_unstable_by(|a, b| b.cmp(a));
        for limit in [0, 1, 20, 50, 256, 257, 300, usize::MAX] {
            let result = super::build_largest_result(&files, root, limit);
            let selected: Vec<_> = result["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["size"].as_u64().unwrap())
                .collect();
            assert_eq!(selected, expected_sizes[..limit.min(files.len())]);
            assert_eq!(result["totalSize"], expected_sizes.iter().sum::<u64>());
            assert_eq!(result["fileCount"], files.len());

            // Independent per-file reference also covers sibling aggregation
            // and top-20 selection when there are more than twenty folders.
            let mut folders = std::collections::HashMap::new();
            for file in &files {
                for parent in file.path.parent().unwrap().ancestors() {
                    if parent != root && parent.starts_with(root) {
                        *folders.entry(parent.to_path_buf()).or_insert(0u64) += file.size;
                    }
                }
            }
            let mut expected: Vec<_> = folders.values().copied().collect();
            expected.sort_unstable_by(|a, b| b.cmp(a));
            expected.truncate(20);
            let actual = result["folders"].as_array().unwrap();
            assert_eq!(
                actual
                    .iter()
                    .map(|f| f["size"].as_u64().unwrap())
                    .collect::<Vec<_>>(),
                expected
            );
            for folder in actual {
                assert_eq!(
                    folder["size"],
                    folders[Path::new(folder["path"].as_str().unwrap())]
                );
            }
        }
    }

    #[test]
    fn cross_drive_folders_are_rejected_without_touching_the_source() {
        let root =
            std::env::temp_dir().join(format!("adho-copy-enumeration-{}", rand::random::<u64>()));
        let source = root.join("source");
        let target = root.join("target");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("keep.txt"), "original").unwrap();
        let result = super::finish_move(
            &source,
            &target,
            Err(std::io::ErrorKind::CrossesDevices.into()),
        );
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(source.join("keep.txt")).unwrap(),
            "original"
        );
        assert!(!target.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_scan_root_is_an_error_not_an_empty_scan() {
        let root =
            std::env::temp_dir().join(format!("adho-missing-scan-{}", rand::random::<u64>()));
        let result = super::scan_largest(root.to_string_lossy().into_owned(), 50, None);
        assert!(result["error"].is_string());
        std::fs::create_dir_all(&root).unwrap();
        let empty = super::scan_largest(root.to_string_lossy().into_owned(), 50, None);
        assert_eq!(empty["fileCount"], 0);
        assert!(empty["error"].is_null());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn protected_paths_are_rejected() {
        for p in [
            r"C:\",
            r"C:\\",
            r"E:\",
            r"C:\Windows",
            r"C:\Windows\System32\drivers\evil.sys",
            r"C:\Windows ",
            r"C:\Windows.",
            r"C:\Windows \System32",
            r"C:\Windows \ ",
            r"C:\Program Files\App",
            r"C:\Program Files (x86)\App",
            r"C:\ProgramData\X",
            r"C:\$Recycle.Bin\S-1-5-21\file",
            r"C:\System Volume Information\restore",
            r"C:\Users",
            r"C:\Users\Alice",
            r"C:\Users\Alice\AppData",
            r"C:\Users\Alice\AppData\Roaming",
            r"C:\Users\Alice\AppData\Local",
            r"C:\Users\Alice\AppData\LocalLow",
            r"C:\Users\Alice\AppData\Roaming\PCOptSuite\journal.json",
            r"C:\PCOptSuite\cache",
            r"C:\Windows.OLD",
            r"C:\EFI\Boot",
            r"C:\RECOVERY\X",
            r"relative\path",
            r"C:relative",
            r"\\.\C:\Windows",
            r"C:\Users\Alice\Downloads\..\Windows",
            r"..\..\Windows\System32",
        ] {
            assert!(is_protected(Path::new(p)), "should be protected: {p}");
        }
    }

    #[test]
    fn short_name_stream_and_boot_aliases_are_rejected() {
        for p in [
            // 8.3 short names alias protected long names.
            r"C:\PROGRA~1\App",
            r"C:\PROGRA~2",
            r"C:\WINDOW~1\System32",
            r"C:\Users\ALICE~1\AppData",
            r"D:\data\LONGFO~1\x",
            // NTFS stream / attribute syntax.
            r"C:\Windows::$INDEX_ALLOCATION",
            r"C:\Windows:$I30:$INDEX_ALLOCATION",
            r"C:\Users\Alice\Downloads\file.zip:Zone.Identifier",
            r"D:\x:y",
            // Boot files and the MSI rollback folder.
            r"C:\Boot",
            r"C:\Boot\BCD",
            r"C:\boot\x",
            r"C:\Config.Msi",
            r"C:\Config.Msi\abc.rbf",
        ] {
            assert!(is_protected(Path::new(p)), "should be protected: {p}");
            assert!(
                is_protected_dest(Path::new(p)),
                "dest should be protected: {p}"
            );
        }
        // A tilde not followed by a digit is an ordinary name.
        assert!(!is_protected(Path::new(r"D:\Games\~backup\save.dat")));
        assert!(!is_protected(Path::new(r"D:\Games\v1~beta\save.dat")));
        assert!(!is_protected(Path::new(r"D:\Bootleg\x")));
    }

    #[test]
    fn verbatim_prefix_is_stripped_only_for_drive_paths() {
        use super::strip_verbatim_prefix;
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\Windows")).as_deref(),
            Some(r"C:\Windows")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"C:\Users\x")).as_deref(),
            Some(r"C:\Users\x")
        );
        assert_eq!(strip_verbatim_prefix(Path::new(r"\\?\UNC\srv\share")), None);
        assert_eq!(strip_verbatim_prefix(Path::new(r"\\?\Volume{x}\a")), None);
    }

    #[cfg(windows)]
    #[test]
    fn existing_paths_are_checked_by_canonical_long_name() {
        // A real 8.3/case alias of a protected directory is caught by the
        // canonical check as well as the string filter.
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(is_protected(Path::new(&windir.to_lowercase())));
        assert!(is_protected(Path::new(&format!(r"{windir}\System32"))));
        // A temp dir under the user profile stays allowed after canonicalisation.
        let tmp = std::env::temp_dir().join("adho-protect-canon");
        std::fs::create_dir_all(&tmp).unwrap();
        // A real file whose long name merely contains `~<digit>`.
        let tilde = tmp.join("Report~1.txt");
        std::fs::write(&tilde, b"x").unwrap();
        let canon_ok = !is_protected(&tmp);
        let tilde_ok = !is_protected(&tilde);
        std::fs::remove_dir_all(&tmp).unwrap();
        // Existing paths are judged by their canonical long form, so an 8.3
        // temp dir (C:\Users\ADRIA~1\...) and `~1` file names are allowed.
        assert!(canon_ok, "temp dir should be allowed: {}", tmp.display());
        assert!(
            tilde_ok,
            "existing ~1 file should be allowed: {}",
            tilde.display()
        );
    }

    #[test]
    fn user_data_paths_are_allowed() {
        for p in [
            r"C:\Users\Alice\Downloads\file.zip",
            r"C:\Users\Alice\Documents\folder",
            r"C:\Users\Alice\AppData\Local\Temp\old.log",
            r"C:\Users\Alice\AppData\Local\Temp",
            r"C:\Users\Alice\AppData\Roaming\SomeApp\cache",
            r"D:\Games\save.dat",
            r"D:\Downloads\Images\photo.jpg",
            r"Z:\backup\2024\archive.7z",
        ] {
            assert!(!is_protected(Path::new(p)), "should be allowed: {p}");
        }
    }

    #[test]
    fn drive_roots_are_allowed_as_move_destinations() {
        for p in [r"C:\", r"D:\", r"Z:\"] {
            assert!(
                is_protected(Path::new(p)),
                "delete target must be protected: {p}"
            );
            assert!(
                !is_protected_dest(Path::new(p)),
                "move destination must be allowed: {p}"
            );
        }
        assert!(is_protected_dest(Path::new(r"C:\Windows")));
    }

    #[cfg(windows)]
    #[test]
    fn refuses_replaced_scan_targets_and_changed_volumes() {
        let root = std::env::temp_dir().join(format!("adho-scan-{}", rand::random::<u64>()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("item");
        std::fs::write(&path, "original").unwrap();
        let scan = super::scan_largest(root.to_string_lossy().into_owned(), 50, None);
        let token = scan["files"][0]["deleteTarget"]
            .as_str()
            .unwrap()
            .to_owned();
        std::fs::rename(&path, root.join("old")).unwrap();
        std::fs::write(&path, "new").unwrap();
        assert_eq!(super::delete_items(vec![token.clone()])["failed"], 1);
        std::fs::rename(&path, root.join("new")).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(super::delete_items(vec![token])["failed"], 1);
        let folder = super::delete_target(&path, true).unwrap();
        std::fs::rename(&path, root.join("old-dir")).unwrap();
        std::fs::create_dir_all(path.join("nested")).unwrap();
        let child = path.join("nested/data");
        std::fs::write(&child, "keep").unwrap();
        assert_eq!(super::delete_items(vec![folder])["failed"], 1);
        let current = super::delete_target(&path, true).unwrap();
        let mut changed: super::DeleteTarget = serde_json::from_str(&current).unwrap();
        changed.identity.volume ^= 1;
        assert_eq!(
            super::delete_items(vec![serde_json::to_string(&changed).unwrap()])["failed"],
            1
        );
        assert!(child.exists());
        let result = super::delete_items(vec![current]);
        assert_eq!(result["deleted"], 1, "{result}");
        assert!(!path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn parent_stays_pinned_until_file_operations_finish() {
        let root = std::env::temp_dir().join(format!("adho-parent-{}", rand::random::<u64>()));
        let folder = root.join("source");
        let moved = root.join("other");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("item.bin");
        std::fs::write(&file, "file").unwrap();
        let guard = super::pin_parent(&file).unwrap();
        assert!(std::fs::rename(&folder, &moved).is_err());
        drop(guard);
        assert_eq!(
            super::delete_items(vec![super::delete_target(&file, false).unwrap()])["deleted"],
            1
        );
        std::fs::rename(&folder, &moved).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn move_refuses_existing_destination_and_self_nesting() {
        use super::move_items;
        use std::fs;

        let root = std::env::temp_dir().join(format!(
            "ad-hyperoptimize-move-test-{}",
            rand::random::<u64>()
        ));
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&destination).unwrap();
        let source_file = source.join("same.txt");
        let destination_file = destination.join("same.txt");
        fs::write(&source_file, "source").unwrap();
        fs::write(&destination_file, "destination").unwrap();

        let result = move_items(
            vec![source_file.to_string_lossy().into_owned()],
            destination.to_string_lossy().into_owned(),
        );
        assert_eq!(result["moved"], 0);
        assert_eq!(fs::read_to_string(&source_file).unwrap(), "source");
        assert_eq!(
            fs::read_to_string(&destination_file).unwrap(),
            "destination"
        );

        let nested = source.join("nested");
        let result = move_items(
            vec![source.to_string_lossy().into_owned()],
            nested.to_string_lossy().into_owned(),
        );
        assert_eq!(result["moved"], 0);
        assert!(source_file.exists());
        assert!(!nested.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn junction_is_detected_as_reparse_point() {
        use super::is_reparse_point;
        use std::fs;
        use std::process::Command;

        let root = std::env::temp_dir().join(format!(
            "ad-hyperoptimize-junction-test-{}",
            rand::random::<u64>()
        ));
        let target = root.join("contents");
        let junction = root.join("junction");
        fs::create_dir_all(&target).unwrap();
        let output = Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .unwrap();
        if !output.status.success() {
            fs::remove_dir_all(&root).unwrap();
            panic!(
                "junction creation failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        assert!(is_reparse_point(&junction));
        assert!(super::create_pinned_directory(&junction.join("nested/folder")).is_err());
        assert!(!target.join("nested").exists());
        fs::write(target.join("a.bin"), vec![7u8; 128 * 1024]).unwrap();
        fs::write(target.join("b.bin"), vec![7u8; 128 * 1024]).unwrap();
        let excluded = root.join("NoDe_MoDuLeS");
        fs::create_dir(&excluded).unwrap();
        fs::write(excluded.join("ignored.bin"), vec![7u8; 128 * 1024]).unwrap();
        let result = super::scan_largest(root.to_string_lossy().into_owned(), 50, None);
        assert_eq!(result["fileCount"], 2);
        assert_eq!(result["totalSize"], 256 * 1024);
        assert_eq!(result["excludedEntries"], 2);
        assert_eq!(result["skippedErrors"], 0);
        let duplicates = super::scan_duplicates_in(&root);
        assert_eq!(duplicates["checked"], 2);
        assert_eq!(duplicates["groups"].as_array().unwrap().len(), 1);
        assert_eq!(duplicates["groups"][0]["count"], 2);
        assert_eq!(duplicates["totalWasted"], 128 * 1024);
        fs::remove_dir(&junction).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }
}
