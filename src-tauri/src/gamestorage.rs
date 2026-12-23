//! Game storage check: where installed games live (Steam, Ubisoft Connect,
//! Epic) and what those drives are (SSD/HDD, bus, free space), plus whether
//! TRIM is enabled. Read-only.

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub name: String,
    pub launcher: &'static str,
    pub path: String,
    pub steam_app_id: Option<u32>,
}

/// Library paths from Steam's libraryfolders.vdf (`"path"  "D:\\SteamLibrary"`).
pub fn parse_vdf_paths(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("\"path\"")?.trim();
            let v = rest.strip_prefix('"')?.strip_suffix('"')?;
            Some(v.replace("\\\\", "\\"))
        })
        .collect()
}

/// A `"key"  "value"` field from an .acf/.vdf file.
pub fn vdf_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    text.lines().find_map(|l| {
        let rest = l.trim().strip_prefix(&needle)?.trim();
        Some(
            rest.strip_prefix('"')?
                .strip_suffix('"')?
                .replace("\\\\", "\\"),
        )
    })
}

/// Drive letter of a path ("D:\\Games\\x" -> 'D').
pub fn drive_letter(path: &str) -> Option<char> {
    let mut c = path.chars();
    let l = c.next()?.to_ascii_uppercase();
    (l.is_ascii_alphabetic() && c.next() == Some(':')).then_some(l)
}

#[cfg(windows)]
fn volume_identity(path: &str) -> Option<(String, Option<char>)> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumePathNameW(path: *const u16, volume: *mut u16, length: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(mount: *const u16, name: *mut u16, length: u32)
            -> i32;
    }
    let path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut volume = vec![0u16; 32768];
    if unsafe { GetVolumePathNameW(path.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) } == 0 {
        return None;
    }
    let length = volume.iter().position(|&c| c == 0)?;
    let letter = (length == 3)
        .then(|| drive_letter(&String::from_utf16_lossy(&volume[..length])))
        .flatten();
    let mut name = [0u16; 50];
    if unsafe {
        GetVolumeNameForVolumeMountPointW(volume.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    } == 0
    {
        return None;
    }
    let end = name.iter().position(|&c| c == 0)?;
    Some((
        String::from_utf16_lossy(&name[..end]).to_ascii_lowercase(),
        letter,
    ))
}

/// Steam's own folder and every library folder registered with it.
#[cfg(windows)]
pub fn steam_libraries() -> Vec<String> {
    let Ok(Some(crate::safety::RegVal::Str(steam))) =
        crate::tweaks::reg_read("HKCU", r"Software\Valve\Steam", "SteamPath")
    else {
        return vec![];
    };
    let steam = steam.replace('/', "\\");
    let mut libs = vec![steam.clone()];
    if let Ok(vdf) = std::fs::read_to_string(format!(r"{steam}\steamapps\libraryfolders.vdf")) {
        for p in parse_vdf_paths(&vdf) {
            if !libs.iter().any(|l| l.eq_ignore_ascii_case(&p)) {
                libs.push(p);
            }
        }
    }
    libs
}

#[cfg(windows)]
fn steam_games() -> Vec<Game> {
    let mut out = Vec::new();
    for lib in steam_libraries() {
        let apps = format!(r"{lib}\steamapps");
        for e in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Ok(acf) = std::fs::read_to_string(e.path()) else {
                continue;
            };
            if let (Some(name), Some(dir)) =
                (vdf_field(&acf, "name"), vdf_field(&acf, "installdir"))
            {
                out.push(Game {
                    name,
                    launcher: "Steam",
                    steam_app_id: vdf_field(&acf, "appid")
                        .and_then(|v| v.parse().ok())
                        .filter(|&id| id != 0),
                    path: format!(r"{apps}\common\{dir}"),
                });
            }
        }
    }
    out
}

#[cfg(windows)]
fn ubisoft_games() -> Vec<Game> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    let Ok(installs) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs", KEY_READ)
    else {
        return vec![];
    };
    installs
        .enum_keys()
        .flatten()
        .filter_map(|id| {
            let k = installs.open_subkey_with_flags(&id, KEY_READ).ok()?;
            let dir: String = k.get_value("InstallDir").ok()?;
            let dir = dir.replace('/', "\\");
            let name = dir
                .trim_end_matches('\\')
                .rsplit('\\')
                .next()
                .unwrap_or(&id)
                .to_string();
            Some(Game {
                name,
                launcher: "Ubisoft Connect",
                steam_app_id: None,
                path: dir,
            })
        })
        .collect()
}

