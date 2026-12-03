//! GPU-specific tweak catalog.
//! Detects primary discrete GPU (NVIDIA / AMD), maps it to the Windows
//! display-adapter class key, then reads/writes driver-level registry values.
//! Previous registry and service state is journaled for exact rollback.

use serde_json::{json, Value};

#[cfg(windows)]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
#[cfg(windows)]
use winreg::RegKey;

#[cfg(windows)]
use crate::safety::{ChangeItem, JournalEntry, RegVal};
use crate::{safety, tweaks};

const GPU_CLASS: &str =
    "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";

// ── registry helpers ────────────────────────────────────────────────────────

#[cfg(windows)]
fn hive(root: &str) -> RegKey {
    RegKey::predef(if root == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    })
}

#[cfg(windows)]
fn reg_read_dword(root: &str, path: &str, name: &str) -> Option<u32> {
    hive(root)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?
        .get_value(name)
        .ok()
}

#[cfg(windows)]
fn reg_write_dword(root: &str, path: &str, name: &str, v: u32) -> Result<(), String> {
    let (key, _) = hive(root)
        .create_subkey(path)
        .map_err(|e| format!("open {path}: {e}"))?;
    key.set_value(name, &v)
        .map_err(|e| format!("set {name}: {e}"))
}

#[cfg(windows)]
fn svc_start_type(name: &str) -> String {
    crate::ps::run(&format!(
        "(Get-Service -Name '{name}' -ErrorAction SilentlyContinue).StartType"
    ))
    .unwrap_or_default()
    .trim()
    .to_string()
}

#[cfg(windows)]
fn svc_set(name: &str, mode: &str) -> Result<(), String> {
    crate::ps::run(&format!(
        "Set-Service -Name '{name}' -StartupType {mode} -ErrorAction Stop; 'OK'"
    ))
    .map(|_| ())
}

// ── GPU detection ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Unknown,
}

impl Vendor {
    #[allow(dead_code)]
    fn as_str(&self) -> &'static str {
        match self {
            Self::Nvidia => "nvidia",
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Unknown => "unknown",
        }
    }
    fn from_name(name: &str) -> Self {
        let n = name.to_lowercase();
        if n.contains("nvidia") || n.contains("geforce") || n.contains("quadro") {
            Self::Nvidia
        } else if n.contains("amd") || n.contains("radeon") {
            Self::Amd
        } else if n.contains("intel")
            && (n.contains("arc")
                || n.contains("iris")
                || n.contains("uhd")
                || n.contains("hd graphics"))
        {
            Self::Intel
        } else {
            Self::Unknown
        }
    }
}

fn detect_gpu() -> (Vendor, String, String) {
    // Returns (Vendor, display name, driver-class subkey path under HKLM)
    let script = r#"
$base = "HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
$all = @()
Get-ChildItem $base -ErrorAction SilentlyContinue | ForEach-Object {
    $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
    if ($p -and $p.DriverDesc -and $p.DriverDesc.Trim() -ne '') {
        $all += [PSCustomObject]@{ Index=$_.PSChildName; Name=$p.DriverDesc.Trim() }
    }
}
$gpu = $null
$ambiguous = $false
foreach ($pattern in @('NVIDIA|GeForce|Quadro', 'AMD|Radeon', 'Intel.*Arc')) {
    $matches = @($all | Where-Object { $_.Name -match $pattern })
    if ($matches.Count -gt 1) { $ambiguous = $true; break }
    if ($matches.Count -eq 1) { $gpu = $matches[0]; break }
}
if (-not $gpu -and -not $ambiguous) {
    $matches = @($all | Where-Object { $_.Name -notmatch 'Microsoft|Basic Display|Remote Desktop' })
    if ($matches.Count -eq 1) { $gpu = $matches[0] }
}
if ($gpu) { $gpu | ConvertTo-Json -Compress } else { '{"Index":"","Name":"Unknown"}' }
"#;

    let raw = crate::ps::run(script).unwrap_or_default();
    let parsed: Value = serde_json::from_str(raw.trim()).unwrap_or(json!({}));

    let name = parsed["Name"].as_str().unwrap_or("Unknown").to_string();
    let index = parsed["Index"].as_str().unwrap_or("").to_string();
    let vendor = Vendor::from_name(&name);
    let driver_key = if index.is_empty() {
        String::new()
    } else {
        format!("{GPU_CLASS}\\{index}")
    };
    (vendor, name, driver_key)
}

// ── Tweak definitions ───────────────────────────────────────────────────────

