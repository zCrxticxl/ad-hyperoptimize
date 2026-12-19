use crate::ps;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;

pub fn hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub fn ping(target: &str) -> Result<Value, String> {
    if target.parse::<IpAddr>().is_err() && !hostname(target) {
        return Err("Enter one IP address or hostname.".into());
    }
    ps::run_json(&format!(
        r#"$ErrorActionPreference='Stop'
$p=New-Object Net.NetworkInformation.Ping
try {{
  $rows=@(1..3 | ForEach-Object {{
    $r=$p.Send({},1200)
    @{{status=[string]$r.Status; ip=[string]$r.Address; ms=$(if($r.Status -eq 'Success'){{$r.RoundtripTime}})}}
  }})
  @{{samples=$rows}}
}} finally {{$p.Dispose()}}"#,
        ps::quote_single(target)
    ))
}

// Query configured mode separately. DNS servers supplied by DHCP must never
// become static just because their effective addresses appeared in the UI.
const ADAPTERS: &str = r#"
$ErrorActionPreference='Stop'
$rows=@(foreach($a in Get-NetAdapter) {
  foreach($family in 'IPv4','IPv6') {
    $d=Get-DnsClientServerAddress -InterfaceIndex $a.ifIndex -AddressFamily $family
    if(!$d){continue}
    $guid=([guid]$a.InterfaceGuid).ToString()
    $svc=if($family -eq 'IPv4'){'Tcpip'}else{'Tcpip6'}
    $key=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey("SYSTEM\CurrentControlSet\Services\$svc\Parameters\Interfaces\{$guid}")
    $configured=if($key){try{[string]$key.GetValue('NameServer','')}finally{$key.Close()}}else{''}
    @{id=$guid;name=$a.Name;family=$family;servers=@($d.ServerAddresses);configured=@($configured -split '[,\s;]+' | Where-Object {$_})}
  }
})
@{adapters=$rows}
"#;

#[derive(Clone, Deserialize, Serialize)]
pub struct Adapter {
    id: String,
    family: String,
    name: String,
    servers: Vec<String>,
    configured: Vec<String>,
}
#[derive(Deserialize)]
struct Inventory {
    adapters: Vec<Adapter>,
}
pub fn adapters() -> Result<Value, String> {
    let rows: Inventory =
        serde_json::from_value(ps::run_json(ADAPTERS)?).map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    let dir = crate::safety::state_dir()?;
    for row in rows.adapters {
        if !ps::is_guid(&row.id) || !matches!(row.family.as_str(), "IPv4" | "IPv6") {
            return Err("Invalid Windows adapter identity.".into());
        }
        let path = dir.join(format!(
            "dns-{}-{}.json",
            row.id.to_ascii_lowercase(),
            row.family
        ));
        let pending = read_backup(&path.with_extension("pending.json"))?;
        let current = addresses(&row.configured, &row.family);
        let mut item = serde_json::to_value(&row).map_err(|e| e.to_string())?;
        if let Ok(current) = current {
            if let Some(record) = pending.filter(|b| b.before != current) {
                item["partial"] = serde_json::json!(current != record.after);
                item["restore"] = serde_json::json!(record.before);
            } else if let Some(record) =
                read_backup(&path)?.filter(|b| b.can_restore_from(&current))
            {
                item["partial"] = serde_json::json!(current != record.after);
                item["restore"] = serde_json::json!(record.before);
            }
        }
        result.push(item);
    }
    Ok(serde_json::json!({"adapters":result}))
}