#[cfg(windows)]
fn epic_games() -> Vec<Game> {
    let dir = format!(
        r"{}\Epic\EpicGamesLauncher\Data\Manifests",
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())
    );
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "item"))
        .filter_map(|e| {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
            Some(Game {
                name: v["DisplayName"].as_str()?.to_string(),
                launcher: "Epic",
                steam_app_id: None,
                path: v["InstallLocation"].as_str()?.to_string(),
            })
        })
        .collect()
}

#[cfg(windows)]
const DRIVES_PS: &str = r#"
$physical = @(Get-PhysicalDisk -ErrorAction Stop)
@(Get-Partition -ErrorAction Stop | ForEach-Object {
    $p = $_
    $disk = Get-Disk -Number $p.DiskNumber -ErrorAction SilentlyContinue
    $pd = @($physical | Where-Object {
        $disk.UniqueId -and $_.UniqueId -and $_.UniqueId -eq $disk.UniqueId
    })
    $v = $p | Get-Volume -ErrorAction SilentlyContinue
    if (-not $v) { return }
    [pscustomobject]@{ letter = $(if ([int]$p.DriveLetter -gt 0) { [string]$p.DriveLetter } else { '' });
        volumeId = [string]$v.Path; paths = @($p.AccessPaths | Where-Object { $_ -and -not $_.StartsWith('\\?\Volume{', [StringComparison]::OrdinalIgnoreCase) });
        media = $(if ($pd.Count -eq 1) { [string]$pd[0].MediaType } else { '' }); bus = [string]$disk.BusType;
        size = [int64]$v.Size; free = [int64]$v.SizeRemaining }
})
"#;

/// "NTFS DisableDeleteNotify = 0  (...)" -> Some(true) when TRIM is on.
pub fn parse_trim(out: &str) -> Option<bool> {
    out.lines().find_map(|l| {
        let rest = l.split("DisableDeleteNotify").nth(1)?;
        let digit = rest.trim_start_matches([' ', '=']).chars().next()?;
        l.contains("NTFS").then_some(digit == '0')
    })
}

#[cfg(windows)]
pub(crate) fn installed_games() -> Vec<Game> {
    let mut games = steam_games();
    games.extend(ubisoft_games());
    games.extend(epic_games());
    games.sort_by_key(|g| g.name.to_lowercase());
    games.truncate(300);
    games
}

