#[cfg(windows)]
use crate::{safety, tweaks};
use serde_json::{json, Value};
#[cfg(windows)]
use std::path::PathBuf;

#[cfg(windows)]
const RGB_ID: &str = "openrgb_profile_login";
#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RGB_VALUE: &str = "ADHyperOptimize.OpenRGB";

pub(crate) fn profile_name(name: &str) -> bool {
    name.len() <= 100
        && (name.ends_with(".orp") || name.ends_with(".json"))
        && name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
}

#[cfg(windows)]
fn openrgb_exe() -> Result<Option<PathBuf>, String> {
    let Some(safety::RegVal::Str(base)) = tweaks::reg_read(
        "HKLM",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion",
        "ProgramFilesDir",
    )?
    else {
        return Err("Cannot locate Program Files".into());
    };
    let path = PathBuf::from(base).join(r"OpenRGB\OpenRGB.exe");
    Ok(path.is_file().then_some(path))
}

#[cfg(windows)]
fn profiles_dir() -> Result<PathBuf, String> {
    Ok(dirs::config_dir()
        .ok_or("Cannot locate the current user's configuration")?
        .join("OpenRGB"))
}

pub fn rgb_status() -> Result<Value, String> {
    #[cfg(windows)]
    {
        let exe = openrgb_exe()?;
        let mut profiles = Vec::new();
        let base = profiles_dir()?;
        for (dir, extension) in [(&base, ".orp"), (&base.join("profiles"), ".json")] {
            match std::fs::read_dir(dir) {
                Ok(entries) => {
                    for entry in entries {
                        let entry = entry.map_err(|e| e.to_string())?;
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.ends_with(extension)
                            && profile_name(&name)
                            && entry.file_type().map_err(|e| e.to_string())?.is_file()
                        {
                            profiles.push(name);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.to_string()),
            }
        }
        profiles.sort();
        let journal = safety::load_current_journal()?;
        let entry = tweaks::open_entry_id(&journal, RGB_ID);
        Ok(
            json!({"installed":exe.is_some(),"profiles":profiles,"entryId":entry,"command":tweaks::reg_read("HKCU",RUN_KEY,RGB_VALUE)?.and_then(|v|match v {safety::RegVal::Str(s)=>Some(s), _=>None})}),
        )
    }
    #[cfg(not(windows))]
    Err("Windows only".into())
}

pub fn rgb_enable(profile: &str) -> Result<Value, String> {
    if !profile_name(profile) {
        return Err("Invalid OpenRGB profile name".into());
    }
    #[cfg(windows)]
    {
        let engine = tweaks::engine_guard()?;
        let exe = openrgb_exe()?.ok_or("OpenRGB is not installed under Program Files")?;
        let base = profiles_dir()?;
        let (path, argument) = match profile.strip_suffix(".json") {
            Some(stem) => (base.join("profiles").join(profile), stem),
            None => (base.join(profile), profile),
        };
        if !path.is_file() || crate::diskanalyzer::has_reparse_ancestor(&path) {
            return Err("Choose an existing local OpenRGB profile".into());
        }
        // HKCU Run starts the vendor CLI at interactive sign-in, as the user.
        // Never start a renderer-selected executable in this privileged process.
        let command = format!(
            "\"{}\" --noautoconnect --profile \"{}\"",
            exe.display(),
            argument
        );
        if command.encode_utf16().count() > 260 {
            return Err("Login command exceeds the Windows Run limit".into());
        }
        if tweaks::reg_read("HKCU", RUN_KEY, RGB_VALUE)?.is_some() {
            return Err("The login entry already exists. Restore the previous entry first.".into());
        }
        let definition = tweaks::Tweak {
            id: RGB_ID,
            name: "OpenRGB profile at sign-in",
            category: "Gaming",
            description: "Load an existing OpenRGB profile once at sign-in.",
            rationale: "Keep a static lighting profile without starting the GUI.",
            impact: "Runs the OpenRGB CLI at sign-in.",
            risk: "Medium",
            requires_admin: false,
            reversible: true,
            actions: vec![tweaks::Action::RegSet {
                root: "HKCU",
                path: RUN_KEY,
                name: RGB_VALUE,
                value: safety::RegVal::Str(command.clone()),
            }],
        };
        let result = tweaks::apply_definition(definition, &engine)?;
        if tweaks::reg_read("HKCU", RUN_KEY, RGB_VALUE)? != Some(safety::RegVal::Str(command)) {
            return Err("Login setting could not be verified. See Reports for recovery.".into());
        }
        Ok(result)
    }
    #[cfg(not(windows))]
    Err("Windows only".into())
}

pub fn defender_games() -> Result<Value, String> {
    #[cfg(windows)]
    {
        let pref = crate::ps::run_json(
            r#"$ErrorActionPreference='Stop'
$p=Get-MpPreference
if (!$p.PSObject.Properties['ExclusionPath'] -or @($p.ExclusionPath) -contains 'N/A: Must be and administrator to view exclusions') { throw 'Exclusions are unavailable' }
@{ paths=@($p.ExclusionPath | Where-Object {$_} | ForEach-Object {[Environment]::ExpandEnvironmentVariables($_)}) }"#,
        )?;
        let paths = pref["paths"]
            .as_array()
            .ok_or("No Defender exclusion data")?;
        let mut exact = Vec::new();
        for value in paths {
            let path = value.as_str().ok_or("Unexpected Defender path")?;
            if !std::path::Path::new(path).is_absolute() && !path.contains(['*', '?']) {
                return Err("Windows did not disclose Defender exclusion paths".into());
            }
            if !path.contains(['*', '?', '%']) {
                exact.push(PathBuf::from(path.to_lowercase()));
            }
        }
        let games = crate::gamestorage::installed_games()
            .into_iter()
            .map(|g| {
                let path = PathBuf::from(g.path.to_lowercase());
                let covered = exact.iter().any(|parent| path.starts_with(parent));
                json!({"name":g.name,"path":g.path,"launcher":g.launcher,"covered":covered})
            })
            .collect::<Vec<_>>();
        Ok(json!({"games":games}))
    }
    #[cfg(not(windows))]
    Err("Windows only".into())
}

pub fn crash_events() -> Result<Value, String> {
    crate::ps::run_json(
        r#"$ErrorActionPreference='Stop'
$since=(Get-Date).AddDays(-14)
$errors=@()
$rows=@(foreach($log in 'System','Application'){
    try {
        $ids=if($log -eq 'System'){@(41,1001,4101,17,18,19)}else{@(1000,1001,1002)}
        $events=Get-WinEvent -FilterHashtable @{LogName=$log;Id=$ids;StartTime=$since} -MaxEvents 200
        foreach($e in $events){
            $kind=switch -regex ($e.ProviderName){
                '^Application Error$' {'appCrash'} '^Application Hang$' {'hang'}
                '^Microsoft-Windows-WER-SystemErrorReporting$' {'bugcheck'}
                '^Windows Error Reporting$' {'wer'}
                '^Microsoft-Windows-Kernel-Power$' {if($e.Id -eq 41){'power'}}
                '^Display$' {'gpuReset'} '^Microsoft-Windows-WHEA-Logger$' {'hardware'}
            }
            if(!$kind){continue}
            $data=@{}
            foreach($field in ([xml]$e.ToXml()).Event.EventData.Data){if($field.Name){$data[[string]$field.Name]=[string]$field.'#text'}}
            if($kind -eq 'wer'){
                if($data.EventName -notin 'BlueScreen','LiveKernelEvent'){continue}
                $kind=if($data.EventName -eq 'BlueScreen'){'bugcheck'}else{'liveKernel'}
                $data.ExceptionCode=$data.P1
                if([string]$data.Bucket -match '(?i)\b([a-z0-9_.-]+\.sys)\b'){$data.ModuleName=$matches[1]}
            }
            $app=if($data.AppName){$data.AppName}else{$data.ExeFileName}
            if($kind -eq 'bugcheck' -and [string]$data.param1 -match '^\s*(0x[0-9a-fA-F]+)'){ $data.ExceptionCode=$matches[1] }
            $details=[string]$e.Message
            @{kind=$kind;time=$e.TimeCreated.ToString('o');id=$e.Id;provider=$e.ProviderName;app=$app;module=$data.ModuleName;code=$data.ExceptionCode;detail=$details.Substring(0,[Math]::Min(1500,$details.Length))}
        }
    } catch {if($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*'){$errors+="$log`: $($_.Exception.Message)"}}
})
@{events=$rows;errors=$errors}"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rgb_profile_is_a_plain_file_name() {
        assert!(profile_name("Desk Blue.orp"));
        for bad in [
            "../Desk.orp",
            "--foo.orp",
            "x\".orp",
            "C:\\file.orp",
            "bad.bat",
        ] {
            assert!(!profile_name(bad));
        }
    }
}
