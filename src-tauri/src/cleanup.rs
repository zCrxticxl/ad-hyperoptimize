//! Cleanup engine. Scan is read-only; deletion only runs on categories the
//! user explicitly selected, only inside hardcoded whitelisted roots, and
//! skips anything locked or younger than `min_age_hours`.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

struct Category {
    id: &'static str,
    name: &'static str,
    note: &'static str,
    min_age_hours: u64,
}

/// Scan cache entry; renamed when categories are added, so an older cached
/// scan does not hide them.
pub const CACHE_KEY: &str = "cleanup-3";

const RECYCLE_BIN: &str = "recycle_bin";

const CATS: &[Category] = &[
    Category {
        id: RECYCLE_BIN,
        name: "Recycle Bin",
        note:
            "Permanently deletes everything in your recycle bin. Check it first if you are unsure.",
        min_age_hours: 0,
    },
    Category {
        id: "win_temp",
        name: "Windows Temp",
        note: "C:\\Windows\\Temp, safe to clear; in-use files are skipped automatically.",
        min_age_hours: 24,
    },
    Category {
        id: "user_temp",
        name: "User Temp",
        note: "%TEMP%, safe to clear; in-use files are skipped automatically.",
        min_age_hours: 24,
    },
    Category {
        id: "wu_cache",
        name: "Windows Update download cache",
        note: "SoftwareDistribution\\Download, already-installed update payloads.",
        min_age_hours: 72,
    },
    Category {
        id: "dx_shader",
        name: "Graphics shader cache",
        note: "Rebuilt on demand; first game launches recompile shaders (brief stutter once).",
        min_age_hours: 0,
    },
    Category {
        id: "thumb_cache",
        name: "Thumbnail cache",
        note: "Explorer rebuilds thumbnails as folders are opened.",
        min_age_hours: 0,
    },
    Category {
        id: "crash_dumps",
        name: "Crash dumps (WER)",
        note: "Old crash reports. Keep if you're actively debugging a problem.",
        min_age_hours: 0,
    },
    Category {
        id: "chrome_cache",
        name: "Chrome HTTP cache",
        note: "Close Chrome first. Pages reload slower once.",
        min_age_hours: 0,
    },
    Category {
        id: "edge_cache",
        name: "Edge HTTP cache",
        note: "Close Edge first. Pages reload slower once.",
        min_age_hours: 0,
    },
    Category {
        id: "brave_cache",
        name: "Brave HTTP cache",
        note: "Close Brave first. Cookies, bookmarks and passwords are kept.",
        min_age_hours: 0,
    },
    Category {
        id: "firefox_cache",
        name: "Firefox HTTP cache",
        note: "Local cache entries only. Bookmarks, cookies and history are kept.",
        min_age_hours: 0,
    },
    Category {
        id: "opera_cache",
        name: "Opera and Opera GX cache",
        note: "Close Opera first. Cookies, bookmarks and passwords are kept.",
        min_age_hours: 0,
    },
    Category {
        id: "discord_cache",
        name: "Discord cache",
        note: "Close Discord first. You stay signed in; images load slower once.",
        min_age_hours: 0,
    },
    Category {
        id: "steam_cache",
        name: "Steam browser cache",
        note: "Close Steam first. You stay signed in; the store loads slower once.",
        min_age_hours: 0,
    },
    Category {
        id: "steam_shader",
        name: "Steam shader cache",
        note: "Steam downloads it again when needed. Games may stutter briefly on the next start.",
        min_age_hours: 0,
    },
    Category {
        id: "amd_setup",
        name: "AMD driver setup files",
        note: "Unpacked installers in C:\\AMD. The installed driver is not affected.",
        min_age_hours: 24,
    },
];

fn browser_caches(base: &Path, firefox: bool) -> Vec<PathBuf> {
    if !base.is_absolute() || crate::diskanalyzer::has_reparse_ancestor(base) {
        return vec![];
    }
    let Ok(profiles) = fs::read_dir(base) else {
        return vec![];
    };
    profiles
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !firefox
                && name != "Default"
                && !name
                    .strip_prefix("Profile ")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            let target = entry
                .path()
                .join(if firefox { r"cache2\entries" } else { "Cache" });
            (target.is_dir() && !crate::diskanalyzer::has_reparse_ancestor(&target))
                .then_some(target)
        })
        .collect()
}

/// Cache folders of one Chromium profile folder. Everything else in there
/// (cookies, sign-ins, settings) is never listed.
fn chromium_caches(profile: &Path) -> Vec<PathBuf> {
    ["Cache", "Code Cache", "GPUCache"]
        .iter()
        .map(|name| profile.join(name))
        .collect()
}

