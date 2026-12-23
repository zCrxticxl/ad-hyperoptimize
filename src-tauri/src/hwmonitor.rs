//! Hardware monitoring: CPU/GPU temperatures, SSD S.M.A.R.T., fan speeds.

use crate::ps;
use serde_json::{json, Value};

const TEMPS_PS: &str = r#"
$out = @{}

# --- CPU thermal zones (ACPI WMI) ---
try {
    $zones = Get-WmiObject MSAcpi_ThermalZoneTemperature -Namespace "root/wmi" -ErrorAction Stop
    $out['cpuZones'] = @($zones | ForEach-Object {
        # 0xFFFFFFFF / 0 = no working sensor on this machine, skip, don't
        # render an absurd temperature on the Monitor page.
        if ($_.CurrentTemperature -eq 0 -or $_.CurrentTemperature -gt 50000) { return }
        [PSCustomObject]@{
            name  = $_.InstanceName -replace 'ACPI\\ThermalZone\\','' -replace '_\d+$',''
            tempC = [math]::Round($_.CurrentTemperature / 10.0 - 273.15, 1)
        }
    })
} catch { $out['cpuZones'] = @(); $out['cpuError'] = $_.Exception.Message }

# --- GPU: NVIDIA via nvidia-smi ---
try {
    $nv = & nvidia-smi --query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw,clocks.current.graphics `
        --format=csv,noheader,nounits 2>$null
    if ($LASTEXITCODE -eq 0 -and $nv) {
        $out['gpus'] = @($nv -split "`n" | Where-Object { $_.Trim() } | ForEach-Object {
            $p = $_ -split ',\s*'
            if ($p.Count -ne 7 -or -not $p[0].Trim()) { return }
            [PSCustomObject]@{
                vendor      = 'NVIDIA'
                name        = $p[0].Trim()
                tempC       = if ($p[1] -match '^\d') { [int]$p[1] } else { $null }
                utilPct     = if ($p[2] -match '^\d') { [int]$p[2] } else { $null }
                memUsedMb   = if ($p[3] -match '^\d') { [int]$p[3] } else { $null }
                memTotalMb  = if ($p[4] -match '^\d') { [int]$p[4] } else { $null }
                powerW      = if ($p[5] -match '[\d.]+') { [math]::Round([double]($p[5] -replace '[^\d.]',''), 1) } else { $null }
                clockMhz    = if ($p[6] -match '^\d') { [int]$p[6] } else { $null }
            }
        })
    }
} catch {}

# --- CPU package temp via CIM (works on some systems) ---
try {
    $cimT = Get-CimInstance -Namespace "root/wmi" -ClassName "MSAcpi_ThermalZoneTemperature" -ErrorAction Stop
    if ($cimT -and $out['cpuZones'].Count -eq 0) {
        $out['cpuZones'] = @($cimT | ForEach-Object {
            # Same sentinel guard as the WMI path: 0 / 0xFFFFFFFF means no sensor.
            if ($_.CurrentTemperature -eq 0 -or $_.CurrentTemperature -gt 50000) { return }
            [PSCustomObject]@{ name='CPU'; tempC=[math]::Round($_.CurrentTemperature/10.0-273.15,1) }
        })
    }
} catch {}

$out | ConvertTo-Json -Depth 4 -Compress
"#;
pub fn temps() -> Value {
    let mut out = ps::run_json(TEMPS_PS).unwrap_or_else(|e| json!({ "cpuError": e }));
    // AMD, Intel and NVIDIA cards without nvidia-smi are read from Windows.
    let from_smi = match out["gpus"].take() {
        Value::Array(gpus) => gpus,
        gpu @ Value::Object(_) => vec![gpu],
        _ => vec![],
    };
    out["gpus"] = json!(crate::gpuperf::merge(from_smi, crate::gpuperf::read()));
    out
}