#[derive(Deserialize, Serialize)]
struct Backup {
    before: Vec<String>,
    after: Vec<String>,
    #[serde(default)]
    restoring: bool,
}
impl Backup {
    fn can_restore_from(&self, current: &[String]) -> bool {
        current == self.after || (self.restoring && current != self.before)
    }
}
fn read_backup(path: &std::path::Path) -> Result<Option<Backup>, String> {
    match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn addresses(raw: &[String], family: &str) -> Result<Vec<String>, String> {
    if !matches!(family, "IPv4" | "IPv6") || raw.len() > 12 {
        return Err("Invalid DNS family or address count.".into());
    }
    raw.iter()
        .map(|text| {
            let ip = text
                .parse::<IpAddr>()
                .map_err(|_| format!("Invalid DNS address: {text}"))?;
            if ip.is_ipv4() != (family == "IPv4") || ip.is_unspecified() || ip.is_multicast() {
                return Err(format!("Invalid {family} DNS server: {ip}"));
            }
            Ok(ip.to_string())
        })
        .collect()
}

fn current(id: &str, family: &str) -> Result<Vec<String>, String> {
    let rows: Inventory =
        serde_json::from_value(ps::run_json(ADAPTERS)?).map_err(|e| e.to_string())?;
    let row = rows
        .adapters
        .into_iter()
        .find(|r| r.id.eq_ignore_ascii_case(id) && r.family == family)
        .ok_or("Adapter no longer available.")?;
    addresses(&row.configured, family)
}

fn write(id: &str, family: &str, requested: &[String]) -> Result<(), String> {
    let setting = if requested.is_empty() {
        "-ResetServerAddresses".to_owned()
    } else {
        format!(
            "-ServerAddresses @({})",
            requested
                .iter()
                .map(|s| ps::quote_single(s))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    ps::run(&format!(
        r#"$ErrorActionPreference='Stop'
$a=Get-NetAdapter | Where-Object {{[guid]$_.InterfaceGuid -eq [guid]'{id}'}}
if(@($a).Count -ne 1){{throw 'Adapter unavailable'}}
$d=Get-DnsClientServerAddress -InterfaceIndex $a.ifIndex -AddressFamily {family}
Set-DnsClientServerAddress -InputObject $d {setting}"#
    ))?;
    if current(id, family)? != requested {
        return Err("Windows did not report the requested DNS configuration.".into());
    }
    Ok(())
}

// Resolve an interrupted commit using the configured (not effective DHCP)
// addresses. Never discard the previous successful backup on a failed write.
fn settle(
    path: &std::path::Path,
    pending: &std::path::Path,
    live: &[String],
) -> Result<(), String> {
    let data = match std::fs::read(pending) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let backup: Backup = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if live == backup.after {
        std::fs::rename(pending, path).map_err(|e| e.to_string())
    } else if live == backup.before {
        std::fs::remove_file(pending).map_err(|e| e.to_string())
    } else {
        Err(format!("An interrupted DNS change differs from the current configuration. Previous: {:?}, requested: {:?}. Recovery record: {}",backup.before,backup.after,pending.display()))
    }
}
pub fn configure(
    id: &str,
    family: &str,
    servers: &[String],
    expected: &[String],
    undo: bool,
) -> Result<(), String> {
    if !ps::is_guid(id) || !matches!(family, "IPv4" | "IPv6") || !ps::is_admin() {
        return Err("Select an adapter in an administrator window.".into());
    }
    let _guard = crate::tweaks::engine_guard()?;
    let path =
        crate::safety::state_dir()?.join(format!("dns-{}-{family}.json", id.to_ascii_lowercase()));
    let before = current(id, family)?;
    let pending = path.with_extension("pending.json");
    if before != addresses(expected, family)? {
        return Err("DNS configuration changed; refresh the adapter list.".into());
    }
    if undo {
        if let Some(record) =
            read_backup(&pending)?.filter(|b| b.before != before && b.after != before)
        {
            let baseline = addresses(&record.before, family)?;
            if baseline != addresses(servers, family)? {
                return Err("Recovery target changed; refresh the adapter list.".into());
            }
            write(id, family, &baseline)?;
            return std::fs::remove_file(pending).map_err(|e| e.to_string());
        }
    }
    settle(&path, &pending, &before)?;
    if undo {
        let data = std::fs::read(&path).map_err(|e| format!("DNS backup: {e}"))?;
        let mut backup: Backup = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        if !backup.can_restore_from(&before) || addresses(servers, family)? != backup.before {
            return Err("DNS settings changed since the backup.".into());
        }
        backup.restoring = true;
        crate::safety::write_user_file(
            &path,
            &serde_json::to_vec(&backup).map_err(|e| e.to_string())?,
        )?;
        write(id, family, &addresses(&backup.before, family)?)?;
        return std::fs::remove_file(path).map_err(|e| e.to_string());
    }
    let after = addresses(servers, family)?;
    if read_backup(&path)?.is_some_and(|b| b.restoring && b.before != before) {
        return Err(
            "Complete the interrupted DNS restoration before applying another change.".into(),
        );
    }
    if before == after {
        return Ok(());
    }
    let data = serde_json::to_vec(&Backup {
        before: before.clone(),
        after: after.clone(),
        restoring: false,
    })
    .map_err(|e| e.to_string())?;
    crate::safety::write_user_file(&pending, &data)?;
    let result = write(id, family, &after);
    let actual = current(id, family)?;
    settle(&path, &pending, &actual)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dns_and_hostname_validation() {
        assert!(hostname("server.local") && !hostname("host\n0.0.0.0") && !hostname("-option"));
        assert!(addresses(&["1.1.1.1".into()], "IPv6").is_err());
        assert!(addresses(&["::".into()], "IPv6").is_err());
        assert_eq!(
            addresses(&["2606:4700:4700::1111".into()], "IPv6").unwrap(),
            ["2606:4700:4700::1111"]
        );
    }

    #[test]
    fn interrupted_undo_keeps_baseline_available_but_normal_drift_is_refused() {
        let mut record: Backup =
            serde_json::from_str(r#"{"before":[],"after":["1.1.1.1"]}"#).unwrap();
        let partial = vec!["8.8.8.8".to_owned()];
        assert!(!record.can_restore_from(&partial));
        record.restoring = true;
        assert!(record.can_restore_from(&partial));
        assert!(!record.can_restore_from(&[]));
    }
    #[test]
    fn failed_configuration_preserves_previous_dns_backup() {
        let base = std::env::temp_dir().join(format!("ad-dns-test-{}", rand::random::<u64>()));
        std::fs::create_dir(&base).unwrap();
        let (last, pending) = (base.join("last"), base.join("pending"));
        std::fs::write(&last, "previous").unwrap();
        let record = r#"{"before":[],"after":["1.1.1.1"]}"#;
        std::fs::write(&pending, record).unwrap();
        settle(&last, &pending, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&last).unwrap(), "previous");
        std::fs::write(&pending, record).unwrap();
        assert!(settle(&last, &pending, &["8.8.8.8".into()]).is_err());
        settle(&last, &pending, &["1.1.1.1".into()]).unwrap();
        assert_eq!(std::fs::read_to_string(&last).unwrap(), record);
        std::fs::remove_dir_all(base).unwrap();
    }
}