#[cfg(windows)]
fn steam_shader_roots() -> Vec<PathBuf> {
    crate::gamestorage::steam_libraries()
        .iter()
        .map(PathBuf::from)
        // A library can be on a removed drive; network paths are never cleaned.
        .filter(|lib| {
            matches!(lib.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::Disk(_)))
        })
        .map(|lib| lib.join(r"steamapps\shadercache"))
        .filter(|p| p.is_dir() && !crate::diskanalyzer::has_reparse_ancestor(p))
        .collect()
}

#[cfg(not(windows))]
fn steam_shader_roots() -> Vec<PathBuf> {
    vec![]
}

/// Cleanup roots of a category: (path, per-user). Machine roots are built
/// from the Windows API / HKLM, never from the environment: the elevated app
/// inherits `%WINDIR%`/`%TEMP%` from its caller, and `HKCU\Environment`
/// (user-writable) could point "User Temp" at `C:\Windows\System32`.
fn cat_roots(id: &str) -> Vec<(PathBuf, bool)> {
    let machine = |p: PathBuf| (p, false);
    let user = |p: PathBuf| (p, true);
    match id {
        "win_temp" | "wu_cache" | "steam_shader" | "amd_setup" => {
            cat_paths(id).into_iter().map(machine).collect()
        }
        "crash_dumps" => {
            let mut v = cat_paths(id);
            let queue = v.pop();
            v.into_iter().map(user).chain(queue.map(machine)).collect()
        }
        _ => cat_paths(id).into_iter().map(user).collect(),
    }
}

fn cat_paths(id: &str) -> Vec<PathBuf> {
    let local = dirs::cache_dir().unwrap_or_default(); // %LOCALAPPDATA%
    let windir = crate::ps::windows_dir();
    #[cfg(windows)]
    let program_data = crate::statestore::program_data_dir().unwrap_or_default();
    #[cfg(not(windows))]
    let program_data = PathBuf::from("C:\\ProgramData");
    match id {
        "win_temp" => vec![PathBuf::from(format!("{windir}\\Temp"))],
        "user_temp" => vec![std::env::temp_dir()],
        "wu_cache" => vec![PathBuf::from(format!(
            "{windir}\\SoftwareDistribution\\Download"
        ))],
        "dx_shader" => vec![
            local.join("D3DSCache"),
            local.join("NVIDIA\\DXCache"),
            local.join("NVIDIA\\GLCache"),
            local.join("AMD\\DxCache"),
            local.join("AMD\\DxcCache"),
            local.join("AMD\\VkCache"),
            local.join("AMD\\GLCache"),
        ],
        "thumb_cache" => vec![local.join("Microsoft\\Windows\\Explorer")],
        "crash_dumps" => vec![
            local.join("CrashDumps"),
            program_data.join("Microsoft\\Windows\\WER\\ReportQueue"),
        ],
        "chrome_cache" => browser_caches(&local.join(r"Google\Chrome\User Data"), false),
        "edge_cache" => browser_caches(&local.join(r"Microsoft\Edge\User Data"), false),
        "brave_cache" => {
            browser_caches(&local.join(r"BraveSoftware\Brave-Browser\User Data"), false)
        }
        "firefox_cache" => browser_caches(&local.join(r"Mozilla\Firefox\Profiles"), true),
        "opera_cache" => ["Opera GX Stable", "Opera Stable"]
            .iter()
            .map(|n| local.join("Opera Software").join(n))
            .flat_map(|base| {
                chromium_caches(&base)
                    .into_iter()
                    .chain(chromium_caches(&base.join("Default")))
            })
            .collect(),
        "discord_cache" => chromium_caches(&dirs::config_dir().unwrap_or_default().join("discord")),
        "steam_cache" => chromium_caches(&local.join(r"Steam\htmlcache\Default")),
        "steam_shader" => steam_shader_roots(),
        "amd_setup" => {
            let drive = windir.get(..2).unwrap_or("C:");
            vec![PathBuf::from(format!("{drive}\\AMD"))]
        }
        _ => vec![],
    }
}

