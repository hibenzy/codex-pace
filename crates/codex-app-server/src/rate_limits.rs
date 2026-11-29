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
    pub rate_limit_reset_credits: Option<RateLimitResetCreditsSummary>,
}

/// Sanitized reset-credit data. Opaque backend credit IDs are intentionally discarded.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitResetCreditsSummary {
    pub available_count: Option<u64>,
    pub credits: Option<Vec<RateLimitResetCredit>>,
}

/// Display-safe fields for one reset-credit detail row.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitResetCredit {
    pub reset_type: Option<String>,
    pub status: Option<String>,
    pub granted_at: Option<i64>,
    /// `None` means the upstream omitted the field; `Some(None)` means it does not expire.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Option<i64>>,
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
        rate_limit_reset_credits: object
            .get("rateLimitResetCredits")
            .and_then(parse_reset_credits),
    })
}

fn parse_reset_credits(value: &Value) -> Option<RateLimitResetCreditsSummary> {
    let summary = value.as_object()?;
    Some(RateLimitResetCreditsSummary {
        available_count: summary.get("availableCount").and_then(Value::as_u64),
        credits: summary.get("credits").and_then(|value| {
            value
                .as_array()
                .map(|credits| credits.iter().filter_map(parse_reset_credit).collect())
        }),
    })
}

fn parse_reset_credit(value: &Value) -> Option<RateLimitResetCredit> {
    let credit = value.as_object()?;
    Some(RateLimitResetCredit {
        reset_type: credit
            .get("resetType")
            .and_then(Value::as_str)
            .map(str::to_owned),
        status: credit
            .get("status")
            .and_then(Value::as_str)
            .map(str::to_owned),
        granted_at: credit.get("grantedAt").and_then(Value::as_i64),
        expires_at: match credit.get("expiresAt") {
            Some(Value::Null) => Some(None),
            Some(value) => value.as_i64().map(Some),
            None => None,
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
        assert_eq!(parsed.rate_limit_reset_credits, None);
    }

    #[test]
    fn reset_credit_fixture_preserves_count_expiry_semantics_and_discards_ids() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rate-limits/reset-credits.json"
        ))
        .unwrap();
        let parsed = parse_rate_limits(&fixture, 123).unwrap();
        let summary = parsed.rate_limit_reset_credits.as_ref().unwrap();

        assert_eq!(summary.available_count, Some(3));
        let credits = summary.credits.as_ref().unwrap();
        assert_eq!(credits.len(), 3);
        assert_eq!(credits[0].expires_at, Some(Some(1_900_604_800)));
        assert_eq!(credits[1].expires_at, Some(None));
        assert_eq!(credits[2].expires_at, None);

        let serialized = serde_json::to_value(parsed).unwrap();
        let json = serialized.to_string();
        assert!(!json.contains("synthetic-credit-id"));
        assert!(serialized["rateLimitResetCredits"]["credits"][0]
            .get("id")
            .is_none());
        assert_eq!(
            serialized["rateLimitResetCredits"]["credits"][1]["expiresAt"],
            Value::Null
        );
        assert!(serialized["rateLimitResetCredits"]["credits"][2]
            .get("expiresAt")
            .is_none());
    }

    #[test]
    fn reset_credit_count_and_details_remain_independently_optional() {
        let parsed = parse_rate_limits(
            &serde_json::json!({
                "rateLimitsByLimitId": {"codex": {"primary": {"usedPercent": 1}}},
                "rateLimitResetCredits": {"credits": null, "futureField": true}
            }),
            0,
        )
        .unwrap();
        let summary = parsed.rate_limit_reset_credits.unwrap();
        assert_eq!(summary.available_count, None);
        assert_eq!(summary.credits, None);

        let parsed = parse_rate_limits(
            &serde_json::json!({
                "rateLimitsByLimitId": {"codex": {"primary": {"usedPercent": 1}}},
                "rateLimitResetCredits": {"availableCount": 0, "credits": []}
            }),
            0,
        )
        .unwrap();
        let summary = parsed.rate_limit_reset_credits.unwrap();
        assert_eq!(summary.available_count, Some(0));
        assert_eq!(summary.credits, Some(Vec::new()));
    }

    #[test]
    fn reset_credit_expiry_survives_missing_optional_display_fields() {
        let parsed = parse_rate_limits(
            &serde_json::json!({
                "rateLimitsByLimitId": {"codex": {"primary": {"usedPercent": 1}}},
                "rateLimitResetCredits": {
                    "availableCount": 1,
                    "credits": [{"expiresAt": 1_900_604_800}]
                }
            }),
            0,
        )
        .unwrap();
        let summary = parsed.rate_limit_reset_credits.unwrap();
        let credits = summary.credits.unwrap();
        let credit = &credits[0];
        assert_eq!(credit.reset_type, None);
        assert_eq!(credit.status, None);
        assert_eq!(credit.expires_at, Some(Some(1_900_604_800)));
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
