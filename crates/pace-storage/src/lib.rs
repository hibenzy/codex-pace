//! Sanitized local persistence for quota snapshots.

use pace_core::{
    DataQuality, QuotaSnapshot, QuotaWindow, QuotaWindowKey, SnapshotAnalysis, WindowSlot,
};
use rusqlite::{params, Connection, Transaction};
use std::{collections::BTreeMap, path::Path};

const SCHEMA_VERSION: i64 = 1;
const DEFAULT_RETENTION_DAYS: u64 = 90;
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Debug)]
pub enum StorageError {
    Sqlite(rusqlite::Error),
    UnsupportedSchema(i64),
    InvalidSnapshot(&'static str),
    TimeOverflow,
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(error) => write!(f, "SQLite storage error: {error}"),
            Self::UnsupportedSchema(version) => {
                write!(
                    f,
                    "database schema version {version} is newer than supported"
                )
            }
            Self::InvalidSnapshot(message) => write!(f, "invalid quota snapshot: {message}"),
            Self::TimeOverflow => write!(f, "retention cutoff timestamp overflowed"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<rusqlite::Error> for StorageError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

/// Owns a local SQLite database and applies migrations on open.
pub struct SnapshotStore {
    connection: Connection,
    retention_days: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredWindowQuality {
    pub captured_at: i64,
    pub key: QuotaWindowKey,
    pub quality: DataQuality,
}

impl SnapshotStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        Self::open_with_retention(path, DEFAULT_RETENTION_DAYS)
    }

    pub fn open_with_retention(
        path: impl AsRef<Path>,
        retention_days: u64,
    ) -> Result<Self, StorageError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&connection)?;
        Ok(Self {
            connection,
            retention_days,
        })
    }

    /// Inserts or replaces one row per window at this snapshot timestamp.
    /// Returns the number of rows written. Repeating a timestamp/key is idempotent.
    pub fn insert_snapshot(
        &mut self,
        snapshot: &QuotaSnapshot,
        analysis: Option<&SnapshotAnalysis>,
    ) -> Result<usize, StorageError> {
        if analysis.is_some_and(|value| value.captured_at != snapshot.captured_at) {
            return Err(StorageError::InvalidSnapshot(
                "analysis timestamp does not match snapshot",
            ));
        }
        let mut keys = std::collections::BTreeSet::new();
        for window in &snapshot.windows {
            if !window.used_percent.is_finite() {
                return Err(StorageError::InvalidSnapshot(
                    "usage percentage must be finite",
                ));
            }
            if !keys.insert(window.key.clone()) {
                return Err(StorageError::InvalidSnapshot(
                    "window keys must be unique within a snapshot",
                ));
            }
        }

        let qualities: BTreeMap<_, _> = analysis
            .into_iter()
            .flat_map(|value| value.windows.iter())
            .map(|window| (window.key.clone(), window.analysis.quality))
            .collect();
        let transaction = self.connection.transaction()?;
        let written = write_snapshot(&transaction, snapshot, &qualities)?;
        transaction.commit()?;
        self.prune_expired(snapshot.captured_at)?;
        Ok(written)
    }

