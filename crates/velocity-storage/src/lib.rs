//! SQLite persistence.
//!
//! * WAL journal, `synchronous=NORMAL`, foreign keys on.
//! * Schema versioned through `PRAGMA user_version` + ordered migrations.
//! * Progress is **not** written per chunk; the app persists it at a low,
//!   fixed rate (see `set_progress`) and checkpoints are written by the engine.
//! * `recover_after_crash` moves downloads that were active when the process
//!   died back to `paused`, so they resume through checkpoint reconciliation.
//! * `mark_completed` refuses to record completion unless the file exists
//!   with the expected size — a corrupted download is never "completed".

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use velocity_core::{Checkpoint, DownloadState};

const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_init.sql")];

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("illegal state transition {from:?} -> {to:?}")]
    IllegalTransition {
        from: DownloadState,
        to: DownloadState,
    },
    #[error("download {0} not found")]
    NotFound(String),
    #[error("refusing to mark completed: {0}")]
    NotVerified(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub id: String,
    pub url: String,
    pub kind: String,
    pub state: DownloadState,
    pub dest_dir: String,
    pub final_path: Option<String>,
    pub filename: Option<String>,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub format_selector: Option<String>,
    pub priority: i64,
    pub queue_position: i64,
    pub error: Option<String>,
    pub sha256: Option<String>,
    pub avg_bps: Option<f64>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub completed_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub download_id: Option<String>,
    pub url: String,
    pub final_path: Option<String>,
    pub state: String,
    pub bytes: Option<u64>,
    pub avg_bps: Option<f64>,
    pub error: Option<String>,
    pub finished_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostProfile {
    pub host: String,
    pub best_connections: u32,
    pub max_ok_connections: Option<u32>,
    pub rate_limited_count: u32,
    pub last_avg_bps: Option<f64>,
    pub samples: u32,
}

#[derive(Debug, Clone, Default)]
pub struct MediaMeta<'a> {
    pub title: Option<&'a str>,
    pub uploader: Option<&'a str>,
    pub duration_secs: Option<f64>,
    pub thumbnail: Option<&'a str>,
    pub extractor: Option<&'a str>,
    pub info_json: &'a str,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct Store {
    conn: Connection,
}

const DL_COLS: &str = "id,url,kind,state,dest_dir,final_path,filename,total_bytes,downloaded_bytes,format_selector,priority,queue_position,error,sha256,avg_bps,created_at_ms,updated_at_ms,completed_at_ms";

