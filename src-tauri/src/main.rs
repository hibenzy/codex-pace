#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use codex_app_server::{
    CodexAppServerClient, CodexLocator, RateLimitResetCreditsSummary, RateLimitSource,
};
use pace_core::{
    analyze_snapshot, build_presentation_snapshot, presentation_window_id,
    rank_presentation_windows, PaceAnalysis, PaceConfig, PresentationConnection,
    PresentationMetadata, PresentationSnapshotV1, PresentationWindow, QuotaEvent, QuotaSnapshot,
};
use pace_storage::SnapshotStore;
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::AtomicU64,
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, LogicalPosition, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as AutostartManagerExt};
use tauri_plugin_notification::NotificationExt;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppSettings {
    #[serde(default = "default_language")]
    language: String,
    refresh_interval_seconds: u64,
    launch_at_login: bool,
    start_minimized: bool,
    history_retention_days: u64,
    pace_warning_threshold_pp: f64,
    pace_critical_threshold_pp: f64,
    notifications_enabled: bool,
    notify_when_fast: bool,
    notify_on_reset: bool,
    notify_on_unavailable: bool,
    #[serde(default = "default_animation_enabled")]
    animation_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            refresh_interval_seconds: 60,
            launch_at_login: false,
            start_minimized: false,
            history_retention_days: 90,
            pace_warning_threshold_pp: 5.0,
            pace_critical_threshold_pp: 15.0,
            notifications_enabled: false,
            notify_when_fast: true,
            notify_on_reset: true,
            notify_on_unavailable: false,
            animation_enabled: true,
        }
    }
}

impl AppSettings {
    fn validate(&self) -> Result<(), String> {
        if !matches!(self.language.as_str(), "zh-CN" | "en") {
            return Err("language must be zh-CN or en".into());
        }
        if !(15..=3_600).contains(&self.refresh_interval_seconds) {
            return Err("refresh interval must be from 15 to 3600 seconds".into());
        }
        if !(1..=3_650).contains(&self.history_retention_days) {
            return Err("history retention must be from 1 to 3650 days".into());
        }
        if !self.pace_warning_threshold_pp.is_finite()
            || !self.pace_critical_threshold_pp.is_finite()
            || self.pace_warning_threshold_pp <= -10.0
            || self.pace_critical_threshold_pp <= self.pace_warning_threshold_pp
            || self.pace_critical_threshold_pp > 100.0
        {
            return Err("pace thresholds must be ordered and within the supported range".into());
        }
        Ok(())
    }

    fn pace_config(&self) -> PaceConfig {
        PaceConfig {
            on_track_threshold_pp: self.pace_warning_threshold_pp,
            ahead_threshold_pp: self.pace_critical_threshold_pp,
            ..PaceConfig::default()
        }
    }
}

fn default_language() -> String {
    "zh-CN".into()
}