#[derive(Clone)]
// The variant fields are consumed by the Windows apply/check paths
// (do_tweak/scan below); on non-Windows builds the catalog is still compiled
// but nothing reads the fields, so silence the dead-code lint there only.
#[cfg_attr(not(windows), allow(dead_code))]
enum TweakAction {
    /// Value in the detected driver-class key (HKLM\...\{index})
    DriverReg {
        name: &'static str,
        apply: u32,
        revert: u32,
    },
    /// Fixed HKLM or HKCU path
    FixedReg {
        root: &'static str,
        path: &'static str,
        name: &'static str,
        apply: u32,
        revert: u32,
    },
    /// Windows service startup type
    Svc {
        name: &'static str,
        apply: &'static str,
        revert: &'static str,
    },
    /// PowerShell script, check returns "True" or "1" when applied
    Ps {
        apply: &'static str,
        revert: &'static str,
        check: &'static str,
    },
}

struct GpuTweak {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    vendor: &'static str, // "nvidia" | "amd" | "any"
    description: &'static str,
    impact: &'static str,
    risk: &'static str,
    reboot: bool,
    actions: Vec<TweakAction>,
}

fn catalog() -> Vec<GpuTweak> {
    vec![
        // ── NVIDIA ────────────────────────────────────────────────────────
        GpuTweak {
            id: "nv_power_max_perf",
            name: "Maximum Performance (Disable PowerMizer)",
            category: "Clock & Power",
            vendor: "nvidia",
            description: "LEGACY, no effect: writes the old PowerMizer registry values. Current NVIDIA drivers do not read them; power management lives in the driver profile (NVIDIA Control Panel > Power management mode).",
            impact: "No effect on current drivers. Hidden for new applies; shown only so an earlier apply can be undone. Use the NVIDIA Control Panel instead.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::DriverReg { name: "PowerMizerEnable",  apply: 0, revert: 1 },
                TweakAction::DriverReg { name: "PowerMizerLevel",   apply: 1, revert: 0 },
                TweakAction::DriverReg { name: "PowerMizerLevelAC", apply: 1, revert: 0 },
            ],
        },
        GpuTweak {
            id: "nv_dynamic_pstate_off",
            name: "Disable Dynamic P-States",
            category: "Clock & Power",
            vendor: "nvidia",
            description: "Stops dynamic switching between GPU performance states (P0-P8).",
            impact: "May smooth frametimes by avoiding clock dips from P-state transitions; not measured by this app. Higher idle power draw.",
            risk: "Medium",
            reboot: true,
            actions: vec![
                TweakAction::DriverReg { name: "DisableDynamicPstate", apply: 1, revert: 0 },
            ],
        },
        GpuTweak {
            id: "nv_fts_telemetry_off",
            name: "Disable NVIDIA FTS Telemetry",
            category: "Privacy",
            vendor: "nvidia",
            description: "Sets three FTS telemetry flags to 0 under HKLM\\SOFTWARE\\NVIDIA Corporation\\Global\\FTS.",
            impact: "Stops NVIDIA usage telemetry upload. No effect on game performance.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::FixedReg { root:"HKLM", path:"SOFTWARE\\NVIDIA Corporation\\Global\\FTS", name:"EnableRID44231", apply:0, revert:1 },
                TweakAction::FixedReg { root:"HKLM", path:"SOFTWARE\\NVIDIA Corporation\\Global\\FTS", name:"EnableRID64640", apply:0, revert:1 },
                TweakAction::FixedReg { root:"HKLM", path:"SOFTWARE\\NVIDIA Corporation\\Global\\FTS", name:"EnableRID66610", apply:0, revert:1 },
            ],
        },
        GpuTweak {
            id: "nv_telemetry_svc_off",
            name: "Set NVIDIA LocalSystem Container to Manual",
            category: "Privacy",
            vendor: "nvidia",
            description: "Sets NvContainerLocalSystem (the NVIDIA App / GeForce Experience LocalSystem container, not a dedicated telemetry service) to Manual so it does not auto-start.",
            impact: "Breaks the NVIDIA App / GeForce Experience overlay, Instant Replay / ShadowPlay recording, and in-app driver updates until set back to Automatic. Display driver and games keep working. No measurable FPS change.",
            risk: "Medium",
            reboot: false,
            actions: vec![
                TweakAction::Svc { name: "NvContainerLocalSystem", apply: "Manual", revert: "Automatic" },
            ],
        },
        GpuTweak {
            id: "nv_threaded_opt",
            name: "Enable NVIDIA Threaded Optimization",
            category: "Rendering",
            vendor: "nvidia",
            description: "LEGACY, no effect: writes an old NVTweak registry value. Current NVIDIA drivers read Threaded Optimization only from the driver profile (NVIDIA Control Panel > Manage 3D settings).",
            impact: "No effect on current drivers. Hidden for new applies; shown only so an earlier apply can be undone.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::FixedReg {
                    root: "HKCU",
                    path: "SOFTWARE\\NVIDIA Corporation\\Global\\NVTweak",
                    name: "Enabled",
                    apply: 0xFF,
                    revert: 0,
                },
            ],
        },

        // ── AMD ───────────────────────────────────────────────────────────
        GpuTweak {
            id: "amd_ulps_off",
            name: "Disable ULPS (Ultra Low Power State)",
            category: "Clock & Power",
            vendor: "amd",
            description: "Disables Ultra Low Power State, which lets idle secondary GPUs (CrossFire / hybrid laptops) power down. REBOOT REQUIRED.",
            impact: "Can fix wake-up stutter or black screens on multi-GPU / hybrid systems. Higher idle power draw and heat (the GPU no longer powers fully down), noticeable on laptops. Little to no effect on single-GPU desktops.",
            risk: "Medium",
            reboot: true,
            actions: vec![
                TweakAction::DriverReg { name: "EnableUlps",   apply: 0, revert: 1 },
                TweakAction::DriverReg { name: "EnableUlpsNV", apply: 0, revert: 1 },
            ],
        },
        GpuTweak {
            id: "amd_sclk_sleep_off",
            name: "Disable Shader Clock Deep Sleep",
            category: "Clock & Power",
            vendor: "amd",
            description: "Prevents the shader clock from entering deep sleep during short inter-frame gaps.",
            impact: "May keep shader performance more consistent between frames; not measured by this app. Higher idle power draw.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::DriverReg { name: "PP_SclkDeepSleepDisable", apply: 1, revert: 0 },
            ],
        },
        GpuTweak {
            id: "amd_compute_preemption_off",
            name: "Disable Compute Preemption",
            category: "Rendering",
            vendor: "amd",
            description: "EXPERT ONLY: disables compute preemption in the AMD kernel driver. Long-running compute work can then no longer be interrupted by Windows' GPU scheduler.",
            impact: "No documented gaming benefit. A long compute dispatch can exceed the Windows TDR timeout, causing driver resets, black screens or full system hangs. Apply only for a specific, verified problem; undo immediately if anything misbehaves.",
            risk: "High",
            reboot: true,
            actions: vec![
                TweakAction::DriverReg { name: "KMD_EnableComputePreemption", apply: 0, revert: 1 },
            ],
        },
        GpuTweak {
            id: "amd_dma_power_off",
            name: "Disable DMA Power Gating",
            category: "Clock & Power",
            vendor: "amd",
            description: "Keeps the GPU DMA engine permanently active instead of gating it during inactivity.",
            impact: "May reduce latency of GPU DMA transfers during asset streaming; not measured by this app. Higher idle power draw.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::DriverReg { name: "DisableDrmdmaPowerGating", apply: 1, revert: 0 },
            ],
        },
        GpuTweak {
            id: "amd_rx_tex_cache",
            name: "Enable Texture Cache Prefetch",
            category: "Rendering",
            vendor: "amd",
            description: "Enables AMD Texture Cache Prefetching for RX GPUs.",
            impact: "May raise texture throughput in games with heavy asset streaming; not measured by this app.",
            risk: "Low",
            reboot: false,
            actions: vec![
                TweakAction::DriverReg { name: "EnableAsyncComputeForGames", apply: 1, revert: 0 },
            ],
        },

        // ── NVIDIA Low Latency ────────────────────────────────────────────
        GpuTweak {
            id:          "nv_prerender_limit_1",
            name:        "Max Pre-Rendered Frames = 1",
            category:    "Low Latency",
            vendor:      "nvidia",
            description: "LEGACY, no effect: writes the old Prerenderlimit NVTweak value. Current NVIDIA drivers take Max Pre-Rendered Frames / Low Latency Mode only from the driver profile (NVIDIA Control Panel).",
            impact:      "No effect on current drivers. Hidden for new applies; shown only so an earlier apply can be undone. Use Low Latency Mode in the NVIDIA Control Panel or Reflex in-game.",
            risk:        "Low",
            reboot:      false,
            actions: vec![
                TweakAction::FixedReg {
                    root:   "HKCU",
                    path:   "Software\\NVIDIA Corporation\\Global\\NVTweak",
                    name:   "Prerenderlimit",
                    apply:  1,
                    revert: 3,
                },
            ],
        },
        GpuTweak {
            id:          "nv_low_latency_ultra",
            name:        "NVIDIA Low Latency Ultra Mode",
            category:    "Low Latency",
            vendor:      "nvidia",
            description: "LEGACY, no effect: writes NVPCFLatencyPolicy / RTHM_MODE registry values that current NVIDIA drivers do not read. Ultra Low Latency is a driver-profile setting (NVIDIA Control Panel > Low Latency Mode).",
            impact:      "No effect on current drivers. Hidden for new applies; shown only so an earlier apply can be undone.",
            risk:        "Low",
            reboot:      false,
            actions: vec![
                TweakAction::FixedReg {
                    root:   "HKCU",
                    path:   "Software\\NVIDIA Corporation\\Global\\NVTweak",
                    name:   "NVPCFLatencyPolicy",
                    apply:  2,
                    revert: 0,
                },
                TweakAction::DriverReg { name: "RTHM_MODE", apply: 2, revert: 0 },
            ],
        },

        // ── Shader Cache ──────────────────────────────────────────────────
        GpuTweak {
            id:          "dx_shader_cache_unlimited",
            name:        "Unlimited DirectX Shader Cache",
            category:    "Rendering",
            vendor:      "any",
            description: "Removes the default 10 GB cap on the DirectX shader cache. Larger cache = fewer in-game shader compilation stalls (the \"stutters\" on first visit to an area).",
            impact:      "Can reduce shader-compilation stutter once the default cache would be full; no effect while it is not. Uses more disk space.",
            risk:        "Low",
            reboot:      false,
            actions: vec![
                TweakAction::Ps {
                    apply: r#"
$p = 'HKLM:\SOFTWARE\Microsoft\DirectX'
if (-not (Test-Path $p)) { New-Item -Path $p -Force | Out-Null }
Set-ItemProperty $p 'MaxShaderCacheSizeInBytes' ([int64]::MaxValue) -Type QWord -EA SilentlyContinue
# NVIDIA OGL shader cache
$nv = 'HKCU:\Software\NVIDIA Corporation\Global\NVTweak'
if (-not (Test-Path $nv)) { New-Item -Path $nv -Force | Out-Null }
Set-ItemProperty $nv 'OglCplShaderDiskCacheMaxSize' 0x7FFFFFFF -Type DWord -EA SilentlyContinue
'Shader cache limit removed'
"#,
                    revert: r#"
Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\DirectX' 'MaxShaderCacheSizeInBytes' -EA SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\NVIDIA Corporation\Global\NVTweak' 'OglCplShaderDiskCacheMaxSize' -EA SilentlyContinue
'Shader cache reverted to default'
"#,
                    check: r#"
$v = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\DirectX' -EA SilentlyContinue).MaxShaderCacheSizeInBytes
if ($v -and $v -gt 10GB) { 'True' } else { 'False' }
"#,
                },
            ],
        },
    ]
}