#[cfg(windows)]
fn is_link(md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(md: &fs::Metadata) -> bool {
    md.file_type().is_symlink()
}

fn walk(root: &Path, min_age: Duration, files: &mut Vec<(PathBuf, u64)>) {
    // Iterative BFS: an explicit stack instead of recursion, so hostile
    // deep temp trees cannot overflow the call stack.
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if crate::diskanalyzer::is_reparse_point(&dir) {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let now = SystemTime::now();
        for entry in rd.flatten() {
            let p = entry.path();
            // Comes with the directory listing and never follows links, so
            // no file has to be opened here.
            let Ok(md) = entry.metadata() else {
                continue;
            };
            if is_link(&md) {
                continue;
            }
            if md.is_dir() {
                stack.push(p);
            } else if md.is_file() {
                let old_enough = md
                    .modified()
                    .ok()
                    .and_then(|m| now.duration_since(m).ok())
                    .map(|age| age >= min_age)
                    .unwrap_or(false);
                if old_enough || min_age.is_zero() {
                    files.push((p, md.len()));
                }
            }
        }
    }
}

/// True when `root` (canonical) lies strictly inside `home` (canonical).
fn is_inside(root: &Path, home: &Path) -> bool {
    root != home && root.starts_with(home)
}

/// A per-user root must resolve to a folder inside this user's profile (the
/// profile path comes from the account, not from redirectable variables);
/// machine roots are fixed. Anything else is never walked or cleaned.
fn root_allowed(root: &Path, per_user: bool) -> bool {
    if !per_user {
        return true;
    }
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    // Cleanup rechecks canonical Windows paths, unlike disk-analyzer input.
    // Normalize only the local-drive prefix; UNC/device roots stay refused.
    let Some(protection_path) = crate::diskanalyzer::strip_verbatim_prefix(root) else {
        return false;
    };
    match (fs::canonicalize(root), fs::canonicalize(home)) {
        (Ok(r), Ok(h)) => {
            is_inside(&r, &h) && !crate::diskanalyzer::is_protected(Path::new(&protection_path))
        }
        _ => false,
    }
}

const TEMP_REFUSED: &str = "user_temp_refused";

fn dedicated_temp(root: &Path, home: &Path, personal: &[PathBuf]) -> bool {
    let expected = home.join("AppData").join("Local").join("Temp");
    let normalized = |p: &Path| {
        PathBuf::from(
            p.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_uppercase(),
        )
    };
    let root = normalized(root);
    root == normalized(&expected)
        && !personal.iter().any(|dir| {
            let dir = normalized(dir);
            dir.starts_with(&root) || root.starts_with(dir)
        })
}

#[cfg(windows)]
fn personal_dirs() -> Option<Vec<PathBuf>> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
        FOLDERID_OneDrive, FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath,
        KF_FLAG_DONT_VERIFY,
    };
    // Read configured locations even if the folders do not exist yet.
    [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Music,
        FOLDERID_OneDrive,
        FOLDERID_Pictures,
        FOLDERID_Videos,
    ]
    .iter()
    .map(|id| unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let value = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        value.ok().map(PathBuf::from)
    })
    .collect()
}

#[cfg(not(windows))]
fn personal_dirs() -> Option<Vec<PathBuf>> {
    None
}

fn user_temp_allowed(root: &Path) -> bool {
    let Some(home) = dirs::home_dir().and_then(|p| fs::canonicalize(p).ok()) else {
        return false;
    };
    let Ok(root) = fs::canonicalize(root) else {
        return false;
    };
    let Some(mut personal) = personal_dirs() else {
        return false;
    };
    personal.extend(
        ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from),
    );
    if !dedicated_temp(&root, &home, &personal) {
        return false;
    }
    for dir in &mut personal {
        match fs::canonicalize(&*dir) {
            Ok(p) => *dir = p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    dedicated_temp(&root, &home, &personal)
}

fn collect(id: &str, min_age_hours: u64) -> Result<Vec<(PathBuf, u64)>, &'static str> {
    let mut files = Vec::new();
    for (root, per_user) in cat_roots(id) {
        if id == "user_temp"
            && (!root_allowed(&root, per_user)
                || !user_temp_allowed(&root)
                || crate::diskanalyzer::has_reparse_ancestor(&root))
        {
            return Err(TEMP_REFUSED);
        }
        if root.exists() && root_allowed(&root, per_user) {
            walk(&root, Duration::from_secs(min_age_hours * 3600), &mut files);
        }
    }
    Ok(files)
}

/// The signed-in user's recycle bin on all drives, through the shell API: its
/// files are never touched by path.
#[cfg(windows)]
mod recycle_bin {
    #[repr(C)]
    #[derive(Default)]
    struct QueryInfo {
        size: u32,
        bytes: i64,
        items: i64,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryRecycleBinW(root: *const u16, info: *mut QueryInfo) -> i32;
        fn SHEmptyRecycleBinW(hwnd: *mut std::ffi::c_void, root: *const u16, flags: u32) -> i32;
    }
    /// SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND; the page
    /// asks for confirmation itself.
    const SILENT: u32 = 0x1 | 0x2 | 0x4;

