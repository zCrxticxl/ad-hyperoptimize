//! Vendor-neutral GPU readings from the Windows display kernel (the source
//! Task Manager uses) and the GPU performance counters. Read-only. A value the
//! driver does not report stays null instead of turning into a zero.

use serde_json::{json, Value};

/// `luid_0x00000000_0x0000D4C5` part of a GPU counter instance, lowercase.
fn instance_luid(instance: &str) -> Option<String> {
    let lower = instance.to_ascii_lowercase();
    let start = lower.find("luid_0x")?;
    let mut parts = lower[start..].split('_');
    let (_, high, low) = (parts.next()?, parts.next()?, parts.next()?);
    Some(format!("{high}_{low}"))
}

/// Load of one adapter: every process adds to its engine, and the busiest
/// engine counts (the same rule as Task Manager).
fn busiest_engine(samples: &[(String, f64)], luid: &str) -> Option<f64> {
    let mut engines: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for (instance, value) in samples {
        if instance_luid(instance).as_deref() != Some(luid) {
            continue;
        }
        let Some(engine) = instance.find("_phys_").map(|i| &instance[i..]) else {
            continue;
        };
        *engines.entry(engine.to_string()).or_default() += value;
    }
    engines
        .into_values()
        .reduce(f64::max)
        .map(|v| v.clamp(0.0, 100.0))
}

fn vendor(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.contains("nvidia") {
        "NVIDIA"
    } else if n.contains("amd") || n.contains("radeon") {
        "AMD"
    } else if n.contains("intel") {
        "Intel"
    } else {
        ""
    }
}

