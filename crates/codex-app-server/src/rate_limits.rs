use pace_core::{QuotaSnapshot, QuotaWindow, QuotaWindowKey, WindowSlot};
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RateLimitSource {
    ByLimitId,
    Legacy,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimits {
    pub source: RateLimitSource,
    #[serde(flatten)]
    pub snapshot: QuotaSnapshot,
}

pub fn parse_rate_limits_json(input: &str, captured_at: i64) -> Result<RateLimits, ParseError> {
    let result: Value = serde_json::from_str(input).map_err(|_| ParseError)?;
    parse_rate_limits(&result, captured_at)
}

pub fn parse_rate_limits(result: &Value, captured_at: i64) -> Result<RateLimits, ParseError> {
    let object = result.as_object().ok_or(ParseError)?;
    let newer = object
        .get("rateLimitsByLimitId")
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty());
    let new_windows = newer.map(parse_map).unwrap_or_default();
    let (source, windows) = if !new_windows.is_empty() {
        (RateLimitSource::ByLimitId, new_windows)
    } else if let Some(legacy) = object.get("rateLimits").and_then(Value::as_object) {
        let windows = if contains_window(legacy) {
            parse_snapshot(None, legacy)
        } else {
            parse_map(legacy)
        };
        (RateLimitSource::Legacy, windows)
    } else {
        return Err(ParseError);
    };
    if windows.is_empty() {
        return Err(ParseError);
    }
    Ok(RateLimits {
        source,
        snapshot: QuotaSnapshot {
            captured_at,
            windows,
            ordinary_usage_allowed: object.get("ordinaryUsageAllowed").and_then(Value::as_bool),
        },
    })
}

fn parse_map(snapshots: &Map<String, Value>) -> Vec<QuotaWindow> {
    let mut windows: Vec<_> = snapshots
        .iter()
        .flat_map(|(id, value)| {
            value
                .as_object()
                .map(|object| parse_snapshot(Some(id), object))
                .unwrap_or_default()
        })
        .collect();
    windows.sort_by(|left, right| left.key.cmp(&right.key));
    windows.dedup_by(|left, right| left.key == right.key);
    windows
}

fn parse_snapshot(map_id: Option<&str>, snapshot: &Map<String, Value>) -> Vec<QuotaWindow> {
    let limit_id = snapshot
        .get("limitId")
        .and_then(Value::as_str)
        .or(map_id)
        .map(str::to_owned);
    let Some(limit_id) = limit_id else {
        return Vec::new();
    };
    let limit_name = snapshot
        .get("limitName")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let normal_model_slug = snapshot
        .get("normalModelSlug")
        .and_then(Value::as_str)
        .map(str::to_owned);
    snapshot
        .iter()
        .filter_map(|(slot, value)| {
            let window = value.as_object()?;
            let used_percent = window.get("usedPercent")?.as_f64()?;
            if !used_percent.is_finite() || !(0.0..=100.0).contains(&used_percent) {
                return None;
            }
            Some(QuotaWindow {
                key: QuotaWindowKey {
                    limit_id: limit_id.clone(),
                    slot: WindowSlot::from_protocol(slot),
                },
                limit_name: limit_name.clone(),
                normal_model_slug: normal_model_slug.clone(),
                used_percent,
                duration_minutes: window.get("windowDurationMins").and_then(Value::as_i64),
                resets_at: window.get("resetsAt").and_then(Value::as_i64),
            })
        })
        .collect()
}

fn contains_window(snapshot: &Map<String, Value>) -> bool {
    snapshot.values().any(|value| {
        value
            .as_object()
            .and_then(|window| window.get("usedPercent"))
            .and_then(Value::as_f64)
            .is_some()
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseError;

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("response contains no valid rate-limit windows")
    }
}
impl std::error::Error for ParseError {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn new_multi_limit_map_wins_and_sanitizes() {
        let mut fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rate-limits/by-limit-id.json"
        ))
        .unwrap();
        fixture["accountId"] = Value::String("redaction-test-marker".into());
        let parsed = parse_rate_limits(&fixture, 123).unwrap();
        assert_eq!(parsed.source, RateLimitSource::ByLimitId);
        assert_eq!(parsed.snapshot.windows.len(), 5);
        assert!(parsed
            .snapshot
            .windows
            .iter()
            .any(|w| w.key.limit_id == "codex-extra"
                && w.key.slot == WindowSlot::Other("futureWindow".into())));
        let json = serde_json::to_value(parsed).unwrap();
        assert!(json.get("accountId").is_none());
        assert!(json.to_string().contains("codex-extra"));
        assert!(!json.to_string().contains("redaction-test-marker"));
    }

    #[test]
    fn old_representation_and_missing_fields_are_supported() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/rate-limits/legacy.json"))
                .unwrap();
        let parsed = parse_rate_limits(&fixture, 99).unwrap();
        assert_eq!(parsed.source, RateLimitSource::Legacy);
        assert_eq!(parsed.snapshot.windows.len(), 1);
        assert_eq!(parsed.snapshot.windows[0].duration_minutes, None);
        assert_eq!(parsed.snapshot.windows[0].resets_at, None);
    }

    #[test]
    fn each_slot_and_arbitrary_duration_is_preserved() {
        let parsed = parse_rate_limits(&serde_json::json!({"rateLimitsByLimitId":{"x":{"primary":{"usedPercent":22,"windowDurationMins":17},"extra":{"usedPercent":5}}}}), 100).unwrap();
        assert_eq!(parsed.snapshot.windows.len(), 2);
        assert_eq!(
            parsed
                .snapshot
                .windows
                .iter()
                .find(|w| w.key.slot == WindowSlot::Primary)
                .unwrap()
                .duration_minutes,
            Some(17)
        );
        assert_eq!(parsed.snapshot.ordinary_usage_allowed, None);
    }

    #[test]
    fn empty_new_map_falls_back_and_invalid_shapes_fail() {
        assert_eq!(parse_rate_limits(&serde_json::json!({"rateLimitsByLimitId":{},"rateLimits":{"limitId":"x","primary":{"usedPercent":2}}}), 0).unwrap().source, RateLimitSource::Legacy);
        assert_eq!(parse_rate_limits(&serde_json::json!({"rateLimitsByLimitId":{"broken":{"primary":{"usedPercent":"bad"}}},"rateLimits":{"limitId":"old","primary":{"usedPercent":9}}}), 0).unwrap().source, RateLimitSource::Legacy);
        assert!(parse_rate_limits(&Value::Null, 0).is_err());
        assert!(parse_rate_limits(&serde_json::json!({"rateLimits":{}}), 0).is_err());
        assert!(parse_rate_limits_json("garbage", 0).is_err());
    }
}