// ── Status detection ────────────────────────────────────────────────────────

#[cfg(windows)]
fn detect_status(tweak: &GpuTweak, driver_key: &str) -> &'static str {
    let mut checkable = 0usize;
    let mut matching = 0usize;

    for action in &tweak.actions {
        match action {
            TweakAction::DriverReg { name, apply, .. } => {
                checkable += 1;
                // `driver_key` (from detect_gpu) is already the full path under
                // HKLM, do not re-prepend GPU_CLASS, or this reads/writes a
                // bogus doubled key and every DriverReg tweak silently no-ops.
                if reg_read_dword("HKLM", driver_key, name) == Some(*apply) {
                    matching += 1;
                }
            }
            TweakAction::FixedReg {
                root,
                path,
                name,
                apply,
                ..
            } => {
                checkable += 1;
                if reg_read_dword(root, path, name) == Some(*apply) {
                    matching += 1;
                }
            }
            TweakAction::Svc { name, apply, .. } => {
                checkable += 1;
                if svc_start_type(name).trim().eq_ignore_ascii_case(apply) {
                    matching += 1;
                }
            }
            TweakAction::Ps { check, .. } => {
                checkable += 1;
                let out = crate::ps::run(check).unwrap_or_default();
                let out = out.trim().to_lowercase();
                if out == "true" || out == "1" {
                    matching += 1;
                }
            }
        }
    }
    if checkable == 0 {
        return "unknown";
    }
    if matching == checkable {
        "applied"
    } else if matching == 0 {
        "not_applied"
    } else {
        "partial"
    }
}