pub fn check() -> Value {
    #[cfg(windows)]
    {
        let games = installed_games();
        let (drives, storage_error) = match crate::ps::run_json(DRIVES_PS) {
            Ok(Value::Array(a)) => (a, None),
            Ok(o @ Value::Object(_)) => (vec![o], None),
            Ok(Value::Null) => (vec![], None),
            Ok(_) => (
                vec![],
                Some("Unexpected storage inventory response".to_string()),
            ),
            Err(e) => (vec![], Some(e)),
        };
        let trim = crate::ps::exec(
            &format!(r"{}\fsutil.exe", crate::ps::system_dir()),
            &["behavior", "query", "DisableDeleteNotify"],
        )
        .ok()
        .and_then(|o| parse_trim(&o));
        json!({
            "games": games.iter().map(|g| {
                let volume = volume_identity(&g.path);
                json!({
                "name": g.name, "launcher": g.launcher, "path": g.path, "steamAppId":g.steam_app_id,
                "drive": volume.as_ref().and_then(|(_, letter)| *letter).map(String::from),
                "volumeId": volume.map(|(id, _)| id),
            })}).collect::<Vec<_>>(),
            "drives": drives,
            "storageError": storage_error,
            "trimEnabled": trim,
        })
    }
    #[cfg(not(windows))]
    json!({ "games": [], "drives": [], "error": "Windows only" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore = "Read-only Windows storage-provider integration probe"]
    fn live_volume_identity_matches_inventory() {
        let path = std::env::current_dir().unwrap();
        let (id, _) = volume_identity(path.to_str().unwrap()).expect("local workspace volume");
        let result = check();
        println!(
            "workspace volume: {id}; storage error: {}",
            result["storageError"]
        );
        assert!(result["storageError"].is_null(), "{result}");
        let drives = result["drives"].as_array().unwrap();
        assert!(
            drives.iter().any(|d| d["volumeId"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(&id))),
            "{result}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn disk_media_uses_unique_identity_not_provider_device_numbers() {
        let mocks = r#"
function Get-Partition { [pscustomobject]@{ DriveLetter=[char]'C'; DiskNumber=0; AccessPaths=@('C:\') } }
function Get-Disk { [pscustomobject]@{ UniqueId=$fixtureId; BusType='SATA' } }
function Get-PhysicalDisk {
    [pscustomobject]@{ DeviceId=0; UniqueId='other'; MediaType='SSD' }
    [pscustomobject]@{ DeviceId=9; UniqueId='actual'; MediaType='HDD' }
}
function Get-Volume { [pscustomobject]@{ Path='\\?\Volume{test}\'; Size=1000; SizeRemaining=500 } }
"#;
        for (id, expected) in [("actual", "HDD"), ("virtual", "")] {
            let v =
                crate::ps::run_json(&format!("$fixtureId='{id}'\n{mocks}\n{DRIVES_PS}")).unwrap();
            let disk = if v.is_array() { &v[0] } else { &v };
            assert_eq!(disk["media"], expected);
            assert_eq!(disk["bus"], "SATA");
        }
    }

    #[cfg(windows)]
    #[test]
    fn mounted_volume_inventory_keeps_its_identity_and_mount_path() {
        let mocks = r#"
function Get-Partition {
    [pscustomobject]@{ DriveLetter=[char]0; DiskNumber=7; AccessPaths=@('\\?\Volume{mounted}\', 'C:\Games\') }
    [pscustomobject]@{ DriveLetter=[char]'C'; DiskNumber=8; AccessPaths=@('C:\') }
}
function Get-Disk { [pscustomobject]@{ UniqueId='disk'; BusType='SATA' } }
function Get-PhysicalDisk { [pscustomobject]@{ UniqueId='disk'; MediaType='HDD' } }
function Get-Volume {
    [CmdletBinding()] param([Parameter(ValueFromPipeline=$true, Mandatory=$true)]$Partition)
    process {
        $id = if ($Partition.DiskNumber -eq 7) { 'mounted' } else { 'parent' }
        [pscustomobject]@{ Path="\\?\Volume{$id}\"; Size=1000; SizeRemaining=400 }
    }
}
"#;
        let v = crate::ps::run_json(&format!("{mocks}\n{DRIVES_PS}")).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
        let disk = &v[0];
        assert_eq!(disk["letter"], "");
        assert_eq!(disk["volumeId"], r"\\?\Volume{mounted}\");
        assert_eq!(disk["paths"], json!([r"C:\Games\"]));
        assert_eq!(disk["media"], "HDD");
        assert_eq!(v[1]["volumeId"], r"\\?\Volume{parent}\");
        assert_eq!(v[1]["letter"], "C");
    }

    #[test]
    fn parses_steam_library_files() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(
            parse_vdf_paths(vdf),
            vec![r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]
        );
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"359550\"\n\t\"name\"\t\t\"Tom Clancy's Rainbow Six Siege\"\n\t\"installdir\"\t\t\"Tom Clancy's Rainbow Six Siege\"\n}";
        assert_eq!(
            vdf_field(acf, "name").as_deref(),
            Some("Tom Clancy's Rainbow Six Siege")
        );
        assert_eq!(drive_letter(r"d:\Games"), Some('D'));
        assert_eq!(drive_letter(r"\\server\share"), None);
    }

    #[test]
    fn parses_trim_state() {
        assert_eq!(parse_trim("NTFS DisableDeleteNotify = 0  (Allows TRIM operations to be sent to the storage device)\nReFS DisableDeleteNotify = 0"), Some(true));
        assert_eq!(
            parse_trim("NTFS DisableDeleteNotify = 1  (Deaktiviert)"),
            Some(false)
        );
        assert_eq!(parse_trim("garbage"), None);
    }
}
