use codex_app_server::{CodexAppServerClient, CodexLocator};
use pace_core::{analyze_window, format_duration, PaceClassification, PaceConfig, QuotaSnapshot};
use serde::Serialize;
use std::error::Error;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDocument {
    schema_version: u8,
    codex_version: String,
    source: codex_app_server::RateLimitSource,
    captured_at: i64,
    ordinary_usage_allowed: Option<bool>,
    windows: Vec<StatusWindow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusWindow {
    key: pace_core::QuotaWindowKey,
    limit_name: Option<String>,
    used_percent: f64,
    duration_minutes: Option<i64>,
    resets_at: Option<i64>,
    analysis: pace_core::PaceAnalysis,
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("codex-pace: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command] if command == "doctor" => doctor().await,
        [command] if command == "status" || command == "refresh" => status(false).await,
        [command, option] if command == "status" && option == "--json" => status(true).await,
        _ => Err("usage: codex-pace <status [--json]|refresh|doctor>".into()),
    }
}

async fn fetch() -> Result<(CodexAppServerClient, codex_app_server::RateLimits), Box<dyn Error>> {
    let mut client = CodexAppServerClient::connect(CodexLocator::default()).await?;
    let result = client.read_rate_limits().await;
    match result {
        Ok(limits) => Ok((client, limits)),
        Err(error) => {
            let _ = client.shutdown().await;
            Err(error.into())
        }
    }
}

async fn status(json_output: bool) -> Result<(), Box<dyn Error>> {
    let (client, limits) = fetch().await?;
    let now = limits.snapshot.captured_at;
    let document = build_status(&limits.snapshot, &client.version, limits.source, now);
    let shutdown = client.shutdown().await;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&document)?);
    } else {
        println!("Codex Pace · {} · live", document.codex_version);
        for window in &document.windows {
            print_window(window);
        }
    }
    shutdown?;
    Ok(())
}

fn build_status(
    snapshot: &QuotaSnapshot,
    version: &str,
    source: codex_app_server::RateLimitSource,
    now: i64,
) -> StatusDocument {
    StatusDocument {
        schema_version: 1,
        codex_version: version.to_owned(),
        source,
        captured_at: snapshot.captured_at,
        ordinary_usage_allowed: snapshot.ordinary_usage_allowed,
        windows: snapshot
            .windows
            .iter()
            .map(|window| StatusWindow {
                key: window.key.clone(),
                limit_name: window.limit_name.clone(),
                used_percent: window.used_percent,
                duration_minutes: window.duration_minutes,
                resets_at: window.resets_at,
                analysis: analyze_window(window, now, PaceConfig::default()),
            })
            .collect(),
    }
}

fn print_window(window: &StatusWindow) {
    let name = window.limit_name.as_deref().unwrap_or(&window.key.limit_id);
    let slot = window.key.slot.as_str();
    let analysis = &window.analysis;
    println!("\n{name} / {slot}");
    println!("  Usage: {:.1}%", window.used_percent);
    if let Some(elapsed) = analysis.elapsed_fraction {
        println!("  Time: {:.1}%", elapsed * 100.0);
        println!(
            "  Pace delta: {:+.1}pp",
            analysis.pace_delta_pp.unwrap_or_default()
        );
        println!(
            "  Pace ratio: {}",
            analysis
                .pace_ratio
                .map(|value| format!("{value:.2}×"))
                .unwrap_or_else(|| "unavailable (window just started)".into())
        );
        println!(
            "  Sustainable remaining pace: {}",
            analysis
                .sustainable_remaining_ratio
                .map(|value| format!("{value:.2}×"))
                .unwrap_or_else(|| "unavailable".into())
        );
        println!(
            "  Projected total: {} (estimate)",
            analysis
                .projected_total_percent
                .map(|value| format!("{value:.1}%"))
                .unwrap_or_else(|| "unavailable".into())
        );
        let label = match analysis.classification {
            PaceClassification::Spare => "SPARE",
            PaceClassification::OnTrack => "ON_TRACK",
            PaceClassification::Ahead => "AHEAD",
            PaceClassification::Fast => "FAST",
            PaceClassification::Unavailable => "UNAVAILABLE",
        };
        println!("  Classification: {label}");
    } else {
        println!("  Pace: unavailable ({:?})", analysis.unavailable_reason);
    }
    if let Some(seconds) = analysis.remaining_duration_seconds {
        println!("  Reset in: {}", format_duration(seconds));
    }
}

