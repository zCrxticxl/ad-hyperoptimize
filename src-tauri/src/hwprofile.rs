//! Hardware profiling: detect CPU/GPU/RAM/storage, compute tier ratings,
//! and generate per-page contextual warnings for the frontend.

use crate::ps;
use serde_json::{json, Value};

const PROFILE_PS: &str = r#"
$out = @{}
$diagnostics = [System.Collections.Generic.List[object]]::new()
function Add-Diagnostic($component, $source, $reason, $detail) {
    $diagnostics.Add(@{ component=$component; source=$source; reason=$reason; detail=[string]$detail })
}
function Add-QueryError($component, $source, $record) {
    $reason = 'queryFailed'
    $category = [string]$record.CategoryInfo.Category
    $status = [string]$record.Exception.StatusCode
    $hresult = $record.Exception.HResult
    if ($category -eq 'PermissionDenied' -or $status -eq 'AccessDenied' -or
        $hresult -in @(-2147024891, -2147217405)) {
        $reason = 'accessDenied'
    } elseif ($record.Exception -is [System.Management.Automation.CommandNotFoundException] -or
        $status -in @('InvalidNamespace', 'InvalidClass', 'NotSupported') -or
        $hresult -in @(-2147217394, -2147217392, -2147217396)) {
        $reason = 'providerUnavailable'
    }
    Add-Diagnostic $component $source $reason $record.Exception.Message
}

# ── CPU ──────────────────────────────────────────────────────────────────────
try {
    $cpu = Get-CimInstance Win32_Processor -ErrorAction Stop | Select-Object -First 1
    $out.cpu = @{
        name    = ([string]$cpu.Name).Trim() -replace '\s+', ' '
        cores   = [int]$cpu.NumberOfCores
        threads = [int]$cpu.NumberOfLogicalProcessors
        maxMhz  = [int]$cpu.MaxClockSpeed
    }
} catch {
    Add-QueryError 'cpu' 'Win32_Processor' $_
    $out.cpu = @{ name='Unknown CPU'; cores=0; threads=0; maxMhz=0 }
}