    /// Returns snapshots strictly older than `before`, newest first, at most `limit` entries.
    pub fn history(
        &self,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<QuotaSnapshot>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "SELECT captured_at, limit_id, limit_name, window_slot, used_percent, \
             window_duration_minutes, resets_at FROM quota_snapshots \
             WHERE captured_at IN (
                 SELECT DISTINCT captured_at FROM quota_snapshots WHERE captured_at < ?1 \
                 ORDER BY captured_at DESC LIMIT ?2
             ) ORDER BY captured_at DESC, limit_id, window_slot",
        )?;
        let before = before.unwrap_or(i64::MAX);
        let rows = statement.query_map(params![before, limit as i64], |row| {
            let slot: String = row.get(3)?;
            Ok((
                row.get::<_, i64>(0)?,
                QuotaWindow {
                    key: QuotaWindowKey {
                        limit_id: row.get(1)?,
                        slot: WindowSlot::from_protocol(&slot),
                    },
                    limit_name: row.get(2)?,
                    normal_model_slug: None,
                    used_percent: row.get(4)?,
                    duration_minutes: row.get(5)?,
                    resets_at: row.get(6)?,
                },
            ))
        })?;
        let mut grouped: BTreeMap<i64, Vec<QuotaWindow>> = BTreeMap::new();
        for row in rows {
            let (captured_at, window) = row?;
            grouped.entry(captured_at).or_default().push(window);
        }
        Ok(grouped
            .into_iter()
            .rev()
            .map(|(captured_at, windows)| QuotaSnapshot {
                captured_at,
                windows,
                ordinary_usage_allowed: None,
            })
            .collect())
    }

    /// Returns the persisted quality for the newest snapshots, grouped by stable window key.
    pub fn history_qualities(
        &self,
        limit: usize,
    ) -> Result<Vec<StoredWindowQuality>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "SELECT captured_at, limit_id, window_slot, data_quality FROM quota_snapshots \
             WHERE captured_at IN (SELECT DISTINCT captured_at FROM quota_snapshots \
             ORDER BY captured_at DESC LIMIT ?1) ORDER BY captured_at, limit_id, window_slot",
        )?;
        let rows = statement.query_map([limit as i64], |row| {
            let slot: String = row.get(2)?;
            let quality: String = row.get(3)?;
            Ok(StoredWindowQuality {
                captured_at: row.get(0)?,
                key: QuotaWindowKey {
                    limit_id: row.get(1)?,
                    slot: WindowSlot::from_protocol(&slot),
                },
                quality: parse_quality(&quality),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    /// Deletes rows older than the configured retention period relative to `now`.
    pub fn prune_expired(&mut self, now: i64) -> Result<usize, StorageError> {
        let retention = i64::try_from(self.retention_days)
            .ok()
            .and_then(|days| days.checked_mul(SECONDS_PER_DAY))
            .ok_or(StorageError::TimeOverflow)?;
        let cutoff = now
            .checked_sub(retention)
            .ok_or(StorageError::TimeOverflow)?;
        Ok(self.connection.execute(
            "DELETE FROM quota_snapshots WHERE captured_at < ?1",
            [cutoff],
        )?)
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        Ok(self
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    pub fn set_retention_days(&mut self, retention_days: u64) {
        self.retention_days = retention_days;
    }
}

fn migrate(connection: &Connection) -> Result<(), StorageError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchema(version));
    }
    if version == 0 {
        let transaction = connection.unchecked_transaction()?;
        transaction.execute_batch(
            "CREATE TABLE quota_snapshots (
                captured_at INTEGER NOT NULL,
                limit_id TEXT NOT NULL,
                limit_name TEXT,
                window_slot TEXT NOT NULL,
                used_percent REAL NOT NULL,
                window_duration_minutes INTEGER,
                resets_at INTEGER,
                data_quality TEXT NOT NULL,
                PRIMARY KEY (captured_at, limit_id, window_slot)
            );
            CREATE INDEX idx_quota_window_time
                ON quota_snapshots (limit_id, window_slot, captured_at);
            PRAGMA user_version = 1;",
        )?;
        transaction.commit()?;
    }
    Ok(())
}

fn write_snapshot(
    transaction: &Transaction<'_>,
    snapshot: &QuotaSnapshot,
    qualities: &BTreeMap<QuotaWindowKey, DataQuality>,
) -> Result<usize, StorageError> {
    let mut statement = transaction.prepare(
        "INSERT INTO quota_snapshots (
            captured_at, limit_id, limit_name, window_slot, used_percent,
            window_duration_minutes, resets_at, data_quality
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(captured_at, limit_id, window_slot) DO UPDATE SET
            limit_name=excluded.limit_name,
            used_percent=excluded.used_percent,
            window_duration_minutes=excluded.window_duration_minutes,
            resets_at=excluded.resets_at,
            data_quality=excluded.data_quality",
    )?;
    let mut written = 0;
    for window in &snapshot.windows {
        let quality = qualities
            .get(&window.key)
            .copied()
            .unwrap_or(DataQuality::InsufficientData);
        written += statement.execute(params![
            snapshot.captured_at,
            window.key.limit_id,
            window.limit_name,
            window.key.slot.as_str(),
            window.used_percent,
            window.duration_minutes,
            window.resets_at,
            quality_name(quality),
        ])?;
    }
    Ok(written)
}

fn quality_name(quality: DataQuality) -> &'static str {
    match quality {
        DataQuality::Reliable => "reliable",
        DataQuality::InsufficientData => "insufficient_data",
        DataQuality::MissingDuration => "missing_duration",
        DataQuality::MissingResetTime => "missing_reset_time",
        DataQuality::AnchorUncertain => "anchor_uncertain",
        DataQuality::ResetDetected => "reset_detected",
        DataQuality::BackendChanged => "backend_changed",
        DataQuality::Stale => "stale",
    }
}