#[cfg(not(windows))]
fn detect_status(_tweak: &GpuTweak, _driver_key: &str) -> &'static str {
    "unknown"
}

// ── Apply / Revert ──────────────────────────────────────────────────────────

#[cfg(windows)]
fn apply_action(action: &TweakAction, driver_key: &str, applying: bool) -> Result<(), String> {
    // See the matching comment in detect_status: driver_key is already a
    // full HKLM path, so it must be used as-is here too.
    match action {
        TweakAction::DriverReg {
            name,
            apply,
            revert,
        } => reg_write_dword(
            "HKLM",
            driver_key,
            name,
            if applying { *apply } else { *revert },
        ),
        TweakAction::FixedReg {
            root,
            path,
            name,
            apply,
            revert,
        } => reg_write_dword(root, path, name, if applying { *apply } else { *revert }),
        TweakAction::Ps { apply, revert, .. } => {
            let script = if applying { apply } else { revert };
            crate::ps::run(script)
                .map(|_| ())
                .map_err(|e| format!("PS: {e}"))
        }
        TweakAction::Svc {
            name,
            apply,
            revert,
        } => svc_set(name, if applying { apply } else { revert }),
    }
}

#[cfg(not(windows))]
fn apply_action(_action: &TweakAction, _driver_key: &str, _applying: bool) -> Result<(), String> {
    Ok(())
}

