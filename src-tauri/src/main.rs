#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use codex_app_server::{CodexAppServerClient, CodexLocator, RateLimitSource};
use pace_core::{analyze_snapshot, PaceAnalysis, PaceConfig, QuotaEvent, QuotaSnapshot};
use pace_storage::SnapshotStore;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, State, WindowEvent,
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDocument {
    schema_version: u8,
    codex_version: String,
    source: RateLimitSource,
    captured_at: i64,
    ordinary_usage_allowed: Option<bool>,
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
    quit: MenuItem<tauri::Wry>,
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
    let mut client = match CodexAppServerClient::connect(CodexLocator::default()).await {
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
    let document = make_status(limits.snapshot, version, limits.source, analysis);
    let previous = state
        .current
        .lock()
        .map_err(lock_error)?
        .replace(document.clone());
    update_tray_tooltip(&app, &document, &settings.language);
    notify_status_transition(&app, state, previous.as_ref(), &document).await;
    app.emit("status-updated", &document)
        .map_err(|error| error.to_string())?;
    if let Err(error) = shutdown {
        eprintln!("Codex Pace: App Server shutdown reported an error: {error}");
    }
    if let Ok(mut tracker) = state.notifications.lock() {
        tracker.unavailable = false;
    }
    Ok(document)
}

async fn report_refresh_failure(app: &tauri::AppHandle, state: &AppState) {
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
    analysis: pace_core::SnapshotAnalysis,
) -> StatusDocument {
    StatusDocument {
        schema_version: 1,
        codex_version: version,
        source,
        captured_at: snapshot.captured_at,
        ordinary_usage_allowed: snapshot.ordinary_usage_allowed,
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

fn update_tray_tooltip(app: &tauri::AppHandle, status: &StatusDocument, language: &str) {
    let mut windows: Vec<_> = status.windows.iter().collect();
    windows.sort_by(|left, right| {
        quality_rank(&left.analysis)
            .cmp(&quality_rank(&right.analysis))
            .then_with(|| {
                right
                    .analysis
                    .pace_delta_pp
                    .unwrap_or(f64::NEG_INFINITY)
                    .total_cmp(&left.analysis.pace_delta_pp.unwrap_or(f64::NEG_INFINITY))
            })
            .then_with(|| right.used_percent.total_cmp(&left.used_percent))
            .then_with(|| {
                left.analysis
                    .remaining_duration_seconds
                    .unwrap_or(u64::MAX)
                    .cmp(
                        &right
                            .analysis
                            .remaining_duration_seconds
                            .unwrap_or(u64::MAX),
                    )
            })
    });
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
    for window in windows.into_iter().take(2) {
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
}

fn quality_rank(analysis: &PaceAnalysis) -> u8 {
    match analysis.quality {
        pace_core::DataQuality::Reliable | pace_core::DataQuality::ResetDetected => 0,
        pace_core::DataQuality::InsufficientData => 1,
        pace_core::DataQuality::MissingDuration | pace_core::DataQuality::MissingResetTime => 2,
        pace_core::DataQuality::AnchorUncertain => 3,
        pace_core::DataQuality::BackendChanged => 4,
        pace_core::DataQuality::Stale => 5,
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
            }
        })
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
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
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&open, &refresh_item, &pause, &settings, &about, &quit],
            )?;
            app.manage(TrayControls {
                pause,
                open,
                refresh: refresh_item,
                settings,
                about,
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
            get_history
            ,get_settings, update_settings, get_history_series
        ])
        .run(tauri::generate_context!())
        .expect("Codex Pace failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;
    use pace_core::{QuotaWindow, QuotaWindowKey, WindowSlot};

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
            analysis,
        );
        assert_eq!(status.windows[0].analysis, expected);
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
        let mut settings: AppSettings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings.language, "zh-CN");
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
}
