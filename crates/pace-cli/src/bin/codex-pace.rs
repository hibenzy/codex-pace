use codex_app_server::{CodexAppServerClient, CodexLocator};
use pace_core::{
    analyze_snapshot, format_duration, PaceClassification, PaceConfig, QuotaEvent, QuotaSnapshot,
};
use pace_storage::SnapshotStore;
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
    events: Vec<QuotaEvent>,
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
        for event in &document.events {
            println!(
                "Event: {:?} ({}/{})",
                event.kind,
                event.window_key.limit_id,
                event.window_key.slot.as_str()
            );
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
    let analyzed = analyze_snapshot(snapshot, &[], now, PaceConfig::default());
    StatusDocument {
        schema_version: 1,
        codex_version: version.to_owned(),
        source,
        captured_at: snapshot.captured_at,
        ordinary_usage_allowed: snapshot.ordinary_usage_allowed,
        windows: snapshot
            .windows
            .iter()
            .zip(analyzed.windows)
            .map(|(window, pace)| StatusWindow {
                key: window.key.clone(),
                limit_name: window.limit_name.clone(),
                used_percent: window.used_percent,
                duration_minutes: window.duration_minutes,
                resets_at: window.resets_at,
                analysis: pace.analysis,
            })
            .collect(),
        events: analyzed.events,
    }
}

fn print_window(window: &StatusWindow) {
    let name = window.limit_name.as_deref().unwrap_or(&window.key.limit_id);
    let slot = window.key.slot.as_str();
    let analysis = &window.analysis;
    println!("\n{name} / {slot}");
    println!("  Usage: {:.1}%", window.used_percent);
    println!("  Data quality: {:?}", analysis.quality);
    if let Some(elapsed) = analysis.elapsed_fraction {
        println!("  Time: {:.1}%", elapsed * 100.0);
        println!("  Pace delta: {}", pace_delta_text(analysis));
        println!("  Pace ratio: {}", pace_ratio_text(analysis));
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
        println!("  Pace: unavailable ({})", unavailable_detail(analysis));
    }
    if let Some(seconds) = analysis.remaining_duration_seconds {
        println!("  Reset in: {}", format_duration(seconds));
    }
}

fn pace_delta_text(analysis: &pace_core::PaceAnalysis) -> String {
    match analysis.pace_delta_pp {
        Some(delta) => format!("{delta:+.1}pp"),
        None => format!("unavailable ({})", unavailable_detail(analysis)),
    }
}

fn pace_ratio_text(analysis: &pace_core::PaceAnalysis) -> String {
    if let Some(ratio) = analysis.pace_ratio {
        return format!("{ratio:.2}×");
    }
    if analysis.quality == pace_core::DataQuality::Reliable
        && analysis.unavailable_reason.is_none()
        && analysis
            .elapsed_fraction
            .is_some_and(|elapsed| elapsed < PaceConfig::default().min_elapsed_for_ratio)
    {
        "unavailable (window just started)".into()
    } else {
        format!("unavailable ({})", unavailable_detail(analysis))
    }
}

fn unavailable_detail(analysis: &pace_core::PaceAnalysis) -> String {
    match &analysis.unavailable_reason {
        Some(reason) => format!("{reason:?}"),
        None => format!("{:?}", analysis.quality),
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
    sqlite_writable_check()?;
    println!("SQLite writable: PASS (temporary database create/write/read succeeded)");
    println!("Background refresh: NOT IMPLEMENTED (CLI commands perform one live read)");
    Ok(())
}

fn sqlite_writable_check() -> Result<(), Box<dyn Error>> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("system clock is before Unix epoch: {error}"))?
        .as_nanos();
    let filename = format!("codex-pace-doctor-{}-{nonce}.db", std::process::id());
    let path = std::env::temp_dir().join(filename);
    let check = (|| -> Result<bool, Box<dyn Error>> {
        let mut store = SnapshotStore::open(&path)?;
        let snapshot = QuotaSnapshot {
            captured_at: 1,
            ordinary_usage_allowed: None,
            windows: vec![pace_core::QuotaWindow {
                key: pace_core::QuotaWindowKey {
                    limit_id: "doctor-check".into(),
                    slot: pace_core::WindowSlot::Primary,
                },
                limit_name: None,
                normal_model_slug: None,
                used_percent: 0.0,
                duration_minutes: None,
                resets_at: None,
            }],
        };
        store.insert_snapshot(&snapshot, None)?;
        let history = store.history(None, 1)?;
        Ok(history.len() == 1 && history[0].captured_at == snapshot.captured_at)
    })();
    let cleanup = match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    };
    match (check, cleanup) {
        (Ok(true), Ok(())) => Ok(()),
        (Ok(false), Ok(())) => Err("temporary SQLite write/read returned unexpected data".into()),
        (Err(error), Ok(())) => Err(error),
        (_, Err(error)) => {
            Err(format!("could not remove temporary SQLite database: {error}").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pace_core::{PaceAnalysis, QuotaWindow, QuotaWindowKey, WindowSlot};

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
        assert_eq!(
            parsed["windows"][0]["analysis"]["quality"],
            "MISSING_DURATION"
        );
        assert_eq!(parsed["events"], serde_json::json!([]));
    }

    #[test]
    fn doctor_sqlite_check_uses_the_bundled_storage_and_cleans_up() {
        assert!(sqlite_writable_check().is_ok());
    }

    #[test]
    fn human_pace_delta_does_not_turn_unavailable_values_into_zero() {
        let analysis = PaceAnalysis {
            usage_fraction: Some(0.5),
            elapsed_fraction: Some(0.4),
            remaining_duration_seconds: Some(60),
            pace_delta_pp: None,
            pace_ratio: None,
            sustainable_remaining_ratio: None,
            projected_total_percent: None,
            classification: PaceClassification::Unavailable,
            unavailable_reason: None,
            quality: pace_core::DataQuality::Stale,
        };
        assert_eq!(pace_delta_text(&analysis), "unavailable (Stale)");
        assert_eq!(pace_ratio_text(&analysis), "unavailable (Stale)");
        assert_eq!(
            pace_ratio_text(&PaceAnalysis {
                quality: pace_core::DataQuality::Reliable,
                elapsed_fraction: Some(0.01),
                ..analysis.clone()
            }),
            "unavailable (window just started)"
        );
        assert_eq!(
            pace_delta_text(&PaceAnalysis {
                pace_delta_pp: Some(-2.26),
                ..analysis
            }),
            "-2.3pp"
        );
    }
}