fn default_animation_enabled() -> bool {
    true
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDocument {
    schema_version: u8,
    codex_version: String,
    source: RateLimitSource,
    captured_at: i64,
    ordinary_usage_allowed: Option<bool>,
    rate_limit_reset_credits: Option<RateLimitResetCreditsSummary>,
    windows: Vec<StatusWindow>,
    events: Vec<QuotaEvent>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusWindow {
    key: pace_core::QuotaWindowKey,
    limit_name: Option<String>,
    used_percent: f64,
    duration_minutes: Option<i64>,
    resets_at: Option<i64>,
    analysis: PaceAnalysis,
}

struct AppState {
    current: Mutex<Option<StatusDocument>>,
    store: Mutex<SnapshotStore>,
    refresh_gate: tokio::sync::Mutex<()>,
    monitoring_paused: AtomicBool,
    settings: tokio::sync::RwLock<AppSettings>,
    settings_path: PathBuf,
    refresh_interval_tx: tokio::sync::watch::Sender<u64>,
    notifications: Mutex<NotificationTracker>,
    presentation_stream_id: String,
    presentation_revision: AtomicU64,
    connection: Mutex<PresentationConnection>,
    refresh_in_progress: AtomicBool,
    task_thread_names: Arc<tokio::sync::Mutex<TaskThreadNameCache>>,
}

#[derive(Default)]
struct TaskThreadNameCache {
    last_attempt: Option<Instant>,
    by_task_key: HashMap<String, CodexThreadLookup>,
}

#[derive(Clone, Default)]
struct CodexThreadLookup {
    thread_id: String,
    title: String,
    latest_prompt: String,
    latest_response: String,
}

#[derive(Default)]
struct NotificationTracker {
    last_sent: HashMap<String, std::time::Instant>,
    reset_events: HashSet<String>,
    unavailable: bool,
}

struct TrayControls {
    pause: CheckMenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    refresh: MenuItem<tauri::Wry>,
    settings: MenuItem<tauri::Wry>,
    about: MenuItem<tauri::Wry>,
    toggle_pet: MenuItem<tauri::Wry>,
    reset_pet: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PetWindowPosition {
    x: f64,
    y: f64,
    monitor_name: Option<String>,
    #[serde(default = "default_pet_scale")]
    scale_factor: f64,
}

fn default_pet_scale() -> f64 {
    1.0
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryPoint {
    captured_at: i64,
    key: pace_core::QuotaWindowKey,
    used_percent: f64,
    elapsed_fraction: Option<f64>,
    quality: pace_core::DataQuality,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CodexTaskActivity {
    status: String,
    title: String,
    #[serde(skip)]
    task_key: String,
    session_name: String,
    latest_prompt: String,
    latest_response: String,
    project_name: Option<String>,
    updated_at: i64,
}

const TASK_HOOK_SCRIPT: &str = include_str!("../resources/codex-pace-task-hook.ps1");

fn task_state_path() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "Windows local application data directory is unavailable".to_owned())?;
    Ok(PathBuf::from(local)
        .join("CodexPace")
        .join("codex-task-state.json"))
}

#[tauri::command]
async fn get_codex_task_activity(
    state: State<'_, AppState>,
) -> Result<Vec<CodexTaskActivity>, String> {
    let Ok(path) = task_state_path() else {
        return Ok(Vec::new());
    };
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(Vec::new());
    };
    let mut activities = parse_codex_task_activity(&bytes, unix_now());
    if activities.is_empty() {
        return Ok(activities);
    }
    let cache = state.task_thread_names.clone();
    let mut cached = cache.lock().await;
    let refresh_due = cached
        .last_attempt
        .is_none_or(|last| last.elapsed() >= Duration::from_secs(30));
    if refresh_due {
        cached.last_attempt = Some(Instant::now());
        let mut by_task_key = load_codex_thread_lookup().unwrap_or_default();
        for (key, cached_thread) in &cached.by_task_key {
            if let Some(thread) = by_task_key.get_mut(key) {
                thread
                    .latest_prompt
                    .clone_from(&cached_thread.latest_prompt);
                thread
                    .latest_response
                    .clone_from(&cached_thread.latest_response);
            }
        }
        cached.by_task_key = by_task_key.clone();
        drop(cached);
        let missing_threads: Vec<_> = activities
            .iter()
            .filter(|activity| {
                matches!(activity.status.as_str(), "running" | "needsInput")
                    && (activity.latest_prompt.trim().is_empty()
                        || activity.latest_response.trim().is_empty())
            })
            .filter_map(|activity| {
                by_task_key
                    .get(&activity.task_key)
                    .map(|thread| (activity.task_key.clone(), thread.thread_id.clone()))
            })
            .collect();
        let refresh_cache = cache.clone();
        tokio::spawn(async move {
            if !missing_threads.is_empty() {
                if let Some(path) = locate_codex_desktop_executable() {
                    if let Ok(mut client) =
                        CodexAppServerClient::connect(CodexLocator::at(path)).await
                    {
                        for (task_key, thread_id) in missing_threads {
                            if let Ok(response) = client.read_thread(&thread_id).await {
                                if let Some(thread) = by_task_key.get_mut(&task_key) {
                                    let (prompt, reply) = thread_messages(&response);
                                    if thread.latest_prompt.is_empty() {
                                        thread.latest_prompt = prompt;
                                    }
                                    if thread.latest_response.is_empty() {
                                        thread.latest_response = reply;
                                    }
                                }
                                if let Some(thread) = by_task_key.get(&task_key).cloned() {
                                    let mut cache = refresh_cache.lock().await;
                                    if let Some(cached) = cache.by_task_key.get_mut(&task_key) {
                                        if cached.latest_prompt.is_empty() {
                                            cached.latest_prompt = thread.latest_prompt;
                                        }
                                        if cached.latest_response.is_empty() {
                                            cached.latest_response = thread.latest_response;
                                        }
                                    }
                                }
                            }
                        }
                        let _ = client.shutdown().await;
                    }
                }
            }
        });
        cached = cache.lock().await;
    }
    for activity in &mut activities {
        if let Some(thread) = cached.by_task_key.get(&activity.task_key) {
            activity.session_name.clone_from(&thread.title);
            if activity.latest_prompt.trim().is_empty() {
                activity.latest_prompt.clone_from(&thread.latest_prompt);
            }
            if activity.latest_response.trim().is_empty() {
                activity.latest_response.clone_from(&thread.latest_response);
            }
        }
    }
    Ok(activities)
}

fn task_key_for_thread_id(thread_id: &str) -> String {
    Sha256::digest(thread_id.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn load_codex_thread_lookup() -> Result<HashMap<String, CodexThreadLookup>, rusqlite::Error> {
    let Some(database) = codex_state_database_path() else {
        return Ok(HashMap::new());
    };
    load_codex_thread_lookup_from(&database)
}

fn codex_state_database_path() -> Option<PathBuf> {
    let codex_home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".codex")));
    let codex_home = codex_home?;
    let Ok(entries) = std::fs::read_dir(&codex_home) else {
        return None;
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let version = name
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse::<u32>()
                .ok()?;
            Some((version, entry.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

fn load_codex_thread_lookup_from(
    database: &std::path::Path,
) -> Result<HashMap<String, CodexThreadLookup>, rusqlite::Error> {
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut statement =
        connection.prepare("SELECT id, name, title FROM threads WHERE archived = 0")?;
    let rows = statement.query_map([], |row| {
        let id: String = row.get(0)?;
        let name: Option<String> = row.get(1)?;
        let title: String = row.get(2)?;
        Ok((
            id,
            name.filter(|name| !name.trim().is_empty()).unwrap_or(title),
        ))
    })?;
    let mut threads = HashMap::new();
    for row in rows {
        let (id, title) = row?;
        let title = title.trim();
        threads.insert(
            task_key_for_thread_id(&id),
            CodexThreadLookup {
                thread_id: id,
                title: title.chars().take(160).collect(),
                ..CodexThreadLookup::default()
            },
        );
    }
    Ok(threads)
}

fn locate_codex_desktop_executable() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let bin_directory = PathBuf::from(local_app_data)
        .join("OpenAI")
        .join("Codex")
        .join("bin");
    std::fs::read_dir(bin_directory)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("codex.exe"))
        .filter(|path| path.is_file())
        .max_by_key(|path| {
            std::fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .ok()
        })
}

fn quota_codex_locator() -> CodexLocator {
    let explicit_path = std::env::var_os("CODEX_PACE_CODEX").map(PathBuf::from);
    select_quota_codex_path(explicit_path, locate_codex_desktop_executable())
        .map(CodexLocator::at)
        .unwrap_or_default()
}

fn select_quota_codex_path(
    explicit_path: Option<PathBuf>,
    desktop_path: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit_path.or(desktop_path)
}

fn thread_messages(response: &serde_json::Value) -> (String, String) {
    let Some(turns) = response
        .get("thread")
        .and_then(|thread| thread.get("turns"))
        .and_then(serde_json::Value::as_array)
    else {
        return (String::new(), String::new());
    };
    let mut latest_prompt = String::new();
    let mut latest_response = String::new();
    for item in turns
        .iter()
        .flat_map(|turn| turn.get("items").and_then(serde_json::Value::as_array))
        .flatten()
    {
        match item.get("type").and_then(serde_json::Value::as_str) {
            Some("userMessage") => {
                let text = item
                    .get("content")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|part| {
                        part.get("type").and_then(serde_json::Value::as_str) == Some("text")
                    })
                    .filter_map(|part| part.get("text").and_then(serde_json::Value::as_str))
                    .collect::<Vec<_>>()
                    .join(" ");
                let text = sanitized_thread_excerpt(&text, 800);
                if !text.is_empty() {
                    latest_prompt = text;
                }
            }
            Some("agentMessage")
                if item.get("phase").and_then(serde_json::Value::as_str)
                    == Some("final_answer") =>
            {
                let text = item
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let text = sanitized_thread_excerpt(text, 400);
                if !text.is_empty() {
                    latest_response = text;
                }
            }
            _ => {}
        }
    }
    (latest_prompt, latest_response)
}

fn sanitized_thread_excerpt(text: &str, max_chars: usize) -> String {
    static CREDENTIAL_PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let pattern = CREDENTIAL_PATTERN.get_or_init(|| {
        Regex::new(
            r"(?i)Bearer\s+[A-Za-z0-9._~+/-]+=*|\b(?:sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9-]{10,}|eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)\b|\b(?:api[_-]?key|access[_-]?token|secret|password)\s*[:=]\s*\S+",
        )
        .expect("static credential redaction pattern")
    });
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let redacted = pattern.replace_all(&compact, "[redacted]");
    redacted.chars().take(max_chars).collect()
}

fn parse_codex_task_activity(bytes: &[u8], now: i64) -> Vec<CodexTaskActivity> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Vec::new();
    };
    let Some(schema_version) = value
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
    else {
        return Vec::new();
    };
    let values: Vec<&serde_json::Value> = match schema_version {
        1 => vec![&value],
        2 => value
            .get("tasks")
            .and_then(serde_json::Value::as_array)
            .map(|tasks| tasks.iter().collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut activities: Vec<_> = values
        .into_iter()
        .filter_map(|task| {
            let status = task.get("status")?.as_str()?;
            if !matches!(status, "running" | "needsInput" | "ready" | "interrupted") {
                return None;
            }
            let updated_at = task.get("updatedAt")?.as_i64()?;
            if now.saturating_sub(updated_at) > 12 * 60 * 60 {
                return None;
            }
            let title = task
                .get("title")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(96)
                .collect();
            let task_key = task
                .get("taskKey")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let latest_prompt = task
                .get("latestPrompt")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(800)
                .collect();
            let latest_response = task
                .get("latestResponse")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect();
            let project_name = task
                .get("projectName")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.contains('/') && !name.contains('\\'))
                .map(|name| name.chars().take(64).collect());
            Some(CodexTaskActivity {
                status: status.to_owned(),
                title,
                task_key,
                session_name: String::new(),
                latest_prompt,
                latest_response,
                project_name,
                updated_at,
            })
        })
        .collect();
    activities.sort_by_key(|activity| activity.updated_at);
    activities
}

#[tauri::command]
fn is_codex_task_bridge_installed() -> bool {
    let (Ok(user), Ok(local)) = (std::env::var("USERPROFILE"), std::env::var("LOCALAPPDATA"))
    else {
        return false;
    };
    let config_path = PathBuf::from(user).join(".codex").join("hooks.json");
    let Ok(bytes) = std::fs::read(config_path) else {
        return false;
    };
    let Ok(config) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return false;
    };
    let marker = PathBuf::from(local)
        .join("CodexPace")
        .join("codex-pace-task-hook.ps1")
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase();
    config
        .get("hooks")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|hooks| {
            hooks.values().any(|event| {
                event_commands(event)
                    .any(|command| command.replace('/', "\\").to_lowercase().contains(&marker))
            })
        })
}

fn refresh_installed_codex_task_hook_script() -> Result<(), String> {
    if !is_codex_task_bridge_installed() {
        return Ok(());
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "Windows local application data directory is unavailable".to_owned())?;
    let local_dir = PathBuf::from(local).join("CodexPace");
    std::fs::create_dir_all(&local_dir).map_err(|error| error.to_string())?;
    std::fs::write(local_dir.join("codex-pace-task-hook.ps1"), TASK_HOOK_SCRIPT)
        .map_err(|error| error.to_string())
}

fn event_commands(event: &serde_json::Value) -> impl Iterator<Item = &str> {
    event
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|handler| handler.get("hooks").and_then(serde_json::Value::as_array))
        .flatten()
        .filter_map(|hook| hook.get("command").and_then(serde_json::Value::as_str))
}

