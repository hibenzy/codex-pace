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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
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
    MissingDuration,
    InvalidDuration,
    MissingResetTime,
    ResetInPast,
    InvalidTimestamp,
    FutureWindowStart,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaceAnalysis {
    pub usage_fraction: f64,
    pub elapsed_fraction: Option<f64>,
    pub remaining_duration_seconds: Option<u64>,
    pub pace_delta_pp: Option<f64>,
    pub pace_ratio: Option<f64>,
    pub sustainable_remaining_ratio: Option<f64>,
    pub projected_total_percent: Option<f64>,
    pub classification: PaceClassification,
    pub unavailable_reason: Option<UnavailableReason>,
}

#[derive(Clone, Copy, Debug)]
pub struct PaceConfig {
    pub min_elapsed_for_ratio: f64,
}

impl Default for PaceConfig {
    fn default() -> Self {
        Self {
            min_elapsed_for_ratio: 0.02,
        }
    }
}

pub fn analyze_window(window: &QuotaWindow, now: i64, config: PaceConfig) -> PaceAnalysis {
    let unavailable = |reason| PaceAnalysis {
        usage_fraction: window.used_percent / 100.0,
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
    };

    if !window.used_percent.is_finite() || !(0.0..=100.0).contains(&window.used_percent) {
        return unavailable(UnavailableReason::InvalidUsage);
    }
    let Some(minutes) = window.duration_minutes else {
        return unavailable(UnavailableReason::MissingDuration);
    };
    if minutes <= 0 {
        return unavailable(UnavailableReason::InvalidDuration);
    }
    let Some(reset) = window.resets_at else {
        return unavailable(UnavailableReason::MissingResetTime);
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
        usage_fraction: usage,
        elapsed_fraction: Some(elapsed),
        remaining_duration_seconds: Some(remaining),
        pace_delta_pp: finite(delta),
        pace_ratio: ratio.and_then(finite),
        sustainable_remaining_ratio: sustainable.and_then(finite),
        projected_total_percent: projected.and_then(finite),
        classification: classify(delta),
        unavailable_reason: None,
    }
}

fn classify(delta: f64) -> PaceClassification {
    if delta < -10.0 {
        PaceClassification::Spare
    } else if delta <= 5.0 {
        PaceClassification::OnTrack
    } else if delta <= 15.0 {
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
    fn handles_zero_full_start_end_and_future_or_past_boundaries() {
        let now = 10_000;
        assert_eq!(
            analyze_window(&window(0.0, 100, now), now, PaceConfig::default()).pace_ratio,
            Some(0.0)
        );
        let full = analyze_window(&window(100.0, 100, now), now, PaceConfig::default());
        assert_eq!(full.sustainable_remaining_ratio, Some(0.0));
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
}