// ── Public API ──────────────────────────────────────────────────────────────

/// No verified effect or no safe restore path: never listed, never applied.
fn is_blocked(id: &str) -> bool {
    matches!(id, "amd_rx_tex_cache" | "dx_shader_cache_unlimited")
}

/// Registry values current NVIDIA drivers no longer read (these settings live
/// in the driver's DRS profile). New applies are refused; an earlier,
/// journaled apply stays listed so it can still be undone.
fn is_legacy_noop(id: &str) -> bool {
    matches!(
        id,
        "nv_threaded_opt" | "nv_prerender_limit_1" | "nv_low_latency_ultra" | "nv_power_max_perf"
    )
}

pub fn scan() -> serde_json::Value {
    let (vendor, gpu_name, driver_key) = detect_gpu();
    let tweaks_data = catalog();
    let journal = safety::load_current_journal().unwrap_or_default();
    let tweaks: Vec<serde_json::Value> = tweaks_data
        .iter()
        .filter(|tw| !is_blocked(tw.id))
        .filter(|tw| {
            !is_legacy_noop(tw.id)
                || journal.iter().any(|entry| {
                    entry.tweak_id == format!("gpu:{}", tw.id) && entry.completed && !entry.reverted
                })
        })
        .map(|tw| {
            let vendor_str = format!("{:?}", vendor).to_lowercase();
            let applicable = tw.vendor == "any" || tw.vendor == vendor_str;
            let driver_key_needed = tw
                .actions
                .iter()
                .any(|a| matches!(a, TweakAction::DriverReg { .. }));
            let driver_key_missing = driver_key_needed && driver_key.is_empty();
            let status = if applicable && !driver_key_missing {
                detect_status(tw, &driver_key)
            } else {
                "unknown"
            };
            // A journal entry restores the saved values; without one an
            // active tweak is reset to its driver defaults.
            let can_revert = journal.iter().any(|entry| {
                entry.tweak_id == format!("gpu:{}", tw.id) && entry.completed && !entry.reverted
            }) || matches!(status, "applied" | "partial");
            serde_json::json!({
                "id":              tw.id,
                "name":            tw.name,
                "category":        tw.category,
                "vendor":          tw.vendor,
                "description":     tw.description,
                "impact":          tw.impact,
                "risk":            tw.risk,
                "reboot":          tw.reboot,
                "status":          status,
                "applicable":      applicable,
                "driverKeyMissing": driver_key_missing,
                "canRevert": can_revert,
                "deprecated": is_legacy_noop(tw.id),
            })
        })
        .collect();
    serde_json::json!({
        "vendor":    format!("{:?}", vendor).to_lowercase(),
        "name":      gpu_name,
        "driverKey": driver_key,
        "supported": !matches!(vendor, Vendor::Unknown),
        "tweaks":    tweaks,
    })
}