const SMART_PS: &str = r#"
$disks = @()
try {
    $physical = Get-PhysicalDisk -ErrorAction Stop
    foreach ($d in $physical) {
        # Keep the provider's object identity even when UniqueId is absent.
        $rc = $d |
            Get-StorageReliabilityCounter -ErrorAction SilentlyContinue |
            Select-Object -First 1
        $health = switch ($d.HealthStatus) {
            'Healthy'  { 'good' }
            'Warning'  { 'warning' }
            'Unhealthy'{ 'bad' }
            default    { $d.HealthStatus }
        }
        $disks += [PSCustomObject]@{
            name         = $d.FriendlyName
            type         = $d.MediaType     # SSD / HDD / SCM / Unspecified
            bus          = $d.BusType
            health       = $health
            sizeGb       = [math]::Round($d.Size / 1GB)
            tempC        = if ($rc -and $rc.Temperature -gt 0) { $rc.Temperature } else { $null }
            wearPct      = if ($rc -and $rc.Wear -ne $null) { $rc.Wear } else { $null }
            powerOnHours = if ($rc) { $rc.PowerOnHours } else { $null }
            readErrors   = if ($rc) { $rc.ReadErrorsTotal } else { $null }
            writeErrors  = if ($rc) { $rc.WriteErrorsTotal } else { $null }
            uncorrected  = if ($rc) { $rc.ReadErrorsUncorrected } else { $null }
        }
    }
} catch { $disks += [PSCustomObject]@{ error = $_.Exception.Message } }
if ($disks.Count -eq 0) { '[]' } else { @($disks) | ConvertTo-Json -Depth 2 -Compress }
"#;
pub fn smart() -> Value {
    match ps::run_json(SMART_PS) {
        Ok(v @ Value::Array(_)) => json!({ "disks": v }),
        Ok(v @ Value::Object(_)) => json!({ "disks": [v] }),
        Ok(_) => json!({ "disks": [] }),
        Err(e) => json!({ "disks": [], "error": e }),
    }
}

pub fn fans() -> Value {
    let script = r#"
$fans = @()
# WMI fan speed (rarely available, but try)
try {
    $wmi = Get-WmiObject Win32_Fan -ErrorAction Stop
    $fans = @($wmi | ForEach-Object {
        [PSCustomObject]@{ name=$_.Name; rpm=$null; desiredRpm=$_.DesiredSpeed }
    })
} catch {}
# CIM fallback
if ($fans.Count -eq 0) {
    try {
        $cim = Get-CimInstance -ClassName CIM_Fan -ErrorAction Stop
        $fans = @($cim | ForEach-Object { [PSCustomObject]@{ name=$_.Name; rpm=$null; desiredRpm=$_.DesiredSpeed } })
    } catch {}
}
if ($fans.Count -eq 0) { '[]' } else { @($fans) | ConvertTo-Json -Compress }
"#;
    match ps::run_json(script) {
        Ok(v @ Value::Array(_)) => json!({ "fans": v }),
        Ok(v @ Value::Object(_)) => json!({ "fans": [v] }),
        _ => json!({ "fans": [] }),
    }
}

pub fn full() -> Value {
    json!({
        "temps": temps(),
        "smart": smart(),
        "fans":  fans(),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reliability_counters_use_the_current_disk_object() {
        let mock = r#"
function Get-PhysicalDisk {
    [pscustomobject]@{ FriendlyName='first'; UniqueId=''; DeviceId=1; Size=1GB }
    [pscustomobject]@{ FriendlyName='second'; UniqueId=''; DeviceId=2; Size=1GB }
}
function Get-StorageReliabilityCounter {
    [CmdletBinding()] param([Parameter(ValueFromPipeline=$true)]$Disk)
    process { [pscustomobject]@{ Temperature=(30 + $Disk.DeviceId); Wear=$Disk.DeviceId } }
}
"#;
        let v = ps::run_json(&format!("{mock}\n{SMART_PS}")).unwrap();
        assert_eq!(v[0]["tempC"], 31);
        assert_eq!(v[1]["tempC"], 32);
        assert_eq!(v[1]["wearPct"], 2);
    }

    #[test]
    fn failed_nvidia_query_is_not_a_gpu_name() {
        for (code, row, expected) in [
            (1, "NVIDIA-SMI failed", false),
            (0, "Unexpected diagnostic", false),
            (0, "NVIDIA Test, N/A, N/A, N/A, N/A, N/A, N/A", true),
        ] {
            let mock = format!(
                r#"
function Get-WmiObject {{ }}
function Get-CimInstance {{ }}
function nvidia-smi {{ $global:LASTEXITCODE={code}; '{row}' }}
"#
            );
            let v = ps::run_json(&format!("{mock}\n{TEMPS_PS}")).unwrap();
            assert_eq!(
                v["gpus"].as_array().is_some_and(|a| !a.is_empty()),
                expected
            );
            if expected {
                assert_eq!(v["gpus"][0]["name"], "NVIDIA Test");
                assert!(v["gpus"][0]["tempC"].is_null());
            }
        }
    }
}
