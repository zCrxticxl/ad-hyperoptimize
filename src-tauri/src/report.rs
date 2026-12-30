//! Report generation: standalone dark-theme HTML + raw JSON export, written
//! to %APPDATA%\PCOptSuite\reports. (HTML prints cleanly to PDF via the
//! system print dialog.)

use serde_json::Value;
use std::fs;

/// HTML-escape text for element content AND quoted attribute values.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sev_label(s: u64) -> (&'static str, &'static str) {
    match s {
        5 => ("CRITICAL", "#ff4d6d"),
        4 => ("HIGH", "#ff8c42"),
        3 => ("MEDIUM", "#ffd166"),
        2 => ("LOW", "#4cc9f0"),
        _ => ("INFO", "#8d99ae"),
    }
}

/// Writes a new report file. The reports folder is user-writable while this
/// process may be elevated: a junction in the path or a pre-planted link at
/// the file name would redirect the write, so both are refused (create_new
/// never opens an existing file or link).
fn write_new(path: &std::path::Path, content: &str) -> Result<(), String> {
    use std::io::Write as _;
    if crate::diskanalyzer::has_reparse_ancestor(path) {
        return Err(format!(
            "refusing to write {}: a folder in the path is a link",
            path.display()
        ));
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(content.as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn history_rows(history: &Value) -> String {
    history
        .as_array()
        .map(|h| {
            h.iter()
                .rev()
                .take(30)
                .map(|e| {
                    format!(
                        "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                        esc(e["time"].as_str().unwrap_or("")),
                        esc(e["tweak_name"].as_str().unwrap_or("")),
                        status(e)
                    )
                })
                .collect()
        })
        .unwrap_or_else(|| {
            format!(
                "<tr><td colspan=\"3\">Change history unavailable. {}</td></tr>",
                esc(history["error"].as_str().unwrap_or(""))
            )
        })
}

fn report_data(scan: &Value, cleanup: &Value, security: &Value, history: &Value) -> Value {
    serde_json::json!({
        "tool": concat!("AD HyperOptimize v", env!("CARGO_PKG_VERSION")),
        "analysis": crate::analysis::analyze(scan, security, cleanup),
        "scan": scan, "security": security, "changeHistory": history,
    })
}

pub fn generate(
    scan: &Value,
    cleanup: &Value,
    security: &Value,
    history: &Value,
) -> Result<Value, String> {
    let ts = chrono::Local::now();
    let dir = crate::safety::app_data_dir().join("reports");
    let html_path = dir.join(format!("report-{}.html", ts.format("%Y%m%d-%H%M%S")));
    let json_path = dir.join(format!("report-{}.json", ts.format("%Y%m%d-%H%M%S")));

    let mut full = report_data(scan, cleanup, security, history);
    full["generated"] = Value::String(ts.to_rfc3339());
    let analysis = &full["analysis"];
    write_new(
        &json_path,
        &serde_json::to_string_pretty(&full).map_err(|e| e.to_string())?,
    )?;

    let (score, score_color) = display_score(analysis);
    let summary = analysis["summary"].as_str().unwrap_or("");
    let empty = vec![];
    let findings = analysis["findings"].as_array().unwrap_or(&empty);

    let mut rows = String::new();
    for fd in findings {
        let (label, color) = sev_label(fd["severity"].as_u64().unwrap_or(1));
        rows.push_str(&format!(
            "<tr><td><span class=\"sev\" style=\"background:{color}\">{label}</span></td>\
             <td><b>{}</b><br><span class=\"muted\">{}</span></td><td>{}</td></tr>",
            esc(fd["title"].as_str().unwrap_or("")),
            esc(fd["detail"].as_str().unwrap_or("")),
            esc(fd["recommendation"].as_str().unwrap_or(""))
        ));
    }

    let os = format!(
        "{} (build {}) · {}",
        scan["os"]["Caption"].as_str().unwrap_or("?"),
        scan["os"]["BuildNumber"].as_str().unwrap_or("?"),
        scan["os"]["OSArchitecture"].as_str().unwrap_or("?")
    );
    let cpu = scan["cpu"]["Name"]
        .as_str()
        .or_else(|| scan["cpu"][0]["Name"].as_str())
        .unwrap_or("?");

    let hist_rows = history_rows(history);

    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<title>AD HyperOptimize, System Report</title><style>
body{{font-family:'Segoe UI',system-ui,sans-serif;background:#0d1117;color:#e6edf3;margin:0;padding:40px;max-width:1000px;margin:auto}}
h1{{font-size:26px}} h2{{font-size:18px;border-bottom:1px solid #21262d;padding-bottom:8px;margin-top:36px}}
.muted{{color:#8b949e;font-size:13px}}
.score{{font-size:54px;font-weight:700;color:{score_color}}}
table{{width:100%;border-collapse:collapse;margin-top:12px}}
td,th{{padding:10px;border-bottom:1px solid #21262d;vertical-align:top;text-align:left;font-size:14px}}
.sev{{padding:3px 10px;border-radius:12px;color:#0d1117;font-weight:700;font-size:11px;white-space:nowrap}}
@media print{{body{{background:#fff;color:#111}} td,th{{border-color:#ddd}} .muted{{color:#555}}}}
</style></head><body>
<h1>AD <span style="color:#4f8cff">Hyper</span>Optimize, System Report</h1>
<p class="muted">Generated {generated} · {os} · {cpu}</p>
<h2>Health Score</h2><div class="score">{score}</div><p>{summary}</p>
<h2>Findings ({nf})</h2><table><tr><th>Severity</th><th>Issue</th><th>Recommendation</th></tr>{rows}</table>
<h2>Optimization History</h2><table><tr><th>Time</th><th>Tweak</th><th>State</th></tr>{hist_rows}</table>
<p class="muted">Full machine-readable data: {json_name}. Use the browser print dialog for a PDF copy.</p>
</body></html>"#,
        generated = ts.format("%Y-%m-%d %H:%M"),
        os = esc(&os),
        cpu = esc(cpu),
        summary = esc(summary),
        nf = findings.len(),
        json_name = esc(&json_path.file_name().unwrap_or_default().to_string_lossy()),
    );
    write_new(&html_path, &html)?;

    Ok(serde_json::json!({
        "htmlPath": html_path.to_string_lossy(),
        "jsonPath": json_path.to_string_lossy(),
    }))
}

fn display_score(analysis: &Value) -> (String, &'static str) {
    let Some(score) = analysis["healthScore"].as_i64() else {
        return ("Unavailable".into(), "#8b949e");
    };
    let color = match score {
        80.. => "#3fb950",
        50.. => "#ffd166",
        _ => "#ff4d6d",
    };
    (format!("{score}/100"), color)
}

fn status(entry: &Value) -> &'static str {
    if entry["reverted"].as_bool() == Some(true) {
        if entry["tweak_id"] == "quickBoost"
            && entry["reverted_items"].as_u64().unwrap_or(0)
                < entry["attempted"]
                    .as_u64()
                    .unwrap_or(u64::MAX)
                    .min(entry["items"].as_array().map_or(0, |v| v.len() as u64))
        {
            return "partial";
        }
        "reverted"
    } else if entry["completed"].as_bool() == Some(true)
        && entry["reverted_items"].as_u64().unwrap_or(0) == 0
    {
        "applied"
    } else {
        "partial"
    }
}

#[cfg(test)]
mod tests {
    use super::esc;
    use serde_json::json;

    #[test]
    fn report_uses_current_cleanup_and_marks_unreadable_history() {
        let history = json!({"error":"<unreadable>"});
        let make = |bytes: u64| {
            super::report_data(
                &json!({}),
                &json!([{"id":"user_temp","bytes":bytes}]),
                &json!({}),
                &history,
            )
        };
        let fresh = make(3_000_000_000);
        assert!(fresh["analysis"]["findings"]
            .to_string()
            .contains("reclaimable_space"));
        assert!(!make(0)["analysis"]["findings"]
            .to_string()
            .contains("reclaimable_space"));
        assert_eq!(fresh["changeHistory"], history);
        let rows = super::history_rows(&history);
        assert!(rows.contains("unavailable") && rows.contains("&lt;unreadable&gt;"));
        assert!(super::history_rows(&json!([])).is_empty());
    }

    #[test]
    fn report_distinguishes_missing_scores_and_partial_changes() {
        assert_eq!(
            super::display_score(&json!({"healthScore": null})).0,
            "Unavailable"
        );
        assert_eq!(
            super::display_score(&json!({"healthScore": 85})).0,
            "85/100"
        );
        assert_eq!(super::status(&json!({"completed":false})), "partial");
        assert_eq!(
            super::status(&json!({"completed":true,"reverted_items":1})),
            "partial"
        );
        assert_eq!(super::status(&json!({"completed":true})), "applied");
        assert_eq!(super::status(&json!({"reverted":true})), "reverted");
    }

    #[test]
    fn esc_covers_text_and_attribute_contexts() {
        assert_eq!(esc("a<b>&c"), "a&lt;b&gt;&amp;c");
        assert_eq!(esc("\"onmouseover=\"x"), "&quot;onmouseover=&quot;x");
        assert_eq!(esc("it's"), "it&#39;s");
        assert_eq!(
            esc("<script>alert('x')</script>"),
            "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"
        );
        // `&` first, so existing entities are not double-decoded.
        assert_eq!(esc("&quot;"), "&amp;quot;");
        assert_eq!(esc("Müller"), "Müller");
    }
}
