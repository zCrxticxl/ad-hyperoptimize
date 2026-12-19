use crate::ps;
use serde_json::Value;
#[cfg(windows)]
mod live;

pub fn windows() -> Result<Value, String> {
    ps::run_json(
        r#"@{ windows = @(Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object {
        $time = $_.StartTime
        if ($time) { @{ pid=$_.Id; name=$_.ProcessName; started=$time.ToFileTimeUtc().ToString() } }
    } | Sort-Object { $_.name }) }"#,
    )
}

fn overlay(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "gameoverlayrenderer.dll" | "gameoverlayrenderer64.dll" => Some("Steam"),
        "discordhook.dll" | "discordhook64.dll" => Some("Discord"),
        "eosovh-win32-shipping.dll" | "eosovh-win64-shipping.dll" => Some("Epic Online Services"),
        "igo32.dll" | "igo64.dll" => Some("EA"),
        "graphics-hook32.dll" | "graphics-hook64.dll" => Some("OBS / Streamlabs"),
        "rtsshooks.dll" | "rtsshooks64.dll" => Some("RivaTuner Statistics Server"),
        "nvspcap.dll" | "nvspcap64.dll" => Some("NVIDIA Capture"),
        "amdihk32.dll" | "amdihk64.dll" | "amddvr64.dll" => Some("AMD Software"),
        "steamoverlayvulkanlayer.dll" | "steamoverlayvulkanlayer64.dll" => Some("Steam Vulkan"),
        "vklayer_steam_fossilize.dll" | "vklayer_steam_fossilize64.dll" => Some("Steam Fossilize"),
        "overlayrenderer.dll" | "overlayrenderer64.dll" => Some("GOG Galaxy"),
        _ => None,
    }
}

pub fn inspect(pid: u32, started: &str) -> Result<Value, String> {
    let ticks: i64 = started.parse().map_err(|_| "Invalid process start time")?;
    if ticks <= 0 || pid == 0 {
        return Err("Invalid process identity".into());
    }
    #[cfg(windows)]
    {
        live::sample(pid, ticks as u64)
    }
    #[cfg(not(windows))]
    Err("Windows only".into())
}

pub fn layers() -> Result<Value, String> {
    // Enumerate registration names and DWORDs only. Never open a third-party
    // manifest or load the library referenced by it.
    ps::run_json(
        r#"$ErrorActionPreference='Stop'
$rows=@(foreach($scope in 'HKLM','HKCU'){
    foreach($view in 'Registry64','Registry32'){
        $hive=if($scope -eq 'HKCU'){'CurrentUser'}else{'LocalMachine'}
        $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,$view)
        try {
            $key=$base.OpenSubKey('SOFTWARE\Khronos\Vulkan\ImplicitLayers')
            if($key){try {foreach($name in $key.GetValueNames()){
                $enabled=if($key.GetValueKind($name) -eq 'DWord'){ $key.GetValue($name) -eq 0 }else{ $null }
                @{scope=$scope;view=$view;manifest=$name;enabled=$enabled}
            }} finally {$key.Close()}}
        } finally {$base.Close()}
    }
})
@{layers=$rows}"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_overlay_names_are_reported() {
        assert_eq!(overlay("DiscordHook64.DLL"), Some("Discord"));
        assert_eq!(
            overlay("SteamOverlayVulkanLayer64.dll"),
            Some("Steam Vulkan")
        );
        assert_eq!(
            overlay("VkLayer_steam_fossilize64.dll"),
            Some("Steam Fossilize")
        );
        assert_eq!(overlay("not-DiscordHook64.dll"), None);
        assert_eq!(overlay("d3d12.dll"), None);
        assert!(inspect(42, "not a timestamp").is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "read-only smoke test needs an interactive Windows desktop"]
    fn interactive_game_diagnostics() {
        let windows = windows().unwrap();
        let targets = windows["windows"].as_array().unwrap();
        let mut readable = 0;
        for w in targets.iter().take(12) {
            let pid = w["pid"].as_u64().unwrap() as u32;
            if let Ok(result) = inspect(pid, w["started"].as_str().unwrap()) {
                assert!(result["overlays"].is_object());
                if result["moduleError"].is_null() {
                    readable += 1;
                }
                assert!(
                    inspect(pid, "1").is_err(),
                    "must reject a different process generation"
                );
            }
        }
        assert!(readable > 0, "no readable interactive window");
        let inventory = layers().unwrap();
        assert!(inventory["layers"].is_array());
        let crashes = crate::game_integrations::crash_events().unwrap();
        assert!(crashes["events"].is_array() && crashes["errors"].is_array());
        println!("Read {readable} process module snapshots, {} layer registrations, {} crash events, {} event-log errors",
            inventory["layers"].as_array().unwrap().len(), crashes["events"].as_array().unwrap().len(), crashes["errors"].as_array().unwrap().len());
    }
}
