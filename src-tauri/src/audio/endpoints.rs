use super::{parse_wave_format, Device};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::{
    eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEngine_DeviceFormat,
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Variant::{VT_BLOB, VT_LPWSTR};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

struct Apartment(bool);

impl Apartment {
    fn enter() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Ok(Self(false)); // The calling thread already has an STA.
        }
        hr.ok().map_err(|e| e.to_string())?;
        Ok(Self(true))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct Endpoint {
    device: IMMDevice,
    id: String,
    enabled: bool,
}

// GetId returns an opaque identifier, unique even for two identically named headsets.
fn render_endpoints() -> windows::core::Result<Vec<Endpoint>> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let states = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0);
        let devices = enumerator.EnumAudioEndpoints(eRender, states)?;
        let mut endpoints = Vec::new();
        for i in 0..devices.GetCount()? {
            let device = devices.Item(i)?;
            let enabled = match device.GetState()? {
                DEVICE_STATE_ACTIVE => true,
                DEVICE_STATE_DISABLED => false,
                _ => continue, // Unplugged between enumeration and GetState.
            };
            let raw = device.GetId()?;
            let id = String::from_utf16_lossy(raw.as_wide());
            CoTaskMemFree(Some(raw.0.cast()));
            endpoints.push(Endpoint {
                device,
                id,
                enabled,
            });
        }
        Ok(endpoints)
    }
}

struct Property(PROPVARIANT);
impl Drop for Property {
    fn drop(&mut self) {
        unsafe {
            let _ = PropVariantClear(&mut self.0);
        }
    }
}

fn text(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let property = Property(store.GetValue(key).ok()?);
        let value = &property.0.Anonymous.Anonymous;
        if value.vt != VT_LPWSTR || value.Anonymous.pwszVal.is_null() {
            return None;
        }
        Some(String::from_utf16_lossy(value.Anonymous.pwszVal.as_wide()))
    }
}

fn format(store: &IPropertyStore) -> Option<(u16, u32, u16)> {
    unsafe {
        let property = Property(store.GetValue(&PKEY_AudioEngine_DeviceFormat).ok()?);
        let value = &property.0.Anonymous.Anonymous;
        if value.vt != VT_BLOB {
            return None;
        }
        let blob = value.Anonymous.blob;
        if blob.pBlobData.is_null() {
            return None;
        }
        // Only the first 20 bytes can be needed to read the format fields.
        parse_wave_format(std::slice::from_raw_parts(
            blob.pBlobData,
            blob.cbSize.min(20) as usize,
        ))
    }
}

pub(super) fn devices() -> Result<Vec<Device>, String> {
    const INTERFACE_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
        pid: 6,
    };
    let _apartment = Apartment::enter()?;
    let endpoints = render_endpoints().map_err(|e| e.to_string())?;
    Ok(endpoints
        .into_iter()
        .map(|ep| {
            // A disabled endpoint can lack format or name properties. Keep its switch.
            let store = unsafe { ep.device.OpenPropertyStore(STGM_READ) }.ok();
            let name = store
                .as_ref()
                .and_then(|s| {
                    text(s, &PKEY_Device_DeviceDesc).or_else(|| text(s, &PKEY_Device_FriendlyName))
                })
                .unwrap_or_else(|| ep.id.clone());
            let interface = store
                .as_ref()
                .and_then(|s| text(s, &INTERFACE_NAME))
                .unwrap_or_default();
            let fmt = store.as_ref().and_then(format);
            Device {
                id: ep.id,
                enabled: ep.enabled,
                name,
                interface,
                channels: fmt.map(|f| f.0),
                sample_rate: fmt.map(|f| f.1),
                bits: fmt.map(|f| f.2),
            }
        })
        .collect())
}

// Windows exposes endpoint visibility via this PolicyConfig interface, which
// is not in the SDK metadata. Query the exact IID; never use another version's vtable.
#[repr(transparent)]
#[derive(Clone)]
struct PolicyConfig(IUnknown);
#[repr(C)]
struct PolicyVtable {
    base: IUnknown_Vtbl,
    preceding_methods: [usize; 11],
    set_endpoint_visibility: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
}
unsafe impl Interface for PolicyConfig {
    type Vtable = PolicyVtable;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}
fn policy() -> windows::core::Result<PolicyConfig> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    unsafe { CoCreateInstance(&CLIENT, None, CLSCTX_INPROC_SERVER) }
}

pub fn set_enabled(id: &str, enabled: bool) -> Result<(), String> {
    let _apartment = Apartment::enter()?;
    // Only an exact match from a fresh render-device enumeration is writable.
    let ep = render_endpoints()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|ep| ep.id == id)
        .ok_or("Playback device is no longer available")?;
    if ep.enabled == enabled {
        return Ok(());
    }
    let policy = policy().map_err(|e| format!("Windows audio policy is unavailable: {e}"))?;
    let wide: Vec<u16> = ep.id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        (policy.vtable().set_endpoint_visibility)(
            policy.as_raw(),
            PCWSTR(wide.as_ptr()),
            i32::from(enabled),
        )
        .ok()
    }
    .map_err(|e| format!("Windows could not change the playback device: {e}"))?;
    let desired = if enabled {
        DEVICE_STATE_ACTIVE
    } else {
        DEVICE_STATE_DISABLED
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if unsafe { ep.device.GetState() }.map_err(|e| e.to_string())? == desired {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("Windows did not confirm the requested playback state".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows audio session"]
    fn inspect_playback_controls_read_only() {
        let _apartment = Apartment::enter().unwrap();
        let _policy = policy().unwrap();
        let devices = devices().unwrap();
        for device in &devices {
            assert!(!device.id.is_empty());
            println!(
                "{} ({}) enabled={} format={:?} Hz",
                device.name, device.interface, device.enabled, device.sample_rate
            );
        }
        assert!(set_enabled("not a playback endpoint", true).is_err());
    }
}