fn parse_quality(value: &str) -> DataQuality {
    match value {
        "reliable" => DataQuality::Reliable,
        "missing_duration" => DataQuality::MissingDuration,
        "missing_reset_time" => DataQuality::MissingResetTime,
        "anchor_uncertain" => DataQuality::AnchorUncertain,
        "reset_detected" => DataQuality::ResetDetected,
        "backend_changed" => DataQuality::BackendChanged,
        "stale" => DataQuality::Stale,
        _ => DataQuality::InsufficientData,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pace_core::{analyze_snapshot, PaceConfig};

    fn temp_db_path(label: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "pace-storage-{label}-{}-{nonce}.db",
            std::process::id()
        ))
    }

    fn sample(at: i64, used: f64) -> QuotaSnapshot {
        QuotaSnapshot {
            captured_at: at,
            windows: vec![QuotaWindow {
                key: QuotaWindowKey {
                    limit_id: "codex".into(),
                    slot: WindowSlot::Primary,
                },
                limit_name: Some("Codex".into()),
                normal_model_slug: Some("not-persisted".into()),
                used_percent: used,
                duration_minutes: Some(300),
                resets_at: Some(at + 18_000),
            }],
            ordinary_usage_allowed: Some(true),
        }
    }

    #[test]
    fn migrates_inserts_deduplicates_and_survives_reopen_without_sensitive_fields() {
        let path = temp_db_path("reopen");
        {
            let mut store = SnapshotStore::open(&path).unwrap();
            assert_eq!(store.schema_version().unwrap(), 1);
            let mut snapshot = sample(10_000, 42.0);
            snapshot.windows.push(QuotaWindow {
                key: QuotaWindowKey {
                    limit_id: "extra".into(),
                    slot: WindowSlot::Other("burst".into()),
                },
                limit_name: None,
                normal_model_slug: None,
                used_percent: 5.0,
                duration_minutes: None,
                resets_at: None,
            });
            assert_eq!(store.insert_snapshot(&snapshot, None).unwrap(), 2);
            assert_eq!(store.insert_snapshot(&snapshot, None).unwrap(), 2);
        }
        let store = SnapshotStore::open(&path).unwrap();
        let history = store.history(None, 1).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].windows.len(), 2);
        assert_eq!(history[0].windows[0].used_percent, 42.0);
        assert_eq!(history[0].ordinary_usage_allowed, None);
        assert_eq!(history[0].windows[0].normal_model_slug, None);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn persists_quality_and_prunes_only_expired_rows() {
        let path = temp_db_path("prune");
        let mut store = SnapshotStore::open_with_retention(&path, 1).unwrap();
        let snapshot = sample(100_000, 42.0);
        let analysis =
            analyze_snapshot(&snapshot, &[], snapshot.captured_at, PaceConfig::default());
        store.insert_snapshot(&snapshot, Some(&analysis)).unwrap();
        assert_eq!(
            store.history_qualities(1).unwrap()[0].quality,
            DataQuality::Reliable
        );
        store.insert_snapshot(&sample(10_000, 10.0), None).unwrap();
        assert_eq!(store.prune_expired(100_000).unwrap(), 1);
        assert_eq!(store.history(None, 10).unwrap().len(), 1);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_non_finite_usage_and_mismatched_analysis_timestamp() {
        let path = temp_db_path("validate");
        let mut store = SnapshotStore::open(&path).unwrap();
        assert!(matches!(
            store.insert_snapshot(&sample(100, f64::NAN), None),
            Err(StorageError::InvalidSnapshot(_))
        ));
        let analysis = analyze_snapshot(&sample(101, 10.0), &[], 101, PaceConfig::default());
        assert!(matches!(
            store.insert_snapshot(&sample(100, 10.0), Some(&analysis)),
            Err(StorageError::InvalidSnapshot(_))
        ));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