#[tauri::command]
fn install_codex_task_bridge() -> Result<(), String> {
    let user = std::env::var_os("USERPROFILE")
        .ok_or_else(|| "Windows user profile directory is unavailable".to_owned())?;
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "Windows local application data directory is unavailable".to_owned())?;
    let local_dir = PathBuf::from(local).join("CodexPace");
    std::fs::create_dir_all(&local_dir).map_err(|error| error.to_string())?;
    let script_path = local_dir.join("codex-pace-task-hook.ps1");
    std::fs::write(&script_path, TASK_HOOK_SCRIPT).map_err(|error| error.to_string())?;

    let config_path = PathBuf::from(user).join(".codex").join("hooks.json");
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut config = if config_path.exists() {
        let bytes = std::fs::read(&config_path).map_err(|error| error.to_string())?;
        serde_json::from_slice::<serde_json::Value>(&bytes)
            .map_err(|error| format!("Could not preserve existing hooks.json: {error}"))?
    } else {
        serde_json::json!({})
    };
    if !config.is_object() {
        return Err("Existing hooks.json must contain a JSON object".into());
    }
    if config.get("hooks").is_some() && !config["hooks"].is_object() {
        return Err(
            "Existing hooks.json has a non-object 'hooks' value; it was left unchanged".into(),
        );
    }
    if config.get("hooks").is_none() {
        config["hooks"] = serde_json::json!({});
    }
    let hooks = config["hooks"]
        .as_object_mut()
        .expect("hooks object initialized");
    let command = format!(
        "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\"",
        script_path.display()
    );
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PermissionRequest",
        "Stop",
        "Interrupt",
        "SessionEnd",
    ] {
        let handlers = hooks
            .entry(event.to_owned())
            .or_insert_with(|| serde_json::Value::Array(Vec::new()));
        let handlers = handlers
            .as_array_mut()
            .ok_or_else(|| format!("Existing hooks.{event} must be an array"))?;
        let mut installed = false;
        for hook in handlers
            .iter_mut()
            .filter_map(|handler| {
                handler
                    .get_mut("hooks")
                    .and_then(serde_json::Value::as_array_mut)
            })
            .flatten()
            .filter(|hook| {
                hook.get("command").and_then(serde_json::Value::as_str) == Some(command.as_str())
            })
        {
            installed = true;
            if matches!(event, "Interrupt" | "SessionEnd") {
                hook["timeout"] = serde_json::json!(3);
            }
            if event == "SessionEnd" {
                if let Some(fields) = hook.as_object_mut() {
                    fields.remove("async");
                }
            }
        }
        if !installed {
            let mut command_hook = serde_json::json!({
                "type": "command",
                "command": command
            });
            if event != "SessionEnd" {
                command_hook["async"] = serde_json::json!(true);
            }
            if matches!(event, "Interrupt" | "SessionEnd") {
                command_hook["timeout"] = serde_json::json!(3);
            }
            handlers.push(serde_json::json!({
                "hooks": [command_hook]
            }));
        }
    }
    let encoded = serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?;
    std::fs::write(config_path, encoded).map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_current_status(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<StatusDocument, String> {
    if let Some(current) = state.current.lock().map_err(lock_error)?.clone() {
        return Ok(current);
    }
    refresh(app, &state).await
}

#[tauri::command]
async fn refresh_now(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<StatusDocument, String> {
    refresh(app, &state).await
}

#[tauri::command]
async fn get_presentation_snapshot(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PresentationSnapshotV1, String> {
    publish_presentation(&app, &state).await
}

#[tauri::command]
fn get_history(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<QuotaSnapshot>, String> {
    state
        .store
        .lock()
        .map_err(lock_error)?
        .history(None, limit.unwrap_or(100).min(1_000))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_history_series(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<HistoryPoint>, String> {
    let store = state.store.lock().map_err(lock_error)?;
    let snapshots = store
        .history(None, limit.unwrap_or(240).min(2_000))
        .map_err(|error| error.to_string())?;
    let qualities: BTreeMap<_, _> = store
        .history_qualities(limit.unwrap_or(240).min(2_000))
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|record| ((record.captured_at, record.key), record.quality))
        .collect();
    let mut points = Vec::new();
    for snapshot in &snapshots {
        for window in &snapshot.windows {
            let analysis =
                pace_core::analyze_window(window, snapshot.captured_at, PaceConfig::default());
            let quality = qualities
                .get(&(snapshot.captured_at, window.key.clone()))
                .copied()
                .unwrap_or(pace_core::DataQuality::InsufficientData);
            points.push(HistoryPoint {
                captured_at: snapshot.captured_at,
                key: window.key.clone(),
                used_percent: window.used_percent,
                elapsed_fraction: matches!(
                    quality,
                    pace_core::DataQuality::Reliable | pace_core::DataQuality::ResetDetected
                )
                .then_some(analysis.elapsed_fraction)
                .flatten(),
                quality,
            });
        }
    }
    Ok(points)
}

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.settings.read().await.clone())
}

#[tauri::command]
async fn update_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.validate()?;
    let previous_settings = state.settings.read().await.clone();
    let autostart = app.autolaunch();
    let autostart_was_enabled = autostart.is_enabled().map_err(|error| error.to_string())?;
    if settings.launch_at_login != autostart_was_enabled {
        let change = if settings.launch_at_login {
            autostart.enable()
        } else {
            autostart.disable()
        };
        change.map_err(|error| error.to_string())?;
    }
    {
        let mut store = state.store.lock().map_err(lock_error)?;
        store.set_retention_days(settings.history_retention_days);
        if let Err(error) = save_settings(&state.settings_path, &settings) {
            store.set_retention_days(previous_settings.history_retention_days);
            if settings.launch_at_login != autostart_was_enabled {
                if autostart_was_enabled {
                    let _ = autostart.enable();
                } else {
                    let _ = autostart.disable();
                }
            }
            return Err(error);
        }
        if let Err(error) = store.prune_expired(unix_now()) {
            eprintln!("Codex Pace could not apply history retention cleanup: {error}");
        }
    }
    let interval = settings.refresh_interval_seconds;
    *state.settings.write().await = settings.clone();
    state
        .refresh_interval_tx
        .send(interval)
        .map_err(|_| "refresh scheduler is unavailable".to_owned())?;
    let paused = state.monitoring_paused.load(Ordering::SeqCst);
    apply_tray_language(&app, &settings.language, paused);
    if let Some(current) = state.current.lock().map_err(lock_error)?.clone() {
        update_tray_tooltip(&app, &current, &settings.language);
    }
    if let Err(error) = publish_presentation(&app, &state).await {
        eprintln!("Codex Pace could not publish presentation state: {error}");
    }
    if let Err(error) = app.emit("settings-updated", &settings) {
        eprintln!("Codex Pace could not publish updated settings: {error}");
    }
    Ok(settings)
}

async fn refresh(app: tauri::AppHandle, state: &AppState) -> Result<StatusDocument, String> {
    let _guard = match state.refresh_gate.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            let guard = state.refresh_gate.lock().await;
            if let Some(current) = state.current.lock().map_err(lock_error)?.clone() {
                return Ok(current);
            }
            guard
        }
    };
    state.refresh_in_progress.store(true, Ordering::SeqCst);
    if let Err(error) = publish_presentation(&app, state).await {
        eprintln!("Codex Pace could not publish refresh state: {error}");
    }
    let mut client = match CodexAppServerClient::connect(quota_codex_locator()).await {
        Ok(client) => client,
        Err(error) => {
            notify_unavailable(&app, state).await;
            report_refresh_failure(&app, state).await;
            return Err(error.to_string());
        }
    };
    let result = client.read_rate_limits().await;
    let limits = match result {
        Ok(value) => value,
        Err(error) => {
            let _ = client.shutdown().await;
            notify_unavailable(&app, state).await;
            report_refresh_failure(&app, state).await;
            return Err(error.to_string());
        }
    };
    let version = client.version.clone();
    let reset_credits = limits.rate_limit_reset_credits.clone();
    let settings = state.settings.read().await.clone();
    let config = settings.pace_config();
    let analysis = match state.store.lock() {
        Ok(mut store) => {
            let history = match store.history(Some(limits.snapshot.captured_at), 120) {
                Ok(history) => history,
                Err(error) => {
                    eprintln!(
                        "Codex Pace history read failed; analyzing current data only: {error}"
                    );
                    Vec::new()
                }
            };
            let analysis = analyze_snapshot(&limits.snapshot, &history, unix_now(), config);
            if let Err(error) = store.insert_snapshot(&limits.snapshot, Some(&analysis)) {
                eprintln!("Codex Pace history write failed; keeping live quota status: {error}");
            }
            analysis
        }
        Err(_) => {
            eprintln!("Codex Pace history store lock failed; keeping live quota status");
            analyze_snapshot(&limits.snapshot, &[], unix_now(), config)
        }
    };
    let shutdown = client.shutdown().await;
    let document = make_status(
        limits.snapshot,
        version,
        limits.source,
        reset_credits,
        analysis,
    );
    let previous = state
        .current
        .lock()
        .map_err(lock_error)?
        .replace(document.clone());
    update_tray_tooltip(&app, &document, &settings.language);
    notify_status_transition(&app, state, previous.as_ref(), &document).await;
    app.emit("status-updated", &document)
        .map_err(|error| error.to_string())?;
    state.refresh_in_progress.store(false, Ordering::SeqCst);
    if let Ok(mut connection) = state.connection.lock() {
        *connection = PresentationConnection::Connected;
    }
    if let Err(error) = publish_presentation(&app, state).await {
        eprintln!("Codex Pace could not publish refreshed presentation state: {error}");
    }
    if let Err(error) = shutdown {
        eprintln!("Codex Pace: App Server shutdown reported an error: {error}");
    }
    if let Ok(mut tracker) = state.notifications.lock() {
        tracker.unavailable = false;
    }
    Ok(document)
}