/// Adds the Windows readings to what nvidia-smi reported: NVIDIA cards only
/// get the fan speed, every other card is added as its own entry.
pub fn merge(from_smi: Vec<Value>, mut windows: Vec<Value>) -> Vec<Value> {
    if from_smi.is_empty() {
        return windows;
    }
    let mut out = from_smi;
    for gpu in &mut out {
        let same: Vec<_> = windows
            .iter()
            .filter(|w| w["name"] == gpu["name"])
            .collect();
        // Two identical cards cannot be told apart by name.
        if let [only] = same.as_slice() {
            gpu["fanRpm"] = only["fanRpm"].clone();
        }
    }
    windows.retain(|w| w["vendor"] != "NVIDIA");
    out.extend(windows);
    out
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    const ADAPTER_SEGMENT_SIZE: i32 = 3;
    const ADAPTER_REGISTRY_INFO: i32 = 8;
    const ADAPTER_TYPE: i32 = 15;
    const ADAPTER_PERF_DATA: i32 = 62;
    const TYPE_RENDER: u32 = 0x1;
    const TYPE_SOFTWARE: u32 = 0x4;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct AdapterInfo {
        handle: u32,
        luid_low: u32,
        luid_high: i32,
        sources: u32,
        precise_present: i32,
    }
    #[repr(C)]
    struct EnumAdapters2 {
        count: u32,
        adapters: *mut AdapterInfo,
    }
    #[repr(C)]
    struct QueryAdapterInfo {
        handle: u32,
        kind: i32,
        data: *mut c_void,
        size: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RegistryInfo {
        adapter: [u16; 260],
        bios: [u16; 260],
        dac: [u16; 260],
        chip: [u16; 260],
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SegmentSize {
        dedicated_video: u64,
        dedicated_system: u64,
        shared_system: u64,
    }
    /// D3DKMT_ADAPTER_PERFDATA
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PerfData {
        physical_adapter: u32,
        memory_frequency: u64,
        max_memory_frequency: u64,
        max_memory_frequency_oc: u64,
        memory_bandwidth: u64,
        pcie_bandwidth: u64,
        fan_rpm: u32,
        /// Tenths of a percent of the power limit.
        power: u32,
        /// Tenths of a degree Celsius.
        temperature: u32,
        power_state_override: u8,
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn D3DKMTEnumAdapters2(args: *mut EnumAdapters2) -> i32;
        fn D3DKMTQueryAdapterInfo(args: *mut QueryAdapterInfo) -> i32;
        fn D3DKMTCloseAdapter(handle: *const u32) -> i32;
    }

    pub struct Adapter {
        pub luid: String,
        pub name: String,
        pub dedicated_bytes: u64,
        pub temperature: Option<f64>,
        pub fan_rpm: Option<u32>,
        pub power_pct: Option<f64>,
    }

    fn query<T: Copy>(handle: u32, kind: i32, mut data: T) -> Option<T> {
        let mut args = QueryAdapterInfo {
            handle,
            kind,
            data: (&mut data as *mut T).cast(),
            size: std::mem::size_of::<T>() as u32,
        };
        // SAFETY: `data` is a writable plain-data struct of the size passed.
        (unsafe { D3DKMTQueryAdapterInfo(&mut args) } == 0).then_some(data)
    }

    fn read(info: &AdapterInfo) -> Option<Adapter> {
        let kind = query(info.handle, ADAPTER_TYPE, 0u32)?;
        if kind & TYPE_RENDER == 0 || kind & TYPE_SOFTWARE != 0 {
            return None;
        }
        let empty = RegistryInfo {
            adapter: [0; 260],
            bios: [0; 260],
            dac: [0; 260],
            chip: [0; 260],
        };
        let names = query(info.handle, ADAPTER_REGISTRY_INFO, empty)?;
        let len = names.adapter.iter().position(|&c| c == 0).unwrap_or(260);
        let name = String::from_utf16_lossy(&names.adapter[..len])
            .trim()
            .to_string();
        if name.is_empty() {
            return None;
        }
        let size =
            query(info.handle, ADAPTER_SEGMENT_SIZE, SegmentSize::default()).unwrap_or_default();
        let perf = query(info.handle, ADAPTER_PERF_DATA, PerfData::default()).unwrap_or_default();
        Some(Adapter {
            luid: format!("0x{:08x}_0x{:08x}", info.luid_high, info.luid_low),
            name,
            dedicated_bytes: size.dedicated_video,
            temperature: (perf.temperature > 0).then(|| f64::from(perf.temperature) / 10.0),
            fan_rpm: (perf.fan_rpm > 0).then_some(perf.fan_rpm),
            power_pct: (perf.power > 0).then(|| f64::from(perf.power) / 10.0),
        })
    }

    pub fn adapters() -> Vec<Adapter> {
        let mut args = EnumAdapters2 {
            count: 0,
            adapters: std::ptr::null_mut(),
        };
        // SAFETY: a null array asks for the number of adapters only.
        if unsafe { D3DKMTEnumAdapters2(&mut args) } != 0 || args.count == 0 {
            return vec![];
        }
        let mut list = vec![AdapterInfo::default(); args.count as usize];
        args.adapters = list.as_mut_ptr();
        // SAFETY: the array holds `count` entries.
        if unsafe { D3DKMTEnumAdapters2(&mut args) } != 0 {
            return vec![];
        }
        list.truncate(args.count as usize);
        let out = list.iter().filter_map(read).collect();
        for info in &list {
            // SAFETY: every handle was opened by the call above.
            unsafe { D3DKMTCloseAdapter(&info.handle) };
        }
        out
    }
}

#[cfg(windows)]
pub fn read() -> Vec<Value> {
    let adapters = imp::adapters();
    if adapters.is_empty() {
        return vec![];
    }
    let mut samples = crate::pdh::sample_instances(
        &[
            "\\GPU Engine(*)\\Utilization Percentage",
            "\\GPU Adapter Memory(*)\\Dedicated Usage",
        ],
        std::time::Duration::from_millis(250),
    )
    .into_iter();
    let load = samples.next().unwrap_or_default();
    let memory = samples.next().unwrap_or_default();
    adapters
        .into_iter()
        .map(|a| {
            let used = memory
                .iter()
                .filter(|(i, _)| instance_luid(i).as_deref() == Some(a.luid.as_str()))
                .map(|(_, v)| *v)
                .reduce(|x, y| x + y);
            // Integrated graphics have next to no memory of their own.
            let own_memory = a.dedicated_bytes >= 512 * 1024 * 1024;
            json!({
                "vendor": vendor(&a.name),
                "name": a.name,
                "tempC": a.temperature,
                "utilPct": busiest_engine(&load, &a.luid).map(f64::round),
                "memUsedMb": used.filter(|_| own_memory).map(|b| (b / 1_048_576.0).round()),
                "memTotalMb": own_memory.then_some(a.dedicated_bytes / 1_048_576),
                "powerPct": a.power_pct,
                "fanRpm": a.fan_rpm,
            })
        })
        .collect()
}

#[cfg(not(windows))]
pub fn read() -> Vec<Value> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_the_busiest_engine_of_the_right_adapter() {
        let luid = "0x00000000_0x0000d4c5";
        let s = |i: &str, v: f64| (i.to_string(), v);
        let samples = [
            s(
                "pid_1_luid_0x00000000_0x0000D4C5_phys_0_eng_0_engtype_3D",
                30.0,
            ),
            s(
                "pid_2_luid_0x00000000_0x0000D4C5_phys_0_eng_0_engtype_3D",
                25.0,
            ),
            s(
                "pid_2_luid_0x00000000_0x0000D4C5_phys_0_eng_3_engtype_VideoDecode",
                40.0,
            ),
            s(
                "pid_2_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D",
                99.0,
            ),
            s("garbage", 99.0),
        ];
        assert_eq!(busiest_engine(&samples, luid), Some(55.0));
        assert_eq!(busiest_engine(&samples, "0x0_0x0"), None);
    }

    #[test]
    fn merge_keeps_smi_values_and_adds_other_vendors() {
        let win = vec![
            json!({ "vendor": "NVIDIA", "name": "NVIDIA GeForce RTX 4070", "fanRpm": 900 }),
            json!({ "vendor": "AMD", "name": "AMD Radeon(TM) Graphics", "fanRpm": null }),
        ];
        let smi =
            vec![json!({ "vendor": "NVIDIA", "name": "NVIDIA GeForce RTX 4070", "tempC": 50 })];
        let all = merge(smi, win.clone());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0]["tempC"], 50);
        assert_eq!(all[0]["fanRpm"], 900);
        assert_eq!(all[1]["vendor"], "AMD");
        assert_eq!(merge(vec![], win.clone()), win);
    }

    /// Prints live values: `cargo test --locked -- --ignored --nocapture gpu_live`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn gpu_live_readings() {
        let start = std::time::Instant::now();
        let gpus = read();
        println!("{:?} {}", start.elapsed(), json!(gpus));
        assert!(!gpus.is_empty());
    }
}