async fn doctor() -> Result<(), Box<dyn Error>> {
    println!("Codex Pace doctor");
    match CodexAppServerClient::connect(CodexLocator::default()).await {
        Ok(mut client) => {
            println!("Codex executable: PASS ({})", client.version);
            println!("App Server launch: PASS ({})", client.command.join(" "));
            match client.read_rate_limits().await {
                Ok(data) => {
                    println!("RPC initialization: PASS");
                    println!(
                        "Authentication and rate limits: PASS ({} windows)",
                        data.snapshot.windows.len()
                    );
                    if data.snapshot.ordinary_usage_allowed.is_none() {
                        println!("Account availability: NOT VERIFIED (optional field absent)");
                    }
                    let _ = client.shutdown().await;
                }
                Err(error) => {
                    let _ = client.shutdown().await;
                    println!("App Server RPC: FAIL ({error})");
                    return Err(error.into());
                }
            }
        }
        Err(error) => {
            println!("Codex/App Server: FAIL ({error})");
            return Err(error.into());
        }
    }
    match sqlite_writable_check() {
        Some(true) => println!("SQLite writable: PASS (temporary database create/write/read succeeded)"),
        Some(false) => {
            println!("SQLite writable: FAIL (temporary database check failed)");
            return Err("SQLite temporary write check failed".into());
        }
        None => println!("SQLite writable: NOT VERIFIED (sqlite3 executable not found; Phase 7 storage is not implemented)"),
    }
    println!("Background refresh: NOT IMPLEMENTED (CLI commands perform one live read)");
    Ok(())
}

fn sqlite_writable_check() -> Option<bool> {
    let executable = std::env::var_os("CODEX_PACE_SQLITE3")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .map(|dir| {
                    #[cfg(windows)]
                    let path = dir.join("sqlite3.exe");
                    #[cfg(not(windows))]
                    let path = dir.join("sqlite3");
                    path
                })
                .find(|path| path.is_file())
        })?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let filename = format!("codex-pace-doctor-{}-{nonce}.db", std::process::id());
    let path = std::env::temp_dir().join(filename);
    let result = std::process::Command::new(executable).arg("-batch").arg(&path)
        .arg("CREATE TABLE doctor_check(value INTEGER); INSERT INTO doctor_check VALUES(1); SELECT value FROM doctor_check;")
        .output().ok().is_some_and(|output| output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "1");
    let _ = std::fs::remove_file(path);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pace_core::{QuotaWindow, QuotaWindowKey, WindowSlot};

    #[test]
    fn json_status_has_stable_shape_and_unavailable_is_null_not_zero() {
        let snapshot = QuotaSnapshot {
            captured_at: 10,
            windows: vec![QuotaWindow {
                key: QuotaWindowKey {
                    limit_id: "x".into(),
                    slot: WindowSlot::Primary,
                },
                limit_name: None,
                normal_model_slug: None,
                used_percent: 50.0,
                duration_minutes: None,
                resets_at: None,
            }],
            ordinary_usage_allowed: None,
        };
        let doc = build_status(
            &snapshot,
            "codex-cli 1",
            codex_app_server::RateLimitSource::Legacy,
            10,
        );
        let json = serde_json::to_string(&doc).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["schemaVersion"], 1);
        assert!(parsed["windows"][0]["analysis"]["paceDeltaPp"].is_null());
    }
}