fn row_to_record(r: &rusqlite::Row) -> rusqlite::Result<DownloadRecord> {
    let state: String = r.get(3)?;
    Ok(DownloadRecord {
        id: r.get(0)?,
        url: r.get(1)?,
        kind: r.get(2)?,
        state: DownloadState::parse(&state).unwrap_or(DownloadState::Failed),
        dest_dir: r.get(4)?,
        final_path: r.get(5)?,
        filename: r.get(6)?,
        total_bytes: r.get::<_, Option<i64>>(7)?.map(|v| v as u64),
        downloaded_bytes: r.get::<_, i64>(8)? as u64,
        format_selector: r.get(9)?,
        priority: r.get(10)?,
        queue_position: r.get(11)?,
        error: r.get(12)?,
        sha256: r.get(13)?,
        avg_bps: r.get(14)?,
        created_at_ms: r.get::<_, i64>(15)? as u64,
        updated_at_ms: r.get::<_, i64>(16)? as u64,
        completed_at_ms: r.get::<_, Option<i64>>(17)?.map(|v| v as u64),
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mut s = Self { conn };
        s.migrate()?;
        Ok(s)
    }

    fn migrate(&mut self) -> Result<()> {
        let v: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(v as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(m)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    pub fn journal_mode(&self) -> Result<String> {
        Ok(self
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))?)
    }

    // ---------------------------------------------------------------- downloads

    pub fn insert_download(&self, d: &DownloadRecord) -> Result<()> {
        self.conn.execute(
            &format!("INSERT INTO downloads ({DL_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)"),
            params![
                d.id, d.url, d.kind, d.state.as_str(), d.dest_dir, d.final_path, d.filename,
                d.total_bytes.map(|v| v as i64), d.downloaded_bytes as i64, d.format_selector, d.priority,
                d.queue_position, d.error, d.sha256, d.avg_bps, d.created_at_ms as i64, d.updated_at_ms as i64,
                d.completed_at_ms.map(|v| v as i64)
            ],
        )?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<DownloadRecord> {
        self.conn
            .query_row(
                &format!("SELECT {DL_COLS} FROM downloads WHERE id=?1"),
                [id],
                row_to_record,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound(id.into()))
    }

    pub fn list(&self) -> Result<Vec<DownloadRecord>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {DL_COLS} FROM downloads ORDER BY priority DESC, queue_position ASC, created_at_ms ASC"
        ))?;
        let rows = st
            .query_map([], row_to_record)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn next_queue_position(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(queue_position),0)+1 FROM downloads",
            [],
            |r| r.get(0),
        )?)
    }

    /// Validated state change (single transaction).
    pub fn set_state(&mut self, id: &str, to: DownloadState, error: Option<&str>) -> Result<()> {
        let tx = self.conn.transaction()?;
        let cur: Option<String> = tx
            .query_row("SELECT state FROM downloads WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let cur = cur.ok_or_else(|| StorageError::NotFound(id.into()))?;
        let from = DownloadState::parse(&cur).unwrap_or(DownloadState::Failed);
        if from != to {
            if to == DownloadState::Completed {
                return Err(StorageError::NotVerified("use mark_completed".into()));
            }
            if !from.can_transition_to(to) {
                return Err(StorageError::IllegalTransition { from, to });
            }
        }
        tx.execute(
            "UPDATE downloads SET state=?2, error=?3, updated_at_ms=?4 WHERE id=?1",
            params![id, to.as_str(), error, now_ms() as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_resolved(&self, id: &str, final_path: &str, total: Option<u64>) -> Result<()> {
        self.conn.execute(
            "UPDATE downloads SET final_path=?2, total_bytes=?3, updated_at_ms=?4 WHERE id=?1",
            params![id, final_path, total.map(|v| v as i64), now_ms() as i64],
        )?;
        Ok(())
    }

    /// Low-frequency progress persistence (the app calls this every few seconds).
    pub fn set_progress(&self, id: &str, downloaded: u64, total: Option<u64>) -> Result<()> {
        self.conn.execute(
            "UPDATE downloads SET downloaded_bytes=?2, total_bytes=COALESCE(?3,total_bytes), updated_at_ms=?4 WHERE id=?1",
            params![id, downloaded as i64, total.map(|v| v as i64), now_ms() as i64],
        )?;
        Ok(())
    }

    pub fn set_priority(&self, id: &str, priority: i64, position: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE downloads SET priority=?2, queue_position=?3 WHERE id=?1",
            params![id, priority, position],
        )?;
        Ok(())
    }

    /// Reorder: positions follow the order of `ids`.
    pub fn reorder(&mut self, ids: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE downloads SET queue_position=?2 WHERE id=?1",
                params![id, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Record completion only if the file is really there with the right size.
    pub fn mark_completed(
        &mut self,
        id: &str,
        path: &str,
        bytes: u64,
        sha256: Option<&str>,
        avg_bps: f64,
    ) -> Result<()> {
        let meta = std::fs::metadata(path)
            .map_err(|e| StorageError::NotVerified(format!("{path}: {e}")))?;
        if meta.len() != bytes {
            return Err(StorageError::NotVerified(format!(
                "{path} is {} bytes, expected {bytes}",
                meta.len()
            )));
        }
        let tx = self.conn.transaction()?;
        let cur: String = tx
            .query_row("SELECT state FROM downloads WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| StorageError::NotFound(id.into()))?;
        let from = DownloadState::parse(&cur).unwrap_or(DownloadState::Failed);
        if from.is_terminal() {
            return Err(StorageError::IllegalTransition {
                from,
                to: DownloadState::Completed,
            });
        }
        let now = now_ms() as i64;
        tx.execute(
            "UPDATE downloads SET state='completed', final_path=?2, total_bytes=?3, downloaded_bytes=?3, sha256=?4, avg_bps=?5, error=NULL, updated_at_ms=?6, completed_at_ms=?6 WHERE id=?1",
            params![id, path, bytes as i64, sha256, avg_bps, now],
        )?;
        tx.execute("DELETE FROM segments WHERE download_id=?1", [id])?;
        tx.execute(
            "INSERT INTO history (download_id,url,final_path,state,bytes,avg_bps,error,finished_at_ms) SELECT id,url,final_path,'completed',?2,?3,NULL,?4 FROM downloads WHERE id=?1",
            params![id, bytes as i64, avg_bps, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_failure(&mut self, id: &str, error: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        let now = now_ms() as i64;
        tx.execute(
            "UPDATE downloads SET state='failed', error=?2, updated_at_ms=?3 WHERE id=?1",
            params![id, error, now],
        )?;
        tx.execute(
            "INSERT INTO history (download_id,url,final_path,state,bytes,avg_bps,error,finished_at_ms) SELECT id,url,final_path,'failed',downloaded_bytes,NULL,?2,?3 FROM downloads WHERE id=?1",
            params![id, error, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_download(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM downloads WHERE id=?1", [id])?;
        Ok(())
    }

    /// After an unclean shutdown, anything that was mid-flight is paused so it
    /// resumes through checkpoint reconciliation. Returns affected ids.
    pub fn recover_after_crash(&mut self) -> Result<Vec<String>> {
        let tx = self.conn.transaction()?;
        let ids: Vec<String> = {
            let mut st = tx.prepare(
                "SELECT id FROM downloads WHERE state IN ('inspecting','downloading','processing','verifying')",
            )?;
            let v = st
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v
        };
        tx.execute(
            "UPDATE downloads SET state='paused', error='interrupted: application closed unexpectedly', updated_at_ms=?1 WHERE state IN ('inspecting','downloading','processing','verifying')",
            [now_ms() as i64],
        )?;
        tx.commit()?;
        Ok(ids)
    }

    // ---------------------------------------------------------------- checkpoints

    pub fn save_checkpoint(&self, id: &str, cp: &Checkpoint) -> Result<()> {
        self.conn.execute(
            "INSERT INTO segments (download_id, checkpoint_json, updated_at_ms) VALUES (?1,?2,?3)
             ON CONFLICT(download_id) DO UPDATE SET checkpoint_json=excluded.checkpoint_json, updated_at_ms=excluded.updated_at_ms",
            params![id, serde_json::to_string(cp)?, now_ms() as i64],
        )?;
        Ok(())
    }

    pub fn load_checkpoint(&self, id: &str) -> Result<Option<Checkpoint>> {
        let s: Option<String> = self
            .conn
            .query_row(
                "SELECT checkpoint_json FROM segments WHERE download_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match s {
            Some(s) => serde_json::from_str(&s).ok(), // corrupt row => treat as absent
            None => None,
        })
    }

    // ---------------------------------------------------------------- media

    pub fn save_media_metadata(&self, id: &str, m: &MediaMeta<'_>) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO media_metadata (download_id,title,uploader,duration_secs,thumbnail_url,extractor,info_json) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![id, m.title, m.uploader, m.duration_secs, m.thumbnail, m.extractor, m.info_json],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- history

    pub fn history(&self, limit: u32) -> Result<Vec<HistoryEntry>> {
        let mut st = self.conn.prepare(
            "SELECT id,download_id,url,final_path,state,bytes,avg_bps,error,finished_at_ms FROM history ORDER BY finished_at_ms DESC, id DESC LIMIT ?1",
        )?;
        let v = st
            .query_map([limit], |r| {
                Ok(HistoryEntry {
                    id: r.get(0)?,
                    download_id: r.get(1)?,
                    url: r.get(2)?,
                    final_path: r.get(3)?,
                    state: r.get(4)?,
                    bytes: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                    avg_bps: r.get(6)?,
                    error: r.get(7)?,
                    finished_at_ms: r.get::<_, i64>(8)? as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn remove_history(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM history WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn total_completed_bytes(&self) -> Result<u64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(bytes),0) FROM history WHERE state='completed'",
            [],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    // ---------------------------------------------------------------- settings

    pub fn get_setting<T: for<'de> Deserialize<'de>>(&self, key: &str) -> Result<Option<T>> {
        let s: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(match s {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- host profiles

    pub fn host_profile(&self, host: &str) -> Result<Option<HostProfile>> {
        Ok(self
            .conn
            .query_row(
                "SELECT host,best_connections,max_ok_connections,rate_limited_count,last_avg_bps,samples FROM host_profiles WHERE host=?1",
                [host],
                |r| {
                    Ok(HostProfile {
                        host: r.get(0)?,
                        best_connections: r.get(1)?,
                        max_ok_connections: r.get(2)?,
                        rate_limited_count: r.get(3)?,
                        last_avg_bps: r.get(4)?,
                        samples: r.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    /// Fold a finished download into the host's profile.
    pub fn record_host_result(
        &self,
        host: &str,
        final_connections: u32,
        rate_limited: bool,
        avg_bps: f64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO host_profiles (host,best_connections,max_ok_connections,rate_limited_count,last_avg_bps,samples,updated_at_ms)
             VALUES (?1,?2,NULL,?3,?4,1,?5)
             ON CONFLICT(host) DO UPDATE SET
               best_connections = (host_profiles.best_connections + excluded.best_connections + 1) / 2,
               rate_limited_count = host_profiles.rate_limited_count + excluded.rate_limited_count,
               max_ok_connections = CASE WHEN ?3 = 1 THEN excluded.best_connections ELSE host_profiles.max_ok_connections END,
               last_avg_bps = excluded.last_avg_bps,
               samples = host_profiles.samples + 1,
               updated_at_ms = excluded.updated_at_ms",
            params![host, final_connections.max(1), rate_limited as i64, avg_bps, now_ms() as i64],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- benchmarks

    pub fn insert_benchmark_run(
        &self,
        scenario: &str,
        tool: &str,
        result_json: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO benchmark_runs (scenario,tool,result_json,created_at_ms) VALUES (?1,?2,?3,?4)",
            params![scenario, tool, result_json, now_ms() as i64],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, state: DownloadState) -> DownloadRecord {
        DownloadRecord {
            id: id.into(),
            url: "https://example.com/a.bin".into(),
            kind: "http".into(),
            state,
            dest_dir: "/tmp".into(),
            final_path: None,
            filename: None,
            total_bytes: None,
            downloaded_bytes: 0,
            format_selector: None,
            priority: 0,
            queue_position: 0,
            error: None,
            sha256: None,
            avg_bps: None,
            created_at_ms: 1,
            updated_at_ms: 1,
            completed_at_ms: None,
        }
    }

    #[test]
    fn migrations_wal_and_reopen() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("v.db");
        {
            let s = Store::open(&p).unwrap();
            assert_eq!(s.schema_version().unwrap(), MIGRATIONS.len() as i64);
            assert_eq!(s.journal_mode().unwrap().to_lowercase(), "wal");
            s.insert_download(&rec("a", DownloadState::Queued)).unwrap();
        }
        let s = Store::open(&p).unwrap(); // idempotent migrations
        assert_eq!(s.list().unwrap().len(), 1);
    }

    #[test]
    fn transitions_are_validated() {
        let mut s = Store::open_in_memory().unwrap();
        s.insert_download(&rec("a", DownloadState::Queued)).unwrap();
        s.set_state("a", DownloadState::Downloading, None).unwrap();
        s.set_state("a", DownloadState::Paused, None).unwrap();
        assert!(matches!(
            s.set_state("a", DownloadState::Verifying, None),
            Err(StorageError::IllegalTransition { .. })
        ));
        assert!(matches!(
            s.set_state("a", DownloadState::Completed, None),
            Err(StorageError::NotVerified(_))
        ));
        s.set_state("a", DownloadState::Cancelled, None).unwrap();
        assert!(s.set_state("a", DownloadState::Queued, None).is_err());
    }

    #[test]
    fn completion_requires_real_file() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open_in_memory().unwrap();
        s.insert_download(&rec("a", DownloadState::Downloading))
            .unwrap();
        let f = d.path().join("f.bin");
        let fp = f.to_str().unwrap();
        assert!(matches!(
            s.mark_completed("a", fp, 10, None, 1.0),
            Err(StorageError::NotVerified(_))
        ));
        std::fs::write(&f, b"12345").unwrap();
        assert!(matches!(
            s.mark_completed("a", fp, 10, None, 1.0),
            Err(StorageError::NotVerified(_))
        ));
        std::fs::write(&f, b"0123456789").unwrap();
        s.mark_completed("a", fp, 10, Some("ab"), 1.0).unwrap();
        let r = s.get("a").unwrap();
        assert_eq!(r.state, DownloadState::Completed);
        assert_eq!(s.history(10).unwrap().len(), 1);
        assert_eq!(s.total_completed_bytes().unwrap(), 10);
    }

    #[test]
    fn crash_recovery_pauses_active_downloads() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("v.db");
        {
            let s = Store::open(&p).unwrap();
            s.insert_download(&rec("active", DownloadState::Downloading))
                .unwrap();
            s.insert_download(&rec("queued", DownloadState::Queued))
                .unwrap();
            s.insert_download(&rec("verifying", DownloadState::Verifying))
                .unwrap();
            // process "dies" here without any clean shutdown
        }
        let mut s = Store::open(&p).unwrap();
        let mut ids = s.recover_after_crash().unwrap();
        ids.sort();
        assert_eq!(ids, vec!["active".to_string(), "verifying".to_string()]);
        assert_eq!(s.get("active").unwrap().state, DownloadState::Paused);
        assert_eq!(s.get("queued").unwrap().state, DownloadState::Queued);
    }

    #[test]
    fn checkpoints_settings_profiles() {
        let s = Store::open_in_memory().unwrap();
        s.insert_download(&rec("a", DownloadState::Downloading))
            .unwrap();
        assert!(s.load_checkpoint("a").unwrap().is_none());
        let cp = Checkpoint {
            version: 1,
            url: "u".into(),
            remote: velocity_core::RemoteInfo {
                final_url: "u".into(),
                total_bytes: Some(10),
                accepts_ranges: true,
                etag: None,
                last_modified: None,
                content_type: None,
                suggested_filename: None,
            },
            completed: velocity_core::RangeSet::from_ranges([velocity_core::ByteRange::new(0, 5)]),
            updated_at_ms: 0,
        };
        s.save_checkpoint("a", &cp).unwrap();
        s.save_checkpoint("a", &cp).unwrap();
        assert_eq!(s.load_checkpoint("a").unwrap().unwrap(), cp);
        // corrupt row is treated as absent, not as truth
        s.conn
            .execute(
                "UPDATE segments SET checkpoint_json='{broken' WHERE download_id='a'",
                [],
            )
            .unwrap();
        assert!(s.load_checkpoint("a").unwrap().is_none());

        s.set_setting("maxConcurrent", &3u32).unwrap();
        assert_eq!(s.get_setting::<u32>("maxConcurrent").unwrap(), Some(3));
        assert_eq!(s.get_setting::<u32>("missing").unwrap(), None);

        s.record_host_result("cdn.example.com", 8, false, 1e7)
            .unwrap();
        s.record_host_result("cdn.example.com", 4, true, 5e6)
            .unwrap();
        let p = s.host_profile("cdn.example.com").unwrap().unwrap();
        assert_eq!(
            (
                p.best_connections,
                p.samples,
                p.rate_limited_count,
                p.max_ok_connections
            ),
            (6, 2, 1, Some(4))
        );
    }

    #[test]
    fn cascade_delete() {
        let s = Store::open_in_memory().unwrap();
        s.insert_download(&rec("a", DownloadState::Paused)).unwrap();
        s.save_media_metadata(
            "a",
            &MediaMeta {
                title: Some("t"),
                duration_secs: Some(1.0),
                extractor: Some("generic"),
                info_json: "{}",
                ..Default::default()
            },
        )
        .unwrap();
        s.delete_download("a").unwrap();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM media_metadata", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}
