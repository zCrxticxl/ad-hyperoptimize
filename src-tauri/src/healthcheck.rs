//! SFC + DISM health check runner.
//! All checks require admin. SFC can take 5-15 min; DISM RestoreHealth even longer.

use crate::ps;
use serde_json::{json, Value};

/// Run a single health check and return full output + parsed result.
pub fn run(kind: String) -> Result<Value, String> {
    if !ps::is_admin() {
        return Err("Administrator-Rechte erforderlich. App als Administrator starten.".into());
    }

    let (label, args): (&str, Vec<&str>) = match kind.as_str() {
        "sfc" => ("SFC /scannow", vec!["sfc", "/scannow"]),
        "dism_check" => (
            "DISM CheckHealth",
            vec!["DISM", "/Online", "/Cleanup-Image", "/CheckHealth"],
        ),
        "dism_scan" => (
            "DISM ScanHealth",
            vec!["DISM", "/Online", "/Cleanup-Image", "/ScanHealth"],
        ),
        "dism_restore" => (
            "DISM RestoreHealth",
            vec!["DISM", "/Online", "/Cleanup-Image", "/RestoreHealth"],
        ),
        "dism_component" => (
            "DISM ComponentCleanup",
            vec![
                "DISM",
                "/Online",
                "/Cleanup-Image",
                "/StartComponentCleanup",
            ],
        ),
        _ => return Err(format!("Unknown check kind: {kind}")),
    };

    let script = if kind == "sfc" {
        // sfc.exe writes its console output as UTF-16LE even into a pipe, so
        // it is read with an explicit Unicode decoder (the generic UTF-8 path
        // turns it into NUL-separated garbage). The verdict comes from this
        // stdout plus sfc's exit code, NOT from CBS.log: the filtered log
        // lines never contain the summary sentence.
        r#"
$ErrorActionPreference = 'Stop'
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = "$env:SystemRoot\System32\sfc.exe"
$psi.Arguments = '/scannow'
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.CreateNoWindow = $true
$psi.StandardOutputEncoding = [System.Text.Encoding]::Unicode
$psi.StandardErrorEncoding = [System.Text.Encoding]::Unicode
$p = [System.Diagnostics.Process]::Start($psi)
$out = $p.StandardOutput.ReadToEndAsync()
$err = $p.StandardError.ReadToEndAsync()
$p.WaitForExit()
$out.GetAwaiter().GetResult()
$err.GetAwaiter().GetResult()
"SFC_EXIT:$($p.ExitCode)"
"#
        .to_string()
    } else {
        // DISM output is localized; the exit code is not. Append a marker the
        // parser reads instead of trusting English phrases.
        format!(
            "& {} 2>&1 | Out-String; \"DISM_EXIT:$($LASTEXITCODE)\"",
            args.join(" ")
        )
    };

    // SFC /scannow and DISM checks/repairs legitimately take minutes, the
    // short 30s command timeout would kill them mid-operation, so use the
    // long (20 min) timeout here.
    let output = ps::run_long(&script)?;
    let clean = if kind == "sfc" {
        sfc_output(&output)
    } else {
        output
            .lines()
            .filter_map(|line| line.rsplit('\r').next())
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };

    let result = parse_result(&kind, &clean);

    Ok(json!({
        "kind":   kind,
        "label":  label,
        "output": clean,
        "result": result,
    }))
}

fn sfc_output(output: &str) -> String {
    // Redirected SFC text can end in CR CR LF. A trailing CR is a delimiter,
    // not an empty progress update that replaces the preceding verdict.
    output
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Locale-independent DISM verdict: "DISM_EXIT:<code>" from the script.
fn dism_exit(lo: &str) -> Option<i64> {
    marker_exit(lo, "dism_exit:")
}

/// Exit code appended by the script as `<marker><code>` (lowercased input).
fn marker_exit(lo: &str, marker: &str) -> Option<i64> {
    let idx = lo.find(marker)?;
    let rest = &lo[idx + marker.len()..];
    let tok: String = rest
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && *c != '-')
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    tok.parse().ok()
}