# ── GPU ───────────────────────────────────────────────────────────────────────
try {
    $gpus = Get-CimInstance Win32_VideoController -ErrorAction Stop |
        Where-Object { $_.Name -notmatch 'Microsoft|Basic Display|Remote Desktop|VMware' }
    $adapters = foreach ($g in $gpus) {
        $vramErrors = @()
        $vramMb = if ($g.AdapterRAM -gt 0) { [math]::Round($g.AdapterRAM / 1MB) } else { 0 }
        # Win32_VideoController.AdapterRAM is a 32-bit field in WMI, it caps/wraps
        # at 4 GB, so any card with >4 GB VRAM (e.g. RX 6800 16GB) misreports as
        # ~4GB or less. The registry's HardwareInformation.qwMemorySize is a real
        # QWORD and is authoritative when it disagrees with the WMI value.
        try {
            $driverKey = (Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Enum\$($g.PNPDeviceID)" -ErrorAction Stop).Driver
            if (-not $driverKey) { throw 'GPU driver registry key unavailable' }
            $regHit = (Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Control\Class\$driverKey" -ErrorAction Stop).'HardwareInformation.qwMemorySize'
            if ($regHit -gt 0) {
                $regMb = [math]::Round($regHit / 1MB)
                if ($regMb -gt $vramMb) { $vramMb = $regMb }
            }
        } catch { $vramErrors += @{ source='GPU driver registry'; record=$_ } }
        # Only use a uniquely matched NVIDIA device, never the first GPU's VRAM.
        try {
            if ($g.Name -match 'NVIDIA') {
                $nvRows = @(& nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits 2>$null |
                    ConvertFrom-Csv -Header name,memory |
                    Where-Object { $_.name.Trim() -eq $g.Name.Trim() })
                if ($LASTEXITCODE -ne 0) { throw "nvidia-smi exit code: $LASTEXITCODE" }
                if ($nvRows.Count -eq 1 -and $nvRows[0].memory.Trim() -match '^\d+$') {
                    $vramMb = [int]$nvRows[0].memory.Trim()
                }
            }
        } catch { $vramErrors += @{ source='nvidia-smi'; record=$_ } }
        if ($vramMb -le 0) {
            foreach ($failure in $vramErrors) { Add-QueryError 'gpu' $failure.source $failure.record }
        }
        @{
            name      = $g.Name.Trim()
            vramMb    = $vramMb
            driver    = $g.DriverVersion
        }
    }
    if ($adapters) {
        $out.gpu = $adapters | Sort-Object { $_.vramMb } -Descending | Select-Object -First 1
        $out.gpu.allGpus = @($gpus | ForEach-Object { $_.Name.Trim() })
    } else {
        $out.gpu = @{ name='Unknown'; vramMb=0; driver=''; allGpus=@() }
    }
} catch {
    Add-QueryError 'gpu' 'Win32_VideoController' $_
    $out.gpu = @{ name='Unknown'; vramMb=0; driver=''; allGpus=@() }
}

# ── RAM ───────────────────────────────────────────────────────────────────────
try {
    $sticks  = @(Get-CimInstance Win32_PhysicalMemory -ErrorAction Stop)
    $totalMb = [math]::Round(($sticks | Measure-Object Capacity -Sum).Sum / 1MB)
    $speedMhz = ($sticks | Select-Object -First 1).Speed
    $smbiosType = [int](($sticks | Select-Object -First 1).SMBIOSMemoryType)
    $ramType = if ($smbiosType -eq 34) { 'DDR5' } elseif ($smbiosType -eq 26) { 'DDR4' } else { '' }
    $out.ram = @{ totalMb=[int]$totalMb; speedMhz=[int]$speedMhz; sticks=$sticks.Count; ramType=$ramType }
} catch {
    Add-QueryError 'ram' 'Win32_PhysicalMemory' $_
    $out.ram = @{ totalMb=0; speedMhz=0; sticks=0; ramType='' }
}

# ── Storage (three-tier detection) ────────────────────────────────────────────
$hasNvme = $false; $hasSsd = $false; $hasHdd = $false
$storageComplete = $false

# MSFT_Disk exposes BusType, not MediaType.
try {
    $msdisks = @(Get-CimInstance -Namespace 'root\Microsoft\Windows\Storage' -ClassName MSFT_Disk -ErrorAction Stop)
    foreach ($d in $msdisks) {
        if ($d.BusType -eq 17) { $hasNvme = $true; $hasSsd = $true }
    }
} catch { Add-QueryError 'storage' 'MSFT_Disk' $_ }

# Always query physical media, including SATA disks alongside NVMe.
try {
    $disks = @(Get-PhysicalDisk -ErrorAction Stop)
    $storageComplete = $disks.Count -gt 0
    foreach ($d in $disks) {
        if ($d.BusType -eq 'NVMe') { $hasNvme = $true; $hasSsd = $true }
        elseif ($d.MediaType -eq 'SSD') { $hasSsd = $true }
        elseif ($d.MediaType -eq 'HDD') { $hasHdd = $true }
        else { $storageComplete = $false }
    }
} catch { Add-QueryError 'storage' 'Get-PhysicalDisk' $_ }

# Tier 3: Win32_DiskDrive model name matching
if (-not $storageComplete) {
    try {
        $drives = @(Get-CimInstance Win32_DiskDrive -ErrorAction Stop)
        foreach ($d in $drives) {
            # Win32_DiskDrive.MediaType "Fixed hard disk media" also describes SSDs.
            $m = "$($d.Model) $($d.Caption)"
            if ($m -match 'NVMe|NVME') { $hasNvme = $true; $hasSsd = $true }
            elseif ($m -match 'SSD|Solid State') { $hasSsd = $true }
            elseif ($m -match '\bHDD\b') { $hasHdd = $true }
        }
    } catch { Add-QueryError 'storage' 'Win32_DiskDrive' $_ }
}

$out.storage = @{ hasNvme=$hasNvme; hasSsd=$hasSsd; hasHdd=$hasHdd; complete=$storageComplete }

# ── Laptop ────────────────────────────────────────────────────────────────────
try {
    $bat = @(Get-CimInstance Win32_Battery -ErrorAction Stop)
    $out.isLaptop = $bat.Count -gt 0
} catch {
    Add-QueryError 'platform' 'Win32_Battery' $_
    $out.isLaptop = $null
}

# ── Network ───────────────────────────────────────────────────────────────────
try {
    $wifi = (Get-NetAdapter -ErrorAction Stop |
        Where-Object { $_.PhysicalMediaType -match 'Native 802\.11' -and $_.Status -eq 'Up' }).Count -gt 0
    $out.isWifi = $wifi
} catch {
    Add-QueryError 'network' 'Get-NetAdapter' $_
    $out.isWifi = $null
}

# A successful query can still omit fields. Keep this distinct from a failure.
foreach ($part in @(
    @{ key='cpu'; source='Win32_Processor'; fields=@('name','cores','threads','maxMhz') },
    @{ key='gpu'; source='Win32_VideoController / GPU memory providers'; fields=@('name','vramMb','driver') },
    @{ key='ram'; source='Win32_PhysicalMemory'; fields=@('totalMb','speedMhz','sticks') }
)) {
    $missing = @($part.fields | Where-Object { -not $out[$part.key][$_] })
    if ($part.key -eq 'gpu' -and $out.gpu.name -eq 'Unknown') { $missing += 'name' }
    if ($missing.Count -gt 0 -and -not @($diagnostics | Where-Object { $_.component -eq $part.key }).Count) {
        Add-Diagnostic $part.key $part.source 'notReported' ($missing -join ', ')
    }
}
if ($out.ram.totalMb -gt 0 -and -not $out.ram.ramType) {
    $reason = if ($smbiosType -gt 0) { 'incomplete' } else { 'notReported' }
    Add-Diagnostic 'ram' 'Win32_PhysicalMemory' $reason "SMBIOSMemoryType=$smbiosType"
}
if (-not $storageComplete) {
    Add-Diagnostic 'storage' 'Get-PhysicalDisk / Win32_DiskDrive' 'incomplete' 'MediaType'
}
$out.diagnostics = @($diagnostics.ToArray())

$out | ConvertTo-Json -Depth 4 -Compress
"#;

pub fn hw_profile() -> Value {
    let raw = ps::run_json(PROFILE_PS).unwrap_or_else(|e| json!({ "error": e }));
    compute_profile(raw)
}

// ─── tier + warning engine ───────────────────────────────────────────────────

fn compute_profile(mut data: Value) -> Value {
    for (key, fallback) in [
        (
            "cpu",
            json!({"name":"Unknown CPU", "cores":0, "threads":0, "maxMhz":0}),
        ),
        (
            "gpu",
            json!({"name":"Unknown", "vramMb":0, "driver":"", "allGpus":[]}),
        ),
        ("ram", json!({"totalMb":0, "speedMhz":0, "sticks":0})),
        (
            "storage",
            json!({"hasNvme":false, "hasSsd":false, "hasHdd":false, "complete":false}),
        ),
    ] {
        if !data[key].is_object() {
            data[key] = fallback;
        }
    }
    // ── read raw fields ──────────────────────────────────────────────────────
    let cpu_name = data["cpu"]["name"].as_str().unwrap_or("").to_lowercase();
    let cpu_cores = data["cpu"]["cores"].as_i64().unwrap_or(0);
    let gpu_name = data["gpu"]["name"].as_str().unwrap_or("").to_lowercase();
    let gpu_vram = data["gpu"]["vramMb"].as_i64().unwrap_or(0);
    let ram_total = data["ram"]["totalMb"].as_i64().unwrap_or(0);
    let is_laptop = data["isLaptop"].as_bool().unwrap_or(false);
    let is_wifi = data["isWifi"].as_bool().unwrap_or(false);
    let has_hdd = data["storage"]["hasHdd"].as_bool().unwrap_or(false);
    let has_nvme = data["storage"]["hasNvme"].as_bool().unwrap_or(false);
    let has_ssd = data["storage"]["hasSsd"].as_bool().unwrap_or(false);
    let storage_complete = data["storage"]["complete"].as_bool().unwrap_or(false);
    let gpu_known = !gpu_name.is_empty() && gpu_name != "unknown";

    // ── vendor flags ─────────────────────────────────────────────────────────
    let is_nvidia = gpu_name.contains("nvidia")
        || gpu_name.contains("geforce")
        || gpu_name.contains("gtx")
        || gpu_name.contains("rtx")
        || gpu_name.contains("quadro");
    let is_amd_gpu = gpu_name.contains("amd") || gpu_name.contains("radeon");

    // Missing VRAM is not evidence of integrated graphics.
    let integrated = |name: &str| {
        (name.contains("intel") && !name.contains("core") && !name.contains("arc"))
            || (name.contains("vega") && !name.contains("radeon rx vega"))
    };
    let is_integrated = integrated(&gpu_name);
    let integrated_only = is_integrated
        && data["gpu"]["allGpus"].as_array().is_none_or(|names| {
            names.iter().all(|n| {
                n.as_str()
                    .is_some_and(|s| integrated(&s.to_ascii_lowercase()))
            })
        });

    // detect older architecture by name patterns
    let is_older_nvidia = is_nvidia
        && (gpu_name.contains("gtx 10")
            || gpu_name.contains("gtx 9")
            || gpu_name.contains("gtx 8")
            || gpu_name.contains("gtx 7")
            || gpu_name.contains("gtx 6")
            || gpu_name.contains("gtx 745")
            || gpu_name.contains("gtx 750"));
    let rx_model = gpu_name.split_once("rx").and_then(|(_, tail)| {
        tail.trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u32>()
            .ok()
    });
    let is_older_amd = is_amd_gpu
        && (matches!(rx_model, Some(400..=599))
            || gpu_name.contains("r9 ")
            || gpu_name.contains("r7 ")
            || gpu_name.contains("r5 "));
    let is_older_arch = is_older_nvidia || is_older_amd;

    // ── CPU tier ─────────────────────────────────────────────────────────────
    let cpu_tier = if cpu_cores <= 0 {
        "unknown"
    } else if cpu_cores <= 2
        || cpu_name.contains("celeron")
        || cpu_name.contains("pentium")
        || cpu_name.contains("atom")
        || cpu_name.contains("n3")
        || cpu_name.contains("n4")
        || cpu_name.contains("n5")
    {
        "budget"
    } else if cpu_cores <= 6 {
        "mid"
    } else {
        "high"
    };

    // ── GPU tier ─────────────────────────────────────────────────────────────
    let gpu_tier = if !gpu_known {
        "unknown"
    } else if is_integrated {
        "integrated"
    } else if gpu_vram > 0 && gpu_vram < 2048
        || gpu_name.contains("gt 710")
        || gpu_name.contains("gt 730")
        || gpu_name.contains("gt 1030")
        || gpu_name.contains("gtx 750")
    {
        "budget"
    } else if gpu_vram <= 0 {
        "unknown"
    } else if gpu_vram < 8192 || is_older_nvidia || is_older_amd {
        "mid"
    } else {
        "high"
    };

    // ── RAM tier ─────────────────────────────────────────────────────────────
    let ram_tier = if ram_total <= 0 {
        "unknown"
    } else if ram_total < 8192 {
        "low"
    } else if ram_total < 32768 {
        "ok"
    } else {
        "good"
    };

    // ── Storage tier ─────────────────────────────────────────────────────────
    let storage_tier = if has_nvme {
        "nvme"
    } else if has_ssd {
        "sata_ssd"
    } else if has_hdd && storage_complete {
        "hdd"
    } else {
        "unknown"
    };

    // ── Warnings ─────────────────────────────────────────────────────────────
    let mut warnings: Vec<Value> = Vec::new();

    macro_rules! w {
        ($page:expr, $id:expr, $sev:expr, $title:expr, $msg:expr) => {
            warnings.push(json!({
                "page":     $page,
                "id":       $id,
                "severity": $sev,
                "title":    $title,
                "message":  $msg,
            }));
        };
    }

    // ─── GPU Tweaks ───────────────────────────────────────────────────────────
    if integrated_only {
        w!("gpu_tweaks", "integrated_only", "danger",
            "No Discrete GPU Detected",
            "Most GPU tweaks require a dedicated graphics card. Only service-level tweaks (HAGS, MPO) may apply to integrated graphics.");
    }
    if gpu_tier == "budget" && !is_integrated {
        w!("gpu_tweaks", "budget_gpu", "warning",
            "Budget GPU",
            "Budget GPUs are more sensitive to driver-level tweaks. Apply changes one at a time and test stability before applying more.");
    }
    if is_older_arch {
        w!("gpu_tweaks", "older_arch_thermal", "warning",
            "Older GPU Architecture, Thermal Risk",
            "GTX 900/1000 and RX 400/500 series GPUs can run hot under P-state locks or forced max clocks. Monitor temps closely and ensure airflow is good.");
    }
    if gpu_vram > 0 && gpu_vram < 4096 && !is_integrated {
        w!("gpu_tweaks", "low_vram", "info",
            "Low VRAM (<4 GB)",
            "No tweak increases VRAM capacity. In modern games, low VRAM causes stuttering even with optimal driver settings. Lower in-game texture quality.");
    }
    if is_laptop && (is_nvidia || is_amd_gpu) {
        w!("gpu_tweaks", "laptop_power_limit", "info",
            "Laptop GPU, Power Limited",
            "Laptop GPUs are throttled by TDP limits set by the manufacturer. P-state and frequency tweaks may have limited effect and can increase heat.");
    }

    // ─── PerfTweaks ──────────────────────────────────────────────────────────
    if cpu_cores > 0 && cpu_cores <= 2 {
        w!("perf_tweaks", "very_low_cores", "warning",
            "Very Low Core Count (≤2 Cores)",
            "Timer resolution improvements have diminishing returns on 2-core CPUs. Prioritize RAM and storage upgrades for the biggest gains.");
    }
    if is_laptop {
        w!("perf_tweaks", "laptop_timer", "info",
            "Laptop, Battery Impact",
            "High-resolution timers (0.5 ms) significantly increase power consumption. Use only while plugged in for gaming sessions.");
    }
    if ram_total > 0 && ram_total < 8192 {
        w!("perf_tweaks", "low_ram_pagefile", "warning",
            "Low RAM (<8 GB), Keep Pagefile On",
            "With less than 8 GB of RAM, disabling the pagefile risks crashes and out-of-memory errors. Recommended: set pagefile to System Managed.");
    }
    if is_wifi {
        w!("perf_tweaks", "wifi_network", "info",
            "Wi-Fi Connection Detected",
            "Network tweaks are optimized for wired Ethernet. On Wi-Fi, adapter queue and interrupt tweaks may have less effect, a wired connection is strongly recommended for gaming.");
    }

    // ─── GameBooster ─────────────────────────────────────────────────────────
    if ram_total > 0 && ram_total < 8192 {
        w!("game_booster", "low_ram", "warning",
            "Critical: Low RAM (<8 GB)",
            "Every freed megabyte matters. Kill all non-essential background processes before launching your game. Consider a RAM upgrade for lasting improvement.");
    }
    if cpu_tier == "budget" {
        w!("game_booster", "budget_cpu_priority", "info",
            "Budget CPU, Priority Boost Helps",
            "Setting your game to High priority has a larger impact on low core count CPUs. Make sure to kill all background apps first.");
    }
    if is_laptop {
        w!("game_booster", "laptop_perf", "info",
            "Laptop, Plug In Before Boosting",
            "Ensure your laptop is plugged into power before boosting. Battery saver modes will cap CPU and GPU performance regardless of boost settings.");
    }

    // ─── PowerPlan ───────────────────────────────────────────────────────────
    if is_laptop {
        w!("power_plan", "laptop_battery_drain", "warning",
            "Laptop, High Performance Drains Battery",
            "High Performance and Ultimate Performance keep the CPU at higher clocks and shorten battery life. Use them only while plugged in.");
    }
    if cpu_tier == "budget" {
        w!("power_plan", "budget_cpu_plan", "info",
            "Budget CPU, Compare Power Plans",
            "Low-end CPUs may clock down more on Balanced. If games stutter, compare Balanced and High Performance with the FPS measurement before keeping either.");
    }
    if data["isLaptop"] == false && gpu_tier != "unknown" && gpu_tier != "high" {
        w!("power_plan", "desktop_custom_plan_thermal_stack", "warning",
            "Custom/Third-Party Power Plans Can Stack Heat With GPU Tweaks",
            "Plans created by tools like Winhance unlock hidden Advanced Power Settings (Processor Boost Mode, Core Parking, min processor state) that pin the CPU at max clock 24/7, the same thing 'Maximum Performance'/'Disable Dynamic P-States' GPU tweaks do for the GPU. On a card below high-tier in an OEM/compact case, running both chips pinned at max simultaneously raises shared case temps and can push the GPU into thermal throttling sooner, lowering FPS instead of raising it. If you're using a custom power plan AND GPU clock-lock tweaks together and saw an FPS regression, test switching back to Balanced first.");
    }

    // ─── Dashboard ───────────────────────────────────────────────────────────
    if storage_tier == "hdd" {
        w!("dashboard", "hdd_only", "warning",
            "No SSD Detected",
            "Windows boot and game load times are much shorter on an SSD. Upgrading to an SSD is the single highest-impact hardware improvement for most systems.");
    }
    if ram_total > 0 && ram_total < 8192 {
        w!("dashboard", "low_ram", "warning",
            "Low RAM (<8 GB)",
            "16 GB is the current gaming standard. With <8 GB, games regularly stutter due to RAM pressure. Optimizations help but won't overcome this hardware limit.");
    }
    if integrated_only {
        w!("dashboard", "no_discrete_gpu", "info",
            "Integrated Graphics Only",
            "A discrete GPU unlocks the full benefit of GPU tweaks and enables significantly higher in-game performance.");
    }
    if is_wifi {
        w!("dashboard", "wifi_latency", "info",
            "Wi-Fi Connection",
            "Wired Ethernet provides lower ping, less jitter, and more consistent speeds for gaming. Consider switching if latency matters.");
    }

    // ─── Debloater ───────────────────────────────────────────────────────────
    if ram_total > 0 && ram_total < 16384 {
        w!("debloater", "low_ram_debloat", "info",
            "RAM Below 16 GB, Debloating Recommended",
            "Removing bloatware frees background RAM and reduces idle CPU usage. High impact on systems with 8 GB or less.");
    }

    // ─── Latency ─────────────────────────────────────────────────────────────
    if is_older_nvidia {
        w!("latency", "older_nvidia_dpc", "info",
            "Older NVIDIA GPU, Check Driver Version",
            "GTX 900/1000-series GPUs can generate elevated DPC latency with outdated drivers. Ensure you're on the latest Game Ready Driver.");
    }
    if is_wifi {
        w!("latency", "wifi_dpc", "warning",
            "Wi-Fi, High DPC Latency Risk",
            "Wi-Fi drivers are a common source of DPC latency spikes. If stalls appear in the Latency Analyzer, try disabling Wi-Fi power saving in Device Manager.");
    }

    // ─── Per-tweak hardware risk engine ──────────────────────────────────────
    // Retired tweaks (optregistry::RETIRED) get no verdict: they can no longer
    // be applied, so a risk badge for them would only suggest otherwise.
    // Maps specific tweak IDs (from tweaks.rs + gputweaks.rs catalogs) to a
    // hardware-aware risk verdict. Severity "danger" means: this exact tweak
    // is a known cause of REGRESSION (lower FPS / instability) on this exact
    // hardware class, frontend must force an explicit "apply anyway" step.
    // "warning" = situational, show badge + let normal confirm flow handle it.
    let mut tweak_risks = serde_json::Map::new();

    macro_rules! risk {
        ($id:expr, $sev:expr, $title:expr, $msg:expr) => {
            tweak_risks.insert($id.to_string(), json!({
                "severity": $sev, "title": $title, "message": $msg,
            }));
        };
    }

    let gpu_not_high = matches!(gpu_tier, "budget" | "mid" | "integrated");

    // ── GPU clock/power locks, the #1 real-world regression cause ─────────
    // Forcing max clock 24/7 only helps if the cooler can sustain it. On any
    // GPU below "high" tier (most laptop GPUs, GTX 16-series and below,
    // OEM/SFF builds) this raises baseline temp until the card hits its
    // thermal limit and boost-clocks DROP below what adaptive boosting
    // would have given, net result: fewer FPS than stock.
    // nv_power_max_perf gets no verdict: current drivers ignore its values
    // (gputweaks::is_legacy_noop), so "locks the GPU at max clock" was false.
    if is_nvidia && gpu_not_high {
        risk!("nv_dynamic_pstate_off", "danger",
            "Thermal Throttle Risk on This GPU",
            "Forces the GPU off its adaptive power curve. On mid/budget cards this is a common cause of reported FPS regressions. Monitor temps and revert if FPS drops.");
    }

    // ── Hardware-accelerated GPU scheduling ─────────────────────────────────
    if is_older_arch {
        risk!("hags_on", "warning",
            "HAGS on Older GPU Architecture",
            "Hardware-Accelerated GPU Scheduling was built for newer schedulers (NVIDIA 10-series+/AMD RDNA+ with current drivers) but real-world stutter/regression reports cluster on older architectures and outdated drivers. Benchmark before/after, revert if frametimes get worse.");
        risk!("amd_compute_preemption_off", "warning",
            "Older AMD Architecture",
            "Disabling compute preemption changes driver scheduling behavior that varies a lot by GPU generation. On older RX 400/500-series cards this can increase stutter instead of reducing it. Test before/after.");
    }

    // ── Memory integrity: always a security trade-off ──────────────────────
    risk!("hvci_off", "danger",
        "Security Trade-off",
        "Turning off Memory integrity removes the hypervisor check that blocks malicious or vulnerable kernel drivers. Only do this on a gaming PC, keep Windows and drivers updated, and turn it back on if a game, anti-cheat or work policy needs it.");

    // ── Network offloads, risk on low core counts ───────────────────────────
    if cpu_tier == "budget" {
        risk!("net_offload_disable", "warning",
            "Budget CPU, Offload Disabling Increases CPU Load",
            "Disabling NIC offloads (TCP checksum, LSO, RSS) moves that work from the network card back onto the CPU. On a low core-count CPU under load (game + voice chat + overlay) this can add enough overhead to cost more frame time than the latency it saves. Test before/after with a frame-time graph, not just ping.");
    }

    // ── Low RAM, pagefile ───────────────────────────────────────────────────
    if ram_tier == "low" {
        risk!("pagefile_disable", "danger",
            "Low RAM, Disabling Pagefile Risks Crashes",
            "With under 8 GB RAM, the pagefile is not optional headroom, it's actively used. Disabling it on this system risks out-of-memory crashes and application instability. Keep at minimum 'System Managed'.");
    }

    // ── Laptop power-draw tweaks, heat & battery, not 'free' performance ───
    if is_laptop {
        risk!("usb_suspend_off", "warning",
            "Laptop, Battery Impact",
            "Keeps all USB devices fully powered, never suspended. Fine on AC power; on battery this is a measurable, continuous drain for the questionable benefit of avoiding mouse/headset micro-stutter most users never notice.");
        risk!("timer_resolution_min", "warning",
            "Laptop, Battery & Heat Impact",
            "Forcing 0.5ms timer resolution wakes the CPU far more often than the Windows default (~15.6ms), increasing power draw and heat. On a laptop this measurably shortens battery life and can add to thermal load under sustained gaming.");
        risk!("power_plan_ultimate", "warning",
            "Laptop, Ultimate Performance Disables Power Saving",
            "Ultimate Performance disables nearly all power-saving parking/throttling. On a laptop this raises idle power draw and heat noticeably and shortens battery life, only use it on AC power.");
    }

    // ── Unknown/third-party power plans (Winhance, OEM-bundled, custom) ────
    // Not hardware-conditional, flagged unconditionally because we cannot
    // see what Advanced Power Settings the plan actually contains. Always
    // surfaced so the user knows to check before relying on "good FPS" from
    // a plan whose settings weren't reviewed.
    risk!("power_plan_custom_unknown", "warning",
        "Custom/Unknown Power Plan",
        "This plan wasn't created by Windows or this app, its Advanced Power Settings (min processor state, Core Parking, Boost Mode) are unknown and may already be forcing max CPU clock 24/7. Combined with GPU clock-lock tweaks this can cause unexpected FPS regressions. Check Power Options → Change plan settings → Change advanced power settings before trusting it for gaming.");

    // ── attach computed fields ────────────────────────────────────────────────
    data["cpu"]["tier"] = json!(cpu_tier);
    data["gpu"]["tier"] = json!(gpu_tier);
    data["gpu"]["isIntegrated"] = json!(is_integrated);
    data["gpu"]["isOlderArch"] = json!(is_older_arch);
    data["ram"]["tier"] = json!(ram_tier);
    data["storage"]["tier"] = json!(storage_tier);
    data["warnings"] = json!(warnings);
    data["tweakRisks"] = Value::Object(tweak_risks);

    data
}

#[cfg(test)]
mod tests {
    use super::compute_profile;
    use serde_json::json;

    /// The worst case for every hardware rule at once: budget dual-core
    /// laptop, older GPU, 4 GB RAM, HDD only.
    fn worst_case() -> serde_json::Value {
        json!({
            "cpu": { "name": "Intel Celeron N4020", "cores": 2 },
            "gpu": { "name": "NVIDIA GeForce GTX 950M", "vramMb": 2048 },
            "ram": { "totalMb": 4096 },
            "storage": { "hasNvme": false, "hasSsd": false, "hasHdd": true },
            "isLaptop": true,
            "isWifi": true,
        })
    }

    #[test]
    fn retired_tweaks_get_no_risk_verdict() {
        let profile = compute_profile(worst_case());
        let risks = profile["tweakRisks"].as_object().unwrap();
        assert!(!risks.is_empty());
        for id in risks.keys() {
            assert!(
                !crate::optregistry::is_retired(id),
                "verdict for retired {id}"
            );
        }
    }

    #[test]
    fn active_tweaks_keep_their_verdicts() {
        let profile = compute_profile(worst_case());
        let risks = &profile["tweakRisks"];
        for id in ["pagefile_disable", "usb_suspend_off", "net_offload_disable"] {
            assert!(risks.get(id).is_some(), "{id} lost its verdict");
        }
    }
    #[cfg(windows)]
    #[test]
    fn mixed_storage_and_gpu_providers_keep_device_identity() {
        let mocks = r#"
function Get-CimInstance {
    [CmdletBinding()] param([string]$ClassName, [string]$Namespace)
    switch ($ClassName) {
        'Win32_Processor' { [pscustomobject]@{ Name='Test CPU'; NumberOfCores=8; NumberOfLogicalProcessors=16; MaxClockSpeed=4000 } }
        'Win32_VideoController' { $fixtureGpus }
        'Win32_PhysicalMemory' { [pscustomobject]@{ Capacity=16GB; Speed=3200; SMBIOSMemoryType=26 } }
        'MSFT_Disk' { [pscustomobject]@{ BusType=17 }; [pscustomobject]@{ BusType=11 } }
        'Win32_Battery' { }
        default { throw "Unexpected provider: $ClassName" }
    }
}
function Get-PhysicalDisk {
    [pscustomobject]@{ BusType='NVMe'; MediaType='SSD' }
    [pscustomobject]@{ BusType='SATA'; MediaType='HDD' }
}
function Get-ItemProperty { throw 'No registry fixture' }
function Get-NetAdapter { }
function nvidia-smi { $global:LASTEXITCODE=0; 'NVIDIA Other, 24576'; 'NVIDIA Selected, 12288' }
"#;
        for (gpus, name, memory) in [
            (
                r#"$fixtureGpus = @([pscustomobject]@{Name='AMD Radeon';AdapterRAM=2GB;DriverVersion='1'}, [pscustomobject]@{Name='NVIDIA Unmatched';AdapterRAM=1GB;DriverVersion='2'})"#,
                "AMD Radeon",
                2048,
            ),
            (
                r#"$fixtureGpus = @([pscustomobject]@{Name='NVIDIA Selected';AdapterRAM=2GB;DriverVersion='1'}, [pscustomobject]@{Name='NVIDIA Unmatched';AdapterRAM=1GB;DriverVersion='2'})"#,
                "NVIDIA Selected",
                12288,
            ),
            (
                r#"$fixtureGpus = @([pscustomobject]@{Name='NVIDIA Selected';AdapterRAM=2GB;DriverVersion='1'}, [pscustomobject]@{Name='NVIDIA Other';AdapterRAM=1GB;DriverVersion='2'})"#,
                "NVIDIA Other",
                24576,
            ),
        ] {
            let raw =
                crate::ps::run_json(&format!("{gpus}\n{mocks}\n{}", super::PROFILE_PS)).unwrap();
            assert_eq!(raw["gpu"]["name"], name);
            assert_eq!(raw["gpu"]["vramMb"], memory);
            assert_eq!(raw["storage"]["hasNvme"], true);
            assert_eq!(raw["storage"]["hasHdd"], true);
            assert_eq!(raw["diagnostics"], json!([]));
        }
    }
    #[test]
    fn unavailable_inventory_has_no_fabricated_hardware_rating() {
        for raw in [
            json!({"error":"provider failed"}),
            json!({"cpu":{"name":"Unknown CPU","cores":0}, "gpu":{"name":"Unknown","vramMb":0}, "ram":{"totalMb":0}}),
            json!({"storage":{"hasHdd":true,"hasSsd":false,"complete":false}}),
        ] {
            let profile = compute_profile(raw);
            for part in ["cpu", "gpu", "ram", "storage"] {
                assert_eq!(profile[part]["tier"], "unknown", "{profile}");
            }
            assert_eq!(profile["gpu"]["isIntegrated"], false);
            assert!(
                profile["warnings"].as_array().unwrap().is_empty(),
                "{profile}"
            );
        }
        let valid = compute_profile(json!({
            "cpu":{"name":"Celeron","cores":2}, "ram":{"totalMb":4096},
            "gpu":{"name":"Intel UHD Graphics","vramMb":0},
            "storage":{"hasHdd":true,"complete":true}
        }));
        assert_eq!(valid["cpu"]["tier"], "budget");
        assert_eq!(valid["ram"]["tier"], "low");
        assert_eq!(valid["gpu"]["tier"], "integrated");
        assert_eq!(valid["storage"]["tier"], "hdd");
    }

    #[cfg(windows)]
    #[test]
    fn corrected_vram_selects_discrete_adapter() {
        let mocks = r#"
function Get-CimInstance {
    [CmdletBinding()] param($ClassName, $Namespace)
    if ($ClassName -eq 'Win32_VideoController') {
        [pscustomobject]@{Name='Intel UHD'; AdapterRAM=1GB; PNPDeviceID='intel'}
        [pscustomobject]@{Name='AMD Radeon RX 5700 XT'; AdapterRAM=0; PNPDeviceID='amd'}
    }
}
function Get-ItemProperty {
    [CmdletBinding()] param($LiteralPath)
    if ($LiteralPath -like '*amd') { @{Driver='amd'; 'HardwareInformation.qwMemorySize'=8GB} }
}
function Get-PhysicalDisk {}
function Get-NetAdapter {}
"#;
        let raw = crate::ps::run_json(&format!("{mocks}\n{}", super::PROFILE_PS)).unwrap();
        assert_eq!(raw["gpu"]["vramMb"], 8192);
        assert_eq!(raw["gpu"]["name"], "AMD Radeon RX 5700 XT");
    }

    #[test]
    fn hybrid_and_rx_models() {
        let hybrid = compute_profile(
            json!({"gpu":{"name":"Intel UHD","allGpus":["Intel UHD","NVIDIA RTX 4070"]}}),
        );
        for code in ["integrated_only", "no_discrete_gpu"] {
            assert!(!hybrid["warnings"].to_string().contains(code));
        }
        for (model, tier) in [("580", "mid"), ("5700 XT", "high"), ("5500", "high")] {
            let profile = compute_profile(
                json!({"gpu":{"name":format!("AMD Radeon RX {model}"),"vramMb":8192}}),
            );
            assert_eq!(profile["gpu"]["tier"], tier);
        }
    }

    #[cfg(windows)]
    #[test]
    fn partial_storage_and_failed_providers_remain_unknown() {
        let mocks = r#"
function Get-CimInstance {
    [CmdletBinding()] param($ClassName, $Namespace)
    if ($ClassName -eq 'Win32_DiskDrive') {
        [pscustomobject]@{ Model='Unclassified'; Caption='Disk'; MediaType='Fixed hard disk media' }
    } else { throw 'Provider unavailable' }
}
function Get-PhysicalDisk {
    [pscustomobject]@{ BusType='SATA'; MediaType='HDD' }
    [pscustomobject]@{ BusType='SATA'; MediaType='Unspecified' }
}
function Get-NetAdapter { throw 'Provider unavailable' }
"#;
        let raw = crate::ps::run_json(&format!("{mocks}\n{}", super::PROFILE_PS)).unwrap();
        assert_eq!(raw["cpu"]["cores"], 0);
        assert_eq!(raw["storage"]["complete"], false);
        assert_eq!(raw["storage"]["hasHdd"], true);
        assert!(raw["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["component"] == "cpu"
                && d["reason"] == "queryFailed"
                && d["source"] == "Win32_Processor"));
        assert!(raw["isLaptop"].is_null());
        assert!(raw["isWifi"].is_null());
        let profile = compute_profile(raw);
        for part in ["cpu", "gpu", "ram", "storage"] {
            assert_eq!(profile[part]["tier"], "unknown");
        }
        assert!(profile["warnings"].as_array().unwrap().is_empty());
        let unidentified = mocks.replace("MediaType='HDD'", "MediaType='Unspecified'");
        let raw = crate::ps::run_json(&format!("{unidentified}\n{}", super::PROFILE_PS)).unwrap();
        assert_eq!(
            raw["storage"]["hasHdd"], false,
            "fixed disk media does not imply a spinning disk"
        );
    }

    #[cfg(windows)]
    #[test]
    fn profile_diagnostics_distinguish_denied_unavailable_and_missing_values() {
        for (failure, reason) in [
            ("throw [System.UnauthorizedAccessException]::new('denied fixture')", "accessDenied"),
            ("throw [System.Management.Automation.CommandNotFoundException]::new('missing fixture')", "providerUnavailable"),
            ("return", "notReported"),
        ] {
            let mocks = format!(r#"
function Get-CimInstance {{
    [CmdletBinding()] param($ClassName, $Namespace)
    if ($ClassName -eq 'Win32_Processor') {{ {failure} }}
}}
function Get-PhysicalDisk {{ }}
function Get-NetAdapter {{ }}
"#);
            let raw = crate::ps::run_json(&format!("{mocks}\n{}", super::PROFILE_PS)).unwrap();
            let diagnostics = raw["diagnostics"].as_array().unwrap();
            let cpu = diagnostics.iter().find(|d| d["component"] == "cpu").unwrap();
            assert_eq!(cpu["reason"], reason, "{raw}");
            assert_eq!(cpu["source"], "Win32_Processor");
            assert!(!cpu["detail"].as_str().unwrap().is_empty());
            assert!(diagnostics.iter().any(|d| d["component"] == "ram" && d["reason"] == "notReported"));
            assert!(diagnostics.iter().any(|d| d["component"] == "storage" && d["reason"] == "incomplete"));
            let computed = compute_profile(raw);
            assert_eq!(computed["cpu"]["tier"], "unknown");
            assert!(computed["diagnostics"].is_array());
        }
    }
}
