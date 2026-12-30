//! Built-in micro-benchmarks: CPU (SHA-256 throughput, single & all-core),
//! memory copy bandwidth, sequential disk write/read. Results persist for
//! before/after comparisons.

use rayon::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write as IoWrite};
use std::time::Instant;

const BUF_MB: usize = 8;
const CPU_ITERS: usize = 24;

fn hash_pass(buf: &[u8], iters: usize) -> f64 {
    let start = Instant::now();
    for _ in 0..iters {
        let mut h = Sha256::new();
        h.update(buf);
        std::hint::black_box(h.finalize());
    }
    (iters * buf.len()) as f64 / 1e6 / start.elapsed().as_secs_f64() // MB/s
}

pub fn cpu() -> Value {
    let buf = vec![0xA5u8; BUF_MB * 1024 * 1024];
    let single = hash_pass(&buf, CPU_ITERS);
    let threads = rayon::current_num_threads();
    let start = Instant::now();
    let total_mb: f64 = (0..threads)
        .into_par_iter()
        .map(|_| {
            let local = vec![0x5Au8; BUF_MB * 1024 * 1024];
            for _ in 0..CPU_ITERS {
                let mut h = Sha256::new();
                h.update(&local);
                std::hint::black_box(h.finalize());
            }
            (CPU_ITERS * local.len()) as f64 / 1e6
        })
        .sum();
    let multi = total_mb / start.elapsed().as_secs_f64();
    json!({
        "kind": "cpu",
        "singleMBs": single.round(),
        "multiMBs": multi.round(),
        "threads": threads,
        "scaling": (multi / single * 10.0).round() / 10.0
    })
}

pub fn memory() -> Value {
    const SZ: usize = 256 * 1024 * 1024;
    let src = vec![0x3Cu8; SZ];
    let mut dst = vec![0u8; SZ];
    // warmup
    dst.copy_from_slice(&src);
    let start = Instant::now();
    let passes = 6;
    for _ in 0..passes {
        dst.copy_from_slice(&src);
        std::hint::black_box(&dst);
    }
    let gbs = (SZ * passes) as f64 / 1e9 / start.elapsed().as_secs_f64();
    json!({ "kind": "memory", "copyGBs": (gbs * 100.0).round() / 100.0, "bufferMB": SZ / 1024 / 1024 })
}

pub fn disk() -> Value {
    const SZ: usize = 256 * 1024 * 1024;
    const CHUNK: usize = 4 * 1024 * 1024;
    // Unique per process/run: concurrent benchmarks overwrote each other.
    let path = std::env::temp_dir().join(format!(
        "pcopt_bench_{}_{}.tmp",
        std::process::id(),
        chrono::Local::now().format("%Y%m%d%H%M%S%6f")
    ));
    let data = vec![0x7Eu8; CHUNK];

    let write_mbs = (|| -> Result<f64, std::io::Error> {
        let mut f = fs::File::create(&path)?;
        let start = Instant::now();
        for _ in 0..(SZ / CHUNK) {
            f.write_all(&data)?;
        }
        f.sync_all()?;
        Ok(SZ as f64 / 1e6 / start.elapsed().as_secs_f64())
    })();

    let read_mbs = (|| -> Result<f64, std::io::Error> {
        let mut f = fs::File::open(&path)?;
        let mut buf = vec![0u8; CHUNK];
        let start = Instant::now();
        let mut total = 0usize;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total += n;
            std::hint::black_box(&buf[..n]);
        }
        Ok(total as f64 / 1e6 / start.elapsed().as_secs_f64())
    })();

    let _ = fs::remove_file(&path);
    json!({
        "kind": "disk",
        "seqWriteMBs": write_mbs.map(|v| v.round()).unwrap_or(-1.0),
        "seqReadMBs": read_mbs.map(|v| v.round()).unwrap_or(-1.0),
        "note": "Sequential, 256MB, temp drive. Read may exceed media speed due to OS cache."
    })
}

fn history_path() -> std::path::PathBuf {
    crate::safety::app_data_dir().join("bench_history.json")
}

pub fn run(kind: &str) -> Result<Value, String> {
    let mut result = match kind {
        "cpu" => cpu(),
        "memory" => memory(),
        "disk" => disk(),
        _ => return Err(format!("unknown benchmark '{kind}'")),
    };
    result["time"] = json!(chrono::Local::now().to_rfc3339());
    // A corrupt history file must never be silently replaced (that would
    // wipe previous results); surface it instead.
    let mut hist = match history() {
        Ok(rows) => rows,
        Err(e) => {
            result["historyError"] = json!(e);
            return Ok(result);
        }
    };
    hist.push(result.clone());
    if let Err(e) = crate::safety::write_user_file(
        &history_path(),
        serde_json::to_string_pretty(&hist)
            .unwrap_or_default()
            .as_bytes(),
    ) {
        result["historyError"] = json!(format!("result not saved to history: {e}"));
    }
    Ok(result)
}

pub fn history() -> Result<Vec<Value>, String> {
    parse_history(fs::read_to_string(history_path()))
}

fn parse_history(raw: std::io::Result<String>) -> Result<Vec<Value>, String> {
    match raw {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not read benchmark history: {e}")),
        Ok(s) => {
            let rows: Vec<Value> =
                serde_json::from_str(&s).map_err(|e| format!("Invalid benchmark history: {e}"))?;
            for (i, row) in rows.iter().enumerate() {
                let numbers = |keys: &[&str]| keys.iter().all(|k| row[*k].is_number());
                let valid = match row["kind"].as_str() {
                    Some("cpu") => numbers(&["singleMBs", "multiMBs", "threads", "scaling"]),
                    Some("memory") => numbers(&["copyGBs"]),
                    Some("disk") => {
                        numbers(&["seqWriteMBs", "seqReadMBs"]) && row["note"].is_string()
                    }
                    _ => false,
                };
                if !row["time"].is_string() || !valid {
                    return Err(format!(
                        "Invalid benchmark history entry {}. File left unchanged.",
                        i + 1
                    ));
                }
            }
            Ok(rows)
        }
    }
}

#[test]
fn distinguishes_missing_history_from_unreadable_history() {
    use std::io::ErrorKind;
    assert!(parse_history(Err(ErrorKind::NotFound.into()))
        .unwrap()
        .is_empty());
    assert!(parse_history(Err(ErrorKind::PermissionDenied.into())).is_err());
    assert!(parse_history(Ok("{".into())).is_err());
    assert!(parse_history(Ok("[null]".into())).is_err());
    assert!(parse_history(Ok(r#"[{"time":"now","kind":"memory","copyGBs":{}}]"#.into())).is_err());
    assert!(parse_history(Ok(r#"[{"time":"now","kind":"memory","copyGBs":42}]"#.into())).is_ok());
    assert!(parse_history(Ok("[]".into())).unwrap().is_empty());
}