async fn report_refresh_failure(app: &tauri::AppHandle, state: &AppState) {
    state.refresh_in_progress.store(false, Ordering::SeqCst);
    let has_snapshot = state
        .current
        .lock()
        .map(|current| current.is_some())
        .unwrap_or(false);
    if let Ok(mut connection) = state.connection.lock() {
        *connection = if has_snapshot {
            PresentationConnection::Reconnecting
        } else {
            PresentationConnection::Unavailable
        };
    }
    let language = state.settings.read().await.language.clone();
    if let Some(tray) = app.tray_by_id("codex-pace") {
        let tooltip = if language == "zh-CN" {
            "Codex Pace · 刷新失败，当前数据可能已过期"
        } else {
            "Codex Pace · refresh failed; displayed data may be stale"
        };
        let _ = tray.set_tooltip(Some(tooltip));
    }
    let _ = app.emit("refresh-failed", ());
    if let Err(error) = publish_presentation(app, state).await {
        eprintln!("Codex Pace could not publish unavailable presentation state: {error}");
    }
}

async fn publish_presentation(
    app: &tauri::AppHandle,
    state: &AppState,
) -> Result<PresentationSnapshotV1, String> {
    let settings = state.settings.read().await.clone();
    let current = state.current.lock().map_err(lock_error)?.clone();
    let snapshot = current.as_ref().map(|status| QuotaSnapshot {
        captured_at: status.captured_at,
        windows: status
            .windows
            .iter()
            .map(|window| pace_core::QuotaWindow {
                key: window.key.clone(),
                limit_name: window.limit_name.clone(),
                normal_model_slug: None,
                used_percent: window.used_percent,
                duration_minutes: window.duration_minutes,
                resets_at: window.resets_at,
            })
            .collect(),
        ordinary_usage_allowed: status.ordinary_usage_allowed,
    });
    let now = unix_now();
    let analysis = if let Some(snapshot) = snapshot.as_ref() {
        let history = match state.store.lock() {
            Ok(store) => store
                .history(Some(snapshot.captured_at), 120)
                .unwrap_or_else(|error| {
                    eprintln!("Codex Pace presentation history read failed: {error}");
                    Vec::new()
                }),
            Err(_) => Vec::new(),
        };
        Some(analyze_snapshot(
            snapshot,
            &history,
            now,
            settings.pace_config(),
        ))
    } else {
        None
    };
    let connection = state
        .connection
        .lock()
        .map(|value| *value)
        .unwrap_or(PresentationConnection::Unavailable);
    let revision = state.presentation_revision.fetch_add(1, Ordering::SeqCst) + 1;
    let presentation = build_presentation_snapshot(
        snapshot.as_ref(),
        analysis.as_ref(),
        now,
        settings.pace_config(),
        PresentationMetadata {
            stream_id: state.presentation_stream_id.clone(),
            revision,
            monitoring_paused: state.monitoring_paused.load(Ordering::SeqCst),
            refresh_in_progress: state.refresh_in_progress.load(Ordering::SeqCst),
            connection,
        },
    );
    app.emit("presentation-updated", &presentation)
        .map_err(|error| error.to_string())?;
    Ok(presentation)
}

async fn notify_unavailable(app: &tauri::AppHandle, state: &AppState) {
    let settings = state.settings.read().await;
    let enabled = settings.notifications_enabled && settings.notify_on_unavailable;
    let language = settings.language.clone();
    drop(settings);
    if !enabled {
        return;
    }
    let should_send = state
        .notifications
        .lock()
        .map(|mut tracker| {
            let notify = !tracker.unavailable;
            tracker.unavailable = true;
            notify
        })
        .unwrap_or(false);
    if should_send {
        if language == "zh-CN" {
            send_notification(app, "配额数据暂不可用", "Codex Pace 无法刷新配额数据。");
        } else {
            send_notification(
                app,
                "Quota data unavailable",
                "Codex Pace could not refresh quota data.",
            );
        }
    }
}

async fn notify_status_transition(
    app: &tauri::AppHandle,
    state: &AppState,
    previous: Option<&StatusDocument>,
    current: &StatusDocument,
) {
    let settings = state.settings.read().await.clone();
    if !settings.notifications_enabled {
        return;
    }
    let mut candidates = Vec::new();
    if settings.notify_when_fast {
        for window in &current.windows {
            if previous.is_some_and(|old| entered_fast(old, window)) {
                candidates.push((
                    format!("fast:{}:{:?}", window.key.limit_id, window.key.slot),
                    if settings.language == "zh-CN" {
                        "配额消耗偏快"
                    } else {
                        "Quota pace is fast"
                    },
                    if settings.language == "zh-CN" {
                        format!("{} 窗口的消耗速度高于均匀使用节奏。", window.key.limit_id)
                    } else {
                        format!("{} is above its even-use pace.", window.key.limit_id)
                    },
                ));
            }
        }
    }
    if settings.notify_on_reset {
        if let Ok(mut tracker) = state.notifications.lock() {
            for event in &current.events {
                if event.kind == pace_core::QuotaEventKind::QuotaResetDetected {
                    let is_new = tracker.reset_events.insert(format!(
                        "{}:{:?}:{}",
                        event.window_key.limit_id, event.window_key.slot, event.detected_at
                    ));
                    if is_new && previous.is_some() {
                        candidates.push((
                            format!(
                                "reset:{}:{:?}:{}",
                                event.window_key.limit_id, event.window_key.slot, event.detected_at
                            ),
                            if settings.language == "zh-CN" {
                                "配额窗口已重置"
                            } else {
                                "Quota window reset"
                            },
                            if settings.language == "zh-CN" {
                                format!("{} 配额窗口已重置。", event.window_key.limit_id)
                            } else {
                                format!("{} quota window reset.", event.window_key.limit_id)
                            },
                        ));
                    }
                }
            }
            if tracker.reset_events.len() > 256 {
                tracker.reset_events.clear();
            }
        }
    }
    for (key, title, body) in candidates {
        let permitted = state
            .notifications
            .lock()
            .map(|mut tracker| {
                let now = std::time::Instant::now();
                let allowed = tracker
                    .last_sent
                    .get(&key)
                    .is_none_or(|last| now.duration_since(*last) >= Duration::from_secs(900));
                if allowed {
                    tracker.last_sent.insert(key, now);
                }
                allowed
            })
            .unwrap_or(false);
        if permitted {
            send_notification(app, title, &body);
        }
    }
}

fn send_notification(app: &tauri::AppHandle, title: &str, body: &str) {
    if let Err(error) = app.notification().builder().title(title).body(body).show() {
        eprintln!("Codex Pace notification failed: {error}");
    }
}

fn entered_fast(previous: &StatusDocument, current: &StatusWindow) -> bool {
    let was_fast = previous
        .windows
        .iter()
        .find(|window| window.key == current.key)
        .is_some_and(|window| {
            window.analysis.classification == pace_core::PaceClassification::Fast
        });
    !was_fast && current.analysis.classification == pace_core::PaceClassification::Fast
}