pub fn do_tweak(id: String, driver_key: String, applying: bool) -> Result<String, String> {
    if applying && is_blocked(&id) {
        return Err("GPU tweak has no verified effect or safe restore path".into());
    }
    if applying && is_legacy_noop(&id) {
        return Err(
            "Current NVIDIA drivers ignore this registry value (the setting lives in the driver \
             profile); use the NVIDIA Control Panel instead"
                .into(),
        );
    }
    let tweaks = catalog();
    let tw = tweaks
        .iter()
        .find(|tw| tw.id == id)
        .ok_or_else(|| format!("Unknown GPU tweak: {id}"))?;
    let (vendor, _, actual_driver_key) = detect_gpu();
    if tw.vendor != "any" && tw.vendor != vendor.as_str() {
        return Err("GPU tweak does not match the detected graphics adapter".into());
    }
    let needs_driver_key = tw
        .actions
        .iter()
        .any(|a| matches!(a, TweakAction::DriverReg { .. }));
    if needs_driver_key && (!is_valid_driver_key(&driver_key) || driver_key != actual_driver_key) {
        return Err("GPU driver registry key does not match the detected adapter".into());
    }
    let tweak_id = format!("gpu:{id}");
    if !applying {
        let open = safety::load_current_journal()?
            .into_iter()
            .rev()
            .find(|entry| entry.tweak_id == tweak_id && entry.completed && !entry.reverted);
        return match open {
            Some(entry) => {
                tweaks::revert_entry(&entry.id)?;
                Ok(format!("Restored previous state for {}", tw.name))
            }
            // Applied by another tool or an older version: driver defaults.
            None => reset_to_defaults(&id),
        };
    }
    #[cfg(windows)]
    {
        let _engine = tweaks::engine_guard()?;
        // Re-applying while an earlier apply is still open would capture the
        // tweak's own values as "previous"; keep the original capture.
        let journal = safety::load_current_journal()?;
        if let Some(open) = tweaks::open_entry_id(&journal, &tweak_id) {
            journal
                .iter()
                .find(|e| e.id == open)
                .ok_or("journal entry missing")?
                .authorize()?;
            if matches!(detect_status(tw, &actual_driver_key), "applied" | "partial") {
                return Ok(format!(
                    "{} is already applied (restore token: {open})",
                    tw.name
                ));
            }
            // E.g. a driver reinstall reset the values: claiming success would
            // be false, and re-capturing would lose the original values.
            return Err(format!(
                "{} was applied earlier but is no longer in effect (e.g. after a driver \
                 reinstall). Undo the earlier change first, then apply again.",
                tw.name
            ));
        }
        let mut items = Vec::new();
        for action in &tw.actions {
            match action {
                TweakAction::DriverReg { name, apply, .. } => items.push(ChangeItem::Registry {
                    root: "HKLM".into(),
                    path: actual_driver_key.clone(),
                    name: (*name).into(),
                    prev: tweaks::reg_read("HKLM", &actual_driver_key, name)?,
                    new: RegVal::Dword(*apply),
                }),
                TweakAction::FixedReg {
                    root,
                    path,
                    name,
                    apply,
                    ..
                } => items.push(ChangeItem::Registry {
                    root: (*root).into(),
                    path: (*path).into(),
                    name: (*name).into(),
                    prev: tweaks::reg_read(root, path, name)?,
                    new: RegVal::Dword(*apply),
                }),
                TweakAction::Svc { name, apply, .. } => {
                    let prev = svc_start_type(name);
                    if prev.is_empty() {
                        return Err(format!("Service {name} was not found"));
                    }
                    items.push(ChangeItem::ServiceStartup {
                        service: (*name).into(),
                        prev,
                        new: (*apply).into(),
                    });
                }
                TweakAction::Ps { .. } => return Err("GPU command has no safe restore path".into()),
            }
        }
        let entry_id = safety::append_entry(JournalEntry {
            id: format!("gpu-{id}-{}", chrono::Local::now().format("%Y%m%d%H%M%S")),
            tweak_id,
            tweak_name: tw.name.into(),
            origin: None,
            session: None,
            time: chrono::Local::now().to_rfc3339(),
            items: items.clone(),
            reverted: false,
            backup_files: vec![],
            completed: false,
            attempted: 0,
            reverted_items: 0,
            untrusted: false,
        })?;
        for idx in 0..items.len() {
            safety::with_journal(|journal| {
                let entry = journal
                    .iter_mut()
                    .find(|entry| entry.id == entry_id)
                    .ok_or("journal entry missing")?;
                entry.attempted = idx + 1;
                Ok(())
            })?;
            if let Err(e) = apply_action(&tw.actions[idx], &actual_driver_key, true) {
                return match tweaks::rollback_entry_items(&entry_id, &items[..=idx]) {
                    Ok(()) => Err(format!("GPU tweak failed ({e}); previous state restored")),
                    Err(re) => Err(format!("GPU tweak failed ({e}); rollback incomplete ({re}); restore token: {entry_id}")),
                };
            }
        }
        safety::with_journal(|journal| {
            let entry = journal
                .iter_mut()
                .find(|entry| entry.id == entry_id)
                .ok_or("journal entry missing")?;
            entry.completed = true;
            Ok(())
        })?;
        Ok(format!("Applied {} (restore token: {entry_id})", tw.name))
    }
    #[cfg(not(windows))]
    {
        Err("Windows only".into())
    }
}

/// Undo without a saved previous state: the catalog's revert values (the
/// driver / Windows defaults) are written after the touched keys are backed
/// up. Used when the tweak was applied outside this app or its journal entry
/// cannot be verified.
pub(crate) fn reset_to_defaults(id: &str) -> Result<String, String> {
    let engine = tweaks::engine_guard()?;
    reset_to_defaults_locked(id, &engine)
}

pub(crate) fn reset_to_defaults_locked(
    id: &str,
    _engine: &tweaks::EngineGuard,
) -> Result<String, String> {
    let tweaks = catalog();
    let tw = tweaks
        .iter()
        .find(|tw| tw.id == id)
        .ok_or_else(|| format!("Unknown GPU tweak: {id}"))?;
    let (_, _, driver_key) = detect_gpu();
    if !matches!(detect_status(tw, &driver_key), "applied" | "partial") {
        return Err("tweak is not currently active, nothing to undo".into());
    }
    if !crate::ps::is_admin() {
        return Err(
            "Undoing GPU tweaks needs administrator rights. Restart the app as admin.".into(),
        );
    }
    for action in &tw.actions {
        let key = match action {
            TweakAction::DriverReg { .. } => Some(("HKLM", driver_key.as_str())),
            TweakAction::FixedReg { root, path, .. } => Some((*root, *path)),
            _ => None,
        };
        if let Some((root, path)) = key {
            if root == "HKLM" && path == driver_key && driver_key.is_empty() {
                return Err("GPU driver registry key not found".into());
            }
            safety::backup_registry_key(root, path)
                .map_err(|e| format!("registry backup failed, nothing changed: {e}"))?;
        }
    }
    let errs: Vec<String> = tw
        .actions
        .iter()
        .filter_map(|a| apply_action(a, &driver_key, false).err())
        .collect();
    if !errs.is_empty() {
        return Err(format!("undo incomplete: {}", errs.join("; ")));
    }
    match detect_status(tw, &driver_key) {
        "applied" | "partial" => {
            Err("the defaults were written, but the tweak still reads as active".into())
        }
        _ => Ok(format!(
            "{} reset to the driver defaults (no saved previous state)",
            tw.name
        )),
    }
}

