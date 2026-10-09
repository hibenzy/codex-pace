use codex_app_server::{CodexAppServerClient, CodexLocator};
use pace_core::{analyze_snapshot, PaceConfig, QuotaSnapshot};
use pace_storage::SnapshotStore;
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_router,
    transport::stdio,
    ServerHandler, ServiceExt,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone)]
struct PaceServer {
    database_path: Option<PathBuf>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct HistoryArguments {
    #[schemars(description = "Maximum number of recent snapshots (1 to 1000)")]
    limit: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PaceResult {
    schema_version: u8,
    codex_version: String,
    captured_at: i64,
    windows: Vec<PaceWindowResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PaceWindowResult {
    key: pace_core::QuotaWindowKey,
    limit_name: Option<String>,
    used_percent: f64,
    elapsed_percent: Option<f64>,
    pace_delta_pp: Option<f64>,
    pace_ratio: Option<f64>,
    sustainable_remaining_ratio: Option<f64>,
    projected_total_percent: Option<f64>,
    reset_in_seconds: Option<u64>,
    classification: pace_core::PaceClassification,
    quality: pace_core::DataQuality,
    unavailable_reason: Option<pace_core::UnavailableReason>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryResult {
    captured_at: i64,
    windows: Vec<HistoryWindowResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryWindowResult {
    key: pace_core::QuotaWindowKey,
    used_percent: f64,
    elapsed_percent: Option<f64>,
    pace_delta_pp: Option<f64>,
    classification: pace_core::PaceClassification,
    quality: pace_core::DataQuality,
}

#[tool_router]
impl PaceServer {
    fn new() -> Self {
        Self {
            database_path: app_data_dir().map(|directory| directory.join("codex-pace.sqlite3")),
        }
    }

    #[tool(
        name = "get_codex_pace",
        description = "Read current Codex quota windows and pace metrics from the locally authenticated Codex App Server. Read-only."
    )]
    async fn get_codex_pace(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        let (snapshot, version) = read_live().await.map_err(tool_error)?;
        let analysis = analyze_snapshot(&snapshot, &[], unix_now(), PaceConfig::default());
        let windows = snapshot
            .windows
            .into_iter()
            .zip(analysis.windows)
            .map(|(window, analyzed)| PaceWindowResult {
                key: window.key,
                limit_name: window.limit_name,
                used_percent: window.used_percent,
                elapsed_percent: analyzed
                    .analysis
                    .elapsed_fraction
                    .map(|value| value * 100.0),
                pace_delta_pp: analyzed.analysis.pace_delta_pp,
                pace_ratio: analyzed.analysis.pace_ratio,
                sustainable_remaining_ratio: analyzed.analysis.sustainable_remaining_ratio,
                projected_total_percent: analyzed.analysis.projected_total_percent,
                reset_in_seconds: analyzed.analysis.remaining_duration_seconds,
                classification: analyzed.analysis.classification,
                quality: analyzed.analysis.quality,
                unavailable_reason: analyzed.analysis.unavailable_reason,
            })
            .collect();
        structured(PaceResult {
            schema_version: 1,
            codex_version: version,
            captured_at: snapshot.captured_at,
            windows,
        })
    }

    #[tool(
        name = "get_codex_windows",
        description = "Discover all current Codex quota windows and their raw percentages, durations, and reset timestamps. Read-only."
    )]
    async fn get_codex_windows(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        let (snapshot, _) = read_live().await.map_err(tool_error)?;
        structured(snapshot)
    }

    #[tool(
        name = "get_codex_pace_history",
        description = "Read recent sanitized Codex quota snapshots from local SQLite history. No history is returned until the desktop application has collected snapshots."
    )]
    async fn get_codex_pace_history(
        &self,
        Parameters(arguments): Parameters<HistoryArguments>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let Some(path) = self.database_path.as_ref() else {
            return Err(tool_error(
                "Codex Pace application data directory is unavailable".to_owned(),
            ));
        };
        if !path.exists() {
            return structured(Vec::<HistoryResult>::new());
        }
        let store = SnapshotStore::open(path).map_err(|error| tool_error(error.to_string()))?;
        let snapshots = store
            .history(
                None,
                arguments.limit.unwrap_or(120).clamp(1, 1_000) as usize,
            )
            .map_err(|error| tool_error(error.to_string()))?;
        let qualities: std::collections::BTreeMap<_, _> = store
            .history_qualities(arguments.limit.unwrap_or(120).clamp(1, 1_000) as usize)
            .map_err(|error| tool_error(error.to_string()))?
            .into_iter()
            .map(|entry| ((entry.captured_at, entry.key), entry.quality))
            .collect();
        structured(
            snapshots
                .into_iter()
                .map(|snapshot| HistoryResult {
                    captured_at: snapshot.captured_at,
                    windows: snapshot
                        .windows
                        .into_iter()
                        .map(|window| {
                            let analysis = pace_core::analyze_window(
                                &window,
                                snapshot.captured_at,
                                PaceConfig::default(),
                            );
                            let quality = qualities
                                .get(&(snapshot.captured_at, window.key.clone()))
                                .copied()
                                .unwrap_or(pace_core::DataQuality::InsufficientData);
                            let reliable = matches!(
                                quality,
                                pace_core::DataQuality::Reliable
                                    | pace_core::DataQuality::ResetDetected
                            );
                            HistoryWindowResult {
                                key: window.key,
                                used_percent: window.used_percent,
                                elapsed_percent: reliable
                                    .then_some(analysis.elapsed_fraction)
                                    .flatten()
                                    .map(|value| value * 100.0),
                                pace_delta_pp: reliable.then_some(analysis.pace_delta_pp).flatten(),
                                classification: if reliable {
                                    analysis.classification
                                } else {
                                    pace_core::PaceClassification::Unavailable
                                },
                                quality,
                            }
                        })
                        .collect(),
                })
                .collect::<Vec<_>>(),
        )
    }
}

#[rmcp::tool_handler]
impl ServerHandler for PaceServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions("Read-only Codex usage pacing. Quota data comes from the local Codex App Server; history is local SQLite. Missing calculations remain unavailable.")
            .with_server_info(Implementation::new("codex-pace", env!("CARGO_PKG_VERSION")).with_title("Codex Pace"))
    }
}

async fn read_live() -> Result<(QuotaSnapshot, String), String> {
    let mut client = CodexAppServerClient::connect(CodexLocator::default())
        .await
        .map_err(|error| error.to_string())?;
    let version = client.version.clone();
    let result = client.read_rate_limits().await;
    let shutdown = client.shutdown().await;
    let limits = result.map_err(|error| error.to_string())?;
    shutdown.map_err(|error| error.to_string())?;
    Ok((limits.snapshot, version))
}

fn structured(value: impl Serialize) -> Result<CallToolResult, rmcp::ErrorData> {
    let json_value = serde_json::to_value(value).map_err(|error| tool_error(error.to_string()))?;
    Ok(CallToolResult::structured(json_value))
}

fn tool_error(message: String) -> rmcp::ErrorData {
    rmcp::ErrorData::internal_error(message, None)
}

fn app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)?
        .join("Library/Application Support");
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(base.join("app.codexpace.desktop"))
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or_default()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let service = PaceServer::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