fn make_status(
    snapshot: QuotaSnapshot,
    version: String,
    source: RateLimitSource,
    rate_limit_reset_credits: Option<RateLimitResetCreditsSummary>,
    analysis: pace_core::SnapshotAnalysis,
) -> StatusDocument {
    StatusDocument {
        schema_version: 1,
        codex_version: version,
        source,
        captured_at: snapshot.captured_at,
        ordinary_usage_allowed: snapshot.ordinary_usage_allowed,
        rate_limit_reset_credits,
        windows: snapshot
            .windows
            .into_iter()
            .zip(analysis.windows)
            .map(|(window, pace)| StatusWindow {
                key: window.key,
                limit_name: window.limit_name,
                used_percent: window.used_percent,
                duration_minutes: window.duration_minutes,
                resets_at: window.resets_at,
                analysis: pace.analysis,
            })
            .collect(),
        events: analysis.events,
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or_default()
}

fn new_presentation_stream_id() -> String {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{nonce}", std::process::id())
}

fn load_settings(path: &PathBuf) -> Result<AppSettings, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(error) => Err(error.to_string()),
    }
}

fn save_settings(path: &PathBuf, settings: &AppSettings) -> Result<(), String> {
    let mut temporary = path.clone();
    temporary.set_extension("json.tmp");
    let data = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    std::fs::write(&temporary, data).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> String {
    "application state lock was poisoned".into()
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn show_pet_window(app: &tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("codex-cat").is_none() {
        let state = app
            .try_state::<AppState>()
            .ok_or_else(|| "Codex Pace application state is unavailable".to_owned())?;
        create_pet_window(app, &state.settings_path.with_file_name("pet-window.json"))?;
    }
    let window = app
        .get_webview_window("codex-cat")
        .ok_or_else(|| "Codex Cat window could not be initialized".to_owned())?;
    window.unminimize().map_err(|error| error.to_string())?;
    window.show().map_err(|error| error.to_string())
}

fn hide_pet_window(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("codex-cat") {
        window.hide().map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn toggle_pet_window(app: &tauri::AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window("codex-cat") else {
        return show_pet_window(app);
    };
    if window.is_visible().map_err(|error| error.to_string())? {
        hide_pet_window(app)
    } else {
        show_pet_window(app)
    }
}

fn reset_pet_position(app: &tauri::AppHandle) -> Result<(), String> {
    show_pet_window(app)?;
    let window = app
        .get_webview_window("codex-cat")
        .ok_or_else(|| "Codex Cat window could not be initialized".to_owned())?;
    window.center().map_err(|error| error.to_string())?;
    window.show().map_err(|error| error.to_string())
}

fn clamp_pet_coordinate(position: f64, origin: f64, extent: f64, window_extent: f64) -> f64 {
    position.clamp(origin, (origin + extent - window_extent).max(origin))
}

fn persist_pet_position(window: &tauri::Window, path: &std::path::Path) {
    let Ok(position) = window.outer_position() else {
        return;
    };
    let Ok(scale) = window.scale_factor() else {
        return;
    };
    let logical = position.to_logical::<f64>(scale);
    let monitor_name = window
        .current_monitor()
        .ok()
        .flatten()
        .and_then(|monitor| monitor.name().cloned());
    let saved = PetWindowPosition {
        x: logical.x,
        y: logical.y,
        monitor_name,
        scale_factor: scale,
    };
    if let Ok(encoded) = serde_json::to_vec(&saved) {
        if let Err(error) = std::fs::write(path, encoded) {
            eprintln!("Codex Pace could not save Codex Cat position: {error}");
        }
    }
}

fn restore_pet_position(window: &tauri::WebviewWindow, path: &std::path::Path) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let Ok(saved) = serde_json::from_slice::<PetWindowPosition>(&bytes) else {
        return;
    };
    let monitors = window.available_monitors().unwrap_or_default();
    let monitor = saved
        .monitor_name
        .as_deref()
        .and_then(|name| {
            monitors.iter().find(|monitor| {
                monitor
                    .name()
                    .is_some_and(|monitor_name| monitor_name.as_str() == name)
            })
        })
        .or_else(|| {
            window
                .primary_monitor()
                .ok()
                .flatten()
                .as_ref()
                .and_then(|primary| monitors.iter().find(|m| m.name() == primary.name()))
        });
    let Some(monitor) = monitor.or_else(|| monitors.first()) else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let origin = area.position.to_logical::<f64>(scale);
    let size = area.size.to_logical::<f64>(scale);
    let window_size = window.inner_size().ok().map(|s| s.to_logical::<f64>(scale));
    let (width, height) = window_size
        .map(|s| (s.width, s.height))
        .unwrap_or((260.0, 220.0));
    let x = clamp_pet_coordinate(saved.x, origin.x, size.width, width);
    let y = clamp_pet_coordinate(saved.y, origin.y, size.height, height);
    let _ = window.set_position(LogicalPosition::new(x, y));
}

fn create_pet_window(
    app: &tauri::AppHandle,
    position_path: &std::path::Path,
) -> Result<(), String> {
    if app.get_webview_window("codex-cat").is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(
        app,
        "codex-cat",
        WebviewUrl::App("index.html?window=pet".into()),
    )
    .title("Codex Cat")
    .inner_size(260.0, 220.0)
    .center()
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false)
    .focusable(false)
    .resizable(false)
    .visible(false)
    .build()
    .map_err(|error| error.to_string())?;
    restore_pet_position(&window, position_path);
    Ok(())
}

fn update_tray_tooltip(app: &tauri::AppHandle, status: &StatusDocument, language: &str) {
    let windows: Vec<_> = status
        .windows
        .iter()
        .map(|window| PresentationWindow {
            window_id: presentation_window_id(&window.key),
            key: window.key.clone(),
            limit_name: window.limit_name.clone(),
            used_percent: window.used_percent,
            duration_minutes: window.duration_minutes,
            resets_at: window.resets_at,
            analysis: window.analysis.clone(),
        })
        .collect();
    let ranked = rank_presentation_windows(&windows);
    let is_chinese = language == "zh-CN";
    let mut text = if status.ordinary_usage_allowed == Some(false) {
        if is_chinese {
            String::from("Codex Pace · 使用受限")
        } else {
            String::from("Codex Pace · usage blocked")
        }
    } else {
        String::from("Codex Pace")
    };
    for window in ranked.into_iter().take(2) {
        let label = window.limit_name.as_deref().unwrap_or(&window.key.limit_id);
        if let Some(delta) = window.analysis.pace_delta_pp {
            if is_chinese {
                text.push_str(&format!(
                    "\n{label}：已用{:.0}% · 节奏差{delta:+.0}个百分点",
                    window.used_percent
                ));
            } else {
                text.push_str(&format!(
                    "\n{label}: {:.0}% · {delta:+.0}pp",
                    window.used_percent
                ));
            }
        } else {
            let unavailable = if is_chinese {
                "节奏暂不可用"
            } else {
                "pace unavailable"
            };
            text.push_str(&format!(
                "\n{label}: {:.0}% · {unavailable}",
                window.used_percent
            ));
        }
    }
    if let Some(tray) = app.tray_by_id("codex-pace") {
        let _ = tray.set_tooltip(Some(text));
    }
}

fn apply_tray_language(app: &tauri::AppHandle, language: &str, paused: bool) {
    let Some(controls) = app.try_state::<TrayControls>() else {
        return;
    };
    let is_chinese = language == "zh-CN";
    let labels = if is_chinese {
        (
            "打开仪表盘",
            "立即刷新",
            "设置",
            "关于",
            "退出",
            "暂停监控",
            "恢复监控",
            "显示 Codex Cat",
            "隐藏 Codex Cat",
            "重置宠物位置",
        )
    } else {
        (
            "Open dashboard",
            "Refresh now",
            "Settings",
            "About",
            "Quit",
            "Pause monitoring",
            "Resume monitoring",
            "Show Codex Cat",
            "Hide Codex Cat",
            "Reset Pet Position",
        )
    };
    let _ = controls.open.set_text(labels.0);
    let _ = controls.refresh.set_text(labels.1);
    let _ = controls.settings.set_text(labels.2);
    let _ = controls.about.set_text(labels.3);
    let _ = controls.quit.set_text(labels.4);
    let _ = controls
        .pause
        .set_text(if paused { labels.6 } else { labels.5 });
    let pet_visible = app
        .get_webview_window("codex-cat")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    let _ = controls
        .toggle_pet
        .set_text(if pet_visible { labels.8 } else { labels.7 });
    let _ = controls.reset_pet.set_text(labels.9);
}

fn refresh_tray_language(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let language = state
            .settings
            .try_read()
            .map(|settings| settings.language.clone())
            .unwrap_or_else(|_| default_language());
        apply_tray_language(
            app,
            &language,
            state.monitoring_paused.load(Ordering::SeqCst),
        );
    }
}

fn retry_delay_seconds(base_interval: u64, consecutive_failures: u32) -> u64 {
    let exponent = consecutive_failures.saturating_sub(1).min(10);
    let multiplier = 1_u64.checked_shl(exponent).unwrap_or(u64::MAX);
    base_interval.saturating_mul(multiplier).min(3_600)
}

fn main() {
    tauri::Builder::default()
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            } else if window.label() == "codex-cat" {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let _ = window.hide();
                        refresh_tray_language(window.app_handle());
                    }
                    WindowEvent::Moved(_) => {
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            persist_pet_position(
                                window,
                                &state.settings_path.with_file_name("pet-window.json"),
                            );
                        }
                    }
                    _ => {}
                }
            }
        })
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            if let Err(error) = refresh_installed_codex_task_hook_script() {
                eprintln!("Codex Pace could not refresh its installed task hook script: {error}");
            }
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let database_path = data_dir.join("codex-pace.sqlite3");
            let settings_path = data_dir.join("settings.json");
            let settings = load_settings(&settings_path).unwrap_or_else(|error| {
                eprintln!("Codex Pace ignored invalid settings: {error}");
                AppSettings::default()
            });
            settings.validate().unwrap_or_else(|error| {
                eprintln!("Codex Pace ignored settings outside supported ranges: {error}");
            });
            let settings = if settings.validate().is_ok() {
                settings
            } else {
                AppSettings::default()
            };
            if settings.launch_at_login {
                app.autolaunch().enable()?;
            }
            let mut store = SnapshotStore::open_with_retention(
                &database_path,
                settings.history_retention_days,
            )?;
            store.prune_expired(unix_now())?;
            let (refresh_interval_tx, mut refresh_interval_rx) =
                tokio::sync::watch::channel(settings.refresh_interval_seconds);
            let startup_language = settings.language.clone();
            let start_minimized = settings.start_minimized;
            let state = AppState {
                current: Mutex::new(None),
                store: Mutex::new(store),
                refresh_gate: tokio::sync::Mutex::new(()),
                monitoring_paused: AtomicBool::new(false),
                settings: tokio::sync::RwLock::new(settings),
                settings_path,
                refresh_interval_tx,
                notifications: Mutex::new(NotificationTracker::default()),
                presentation_stream_id: new_presentation_stream_id(),
                presentation_revision: AtomicU64::new(0),
                connection: Mutex::new(PresentationConnection::Unavailable),
                refresh_in_progress: AtomicBool::new(false),
                task_thread_names: Arc::new(tokio::sync::Mutex::new(TaskThreadNameCache::default())),
            };
            app.manage(state);

            let open = MenuItem::with_id(app, "open", "Open dashboard", true, None::<&str>)?;
            let refresh_item =
                MenuItem::with_id(app, "refresh", "Refresh now", true, None::<&str>)?;
            let pause = CheckMenuItem::with_id(
                app,
                "pause",
                "Pause monitoring",
                true,
                false,
                None::<&str>,
            )?;
            let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let about = MenuItem::with_id(app, "about", "About", true, None::<&str>)?;
            let toggle_pet = MenuItem::with_id(app, "toggle-pet", "Show/Hide Codex Cat", true, None::<&str>)?;
            let reset_pet = MenuItem::with_id(app, "reset-pet", "Reset Pet Position", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&open, &refresh_item, &pause, &settings, &about, &toggle_pet, &reset_pet, &quit],
            )?;
            app.manage(TrayControls {
                pause,
                open,
                refresh: refresh_item,
                settings,
                about,
                toggle_pet,
                reset_pet,
                quit,
            });
            apply_tray_language(app.handle(), &startup_language, false);
            TrayIconBuilder::with_id("codex-pace")
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .ok_or("app icon is unavailable")?,
                )
                .tooltip(if startup_language == "zh-CN" {
                    "Codex Pace · 正在连接 Codex"
                } else {
                    "Codex Pace · connecting to Codex"
                })
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" | "settings" | "about" => {
                        show_main_window(app);
                        if event.id.as_ref() == "about" {
                            let _ = app.emit("show-about", ());
                        } else if event.id.as_ref() == "settings" {
                            let _ = app.emit("show-settings", ());
                        }
                    }
                    "refresh" => {
                        let handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Some(state) = handle.try_state::<AppState>() {
                                if let Err(error) = refresh(handle.clone(), &state).await {
                                    eprintln!("Codex Pace refresh failed: {error}");
                                }
                            }
                        });
                    }
                    "toggle-pet" => {
                        if let Err(error) = toggle_pet_window(app) {
                            eprintln!("Codex Pace could not toggle Codex Cat: {error}");
                        }
                        refresh_tray_language(app);
                    }
                    "reset-pet" => {
                        if let Err(error) = reset_pet_position(app) {
                            eprintln!("Codex Pace could not reset Codex Cat position: {error}");
                        }
                        refresh_tray_language(app);
                    }
                    "pause" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let paused = !state.monitoring_paused.fetch_xor(true, Ordering::SeqCst);
                            let language = state
                                .settings
                                .try_read()
                                .map(|settings| settings.language.clone())
                                .unwrap_or_else(|_| default_language());
                            if let Some(controls) = app.try_state::<TrayControls>() {
                                let _ = controls.pause.set_checked(paused);
                            }
                            apply_tray_language(app, &language, paused);
                            let handle = app.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(state) = handle.try_state::<AppState>() {
                                    if let Err(error) = publish_presentation(&handle, &state).await {
                                        eprintln!("Codex Pace could not publish monitoring state: {error}");
                                    }
                                }
                            });
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            if start_minimized {
                if let Some(window) = app.get_webview_window("main") {
                    window.hide()?;
                }
            }

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let Some(state) = handle.try_state::<AppState>() else {
                    return;
                };
                let mut consecutive_failures = 0;
                let base_interval = state.settings.read().await.refresh_interval_seconds;
                let first_delay = match refresh(handle.clone(), &state).await {
                    Ok(_) => base_interval,
                    Err(error) => {
                        eprintln!("Codex Pace startup refresh failed: {error}");
                        consecutive_failures = 1;
                        retry_delay_seconds(base_interval, consecutive_failures)
                    }
                };
                let mut timer = Box::pin(tokio::time::sleep(Duration::from_secs(first_delay)));
                loop {
                    tokio::select! {
                        _ = &mut timer => {
                            let Some(state) = handle.try_state::<AppState>() else {
                                break;
                            };
                            let seconds = state.settings.read().await.refresh_interval_seconds;
                            let mut next_delay = seconds;
                            if !state.monitoring_paused.load(Ordering::SeqCst) {
                                match refresh(handle.clone(), &state).await {
                                    Ok(_) => consecutive_failures = 0,
                                    Err(error) => {
                                        consecutive_failures = consecutive_failures.saturating_add(1);
                                        next_delay = retry_delay_seconds(seconds, consecutive_failures);
                                        eprintln!("Codex Pace refresh failed; retrying in {next_delay}s: {error}");
                                    }
                                }
                            } else if let Err(error) = publish_presentation(&handle, &state).await {
                                eprintln!("Codex Pace could not refresh presentation age: {error}");
                            }
                            timer.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(next_delay));
                        }
                        changed = refresh_interval_rx.changed() => {
                            if changed.is_err() { break; }
                            let seconds = *refresh_interval_rx.borrow_and_update();
                            consecutive_failures = 0;
                            timer.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(seconds));
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_current_status,
            refresh_now,
            get_presentation_snapshot,
            get_history
            ,get_settings, update_settings, get_history_series,
            get_codex_task_activity, is_codex_task_bridge_installed, install_codex_task_bridge
        ])
        .run(tauri::generate_context!())
        .expect("Codex Pace failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;
    use pace_core::{QuotaWindow, QuotaWindowKey, WindowSlot};

    #[test]
    fn explicit_codex_override_precedes_desktop_app_path() {
        let override_path = PathBuf::from("custom/codex.exe");
        let desktop_path = PathBuf::from("desktop/codex.exe");
        assert_eq!(
            select_quota_codex_path(Some(override_path.clone()), Some(desktop_path.clone())),
            Some(override_path)
        );
        assert_eq!(
            select_quota_codex_path(None, Some(desktop_path.clone())),
            Some(desktop_path)
        );
        assert_eq!(select_quota_codex_path(None, None), None);
    }

    #[test]
    fn codex_thread_title_lookup_reads_names_without_exposing_prompts() {
        let database =
            std::env::temp_dir().join(format!("codex-pace-thread-titles-{}.sqlite", unix_now()));
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE threads (id TEXT, name TEXT, title TEXT, archived INTEGER);
                 INSERT INTO threads VALUES ('session-a', 'Codex default title', 'first prompt preview', 0);
                 INSERT INTO threads VALUES ('archived', 'Old title', 'Old preview', 1);",
            )
            .unwrap();
        drop(connection);

        let titles = load_codex_thread_lookup_from(&database).unwrap();
        assert_eq!(
            titles
                .get(&task_key_for_thread_id("session-a"))
                .map(|thread| thread.title.as_str()),
            Some("Codex default title")
        );
        assert!(!titles.contains_key(&task_key_for_thread_id("archived")));
        assert!(!titles
            .values()
            .any(|thread| thread.title == "first prompt preview"));

        std::fs::remove_file(database).unwrap();
    }

    #[test]
    fn thread_read_uses_latest_user_question_and_final_reply_with_redaction() {
        let response = serde_json::json!({"thread":{"turns":[
            {"items":[
                {"type":"userMessage","content":[{"type":"text","text":"旧提问"}]},
                {"type":"agentMessage","phase":"final_answer","text":"旧回复"}
            ]},
            {"items":[
                {"type":"userMessage","content":[{"type":"text","text":"我的最新提问 api_key=private-value"}]},
                {"type":"agentMessage","phase":"commentary","text":"处理中"},
                {"type":"agentMessage","phase":"final_answer","text":"上一条 Codex 回复 Bearer secret-value"}
            ]}
        ]}});
        assert_eq!(
            thread_messages(&response),
            (
                "我的最新提问 [redacted]".to_owned(),
                "上一条 Codex 回复 [redacted]".to_owned()
            )
        );
    }

    #[test]
    fn task_activity_hides_legacy_titles_and_preserves_utf8_titles() {
        let now = 1_000;
        let legacy = br#"{"status":"running","title":"legacy title","updatedAt":1000}"#;
        assert!(parse_codex_task_activity(legacy, now).is_empty());

        let current =
            r#"{"schemaVersion":1,"status":"running","title":"中文任务标题","updatedAt":1000}"#
                .as_bytes();
        assert_eq!(
            parse_codex_task_activity(current, now)[0].title,
            "中文任务标题"
        );
    }

    #[test]
    fn task_activity_reads_multiple_fresh_tasks_and_ignores_stale_entries() {
        let state = serde_json::json!({
            "schemaVersion": 2,
            "tasks": [
                {"taskKey":"hash-a","status":"running","title":"任务甲","latestPrompt":"完整的最新提问","latestResponse":"最新回复甲","projectName":"Alpha","updatedAt":900},
                {"taskKey":"hash-b","status":"needsInput","title":"任务乙","projectName":"private/name","updatedAt":950},
                {"taskKey":"hash-c","status":"ready","title":"旧任务","updatedAt":-50_000_000}
            ]
        });
        let activities = parse_codex_task_activity(&serde_json::to_vec(&state).unwrap(), 1_000);
        assert_eq!(activities.len(), 2);
        assert_eq!(activities[0].title, "任务甲");
        assert_eq!(activities[0].task_key, "hash-a");
        assert_eq!(activities[0].session_name, "");
        assert_eq!(activities[0].latest_prompt, "完整的最新提问");
        assert_eq!(activities[0].latest_response, "最新回复甲");
        assert_eq!(activities[0].project_name.as_deref(), Some("Alpha"));
        assert_eq!(activities[1].status, "needsInput");
        assert_eq!(activities[1].project_name, None);
    }

    #[cfg(windows)]
    #[test]
    fn powershell_51_task_hook_preserves_utf8_across_events_and_migrates_legacy_state() {
        use std::io::Write;
        use std::process::Stdio;

        let temp = std::env::temp_dir().join(format!(
            "codex-pace-task-hook-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp).unwrap();
        let script = temp.join("codex-pace-task-hook.ps1");
        std::fs::write(&script, TASK_HOOK_SCRIPT).unwrap();
        let state_path = temp.join("CodexPace").join("codex-task-state.json");

        let run_event =
            |event: &str, prompt: Option<&str>, response: Option<&str>, session_id: &str| {
                let mut child = std::process::Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                    ])
                    .arg(&script)
                    .env("LOCALAPPDATA", &temp)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let mut input =
                    serde_json::json!({ "hook_event_name": event, "session_id": session_id });
                input["cwd"] = serde_json::json!(if session_id == "session-a" {
                    r#"D:\Projects\Alpha"#
                } else {
                    r#"D:\Projects\Beta"#
                });
                if let Some(prompt) = prompt {
                    input["prompt"] = serde_json::json!(prompt);
                }
                if let Some(response) = response {
                    input["last_assistant_message"] = serde_json::json!(response);
                }
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(&serde_json::to_vec(&input).unwrap())
                    .unwrap();
                assert!(child.wait().unwrap().success());
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&state_path).unwrap())
                    .unwrap()
            };

        let expected_title = "你好，正在测试中文任务标题";
        let first = run_event("UserPromptSubmit", Some(expected_title), None, "session-a");
        assert_eq!(first["tasks"][0]["title"], expected_title);
        assert_eq!(
            first["tasks"][0]["taskKey"],
            task_key_for_thread_id("session-a")
        );
        assert_eq!(first["tasks"][0]["latestPrompt"], expected_title);
        assert_eq!(first["tasks"][0]["latestResponse"], "");
        assert_eq!(first["tasks"][0]["projectName"], "Alpha");
        let follow_up = run_event("PreToolUse", None, None, "session-a");
        assert_eq!(follow_up["tasks"][0]["title"], expected_title);
        assert_eq!(follow_up["schemaVersion"], 2);
        let stopped = run_event(
            "Stop",
            None,
            Some("这是最新回复\napi_key=private-example"),
            "session-a",
        );
        assert_eq!(
            stopped["tasks"][0]["latestResponse"],
            "这是最新回复 api_key=[redacted]"
        );
        let next_turn = run_event("UserPromptSubmit", Some("继续处理"), None, "session-a");
        assert_eq!(next_turn["tasks"][0]["latestPrompt"], "继续处理");
        assert_eq!(
            next_turn["tasks"][0]["latestResponse"],
            "这是最新回复 api_key=[redacted]"
        );
        let session_start = run_event("SessionStart", None, None, "session-a");
        assert_eq!(session_start["tasks"][0]["title"], "继续处理");
        assert_eq!(session_start["tasks"][0]["latestPrompt"], "继续处理");
        assert_eq!(
            session_start["tasks"][0]["latestResponse"],
            "这是最新回复 api_key=[redacted]"
        );
        let prompt_missing = run_event("UserPromptSubmit", None, None, "session-a");
        assert_eq!(prompt_missing["tasks"][0]["title"], "继续处理");
        assert_eq!(prompt_missing["tasks"][0]["latestPrompt"], "继续处理");
        assert_eq!(
            prompt_missing["tasks"][0]["latestResponse"],
            "这是最新回复 api_key=[redacted]"
        );
        let second = run_event("UserPromptSubmit", Some("第二个任务"), None, "session-b");
        assert_eq!(second["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(second["tasks"][1]["title"], "第二个任务");
        assert_eq!(second["tasks"][1]["projectName"], "Beta");
        let persisted = std::fs::read_to_string(&state_path).unwrap();
        assert!(!persisted.contains("session-a"));
        assert!(!persisted.contains("session-b"));
        assert!(!persisted.contains(r#"D:\Projects"#));
        let ended = run_event("SessionEnd", None, None, "session-a");
        assert_eq!(ended["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(ended["tasks"][0]["title"], "第二个任务");

        std::fs::write(
            &state_path,
            br#"{"status":"running","title":"legacy title","updatedAt":1000}"#,
        )
        .unwrap();
        let migrated = run_event("PreToolUse", None, None, "session-b");
        assert_eq!(migrated["schemaVersion"], 2);
        assert_eq!(migrated["tasks"][0]["title"], "");

        std::fs::remove_file(&state_path).unwrap();
        std::fs::remove_file(state_path.with_file_name("codex-task-state.json.lock")).unwrap();
        std::fs::remove_dir(state_path.parent().unwrap()).unwrap();
        std::fs::remove_file(script).unwrap();
        std::fs::remove_dir(temp).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires active local Codex Pace hook records and Codex state database"]
    fn live_codex_titles_match_hashed_hook_sessions() {
        let state_path = task_state_path().expect("Codex Pace task state path");
        let state = std::fs::read(state_path).expect("existing Codex Pace task hook state");
        let activities = parse_codex_task_activity(&state, unix_now());
        let active_keys: HashSet<_> = activities
            .iter()
            .filter(|activity| matches!(activity.status.as_str(), "running" | "needsInput"))
            .map(|activity| activity.task_key.as_str())
            .collect();
        assert!(!active_keys.is_empty(), "no active task hook records found");

        let titles = load_codex_thread_lookup().expect("read-only Codex thread title lookup");
        let matched = active_keys
            .iter()
            .filter(|key| titles.contains_key(**key))
            .count();
        println!(
            "titles_loaded={}; matched_active_sessions={}/{}",
            titles.len(),
            matched,
            active_keys.len(),
        );
        assert!(
            matched > 0,
            "Codex title database IDs did not match active hook IDs"
        );
        assert!(matched > 0, "no active task matched a Codex title");
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires active local Codex Pace hook records and Codex state database"]
    async fn live_app_server_thread_read_has_previous_user_and_assistant_messages() {
        let state_path = task_state_path().expect("Codex Pace task state path");
        let state = std::fs::read(state_path).expect("existing Codex Pace task hook state");
        let active_keys: HashSet<_> = parse_codex_task_activity(&state, unix_now())
            .into_iter()
            .filter(|activity| matches!(activity.status.as_str(), "running" | "needsInput"))
            .map(|activity| activity.task_key)
            .collect();
        let database = codex_state_database_path().expect("Codex state database");
        let connection = Connection::open_with_flags(
            database,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .unwrap();
        let mut statement = connection
            .prepare("SELECT id FROM threads WHERE archived = 0")
            .unwrap();
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap();
        let thread_ids: Vec<_> = rows
            .filter_map(Result::ok)
            .filter(|id| active_keys.contains(&task_key_for_thread_id(id)))
            .collect();
        drop(statement);
        drop(connection);

        let desktop_executable =
            locate_codex_desktop_executable().expect("Codex Desktop executable");
        let mut client = CodexAppServerClient::connect(CodexLocator::at(desktop_executable))
            .await
            .expect("Codex Desktop App Server");
        let mut readable = 0;
        let mut with_prompt = 0;
        let mut with_reply = 0;
        for thread_id in &thread_ids {
            if let Ok(response) = client.read_thread(thread_id).await {
                readable += 1;
                let (prompt, reply) = thread_messages(&response);
                with_prompt += usize::from(!prompt.is_empty());
                with_reply += usize::from(!reply.is_empty());
            }
        }
        println!(
            "matched_active_threads={}; readable={}; with_prompt={}; with_final_reply={}",
            thread_ids.len(),
            readable,
            with_prompt,
            with_reply
        );
        assert!(readable > 0);
        assert!(with_prompt > 0);
        assert!(with_reply > 0);
        client.shutdown().await.unwrap();
    }

    #[test]
    fn desktop_status_uses_the_shared_core_pace_values() {
        let now = 10_000;
        let snapshot = QuotaSnapshot {
            captured_at: now,
            ordinary_usage_allowed: None,
            windows: vec![QuotaWindow {
                key: QuotaWindowKey {
                    limit_id: "codex".into(),
                    slot: WindowSlot::Primary,
                },
                limit_name: None,
                normal_model_slug: None,
                used_percent: 61.0,
                duration_minutes: Some(100),
                resets_at: Some(now + 3_420),
            }],
        };
        let analysis = analyze_snapshot(&snapshot, &[], now, PaceConfig::default());
        let expected = analysis.windows[0].analysis.clone();
        let status = make_status(
            snapshot,
            "codex-cli test".into(),
            RateLimitSource::Legacy,
            Some(RateLimitResetCreditsSummary {
                available_count: Some(2),
                credits: None,
            }),
            analysis,
        );
        assert_eq!(status.windows[0].analysis, expected);
        let serialized = serde_json::to_value(&status).unwrap();
        assert_eq!(serialized["rateLimitResetCredits"]["availableCount"], 2);
        assert_eq!(
            serialized["rateLimitResetCredits"]["credits"],
            serde_json::Value::Null
        );
        assert_eq!(status.windows[0].analysis.pace_delta_pp, Some(18.0));
        assert_eq!(
            status.windows[0].analysis.classification,
            pace_core::PaceClassification::Fast
        );
    }

    #[test]
    fn settings_validate_thresholds_and_persist_across_loads() {
        let path = std::env::temp_dir().join(format!(
            "codex-pace-settings-{}-{}.json",
            std::process::id(),
            unix_now()
        ));
        let mut settings = AppSettings::default();
        assert!(settings.validate().is_ok());
        settings.refresh_interval_seconds = 5;
        assert!(settings.validate().is_err());
        settings.refresh_interval_seconds = 120;
        settings.pace_warning_threshold_pp = 20.0;
        assert!(settings.validate().is_err());
        settings.pace_warning_threshold_pp = 5.0;
        assert!(settings.validate().is_ok());
        save_settings(&path, &settings).unwrap();
        settings.refresh_interval_seconds = 300;
        save_settings(&path, &settings).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert_eq!(loaded.refresh_interval_seconds, 300);
        assert_eq!(loaded.pace_critical_threshold_pp, 15.0);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn old_settings_default_to_chinese_and_supported_languages_validate() {
        let mut legacy = serde_json::to_value(AppSettings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("language");
        legacy.as_object_mut().unwrap().remove("animationEnabled");
        let mut settings: AppSettings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings.language, "zh-CN");
        assert!(settings.animation_enabled);
        assert!(settings.validate().is_ok());
        settings.language = "en".into();
        assert!(settings.validate().is_ok());
        settings.language = "fr".into();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn fast_notification_requires_a_real_transition() {
        let key = QuotaWindowKey {
            limit_id: "codex".into(),
            slot: WindowSlot::Primary,
        };
        let make = |classification| StatusWindow {
            key: key.clone(),
            limit_name: None,
            used_percent: 20.0,
            duration_minutes: Some(100),
            resets_at: Some(200),
            analysis: PaceAnalysis {
                usage_fraction: Some(0.2),
                elapsed_fraction: Some(0.1),
                remaining_duration_seconds: Some(90),
                pace_delta_pp: Some(10.0),
                pace_ratio: Some(2.0),
                sustainable_remaining_ratio: Some(0.88),
                projected_total_percent: Some(200.0),
                classification,
                unavailable_reason: None,
                quality: pace_core::DataQuality::Reliable,
            },
        };
        let status = |window| StatusDocument {
            schema_version: 1,
            codex_version: "test".into(),
            source: RateLimitSource::Legacy,
            captured_at: 100,
            ordinary_usage_allowed: None,
            rate_limit_reset_credits: None,
            windows: vec![window],
            events: vec![],
        };
        let current = make(pace_core::PaceClassification::Fast);
        assert!(entered_fast(
            &status(make(pace_core::PaceClassification::Ahead)),
            &current
        ));
        assert!(!entered_fast(
            &status(make(pace_core::PaceClassification::Fast)),
            &current
        ));
        assert!(!entered_fast(
            &status(make(pace_core::PaceClassification::Ahead)),
            &make(pace_core::PaceClassification::Ahead)
        ));
    }

    #[test]
    fn refresh_retry_delay_backs_off_and_respects_the_supported_maximum() {
        assert_eq!(retry_delay_seconds(60, 0), 60);
        assert_eq!(retry_delay_seconds(60, 1), 60);
        assert_eq!(retry_delay_seconds(60, 2), 120);
        assert_eq!(retry_delay_seconds(60, 3), 240);
        assert_eq!(retry_delay_seconds(60, 7), 3_600);
        assert_eq!(retry_delay_seconds(3_600, 2), 3_600);
    }

    #[test]
    fn pet_position_is_clamped_inside_work_area_including_negative_origins() {
        assert_eq!(clamp_pet_coordinate(900.0, 0.0, 1_000.0, 190.0), 810.0);
        assert_eq!(
            clamp_pet_coordinate(-2_000.0, -1_920.0, 1_920.0, 190.0),
            -1_920.0
        );
        assert_eq!(clamp_pet_coordinate(15.0, 100.0, 80.0, 190.0), 100.0);
        assert_eq!(clamp_pet_coordinate(500.0, -100.0, 1_000.0, 190.0), 500.0);
    }
}