    /// (bytes, items)
    pub fn size() -> Result<(u64, u64), String> {
        let mut info = QueryInfo {
            size: std::mem::size_of::<QueryInfo>() as u32,
            ..Default::default()
        };
        // SAFETY: a null root means all drives; `info` carries its own size.
        let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
        if hr < 0 {
            return Err(format!("Recycle Bin: 0x{hr:08X}"));
        }
        Ok((info.bytes.max(0) as u64, info.items.max(0) as u64))
    }

    pub fn empty() -> Result<(), String> {
        // SAFETY: no owner window, all drives.
        let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SILENT) };
        if hr < 0 {
            return Err(format!("Recycle Bin: 0x{hr:08X}"));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod recycle_bin {
    pub fn size() -> Result<(u64, u64), String> {
        Ok((0, 0))
    }
    pub fn empty() -> Result<(), String> {
        Ok(())
    }
}

/// Empties the recycle bin; returns (freed bytes, deleted items).
fn empty_recycle_bin() -> Result<(u64, u64), String> {
    let (bytes, items) = recycle_bin::size()?;
    if items == 0 {
        return Ok((0, 0));
    }
    recycle_bin::empty()?;
    let (left, left_items) = recycle_bin::size()?;
    Ok((bytes.saturating_sub(left), items.saturating_sub(left_items)))
}

/// Read-only scan: what could be freed, per category.
pub fn scan() -> Value {
    let out: Vec<Value> = crate::ps::parallel(CATS, |c| {
        if c.id == RECYCLE_BIN {
            let size = recycle_bin::size();
            let (bytes, items) = size.clone().unwrap_or_default();
            return json!({
                "id": c.id, "name": c.name, "note": c.note,
                "fileCount": items, "bytes": bytes, "paths": [], "error": size.err(),
            });
        }
        let result = collect(c.id, c.min_age_hours);
        let error = result.as_ref().err().copied();
        let files = result.unwrap_or_default();
        let bytes: u64 = files.iter().map(|(_, s)| s).sum();
        json!({
            "id": c.id, "name": c.name, "note": c.note,
            "fileCount": files.len(), "bytes": bytes, "error": error,
            "paths": cat_paths(c.id).iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        })
    });
    json!(out)
}

/// Delete files in the selected categories. Locked/in-use files are skipped.
pub fn clean(category_ids: Vec<String>) -> Value {
    let mut freed: u64 = 0;
    let mut deleted = 0usize;
    let mut skipped = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for id in &category_ids {
        let Some(c) = CATS.iter().find(|c| c.id == id) else {
            continue;
        };
        if c.id == RECYCLE_BIN {
            match empty_recycle_bin() {
                Ok((bytes, items)) => {
                    freed += bytes;
                    deleted += items as usize;
                }
                Err(e) => errors.push(e),
            }
            continue;
        }
        for (root, per_user) in cat_roots(c.id) {
            let approve = || {
                if !root_allowed(&root, per_user) {
                    return None;
                }
                let guard = safe_delete::ApprovedRoot::open(&root).ok()?;
                let canonical = fs::canonicalize(&root).ok()?;
                if !root_allowed(&canonical, per_user)
                    || (c.id == "user_temp" && !user_temp_allowed(&canonical))
                {
                    return None;
                }
                Some(guard)
            };
            let Some(approved_root) = approve() else {
                if c.id == "user_temp" {
                    errors.push(TEMP_REFUSED.into());
                }
                continue;
            };
            let mut files = Vec::new();
            walk(
                &root,
                Duration::from_secs(c.min_age_hours * 3600),
                &mut files,
            );
            for (path, size) in files {
                match approved_root.delete_file(&path) {
                    Ok(()) => {
                        freed += size;
                        deleted += 1;
                    }
                    // locked, permission, or the path no longer resolves to
                    // a plain file inside the root: never force
                    Err(_) => skipped += 1,
                }
            }
            // Keep empty directories: pathname-based sweeps can follow a
            // concurrently replaced junction outside the approved boundary.
        }
    }
    json!({ "freedBytes": freed, "deleted": deleted, "skippedInUse": skipped, "errors": errors })
}

/// Race-free single-file deletion for the elevated cleaner.
///
/// Roots such as `C:\Windows\Temp` are writable by unprivileged users, so a
/// path-based check followed by `remove_file` is a TOCTOU window: a local
/// user can swap a parent directory for a junction between the check and
/// the delete and make the elevated process delete a protected file. Here
/// the file is opened ONCE by handle (`FILE_FLAG_OPEN_REPARSE_POINT`, so a
/// final-component link is opened itself, never followed), every check runs
/// on that handle, and the delete is issued on the same handle:
/// 1. `GetFileInformationByHandle`: must be a plain, single-link file (no
///    reparse point, no directory, no hard link to another location);
/// 2. `GetFinalPathNameByHandleW`: the object actually opened must still lie
///    strictly under the canonical cleanup root (catches junctions planted in
///    any intermediate component);
/// 3. `SetFileInformationByHandle(FileDispositionInfo)`: deletes exactly the
///    object that was verified.
///
/// The Win32 calls are declared directly (same pattern as the PDH bindings
/// in monitor.rs): Cargo.toml has no `windows`/`windows-sys` dependency.
#[cfg(windows)]
pub(crate) mod safe_delete {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;

    const DELETE: u32 = 0x0001_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x0000_0080;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    /// FILE_INFO_BY_HANDLE_CLASS::FileDispositionInfo
    const FILE_DISPOSITION_INFO_CLASS: i32 = 4;
    /// FILE_NAME_NORMALIZED | VOLUME_NAME_DOS
    const FINAL_PATH_FLAGS: u32 = 0;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    /// BY_HANDLE_FILE_INFORMATION
    #[repr(C)]
    #[derive(Default)]
    struct ByHandleFileInformation {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        volume_serial_number: u32,
        file_size_high: u32,
        file_size_low: u32,
        number_of_links: u32,
        file_index_high: u32,
        file_index_low: u32,
    }

    /// FILE_DISPOSITION_INFO (`BOOLEAN DeleteFile`)
    #[repr(C)]
    struct FileDispositionInfo {
        delete_file: u8,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn GetFileInformationByHandle(h: Handle, info: *mut ByHandleFileInformation) -> i32;
        fn GetFinalPathNameByHandleW(h: Handle, buf: *mut u16, len: u32, flags: u32) -> u32;
        fn SetFileInformationByHandle(h: Handle, class: i32, info: *const c_void, size: u32)
            -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    struct Owned(Handle);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: self.0 is a valid handle returned by CreateFileW.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn final_path(h: &Owned) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        loop {
            // SAFETY: buf is a writable buffer of buf.len() u16s.
            let n = unsafe {
                GetFinalPathNameByHandleW(h.0, buf.as_mut_ptr(), buf.len() as u32, FINAL_PATH_FLAGS)
            } as usize;
            if n == 0 {
                return None;
            }
            if n < buf.len() {
                return Some(String::from_utf16_lossy(&buf[..n]));
            }
            if n > 32_768 {
                return None;
            }
            buf.resize(n + 1, 0);
        }
    }

    /// Normalise a `\\?\C:\…` final/canonical path for comparison.
    fn norm(p: &str) -> String {
        p.strip_prefix(r"\\?\")
            .unwrap_or(p)
            .trim_end_matches('\\')
            .to_lowercase()
    }

    // Expand 8.3 components without resolving junctions. Windows can supply a
    // short profile name in TEMP even when the directory is an ordinary one.
    fn expanded_name(path: &Path) -> Result<String, String> {
        use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;
        let input = wide(path);
        let mut output = vec![0u16; 32_768];
        // SAFETY: input is NUL-terminated and output holds the specified units.
        let len =
            unsafe { GetLongPathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32) }
                as usize;
        if len == 0 || len >= output.len() {
            return Err("could not expand the directory name".into());
        }
        String::from_utf16(&output[..len]).map_err(|e| e.to_string())
    }

    /// True when `final_path` lies strictly below `root` (both as returned
    /// by GetFinalPathNameByHandleW / canonicalize).
    pub(super) fn is_strictly_under(final_path: &str, root: &str) -> bool {
        let (f, r) = (norm(final_path), norm(root));
        // A `\\?\UNC\…` root or target never qualifies.
        if f.starts_with("unc\\") || r.starts_with("unc\\") || r.is_empty() {
            return false;
        }
        f.len() > r.len() + 1 && f.starts_with(&r) && f.as_bytes()[r.len()] == b'\\'
    }

    #[cfg(test)]
    pub fn delete_file_under(path: &Path, root: &Path) -> Result<(), String> {
        ApprovedRoot::open(root)?.delete_file(path)
    }

    pub struct ApprovedRoot {
        path: String,
        // Deny delete sharing for the full lifetime of the directory chain.
        _handles: Vec<Owned>,
    }

    impl ApprovedRoot {
        pub fn open(root: &Path) -> Result<Self, String> {
            Self::open_with_sharing(root, FILE_SHARE_READ | FILE_SHARE_WRITE)
        }

        pub(crate) fn for_creation(root: &Path) -> Result<Self, String> {
            Self::open_with_sharing(root, FILE_SHARE_READ)
        }

        fn open_with_sharing(root: &Path, sharing: u32) -> Result<Self, String> {
            let canonical = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
            let expected = norm(&canonical.to_string_lossy());
            if expected != norm(&root.to_string_lossy())
                && (crate::diskanalyzer::has_reparse_ancestor(root)
                    || expected != norm(&expanded_name(root)?))
            {
                return Err("cleanup root was redirected".into());
            }
            let mut handles = Vec::new();
            for ancestor in canonical.ancestors() {
                if ancestor.parent().is_none() {
                    continue;
                }
                let name = wide(ancestor);
                // SAFETY: name is NUL-terminated; the handle is owned below.
                let raw = unsafe {
                    CreateFileW(
                        name.as_ptr(),
                        FILE_READ_ATTRIBUTES | 0x1, // FILE_LIST_DIRECTORY enforces share-access checks
                        sharing,
                        std::ptr::null_mut(),
                        OPEN_EXISTING,
                        FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                        std::ptr::null_mut(),
                    )
                };
                if raw == INVALID_HANDLE_VALUE || raw.is_null() {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                let handle = Owned(raw);
                let mut info = ByHandleFileInformation::default();
                // SAFETY: handle and output buffer are valid.
                if unsafe { GetFileInformationByHandle(handle.0, &mut info) } == 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                if info.file_attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    || info.file_attributes & FILE_ATTRIBUTE_DIRECTORY == 0
                {
                    return Err("cleanup root contains a reparse point or non-directory".into());
                }
                handles.push(handle);
            }
            let path = canonical.to_string_lossy().into_owned();
            if handles
                .first()
                .and_then(final_path)
                .is_none_or(|p| norm(&p) != norm(&path))
            {
                return Err("cleanup root changed while opening".into());
            }
            Ok(Self {
                path,
                _handles: handles,
            })
        }

        pub fn delete_file(&self, path: &Path) -> Result<(), String> {
            delete_file_checked(path, &self.path)
        }
    }

    fn delete_file_checked(path: &Path, root_canon: &str) -> Result<(), String> {
        let name = wide(path);
        // SAFETY: name is NUL-terminated; all other pointers are null/valid.
        let raw = unsafe {
            CreateFileW(
                name.as_ptr(),
                DELETE | FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let h = Owned(raw);

        let mut info = ByHandleFileInformation::default();
        // SAFETY: info is a valid, writable BY_HANDLE_FILE_INFORMATION.
        if unsafe { GetFileInformationByHandle(h.0, &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if info.file_attributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return Err("not a plain file".into());
        }
        if info.number_of_links != 1 {
            return Err("hard-linked file".into());
        }

        let fp = final_path(&h).ok_or("cannot resolve final path")?;
        if !is_strictly_under(&fp, root_canon) {
            return Err(format!("{fp} is outside the cleanup root"));
        }

        let disp = FileDispositionInfo { delete_file: 1 };
        // SAFETY: disp is a valid FILE_DISPOSITION_INFO of the given size.
        let ok = unsafe {
            SetFileInformationByHandle(
                h.0,
                FILE_DISPOSITION_INFO_CLASS,
                &disp as *const FileDispositionInfo as *const c_void,
                std::mem::size_of::<FileDispositionInfo>() as u32,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}

/// Non-Windows builds (unit tests on dev hosts): plain path-based delete
/// with the reparse-ancestor guard; the elevated TOCTOU threat only exists
/// on Windows.
#[cfg(not(windows))]
pub(crate) mod safe_delete {
    use std::path::Path;

    pub struct ApprovedRoot(std::path::PathBuf);
    impl ApprovedRoot {
        pub(crate) fn for_creation(root: &Path) -> Result<Self, String> {
            Self::open(root)
        }

        pub fn open(root: &Path) -> Result<Self, String> {
            std::fs::canonicalize(root)
                .map(Self)
                .map_err(|e| e.to_string())
        }
        pub fn delete_file(&self, path: &Path) -> Result<(), String> {
            delete_file_under(path, &self.0)
        }
    }

    pub fn delete_file_under(path: &Path, root: &Path) -> Result<(), String> {
        if !path.starts_with(root) || crate::diskanalyzer::has_reparse_ancestor(path) {
            return Err("outside root or behind a link".into());
        }
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::walk;
    use std::fs;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn accepts_the_short_name_of_a_plain_directory() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let root =
            std::env::temp_dir().join(format!("ad-clean-long-name-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        let input: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        let mut output = vec![0u16; 32_768];
        // SAFETY: input is NUL-terminated; output lives through the call.
        let len =
            unsafe { GetShortPathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32) }
                as usize;
        assert!(len > 0 && len < output.len());
        let short = std::path::PathBuf::from(std::ffi::OsString::from_wide(&output[..len]));
        // Volumes without 8.3 names return the original path.
        let guard = super::safe_delete::ApprovedRoot::open(&short).unwrap();
        assert!(fs::rename(&root, root.with_extension("other")).is_err());
        drop(guard);
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn approved_root_cannot_be_renamed_or_replaced_until_released() {
        let base = std::env::temp_dir().join(format!("ad-clean-root-{}", rand::random::<u64>()));
        let root = base.join("root");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("old.tmp"), "old").unwrap();
        // Match clean(): resolve the approved boundary before pinning it.
        let root = fs::canonicalize(root).unwrap();
        let approved = super::safe_delete::ApprovedRoot::open(&root).unwrap();
        assert!(fs::rename(&root, base.join("moved")).is_err());
        assert!(fs::rename(&base, base.with_extension("moved")).is_err());
        approved.delete_file(&root.join("old.tmp")).unwrap();
        drop(approved);
        fs::rename(&root, base.join("moved")).unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cleanup_scan_does_not_follow_junctions() {
        let root = std::env::temp_dir().join(format!(
            "ad-hyperoptimize-cleanup-test-{}",
            rand::random::<u64>()
        ));
        let scan_root = root.join("scan");
        let outside = root.join("outside");
        let junction = scan_root.join("junction");
        fs::create_dir_all(&scan_root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep.txt"), "keep").unwrap();

        let output = Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .output()
            .unwrap();
        if !output.status.success() {
            fs::remove_dir_all(&root).unwrap();
            panic!(
                "junction creation failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let mut files = Vec::new();
        walk(&scan_root, Duration::ZERO, &mut files);
        fs::remove_dir(&junction).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn final_path_containment() {
        use super::safe_delete::is_strictly_under;
        let root = r"\\?\C:\Windows\Temp";
        assert!(is_strictly_under(r"\\?\C:\Windows\Temp\a.tmp", root));
        assert!(is_strictly_under(r"\\?\C:\WINDOWS\TEMP\sub\a.tmp", root));
        assert!(!is_strictly_under(r"\\?\C:\Windows\Temp", root));
        assert!(!is_strictly_under(r"\\?\C:\Windows\TempX\a.tmp", root));
        assert!(!is_strictly_under(
            r"\\?\C:\Windows\System32\drivers\x.sys",
            root
        ));
        assert!(!is_strictly_under(r"\\?\UNC\srv\share\a", root));
        assert!(!is_strictly_under(r"\\?\C:\a", ""));
    }

    #[test]
    fn handle_delete_stays_inside_root_and_refuses_junction_escape() {
        use super::safe_delete::delete_file_under;
        let base = std::env::temp_dir().join(format!(
            "ad-hyperoptimize-safedel-test-{}",
            rand::random::<u64>()
        ));
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let inside_file = root.join("sub").join("old.tmp");
        fs::write(&inside_file, "x").unwrap();
        let keep = outside.join("keep.txt");
        fs::write(&keep, "keep").unwrap();

        // A plain file inside the root is deleted.
        delete_file_under(&inside_file, &root).unwrap();
        assert!(!inside_file.exists());

        // A file reached through a junction inside the root resolves
        // outside it and must be refused.
        let junction = root.join("j");
        let ok = Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .output()
            .unwrap()
            .status
            .success();
        let via_junction = junction.join("keep.txt");
        let escaped = ok && delete_file_under(&via_junction, &root).is_ok();
        // The junction itself is a reparse point, never deleted as a file.
        let junction_deleted = ok && delete_file_under(&junction, &root).is_ok();
        let keep_exists = keep.exists();
        if ok {
            fs::remove_dir(&junction).unwrap();
        }
        // A file outside the root is refused even by direct path.
        let direct = delete_file_under(&keep, &root).is_ok();
        fs::remove_dir_all(&base).unwrap();

        assert!(ok, "junction creation failed");
        assert!(!escaped, "deleted a file through a junction");
        assert!(!junction_deleted, "deleted a junction as a file");
        assert!(keep_exists);
        assert!(!direct);
    }
}

#[cfg(test)]
mod root_tests {
    use super::{cat_paths, cat_roots, dedicated_temp, is_inside, CATS};
    use std::path::Path;

    #[cfg(windows)]
    #[test]
    fn per_user_root_accepts_canonical_path_and_deletes_scanned_file() {
        let home = dirs::home_dir().unwrap();
        let root = home.join(format!("ad-clean-canonical-{}", rand::random::<u64>()));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("shader.dxcache");
        std::fs::write(&file, b"shader cache").unwrap();

        assert!(super::root_allowed(&root, true));
        let canonical = std::fs::canonicalize(&root).unwrap();
        let allowed = super::root_allowed(&canonical, true);
        if !allowed {
            std::fs::remove_dir_all(&root).unwrap();
        }
        assert!(allowed, "canonical per-user root was rejected");
        let approved = super::safe_delete::ApprovedRoot::open(&canonical).unwrap();
        let mut files = Vec::new();
        super::walk(&root, std::time::Duration::ZERO, &mut files);
        assert_eq!(files, vec![(file.clone(), 12)]);
        approved.delete_file(&files[0].0).unwrap();
        assert!(!file.exists());
        drop(approved);
        std::fs::remove_dir(&root).unwrap();
        assert!(!super::root_allowed(&home, true));
        assert!(!super::root_allowed(
            &std::fs::canonicalize(&home).unwrap(),
            true
        ));
        assert!(!super::root_allowed(
            &std::fs::canonicalize(crate::ps::windows_dir()).unwrap(),
            true
        ));
    }

    #[test]
    fn only_default_temp_outside_personal_folders_is_allowed() {
        let home = Path::new("Users/Alice");
        let temp = home.join("AppData/Local/Temp");
        assert!(dedicated_temp(&temp, home, &[]));
        for name in [
            "",
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Music",
            "Videos",
            "OneDrive",
            "Temp",
            "Documents/Temp",
            "AppData",
        ] {
            assert!(!dedicated_temp(&home.join(name), home, &[]));
        }
        for personal in [
            temp.clone(),
            temp.join("Photos"),
            home.join("AppData/Local"),
        ] {
            assert!(!dedicated_temp(&temp, home, &[personal]));
        }
    }

    #[test]
    fn per_user_roots_must_stay_inside_the_profile() {
        let home = Path::new("Users").join("me");
        let temp = home.join("AppData").join("Local").join("Temp");
        assert!(is_inside(&temp, &home));
        assert!(!is_inside(&home, &home));
        assert!(!is_inside(&Path::new("Windows").join("System32"), &home));
        assert!(!is_inside(
            &Path::new("Users").join("me2").join("Temp"),
            &home
        ));
    }

    #[test]
    fn every_category_root_is_classified() {
        for c in CATS {
            assert_eq!(cat_roots(c.id).len(), cat_paths(c.id).len(), "{}", c.id);
        }
        // Machine roots: Windows Temp, the update cache and the WER queue.
        let machine = |id: &str| cat_roots(id).iter().filter(|(_, u)| !u).count();
        assert_eq!(machine("win_temp"), 1);
        assert_eq!(machine("wu_cache"), 1);
        assert_eq!(machine("crash_dumps"), 1);
        assert_eq!(machine("user_temp"), 0);
        assert_eq!(machine("amd_setup"), 1);
        assert_eq!(machine("discord_cache"), 0);
        // The recycle bin is only ever emptied through the shell API.
        assert!(cat_paths(super::RECYCLE_BIN).is_empty());
    }

    /// Prints what a real scan finds, read-only:
    /// `cargo test --locked -- --ignored --nocapture cleanup_sizes_live`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn cleanup_sizes_live() {
        for c in super::scan().as_array().unwrap() {
            let mb = c["bytes"].as_u64().unwrap() / 1_048_576;
            println!("{} = {mb} MB, {} files", c["id"], c["fileCount"]);
        }
    }

    #[test]
    fn app_caches_never_include_sign_in_data() {
        for id in ["opera_cache", "discord_cache", "steam_cache"] {
            let paths = cat_paths(id);
            assert!(!paths.is_empty(), "{id}");
            for p in paths {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                assert!(
                    ["Cache", "Code Cache", "GPUCache"].contains(&name.as_str()),
                    "{id}: {name}"
                );
            }
        }
    }

    #[test]
    fn browser_discovery_selects_only_cache_directories() {
        let base = std::env::temp_dir().join(format!("ad-browser-{}", rand::random::<u64>()));
        for dir in [
            r"Default\Cache",
            r"Profile 2\Cache",
            r"Extensions\Cache",
            r"abc.default\cache2\entries",
        ] {
            std::fs::create_dir_all(base.join(dir)).unwrap();
        }
        std::fs::write(base.join(r"Default\Bookmarks"), "keep").unwrap();
        let mut chromium = super::browser_caches(&base, false);
        chromium.sort();
        assert_eq!(
            chromium,
            [base.join(r"Default\Cache"), base.join(r"Profile 2\Cache")]
        );
        assert_eq!(
            super::browser_caches(&base, true),
            [base.join(r"abc.default\cache2\entries")]
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
