use serde::{Serialize, Serializer};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaSnapshot {
    pub captured_at: i64,
    pub windows: Vec<QuotaWindow>,
    pub ordinary_usage_allowed: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub key: QuotaWindowKey,
    pub limit_name: Option<String>,
    pub normal_model_slug: Option<String>,
    pub used_percent: f64,
    pub duration_minutes: Option<i64>,
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindowKey {
    pub limit_id: String,
    pub slot: WindowSlot,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum WindowSlot {
    Primary,
    Secondary,
    Other(String),
}

impl Serialize for WindowSlot {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl WindowSlot {
    pub fn from_protocol(value: &str) -> Self {
        match value {
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Other(name) => name,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaceClassification {
    Spare,
    OnTrack,
    Ahead,
    Fast,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableReason {
    InvalidUsage,
    InvalidConfiguration,
    MissingDuration,
    InvalidDuration,
    MissingResetTime,
    ResetInPast,
    InvalidTimestamp,
    FutureWindowStart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataQuality {
    Reliable,
    InsufficientData,
    MissingDuration,
    MissingResetTime,
    AnchorUncertain,
    ResetDetected,
    BackendChanged,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaceAnalysis {
    pub usage_fraction: Option<f64>,
    pub elapsed_fraction: Option<f64>,
    pub remaining_duration_seconds: Option<u64>,
    pub pace_delta_pp: Option<f64>,
    pub pace_ratio: Option<f64>,
    pub sustainable_remaining_ratio: Option<f64>,
    pub projected_total_percent: Option<f64>,
    pub classification: PaceClassification,
    pub unavailable_reason: Option<UnavailableReason>,
    pub quality: DataQuality,
}

#[derive(Clone, Copy, Debug)]
pub struct PaceConfig {
    pub min_elapsed_for_ratio: f64,
    pub stale_after_seconds: u64,
    pub future_clock_skew_seconds: u64,
    pub anchor_tolerance_seconds: u64,
    pub reset_usage_drop_pp: f64,
    pub unchanged_usage_tolerance_pp: f64,
    pub spare_threshold_pp: f64,
    pub on_track_threshold_pp: f64,
    pub ahead_threshold_pp: f64,
}

impl Default for PaceConfig {
    fn default() -> Self {
        Self {
            min_elapsed_for_ratio: 0.02,
            stale_after_seconds: 300,
            future_clock_skew_seconds: 30,
            anchor_tolerance_seconds: 120,
            reset_usage_drop_pp: 20.0,
            unchanged_usage_tolerance_pp: 1.0,
            spare_threshold_pp: -10.0,
            on_track_threshold_pp: 5.0,
            ahead_threshold_pp: 15.0,
        }
    }
}

impl PaceConfig {
    fn is_valid(self) -> bool {
        self.min_elapsed_for_ratio.is_finite()
            && (0.0..=1.0).contains(&self.min_elapsed_for_ratio)
            && self.reset_usage_drop_pp.is_finite()
            && self.reset_usage_drop_pp > 0.0
            && self.reset_usage_drop_pp <= 100.0
            && self.unchanged_usage_tolerance_pp.is_finite()
            && (0.0..=100.0).contains(&self.unchanged_usage_tolerance_pp)
            && self.spare_threshold_pp.is_finite()
            && self.on_track_threshold_pp.is_finite()
            && self.ahead_threshold_pp.is_finite()
            && self.spare_threshold_pp < self.on_track_threshold_pp
            && self.on_track_threshold_pp < self.ahead_threshold_pp
    }
}

pub fn analyze_window(window: &QuotaWindow, now: i64, config: PaceConfig) -> PaceAnalysis {
    let unavailable = |reason| PaceAnalysis {
        usage_fraction: (window.used_percent.is_finite()
            && (0.0..=100.0).contains(&window.used_percent))
        .then(|| window.used_percent / 100.0),
        elapsed_fraction: None,
        remaining_duration_seconds: window
            .resets_at
            .filter(|reset| *reset >= now)
            .map(|reset| reset.saturating_sub(now) as u64),
        pace_delta_pp: None,
        pace_ratio: None,
        sustainable_remaining_ratio: None,
        projected_total_percent: None,
        classification: PaceClassification::Unavailable,
        unavailable_reason: Some(reason),
        quality: DataQuality::InsufficientData,
    };

    if !config.is_valid() {
        return unavailable(UnavailableReason::InvalidConfiguration);
    }
    if !window.used_percent.is_finite() || !(0.0..=100.0).contains(&window.used_percent) {
        return unavailable(UnavailableReason::InvalidUsage);
    }
    let Some(minutes) = window.duration_minutes else {
        let mut result = unavailable(UnavailableReason::MissingDuration);
        result.quality = DataQuality::MissingDuration;
        return result;
    };
    if minutes <= 0 {
        return unavailable(UnavailableReason::InvalidDuration);
    }
    let Some(reset) = window.resets_at else {
        let mut result = unavailable(UnavailableReason::MissingResetTime);
        result.quality = DataQuality::MissingResetTime;
        return result;
    };
    let Some(duration) = minutes.checked_mul(60) else {
        return unavailable(UnavailableReason::InvalidDuration);
    };
    let Some(start) = reset.checked_sub(duration) else {
        return unavailable(UnavailableReason::InvalidTimestamp);
    };
    if reset < now {
        return unavailable(UnavailableReason::ResetInPast);
    }
    if start > now {
        return unavailable(UnavailableReason::FutureWindowStart);
    }

    let usage = window.used_percent / 100.0;
    let elapsed_seconds = (now as i128 - start as i128).clamp(0, duration as i128);
    let elapsed = elapsed_seconds as f64 / duration as f64;
    let delta = window.used_percent - elapsed * 100.0;
    let ratio = (elapsed >= config.min_elapsed_for_ratio).then(|| usage / elapsed);
    let sustainable = (elapsed < 1.0).then(|| (1.0 - usage) / (1.0 - elapsed));
    let projected = ratio.map(|value| value * 100.0);
    let remaining = reset.saturating_sub(now) as u64;
    let finite = |value: f64| value.is_finite().then_some(value);
    PaceAnalysis {
        usage_fraction: Some(usage),
        elapsed_fraction: Some(elapsed),
        remaining_duration_seconds: Some(remaining),
        pace_delta_pp: finite(delta),
        pace_ratio: ratio.and_then(finite),
        sustainable_remaining_ratio: sustainable.and_then(finite),
        projected_total_percent: projected.and_then(finite),
        classification: classify(delta, config),
        unavailable_reason: None,
        quality: DataQuality::Reliable,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaEventKind {
    BucketAppeared,
    BucketDisappeared,
    WindowDurationChanged,
    ResetAnchorChanged,
    QuotaResetDetected,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaEvent {
    pub window_key: QuotaWindowKey,
    pub kind: QuotaEventKind,
    pub detected_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPaceAnalysis {
    pub key: QuotaWindowKey,
    pub analysis: PaceAnalysis,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotAnalysis {
    pub captured_at: i64,
    pub windows: Vec<WindowPaceAnalysis>,
    pub events: Vec<QuotaEvent>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationConnection {
    Connected,
    Reconnecting,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryQuality {
    Reliable,
    Uncertain,
    Stale,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaAvailability {
    Available,
    Blocked,
    Exhausted,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorePetSummary {
    pub selected_window_id: Option<String>,
    pub quality: SummaryQuality,
    pub availability: QuotaAvailability,
    pub classification: Option<PaceClassification>,
    pub reason_code: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationWindow {
    pub window_id: String,
    pub key: QuotaWindowKey,
    pub limit_name: Option<String>,
    pub used_percent: f64,
    pub duration_minutes: Option<i64>,
    pub resets_at: Option<i64>,
    pub analysis: PaceAnalysis,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationEventKind {
    QuotaResetConfirmed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationEvent {
    pub id: String,
    pub window_id: String,
    pub kind: PresentationEventKind,
    pub occurred_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationSnapshotV1 {
    pub schema_version: u8,
    pub stream_id: String,
    pub revision: u64,
    pub captured_at: Option<i64>,
    pub analyzed_at: i64,
    pub monitoring_paused: bool,
    pub refresh_in_progress: bool,
    pub connection: PresentationConnection,
    pub summary: CorePetSummary,
    pub windows: Vec<PresentationWindow>,
    pub events: Vec<PresentationEvent>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentationMetadata {
    pub stream_id: String,
    pub revision: u64,
    pub monitoring_paused: bool,
    pub refresh_in_progress: bool,
    pub connection: PresentationConnection,
}

/// Build the versioned, read-only presentation contract from the same core
/// snapshot analysis consumed by the CLI and desktop status view.
pub fn build_presentation_snapshot(
    snapshot: Option<&QuotaSnapshot>,
    analysis: Option<&SnapshotAnalysis>,
    analyzed_at: i64,
    config: PaceConfig,
    metadata: PresentationMetadata,
) -> PresentationSnapshotV1 {
    let captured_at = snapshot.map(|value| value.captured_at);
    let analysis_matches = snapshot.zip(analysis).is_some_and(|(snapshot, analysis)| {
        snapshot.captured_at == analysis.captured_at
            && snapshot.windows.len() == analysis.windows.len()
            && snapshot
                .windows
                .iter()
                .zip(&analysis.windows)
                .all(|(window, result)| window.key == result.key)
    });

    let windows = if analysis_matches {
        let (snapshot, analysis) = snapshot.zip(analysis).expect("checked above");
        snapshot
            .windows
            .iter()
            .zip(&analysis.windows)
            .map(|(window, result)| PresentationWindow {
                window_id: presentation_window_id(&window.key),
                key: window.key.clone(),
                limit_name: window.limit_name.clone(),
                used_percent: window.used_percent,
                duration_minutes: window.duration_minutes,
                resets_at: window.resets_at,
                analysis: result.analysis.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let summary = summarize_presentation(
        snapshot,
        analysis_matches,
        &windows,
        analyzed_at,
        config,
        metadata.connection,
    );
    let events = if analysis_matches && metadata.connection == PresentationConnection::Connected {
        analysis
            .into_iter()
            .flat_map(|analysis| &analysis.events)
            .filter(|event| event.kind == QuotaEventKind::QuotaResetDetected)
            .map(|event| {
                let window_id = presentation_window_id(&event.window_key);
                PresentationEvent {
                    id: format!("reset:{window_id}:{}", event.detected_at),
                    window_id,
                    kind: PresentationEventKind::QuotaResetConfirmed,
                    occurred_at: event.detected_at,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    PresentationSnapshotV1 {
        schema_version: 1,
        stream_id: metadata.stream_id,
        revision: metadata.revision,
        captured_at,
        analyzed_at,
        monitoring_paused: metadata.monitoring_paused,
        refresh_in_progress: metadata.refresh_in_progress,
        connection: metadata.connection,
        summary,
        windows,
        events,
    }
}

/// Encode a window key without relying on display names or ambiguous delimiters.
pub fn presentation_window_id(key: &QuotaWindowKey) -> String {
    format!(
        "{}:{}:{}",
        key.limit_id.len(),
        key.limit_id,
        key.slot.as_str()
    )
}

fn summarize_presentation(
    snapshot: Option<&QuotaSnapshot>,
    analysis_matches: bool,
    windows: &[PresentationWindow],
    analyzed_at: i64,
    config: PaceConfig,
    connection: PresentationConnection,
) -> CorePetSummary {
    let unavailable = |reason: &str| CorePetSummary {
        selected_window_id: None,
        quality: SummaryQuality::Unavailable,
        availability: QuotaAvailability::Unknown,
        classification: None,
        reason_code: reason.to_owned(),
    };

    if connection != PresentationConnection::Connected {
        return unavailable(match connection {
            PresentationConnection::Reconnecting => "connection_reconnecting",
            PresentationConnection::Unavailable => "connection_unavailable",
            PresentationConnection::Connected => unreachable!(),
        });
    }
    let Some(snapshot) = snapshot else {
        return unavailable("no_snapshot");
    };
    if !analysis_matches {
        return CorePetSummary {
            quality: SummaryQuality::Uncertain,
            reason_code: "analysis_mismatch".to_owned(),
            ..unavailable("analysis_mismatch")
        };
    }
    if analyzed_at as i128 - snapshot.captured_at as i128 > config.stale_after_seconds as i128
        || windows
            .iter()
            .any(|window| window.analysis.quality == DataQuality::Stale)
    {
        return CorePetSummary {
            quality: SummaryQuality::Stale,
            reason_code: "snapshot_stale".to_owned(),
            ..unavailable("snapshot_stale")
        };
    }
    if snapshot.ordinary_usage_allowed == Some(false) {
        return CorePetSummary {
            selected_window_id: None,
            quality: SummaryQuality::Reliable,
            availability: QuotaAvailability::Blocked,
            classification: None,
            reason_code: "ordinary_usage_blocked".to_owned(),
        };
    }
    if windows.is_empty() {
        return unavailable("no_quota_windows");
    }
    if windows.iter().any(|window| {
        !matches!(
            window.analysis.quality,
            DataQuality::Reliable | DataQuality::ResetDetected
        ) || window.analysis.unavailable_reason.is_some()
    }) {
        return CorePetSummary {
            quality: SummaryQuality::Uncertain,
            reason_code: "window_quality_uncertain".to_owned(),
            ..unavailable("window_quality_uncertain")
        };
    }

    let Some(selected) = rank_presentation_windows(windows).into_iter().next() else {
        return unavailable("no_quota_windows");
    };
    let (availability, reason_code) = if selected.used_percent >= 100.0 {
        (QuotaAvailability::Exhausted, "selected_window_exhausted")
    } else {
        (QuotaAvailability::Available, "selected_window_available")
    };

    CorePetSummary {
        selected_window_id: Some(selected.window_id.clone()),
        quality: SummaryQuality::Reliable,
        availability,
        classification: (selected.analysis.classification != PaceClassification::Unavailable)
            .then_some(selected.analysis.classification),
        reason_code: reason_code.to_owned(),
    }
}

pub fn rank_presentation_windows(windows: &[PresentationWindow]) -> Vec<&PresentationWindow> {
    let mut ranked: Vec<_> = windows.iter().collect();
    ranked.sort_by(|left, right| presentation_rank(left, right));
    ranked
}

fn presentation_rank(left: &PresentationWindow, right: &PresentationWindow) -> std::cmp::Ordering {
    let reliable = |window: &PresentationWindow| {
        matches!(
            window.analysis.quality,
            DataQuality::Reliable | DataQuality::ResetDetected
        ) && window.analysis.unavailable_reason.is_none()
    };
    let exhausted = |window: &PresentationWindow| {
        reliable(window) && window.used_percent.is_finite() && window.used_percent >= 100.0
    };
    let usage = |window: &PresentationWindow| {
        if window.used_percent.is_finite() && (0.0..=100.0).contains(&window.used_percent) {
            window.used_percent
        } else {
            f64::NEG_INFINITY
        }
    };
    let class_rank = |classification| match classification {
        PaceClassification::Fast => 4,
        PaceClassification::Ahead => 3,
        PaceClassification::OnTrack => 2,
        PaceClassification::Spare => 1,
        PaceClassification::Unavailable => 0,
    };
    reliable(right)
        .cmp(&reliable(left))
        .then_with(|| exhausted(right).cmp(&exhausted(left)))
        .then_with(|| {
            class_rank(right.analysis.classification).cmp(&class_rank(left.analysis.classification))
        })
        .then_with(|| {
            right
                .analysis
                .pace_delta_pp
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&left.analysis.pace_delta_pp.unwrap_or(f64::NEG_INFINITY))
        })
        .then_with(|| usage(right).total_cmp(&usage(left)))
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
        .then_with(|| left.key.cmp(&right.key))
}

/// Analyze one observation against earlier snapshots. The history is borrowed and never persisted.
/// Out-of-order and duplicate snapshots are ignored for comparison.
pub fn analyze_snapshot(
    current: &QuotaSnapshot,
    history: &[QuotaSnapshot],
    now: i64,
    config: PaceConfig,
) -> SnapshotAnalysis {
    if !config.is_valid() {
        return SnapshotAnalysis {
            captured_at: current.captured_at,
            windows: current
                .windows
                .iter()
                .map(|window| WindowPaceAnalysis {
                    key: window.key.clone(),
                    analysis: analyze_window(window, now, config),
                })
                .collect(),
            events: Vec::new(),
        };
    }
    let mut earlier: Vec<_> = history
        .iter()
        .filter(|snapshot| snapshot.captured_at < current.captured_at)
        .collect();
    earlier.sort_by_key(|snapshot| snapshot.captured_at);
    earlier.dedup_by_key(|snapshot| snapshot.captured_at);

    let current_keys: std::collections::BTreeSet<_> = current
        .windows
        .iter()
        .map(|window| window.key.clone())
        .collect();
    let previous = earlier.last().copied();
    let previous_keys: std::collections::BTreeSet<_> = previous
        .map(|snapshot| {
            snapshot
                .windows
                .iter()
                .map(|window| window.key.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut events = Vec::new();

    if previous.is_some() {
        for key in current_keys.difference(&previous_keys) {
            events.push(QuotaEvent {
                window_key: key.clone(),
                kind: QuotaEventKind::BucketAppeared,
                detected_at: current.captured_at,
            });
        }
    }
    if previous.is_some() {
        for key in previous_keys.difference(&current_keys) {
            events.push(QuotaEvent {
                window_key: key.clone(),
                kind: QuotaEventKind::BucketDisappeared,
                detected_at: current.captured_at,
            });
        }
    }

    let stale = is_stale(current.captured_at, now, config);
    let mut windows = Vec::with_capacity(current.windows.len());
    for window in &current.windows {
        let previous_window = previous.and_then(|snapshot| find_window(snapshot, &window.key));
        let appeared = !earlier.is_empty() && previous_window.is_none();
        let duration_changed =
            previous_window.is_some_and(|prior| prior.duration_minutes != window.duration_minutes);
        if duration_changed {
            events.push(QuotaEvent {
                window_key: window.key.clone(),
                kind: QuotaEventKind::WindowDurationChanged,
                detected_at: current.captured_at,
            });
        }

        let history_for_window: Vec<_> = earlier
            .iter()
            .filter_map(|snapshot| {
                find_window(snapshot, &window.key).map(|prior| (*snapshot, prior))
            })
            .collect();
        let sliding_anchor =
            is_sliding_anchor(window, current.captured_at, &history_for_window, config);
        let reset_detected =
            previous_window.is_some_and(|prior| probable_reset(prior, window, config));
        let reset_anchor_changed =
            previous
                .zip(previous_window)
                .is_some_and(|(snapshot, prior)| {
                    anchor_changed(
                        prior,
                        snapshot.captured_at,
                        window,
                        current.captured_at,
                        config,
                        reset_detected,
                    )
                });

        if reset_detected {
            events.push(QuotaEvent {
                window_key: window.key.clone(),
                kind: QuotaEventKind::QuotaResetDetected,
                detected_at: current.captured_at,
            });
        } else if reset_anchor_changed {
            events.push(QuotaEvent {
                window_key: window.key.clone(),
                kind: QuotaEventKind::ResetAnchorChanged,
                detected_at: current.captured_at,
            });
        }

        let mut analysis = analyze_window(window, now, config);
        let backend_changed = appeared
            || duration_changed
            || reset_anchor_changed
            || events
                .iter()
                .any(|event| event.kind == QuotaEventKind::BucketDisappeared);
        analysis.quality = if stale {
            DataQuality::Stale
        } else if analysis.unavailable_reason.is_some() {
            analysis.quality
        } else if sliding_anchor {
            DataQuality::AnchorUncertain
        } else if backend_changed {
            DataQuality::BackendChanged
        } else if reset_detected {
            DataQuality::ResetDetected
        } else {
            analysis.quality
        };

        if matches!(
            analysis.quality,
            DataQuality::Stale | DataQuality::AnchorUncertain | DataQuality::BackendChanged
        ) {
            suppress_pace(&mut analysis);
        }
        windows.push(WindowPaceAnalysis {
            key: window.key.clone(),
            analysis,
        });
    }

    events.sort_by(|left, right| {
        left.window_key
            .cmp(&right.window_key)
            .then(left.kind.cmp(&right.kind))
    });
    SnapshotAnalysis {
        captured_at: current.captured_at,
        windows,
        events,
    }
}

fn find_window<'a>(snapshot: &'a QuotaSnapshot, key: &QuotaWindowKey) -> Option<&'a QuotaWindow> {
    snapshot.windows.iter().find(|window| &window.key == key)
}

fn is_stale(captured_at: i64, now: i64, config: PaceConfig) -> bool {
    let age = now as i128 - captured_at as i128;
    age > config.stale_after_seconds as i128 || age < -(config.future_clock_skew_seconds as i128)
}

fn is_sliding_anchor(
    current: &QuotaWindow,
    captured_at: i64,
    earlier: &[(&QuotaSnapshot, &QuotaWindow)],
    config: PaceConfig,
) -> bool {
    if earlier.len() < 2 {
        return false;
    }
    let first = earlier[earlier.len() - 2];
    let second = earlier[earlier.len() - 1];
    if [first.1, second.1, current]
        .iter()
        .any(|window| window.duration_minutes != current.duration_minutes)
    {
        return false;
    }
    let usages = [
        first.1.used_percent,
        second.1.used_percent,
        current.used_percent,
    ];
    let all_zero = usages
        .iter()
        .all(|usage| usage.abs() <= config.unchanged_usage_tolerance_pp);
    let unchanged = usages
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), value| {
            (min.min(*value), max.max(*value))
        });
    if !all_zero && unchanged.1 - unchanged.0 > config.unchanged_usage_tolerance_pp {
        return false;
    }
    let current_point = (captured_at, current);
    [
        (first.0.captured_at, first.1),
        (second.0.captured_at, second.1),
        current_point,
    ]
    .windows(2)
    .all(|pair| reset_tracks_time(pair[0], pair[1], config.anchor_tolerance_seconds))
}

fn reset_tracks_time(
    before: (i64, &QuotaWindow),
    after: (i64, &QuotaWindow),
    tolerance: u64,
) -> bool {
    let Some(before_reset) = before.1.resets_at else {
        return false;
    };
    let Some(after_reset) = after.1.resets_at else {
        return false;
    };
    let sample_delta = after.0 as i128 - before.0 as i128;
    let reset_delta = after_reset as i128 - before_reset as i128;
    // An unchanged reset timestamp must never count as tracking elapsed time.
    // With frequent polling, the tolerance can exceed the sample interval and
    // otherwise make a fixed reset look like a sliding window.
    sample_delta > 0 && reset_delta > 0 && (sample_delta - reset_delta).abs() <= tolerance as i128
}

fn probable_reset(previous: &QuotaWindow, current: &QuotaWindow, config: PaceConfig) -> bool {
    let usage_drop = previous.used_percent - current.used_percent >= config.reset_usage_drop_pp;
    let duration = current
        .duration_minutes
        .and_then(|minutes| minutes.checked_mul(60));
    let reset_advanced = previous
        .resets_at
        .zip(current.resets_at)
        .zip(duration)
        .is_some_and(|((old, new), duration)| {
            new > old
                && ((new as i128 - old as i128) - duration as i128).abs()
                    <= config.anchor_tolerance_seconds as i128
        });
    usage_drop || reset_advanced
}

fn anchor_changed(
    previous: &QuotaWindow,
    previous_captured_at: i64,
    current: &QuotaWindow,
    current_captured_at: i64,
    config: PaceConfig,
    reset_detected: bool,
) -> bool {
    if reset_detected {
        return false;
    }
    let (Some(old_reset), Some(new_reset)) = (previous.resets_at, current.resets_at) else {
        return false;
    };
    let reset_delta = new_reset as i128 - old_reset as i128;
    if reset_delta.abs() <= config.anchor_tolerance_seconds as i128 {
        return false;
    }
    let sample_delta = current_captured_at as i128 - previous_captured_at as i128;
    if sample_delta > 0
        && (sample_delta - reset_delta).abs() <= config.anchor_tolerance_seconds as i128
    {
        return false; // A single matching interval is only a candidate; require repeated samples.
    }
    true
}

fn suppress_pace(analysis: &mut PaceAnalysis) {
    analysis.pace_delta_pp = None;
    analysis.pace_ratio = None;
    analysis.sustainable_remaining_ratio = None;
    analysis.projected_total_percent = None;
    analysis.classification = PaceClassification::Unavailable;
}

fn classify(delta: f64, config: PaceConfig) -> PaceClassification {
    if delta < config.spare_threshold_pp {
        PaceClassification::Spare
    } else if delta <= config.on_track_threshold_pp {
        PaceClassification::OnTrack
    } else if delta <= config.ahead_threshold_pp {
        PaceClassification::Ahead
    } else {
        PaceClassification::Fast
    }
}

pub fn format_duration(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

pub fn remaining_duration(analysis: &PaceAnalysis) -> Option<Duration> {
    analysis.remaining_duration_seconds.map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(used: f64, duration: i64, now: i64) -> QuotaWindow {
        QuotaWindow {
            key: QuotaWindowKey {
                limit_id: "codex".into(),
                slot: WindowSlot::Primary,
            },
            limit_name: None,
            normal_model_slug: None,
            used_percent: used,
            duration_minutes: Some(duration),
            resets_at: Some(now + duration * 30),
        }
    }

    fn keyed_window(id: &str, slot: &str, used: f64, duration: i64, reset: i64) -> QuotaWindow {
        QuotaWindow {
            key: QuotaWindowKey {
                limit_id: id.into(),
                slot: WindowSlot::from_protocol(slot),
            },
            limit_name: None,
            normal_model_slug: None,
            used_percent: used,
            duration_minutes: Some(duration),
            resets_at: Some(reset),
        }
    }

    fn snapshot(at: i64, windows: Vec<QuotaWindow>) -> QuotaSnapshot {
        QuotaSnapshot {
            captured_at: at,
            windows,
            ordinary_usage_allowed: None,
        }
    }

    #[test]
    fn computes_exact_ahead_and_behind_pace() {
        let now = 10_000;
        assert_eq!(
            analyze_window(&window(50.0, 100, now), now, PaceConfig::default()).pace_delta_pp,
            Some(0.0)
        );
        let ahead = analyze_window(&window(60.0, 100, now), now, PaceConfig::default());
        assert!((ahead.pace_delta_pp.unwrap() - 10.0).abs() < 1e-10);
        assert_eq!(ahead.pace_ratio, Some(1.2));
        let behind = analyze_window(&window(20.0, 100, now), now, PaceConfig::default());
        assert_eq!(behind.classification, PaceClassification::Spare);
    }

    #[test]
    fn computes_all_documented_pace_metrics_for_sixty_one_over_forty_three() {
        let now = 50_000;
        let mut window = window(61.0, 100, now);
        window.resets_at = Some(now + 3_420); // 57% of this window remains.
        let analysis = analyze_window(&window, now, PaceConfig::default());
        assert!((analysis.elapsed_fraction.unwrap() - 0.43).abs() < 1e-12);
        assert!((analysis.pace_delta_pp.unwrap() - 18.0).abs() < 1e-10);
        assert!((analysis.pace_ratio.unwrap() - 61.0 / 43.0).abs() < 1e-12);
        assert!((analysis.sustainable_remaining_ratio.unwrap() - 39.0 / 57.0).abs() < 1e-12);
        assert!((analysis.projected_total_percent.unwrap() - 61.0 / 43.0 * 100.0).abs() < 1e-10);
        assert_eq!(analysis.remaining_duration_seconds, Some(3_420));
    }

    #[test]
    fn classification_thresholds_match_the_architecture() {
        let now = 10_000;
        for (usage, expected) in [
            (39.0, PaceClassification::Spare),
            (40.0, PaceClassification::OnTrack),
            (55.0, PaceClassification::OnTrack),
            (56.0, PaceClassification::Ahead),
            (65.0, PaceClassification::Ahead),
            (66.0, PaceClassification::Fast),
        ] {
            assert_eq!(
                analyze_window(&window(usage, 100, now), now, PaceConfig::default()).classification,
                expected
            );
        }
    }

    #[test]
    fn configured_classification_thresholds_are_applied_and_validated() {
        let now = 10_000;
        let config = PaceConfig {
            on_track_threshold_pp: 8.0,
            ahead_threshold_pp: 24.0,
            ..PaceConfig::default()
        };
        let mut value = window(0.0, 100, now);
        value.resets_at = Some(now + 6_000);
        assert_eq!(
            analyze_window(&value, now, config).classification,
            PaceClassification::OnTrack
        );
        let invalid = PaceConfig {
            ahead_threshold_pp: 4.0,
            ..config
        };
        assert_eq!(
            analyze_window(&value, now, invalid).unavailable_reason,
            Some(UnavailableReason::InvalidConfiguration)
        );
    }

    #[test]
    fn handles_zero_full_start_end_and_future_or_past_boundaries() {
        let now = 10_000;
        assert_eq!(
            analyze_window(&window(0.0, 100, now), now, PaceConfig::default()).pace_ratio,
            Some(0.0)
        );
        let full = analyze_window(&window(100.0, 100, now), now, PaceConfig::default());
        assert_eq!(full.sustainable_remaining_ratio, Some(0.0));
        assert_eq!(full.classification, PaceClassification::Fast);
        assert_eq!(full.projected_total_percent, Some(200.0));
        let mut ended = window(100.0, 100, now);
        ended.resets_at = Some(now);
        let ended = analyze_window(&ended, now, PaceConfig::default());
        assert_eq!(ended.elapsed_fraction, Some(1.0));
        assert_eq!(ended.remaining_duration_seconds, Some(0));
        assert_eq!(ended.sustainable_remaining_ratio, None);
        let mut start = window(5.0, 100, now);
        start.resets_at = Some(now + 6_000);
        assert_eq!(
            analyze_window(&start, now, PaceConfig::default()).pace_ratio,
            None
        );
        let mut future = start.clone();
        future.resets_at = Some(now + 6_001);
        assert_eq!(
            analyze_window(&future, now, PaceConfig::default()).unavailable_reason,
            Some(UnavailableReason::FutureWindowStart)
        );
        let mut past = start;
        past.resets_at = Some(now - 1);
        assert_eq!(
            analyze_window(&past, now, PaceConfig::default()).unavailable_reason,
            Some(UnavailableReason::ResetInPast)
        );
    }

    #[test]
    fn missing_and_invalid_inputs_are_unavailable_not_zero() {
        let now = 10_000;
        let mut value = window(20.0, 100, now);
        value.duration_minutes = None;
        let missing_duration = analyze_window(&value, now, PaceConfig::default());
        assert_eq!(
            missing_duration.unavailable_reason,
            Some(UnavailableReason::MissingDuration)
        );
        assert_eq!(missing_duration.remaining_duration_seconds, Some(3_000));
        let mut value = window(20.0, 100, now);
        value.resets_at = None;
        assert_eq!(
            analyze_window(&value, now, PaceConfig::default()).unavailable_reason,
            Some(UnavailableReason::MissingResetTime)
        );
        let value = window(101.0, 100, now);
        assert_eq!(
            analyze_window(&value, now, PaceConfig::default()).unavailable_reason,
            Some(UnavailableReason::InvalidUsage)
        );
        let mut value = window(20.0, 100, now);
        value.duration_minutes = Some(0);
        assert_eq!(
            analyze_window(&value, now, PaceConfig::default()).unavailable_reason,
            Some(UnavailableReason::InvalidDuration)
        );
    }

    #[test]
    fn first_observation_is_usable_and_out_of_order_history_is_ignored() {
        let current = snapshot(
            5_000,
            vec![keyed_window("codex", "primary", 50.0, 100, 8_000)],
        );
        let future = snapshot(
            6_000,
            vec![keyed_window("codex", "primary", 20.0, 100, 9_000)],
        );
        let analysis = analyze_snapshot(&current, &[future], 5_000, PaceConfig::default());
        assert!(analysis.events.is_empty());
        assert_eq!(analysis.windows[0].analysis.quality, DataQuality::Reliable);
        assert!(analysis.windows[0].analysis.pace_delta_pp.is_some());
    }

    #[test]
    fn repeated_sliding_reset_anchor_is_uncertain_but_one_interval_is_not_enough() {
        let duration = 100;
        let history = [1_000, 1_060].map(|at| {
            snapshot(
                at,
                vec![keyed_window(
                    "codex",
                    "primary",
                    0.0,
                    duration,
                    at + duration * 60,
                )],
            )
        });
        let current = snapshot(
            1_120,
            vec![keyed_window("codex", "primary", 0.0, duration, 7_120)],
        );
        let analysis = analyze_snapshot(&current, &history, 1_120, PaceConfig::default());
        assert_eq!(
            analysis.windows[0].analysis.quality,
            DataQuality::AnchorUncertain
        );
        assert_eq!(analysis.windows[0].analysis.pace_delta_pp, None);
        assert_eq!(analysis.windows[0].analysis.elapsed_fraction, Some(0.0));
        assert_eq!(
            analysis.windows[0].analysis.remaining_duration_seconds,
            Some(6_000)
        );

        let one_interval = analyze_snapshot(&current, &history[1..], 1_120, PaceConfig::default());
        assert_eq!(
            one_interval.windows[0].analysis.quality,
            DataQuality::Reliable
        );
    }

    #[test]
    fn bucket_appearance_disappearance_and_duration_changes_are_reported() {
        let previous = snapshot(
            5_000,
            vec![
                keyed_window("codex", "primary", 50.0, 100, 8_000),
                keyed_window("codex", "secondary", 10.0, 100, 8_000),
            ],
        );
        let appeared = snapshot(
            5_060,
            vec![
                keyed_window("codex", "primary", 50.0, 100, 8_000),
                keyed_window("codex", "secondary", 10.0, 100, 8_000),
                keyed_window("extra", "primary", 10.0, 100, 8_060),
            ],
        );
        let analysis = analyze_snapshot(
            &appeared,
            std::slice::from_ref(&previous),
            5_060,
            PaceConfig::default(),
        );
        assert_eq!(
            analysis
                .events
                .iter()
                .filter(|event| event.kind == QuotaEventKind::BucketAppeared)
                .count(),
            1
        );
        assert_eq!(
            analysis
                .windows
                .iter()
                .find(|window| window.key.limit_id == "extra")
                .unwrap()
                .analysis
                .quality,
            DataQuality::BackendChanged
        );

        let duration_changed = snapshot(
            5_060,
            vec![keyed_window("codex", "primary", 50.0, 120, 8_000)],
        );
        let changed = analyze_snapshot(
            &duration_changed,
            std::slice::from_ref(&previous),
            5_060,
            PaceConfig::default(),
        );
        assert_eq!(
            changed
                .events
                .iter()
                .filter(|event| event.kind == QuotaEventKind::BucketDisappeared)
                .count(),
            1
        );
        assert!(changed
            .events
            .iter()
            .any(|event| event.kind == QuotaEventKind::WindowDurationChanged));
        assert_eq!(
            changed.windows[0].analysis.quality,
            DataQuality::BackendChanged
        );
        assert_eq!(changed.windows[0].analysis.pace_delta_pp, None);
    }

    #[test]
    fn reset_event_stale_samples_and_anchor_changes_have_distinct_quality() {
        let prior = snapshot(
            10_000,
            vec![keyed_window("codex", "primary", 70.0, 100, 10_100)],
        );
        let reset = snapshot(
            10_100,
            vec![keyed_window("codex", "primary", 5.0, 100, 16_100)],
        );
        let reset_analysis = analyze_snapshot(
            &reset,
            std::slice::from_ref(&prior),
            10_100,
            PaceConfig::default(),
        );
        assert_eq!(
            reset_analysis.windows[0].analysis.quality,
            DataQuality::ResetDetected
        );
        assert!(reset_analysis
            .events
            .iter()
            .any(|event| event.kind == QuotaEventKind::QuotaResetDetected));

        let changed_anchor = snapshot(
            5_060,
            vec![keyed_window("codex", "primary", 20.0, 100, 8_600)],
        );
        let anchor = analyze_snapshot(
            &changed_anchor,
            &[snapshot(
                5_000,
                vec![keyed_window("codex", "primary", 20.0, 100, 8_000)],
            )],
            5_060,
            PaceConfig::default(),
        );
        assert_eq!(
            anchor.windows[0].analysis.quality,
            DataQuality::BackendChanged
        );
        assert!(anchor
            .events
            .iter()
            .any(|event| event.kind == QuotaEventKind::ResetAnchorChanged));

        let stale = analyze_snapshot(
            &snapshot(
                4_000,
                vec![keyed_window("codex", "primary", 50.0, 100, 8_000)],
            ),
            &[],
            5_000,
            PaceConfig::default(),
        );
        assert_eq!(stale.windows[0].analysis.quality, DataQuality::Stale);
        assert_eq!(stale.windows[0].analysis.pace_delta_pp, None);
        assert_eq!(stale.windows[0].analysis.elapsed_fraction, Some(0.5));
    }

    #[test]
    fn future_snapshot_after_clock_moves_backward_is_marked_stale() {
        let future = snapshot(
            5_031,
            vec![keyed_window("codex", "primary", 40.0, 100, 8_031)],
        );
        let analysis = analyze_snapshot(&future, &[], 5_000, PaceConfig::default());
        assert_eq!(analysis.windows[0].analysis.quality, DataQuality::Stale);
        assert_eq!(analysis.windows[0].analysis.pace_delta_pp, None);
        assert!((analysis.windows[0].analysis.elapsed_fraction.unwrap() - 0.4948).abs() < 0.0001);
    }

    #[test]
    fn invalid_usage_does_not_put_nan_into_serialized_analysis() {
        let result = analyze_window(
            &window(f64::NAN, 100, 10_000),
            10_000,
            PaceConfig::default(),
        );
        assert_eq!(result.usage_fraction, None);
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("\"usageFraction\":null"));
    }

    #[test]
    fn invalid_configuration_is_reported_without_non_finite_metrics() {
        let config = PaceConfig {
            min_elapsed_for_ratio: f64::NAN,
            ..PaceConfig::default()
        };
        let result = analyze_window(&window(50.0, 100, 10_000), 10_000, config);
        assert_eq!(
            result.unavailable_reason,
            Some(UnavailableReason::InvalidConfiguration)
        );
        let json = serde_json::to_string(&result).unwrap();
        assert!(!json.contains("NaN"));
        assert!(json.contains("\"paceRatio\":null"));
    }

    fn presentation(
        current: Option<&QuotaSnapshot>,
        history: &[QuotaSnapshot],
        now: i64,
        connection: PresentationConnection,
    ) -> PresentationSnapshotV1 {
        let analysis =
            current.map(|snapshot| analyze_snapshot(snapshot, history, now, PaceConfig::default()));
        build_presentation_snapshot(
            current,
            analysis.as_ref(),
            now,
            PaceConfig::default(),
            PresentationMetadata {
                stream_id: "test-stream".into(),
                revision: 7,
                monitoring_paused: true,
                refresh_in_progress: false,
                connection,
            },
        )
    }

    #[test]
    fn presentation_contract_selects_the_most_constrained_reliable_window() {
        let now = 10_000;
        let current = snapshot(
            now,
            vec![
                keyed_window("zeta", "secondary", 80.0, 100, 13_000),
                keyed_window("alpha", "primary", 100.0, 100, 13_000),
                keyed_window("beta", "other", 40.0, 100, 13_000),
            ],
        );
        let result = presentation(Some(&current), &[], now, PresentationConnection::Connected);

        assert_eq!(result.schema_version, 1);
        assert_eq!(result.stream_id, "test-stream");
        assert_eq!(result.revision, 7);
        assert!(result.monitoring_paused);
        assert!(!result.refresh_in_progress);
        assert_eq!(result.windows.len(), 3);
        assert_eq!(result.summary.quality, SummaryQuality::Reliable);
        assert_eq!(result.summary.availability, QuotaAvailability::Exhausted);
        assert_eq!(
            result.summary.classification,
            Some(PaceClassification::Fast)
        );
        assert_eq!(result.summary.reason_code, "selected_window_exhausted");
        assert_eq!(
            result.summary.selected_window_id.as_deref(),
            Some(presentation_window_id(&current.windows[1].key).as_str())
        );
        let shared_analysis = analyze_snapshot(&current, &[], now, PaceConfig::default());
        for (view, core) in result.windows.iter().zip(shared_analysis.windows) {
            assert_eq!(view.key, core.key);
            assert_eq!(view.analysis, core.analysis);
        }
    }

    #[test]
    fn presentation_does_not_infer_blocking_from_missing_optional_permission() {
        let now = 10_000;
        let current = snapshot(
            now,
            vec![keyed_window("codex", "primary", 20.0, 100, 13_000)],
        );
        let result = presentation(Some(&current), &[], now, PresentationConnection::Connected);
        assert_eq!(result.summary.availability, QuotaAvailability::Available);
        assert_eq!(result.summary.quality, SummaryQuality::Reliable);

        let mut blocked = current;
        blocked.ordinary_usage_allowed = Some(false);
        let result = presentation(Some(&blocked), &[], now, PresentationConnection::Connected);
        assert_eq!(result.summary.availability, QuotaAvailability::Blocked);
        assert_eq!(result.summary.reason_code, "ordinary_usage_blocked");

        let mut no_windows = snapshot(now, vec![]);
        no_windows.ordinary_usage_allowed = Some(false);
        let result = presentation(
            Some(&no_windows),
            &[],
            now,
            PresentationConnection::Connected,
        );
        assert_eq!(result.summary.availability, QuotaAvailability::Blocked);
        assert_eq!(result.summary.quality, SummaryQuality::Reliable);
    }

    #[test]
    fn presentation_quality_prevents_uncertain_or_stale_data_from_driving_pet_state() {
        let now = 10_000;
        let current = snapshot(
            now,
            vec![
                keyed_window("good", "primary", 10.0, 100, 13_000),
                QuotaWindow {
                    resets_at: None,
                    ..keyed_window("unknown", "secondary", 10.0, 100, 13_000)
                },
            ],
        );
        let result = presentation(Some(&current), &[], now, PresentationConnection::Connected);
        assert_eq!(result.summary.quality, SummaryQuality::Uncertain);
        assert_eq!(result.summary.classification, None);
        assert_eq!(result.summary.availability, QuotaAvailability::Unknown);
        assert_eq!(result.summary.selected_window_id, None);

        let stale = snapshot(
            now - 1_000,
            vec![keyed_window("codex", "primary", 10.0, 100, 13_000)],
        );
        let result = presentation(Some(&stale), &[], now, PresentationConnection::Connected);
        assert_eq!(result.summary.quality, SummaryQuality::Stale);
        assert_eq!(result.summary.availability, QuotaAvailability::Unknown);
    }

    #[test]
    fn presentation_connection_and_empty_snapshot_are_unavailable() {
        let now = 10_000;
        for connection in [
            PresentationConnection::Unavailable,
            PresentationConnection::Reconnecting,
        ] {
            let result = presentation(None, &[], now, connection);
            assert_eq!(result.summary.quality, SummaryQuality::Unavailable);
            assert_eq!(result.summary.availability, QuotaAvailability::Unknown);
            assert_eq!(result.summary.classification, None);
        }

        let empty = snapshot(now, vec![]);
        let result = presentation(Some(&empty), &[], now, PresentationConnection::Connected);
        assert_eq!(result.summary.reason_code, "no_quota_windows");
        assert_eq!(result.summary.quality, SummaryQuality::Unavailable);
    }

    #[test]
    fn presentation_reset_events_have_stable_window_scoped_ids() {
        let prior = snapshot(
            10_000,
            vec![keyed_window("codex", "primary", 70.0, 100, 10_100)],
        );
        let current = snapshot(
            10_100,
            vec![keyed_window("codex", "primary", 5.0, 100, 16_100)],
        );
        let result = presentation(
            Some(&current),
            std::slice::from_ref(&prior),
            10_100,
            PresentationConnection::Connected,
        );
        assert_eq!(result.events.len(), 1);
        assert_eq!(
            result.events[0].kind,
            PresentationEventKind::QuotaResetConfirmed
        );
        assert_eq!(result.events[0].occurred_at, 10_100);
        assert_eq!(result.events[0].id, "reset:5:codex:primary:10100");

        let disconnected = build_presentation_snapshot(
            Some(&current),
            Some(&analyze_snapshot(
                &current,
                std::slice::from_ref(&prior),
                10_100,
                PaceConfig::default(),
            )),
            10_101,
            PaceConfig::default(),
            PresentationMetadata {
                stream_id: "test-stream".into(),
                revision: 8,
                monitoring_paused: false,
                refresh_in_progress: true,
                connection: PresentationConnection::Reconnecting,
            },
        );
        assert!(disconnected.events.is_empty());
    }

    #[test]
    fn presentation_window_keys_are_unambiguous_and_json_is_stable() {
        let a = QuotaWindowKey {
            limit_id: "a:b".into(),
            slot: WindowSlot::Other("c".into()),
        };
        let b = QuotaWindowKey {
            limit_id: "a".into(),
            slot: WindowSlot::Other("b:c".into()),
        };
        assert_ne!(presentation_window_id(&a), presentation_window_id(&b));

        let value = presentation(None, &[], 10_000, PresentationConnection::Unavailable);
        let json = serde_json::to_value(value).unwrap();
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["connection"], "unavailable");
        assert_eq!(json["monitoringPaused"], true);
        assert_eq!(json["summary"]["quality"], "unavailable");
        assert!(json["capturedAt"].is_null());
        assert!(json["windows"].as_array().unwrap().is_empty());
    }
}