/// The driver class key is HKLM\SYSTEM\CurrentControlSet\Control\Class\
/// {4d36e968-…}\<index>; require that exact prefix plus shell-safe chars so
/// renderer-supplied paths can never escape into other registry areas.
/// `..`/`.` components are rejected as defense in depth (registry has no
/// traversal semantics, but such keys are never legitimate here).
fn is_valid_driver_key(key: &str) -> bool {
    let prefix = format!("{GPU_CLASS}\\");
    if key.len() <= prefix.len() || !key.starts_with(&prefix) {
        return false;
    }
    if !crate::ps::is_safe_ident(key) {
        return false;
    }
    key.split('\\').all(|c| !matches!(c, "" | "." | ".."))
}

/// True when GPU tweak `id` writes this registry value (migration check).
pub(crate) fn declares_registry(id: &str, root: &str, path: &str, name: &str) -> bool {
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    catalog()
        .iter()
        .filter(|tw| tw.id == id)
        .flat_map(|tw| tw.actions.iter())
        .any(|a| match a {
            TweakAction::DriverReg { name: n, .. } => {
                eq(root, "HKLM") && is_valid_driver_key(path) && eq(name, n)
            }
            TweakAction::FixedReg {
                root: r,
                path: p,
                name: n,
                ..
            } => eq(root, r) && eq(path, p) && eq(name, n),
            _ => false,
        })
}

/// True when GPU tweak `id` changes this service's startup type.
pub(crate) fn declares_service(id: &str, service: &str) -> bool {
    catalog()
        .iter()
        .filter(|tw| tw.id == id)
        .flat_map(|tw| tw.actions.iter())
        .any(|a| matches!(a, TweakAction::Svc { name, .. } if name.eq_ignore_ascii_case(service)))
}

/// True for the values the NVIDIA Control Panel page writes.
pub(crate) fn nv_panel_declares(root: &str, path: &str, name: &str) -> bool {
    root.eq_ignore_ascii_case("HKCU")
        && path.eq_ignore_ascii_case(NV_TWEAK_HKCU)
        && ["Prerenderlimit", "NVPCFLatencyPolicy", "Enabled"]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
}

// ── NVIDIA Control Panel ───────────────────────────────────────────────────
// Earlier versions wrote PowerMizer*, Prerenderlimit, NVPCFLatencyPolicy /
// RTHM_MODE and NVTweak\Enabled from a "Global 3D settings" page. Current
// drivers read these settings only from their own profile database (DRS),
// so those writes changed nothing (the GPU catalog marks the same values as
// legacy no-ops). New writes are no longer offered; entries applied earlier
// stay listed here so they can still be undone through the journal.

const NV_TWEAK_HKCU: &str = "Software\\NVIDIA Corporation\\Global\\NVTweak";

/// NVIDIA GPU present, plus the still-open entries of the retired page.
pub fn nv_status() -> Value {
    let (vendor, name, _) = detect_gpu();
    let open: Vec<Value> = safety::load_current_journal()
        .unwrap_or_default()
        .iter()
        .filter(|e| e.tweak_id.starts_with("nvCtrlPanel:") && e.completed && !e.reverted)
        .map(|e| json!({ "id": e.id, "name": e.tweak_name, "time": e.time }))
        .collect();
    json!({
        "supported": vendor == Vendor::Nvidia,
        "name": name,
        "openEntries": open,
    })
}

/// App user model id (`PackageFamilyName!AppId`) of the installed NVIDIA
/// Control Panel Store app.
#[cfg(windows)]
fn store_panel_aumid() -> Result<String, String> {
    let out = crate::ps::run(
        "$p = Get-AppxPackage -Name 'NVIDIACorp.NVIDIAControlPanel' -ErrorAction SilentlyContinue | Select-Object -First 1; \
         if ($p) { $id = @((Get-AppxPackageManifest $p).Package.Applications.Application)[0].Id; \
         \"$($p.PackageFamilyName)!$id\" }",
    )?;
    let aumid = out.trim();
    if is_valid_aumid(aumid) {
        Ok(aumid.to_string())
    } else {
        Err("The NVIDIA Control Panel is not installed. Get it from the Microsoft Store (\"NVIDIA Control Panel\") or use the NVIDIA App.".into())
    }
}