fn parse_result(kind: &str, output: &str) -> &'static str {
    let lo = output.to_lowercase();
    match kind {
        "sfc" => {
            // sfc stdout summary sentence (English/German), checked from
            // most to least specific.
            if lo.contains("component metadata is corrupt")
                || lo.contains("komponentenmetadaten beschädigt")
            {
                "corrupt"
            } else if lo.contains("did not find any integrity violations")
                || lo.contains("no integrity violations")
                || lo.contains("keine integritätsverletzungen")
            {
                "clean"
            } else if lo.contains("found corrupt files and successfully repaired")
                || lo.contains("gefunden und erfolgreich repariert")
            {
                "repaired"
            } else if lo.contains("found corrupt files but was unable to fix")
                || lo.contains("found integrity violations")
                || lo.contains("hat integritätsverletzungen gefunden")
                || lo.contains("konnte jedoch einige")
                || lo.contains("beschädigte dateien gefunden")
            {
                "corrupt"
            } else if lo.contains("could not perform the requested operation")
                || lo.contains("could not start the repair service")
                || lo.contains("konnte den reparaturdienst nicht starten")
                || lo.contains("konnte den angeforderten vorgang nicht")
                || lo.contains("there is a system repair pending")
                || lo.contains("systemreparatur aus")
            {
                "error"
            } else {
                // Unrecognized language: a non-zero exit with no recognized
                // summary is still an honest failure; exit 0 alone does not
                // tell clean from repaired, so it stays unknown.
                match marker_exit(&lo, "sfc_exit:") {
                    Some(c) if c != 0 => "error",
                    _ => "unknown",
                }
            }
        }
        "dism_check" | "dism_scan" => {
            if lo.contains("component store is repairable")
                || lo.contains("component store cannot be repaired")
                || lo.contains("komponentenspeicher kann nicht repariert werden")
                || lo.contains("corruption was detected")
                || lo.contains("komponentenspeicher kann repariert werden")
                || lo.contains("komponentenspeicher ist reparierbar")
            {
                "corrupt"
            } else if lo.contains("no component store corruption detected")
                || lo.contains("keine beschädigung des komponentenspeichers erkannt")
                || lo.contains("keine komponentenspeicherbeschädigung erkannt")
            {
                "clean"
            } else if dism_exit(&lo).is_some_and(|code| code != 0) {
                "error"
            } else {
                "unknown"
            }
        }
        "dism_restore" => match dism_exit(&lo) {
            Some(0) => "repaired",
            Some(_) => "error",
            None => {
                if lo.contains("the restore operation completed successfully")
                    || lo.contains("the operation completed successfully")
                {
                    "repaired"
                } else if lo.contains("the source files could not be found") {
                    "error"
                } else {
                    "unknown"
                }
            }
        },
        "dism_component" => match dism_exit(&lo) {
            Some(0) => "clean",
            Some(_) => "unknown",
            None if lo.contains("the operation completed successfully") => "clean",
            _ => "unknown",
        },
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_result, sfc_output};

    #[test]
    fn redirected_sfc_keeps_the_windows_verdict_and_exit_code() {
        for (verdict, expected) in [
            (
                "Der Windows-Ressourcenschutz hat keine Integritätsverletzungen gefunden.",
                "clean",
            ),
            (
                "Windows Resource Protection found corrupt files and successfully repaired them.",
                "repaired",
            ),
            (
                "Der Windows-Ressourcenschutz hat keine Integritätsverletzungen gefunden. Er kann jedoch\r\r\ndie Integrität des Systems nicht gewährleisten, da die Komponentenmetadaten beschädigt sind.",
                "corrupt",
            ),
        ] {
            let raw = format!("Überprüfung 99 %\rÜberprüfung 100 % abgeschlossen.\r\n\r\r\n{verdict}\r\r\n\r\nSFC_EXIT:0\r\n");
            let output = sfc_output(&raw);
            assert!(output.contains(&verdict.replace("\r\r\n", "\n")));
            assert!(output.ends_with("SFC_EXIT:0"));
            assert_eq!(parse_result("sfc", &output), expected);
        }
    }

    #[test]
    fn sfc_verdict_from_stdout() {
        assert_eq!(
            parse_result(
                "sfc",
                "Verification 100% complete.\nWindows Resource Protection did not find any integrity violations.\nSFC_EXIT:0"
            ),
            "clean"
        );
        assert_eq!(
            parse_result(
                "sfc",
                "Der Windows-Ressourcenschutz hat keine Integritätsverletzungen gefunden.\nSFC_EXIT:0"
            ),
            "clean"
        );
        assert_eq!(
            parse_result(
                "sfc",
                "Windows Resource Protection found corrupt files and successfully repaired them.\nSFC_EXIT:0"
            ),
            "repaired"
        );
        assert_eq!(
            parse_result(
                "sfc",
                "Der Windows-Ressourcenschutz hat beschädigte Dateien gefunden und erfolgreich repariert.\nSFC_EXIT:0"
            ),
            "repaired"
        );
        assert_eq!(
            parse_result(
                "sfc",
                "Der Windows-Ressourcenschutz hat beschädigte Dateien gefunden, konnte jedoch einige nicht reparieren.\nSFC_EXIT:0"
            ),
            "corrupt"
        );
        assert_eq!(
            parse_result(
                "sfc",
                "Windows Resource Protection could not perform the requested operation.\nSFC_EXIT:1"
            ),
            "error"
        );
        assert_eq!(parse_result("sfc", "???\nSFC_EXIT:5"), "error");
        assert_eq!(parse_result("sfc", "???\nSFC_EXIT:0"), "unknown");
    }

    // Sentences from CbsProvider.dll.mui (de-DE, en-US).
    #[test]
    fn dism_verdicts_match_the_windows_messages() {
        for (message, expected) in [
            ("No component store corruption detected.", "clean"),
            ("The component store is repairable.", "corrupt"),
            ("The component store cannot be repaired.", "corrupt"),
            (
                "Es wurde keine Komponentenspeicherbeschädigung erkannt.",
                "clean",
            ),
            ("Der Komponentenspeicher kann repariert werden.", "corrupt"),
            (
                "Der Komponentenspeicher kann nicht repariert werden.",
                "corrupt",
            ),
        ] {
            for kind in ["dism_check", "dism_scan"] {
                assert_eq!(
                    parse_result(kind, &format!("{message}\nDISM_EXIT:0")),
                    expected,
                    "{kind}: {message}"
                );
            }
        }
    }

    #[test]
    fn dism_success_does_not_hide_repairable_store() {
        assert_eq!(parse_result("dism_scan", "The component store is repairable\nThe operation completed successfully.\nDISM_EXIT:0"), "corrupt");
        assert_eq!(
            parse_result(
                "dism_scan",
                "Der Komponentenspeicher ist reparierbar.\nDISM_EXIT:0"
            ),
            "corrupt"
        );
        assert_eq!(
            parse_result(
                "dism_scan",
                "The operation completed successfully.\nDISM_EXIT:0"
            ),
            "unknown"
        );
    }
}