/// `Family_publisherhash!AppId`, ASCII letters, digits, dots, underscores
/// and dashes only (it is passed to explorer.exe).
#[cfg_attr(not(windows), allow(dead_code))]
fn is_valid_aumid(s: &str) -> bool {
    let Some((family, app)) = s.split_once('!') else {
        return false;
    };
    let ok = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    ok(family) && ok(app) && family.contains('_')
}

/// Launch NVIDIA's own Control Panel app, for the settings (anisotropic
/// filtering, antialiasing, vertical sync, digital vibrance, per-app
/// profiles, …) that live only in NVIDIA's proprietary DRS database.
pub fn nv_open_panel() -> Result<String, String> {
    // Through explorer.exe, like cmd_open_path: the running shell starts the
    // panel with the user's token, not this process's admin token. The
    // classic panel's folder comes from HKLM, not from %ProgramFiles%.
    #[cfg(windows)]
    {
        let classic = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion")
            .and_then(|k| k.get_value::<String, _>("ProgramFilesDir"))
            .ok()
            .filter(|p| !p.contains('%'))
            .map(|p| {
                std::path::Path::new(&p)
                    .join(r"NVIDIA Corporation\Control Panel Client\nvcplui.exe")
            })
            .filter(|p| p.is_file());
        let target = match classic {
            Some(exe) => exe.to_string_lossy().into_owned(),
            // DCH drivers ship the panel as a Store app; its app id is read
            // from the installed package, since explorer.exe silently opens
            // the Documents folder for an unknown shell:AppsFolder target.
            None => format!(r"shell:AppsFolder\{}", store_panel_aumid()?),
        };
        std::process::Command::new(
            std::path::Path::new(&crate::ps::windows_dir()).join("explorer.exe"),
        )
        .arg(&target)
        .spawn()
        .map(|_| "opened".to_string())
        .map_err(|e| format!("explorer: {e}"))
    }
    #[cfg(not(windows))]
    Err("Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::{
        catalog, is_blocked, is_legacy_noop, is_valid_aumid, is_valid_driver_key, GPU_CLASS,
    };

    #[test]
    fn aumid_validation() {
        assert!(is_valid_aumid(
            "NVIDIACorp.NVIDIAControlPanel_56jybvy8c3kt8!NVIDIACorp.NVIDIAControlPanel"
        ));
        assert!(!is_valid_aumid(""));
        assert!(!is_valid_aumid(
            "NVIDIACorp.NVIDIAControlPanel_56jybvy8c3kt8"
        ));
        assert!(!is_valid_aumid("a_b!c\" & calc"));
    }

    #[test]
    fn legacy_nvidia_registry_tweaks_are_flagged_but_kept_for_undo() {
        for id in [
            "nv_threaded_opt",
            "nv_prerender_limit_1",
            "nv_low_latency_ultra",
            "nv_power_max_perf",
        ] {
            assert!(is_legacy_noop(id), "{id}");
            assert!(!is_blocked(id), "{id} must keep its revert path");
            assert!(catalog().iter().any(|t| t.id == id), "{id} missing");
        }
        assert!(!is_legacy_noop("nv_dynamic_pstate_off"));
        assert!(is_blocked("amd_rx_tex_cache"));
    }

    #[test]
    fn risky_amd_tweaks_are_labelled_honestly() {
        let cat = catalog();
        let ulps = cat.iter().find(|t| t.id == "amd_ulps_off").unwrap();
        assert!(ulps.reboot);
        assert!(!ulps.impact.contains("No measurable power increase"));
        let pre = cat
            .iter()
            .find(|t| t.id == "amd_compute_preemption_off")
            .unwrap();
        assert_eq!(pre.risk, "High");
    }

    #[test]
    fn driver_key_validation() {
        assert!(is_valid_driver_key(&format!("{GPU_CLASS}\\0000")));
        assert!(is_valid_driver_key(&format!("{GPU_CLASS}\\0001\\Extra")));
        assert!(!is_valid_driver_key(GPU_CLASS));
        assert!(!is_valid_driver_key(&format!("{GPU_CLASS}\\")));
        assert!(!is_valid_driver_key("SYSTEM\\CurrentControlSet\\Control\\Class\\{00000000-0000-0000-0000-000000000000}\\0000"));
        assert!(!is_valid_driver_key(&format!(
            "{GPU_CLASS}\\0000'; calc; '"
        )));
        assert!(!is_valid_driver_key(&format!(
            "{GPU_CLASS}\\0000\\..\\..\\SOFTWARE\\Evil"
        )));
        assert!(!is_valid_driver_key(""));
    }
}
