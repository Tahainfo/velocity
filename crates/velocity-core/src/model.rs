//! Shared data model used across engine, storage and the desktop IPC layer.

use crate::{range::RangeSet, retry::RetryPolicy, state::DownloadState};
use serde::{Deserialize, Serialize};

pub type DownloadId = uuid::Uuid;

/// How the transfer engine chooses its number of connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ConcurrencyMode {
    /// Exactly `n` connections (bounded by what the file size allows).
    Fixed { n: usize },
    /// Hill-climbing controller between `min` and `max`.
    Adaptive { min: usize, max: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadOptions {
    pub concurrency: ConcurrencyMode,
    /// Never split work into pieces smaller than this.
    pub min_segment_bytes: u64,
    /// Size of each disk write batch per connection.
    pub write_buffer_bytes: usize,
    /// Bound on bytes queued between network and disk (backpressure).
    pub max_inflight_write_bytes: usize,
    pub connect_timeout_ms: u64,
    /// Max silence on an open body before the connection is considered stalled.
    pub read_timeout_ms: u64,
    pub retry: RetryPolicy,
    /// Preallocate the temporary file to its final size.
    pub preallocate: bool,
    /// Compute SHA-256 of the final file.
    pub compute_sha256: bool,
    /// If set, the final file must match this SHA-256 (hex).
    pub expected_sha256: Option<String>,
    /// Interval for checkpoint persistence.
    pub checkpoint_interval_ms: u64,
    /// Measurement window of the adaptive controller (one settle window
    /// follows every change, so a step costs two windows).
    pub adaptive_window_ms: u64,
    pub user_agent: String,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            concurrency: ConcurrencyMode::Adaptive { min: 2, max: 16 },
            min_segment_bytes: 1024 * 1024,
            write_buffer_bytes: 256 * 1024,
            max_inflight_write_bytes: 32 * 1024 * 1024,
            connect_timeout_ms: 15_000,
            read_timeout_ms: 30_000,
            retry: RetryPolicy::default(),
            preallocate: true,
            compute_sha256: false,
            expected_sha256: None,
            checkpoint_interval_ms: 1000,
            adaptive_window_ms: 250,
            user_agent: concat!("VELOCITY/", env!("CARGO_PKG_VERSION")).to_string(),
        }
    }
}

/// What we learned about a remote resource before downloading it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteInfo {
    /// URL after redirects.
    pub final_url: String,
    pub total_bytes: Option<u64>,
    pub accepts_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    pub suggested_filename: Option<String>,
}

impl RemoteInfo {
    /// True if `other` describes the same bytes (used before resuming).
    pub fn same_content_as(&self, other: &RemoteInfo) -> bool {
        if self.total_bytes != other.total_bytes {
            return false;
        }
        match (&self.etag, &other.etag) {
            (Some(a), Some(b)) => return a == b && !a.starts_with("W/"),
            (Some(_), None) | (None, Some(_)) => return false,
            (None, None) => {}
        }
        match (&self.last_modified, &other.last_modified) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true, // only length to go by; caller decides policy
            _ => false,
        }
    }
}

/// Persisted resume state. Stored next to the temporary file and in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    pub version: u32,
    pub url: String,
    pub remote: RemoteInfo,
    /// Byte ranges that are durably written in the temporary file.
    pub completed: RangeSet,
    pub updated_at_ms: u64,
}

/// Live progress snapshot emitted by the engine (~4 Hz).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProgressSnapshot {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    /// Smoothed throughput (bytes/s).
    pub speed_bps: f64,
    /// Instantaneous throughput of the last sample window.
    pub instant_bps: f64,
    pub active_connections: usize,
    pub target_connections: usize,
    pub retries: u64,
    pub eta_secs: Option<f64>,
    pub elapsed_ms: u64,
}

/// A decision taken by the adaptive concurrency controller, exposed so the UI
/// can explain what the engine is doing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SchedulerDecision {
    pub at_ms: u64,
    pub from: usize,
    pub to: usize,
    pub throughput_bps: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadOutcome {
    pub state: DownloadState,
    pub path: Option<String>,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub avg_bps: f64,
    pub peak_bps: f64,
    pub ttfb_ms: Option<u64>,
    pub sha256: Option<String>,
    pub retries: u64,
    pub max_connections_used: usize,
    pub decisions: Vec<SchedulerDecision>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(etag: Option<&str>, lm: Option<&str>, len: u64) -> RemoteInfo {
        RemoteInfo {
            final_url: "u".into(),
            total_bytes: Some(len),
            accepts_ranges: true,
            etag: etag.map(Into::into),
            last_modified: lm.map(Into::into),
            content_type: None,
            suggested_filename: None,
        }
    }

    #[test]
    fn content_identity() {
        assert!(info(Some("\"a\""), None, 10).same_content_as(&info(Some("\"a\""), None, 10)));
        assert!(!info(Some("\"a\""), None, 10).same_content_as(&info(Some("\"b\""), None, 10)));
        assert!(!info(Some("\"a\""), None, 10).same_content_as(&info(Some("\"a\""), None, 11)));
        assert!(!info(Some("W/\"a\""), None, 10).same_content_as(&info(Some("W/\"a\""), None, 10)));
        assert!(info(None, Some("x"), 10).same_content_as(&info(None, Some("x"), 10)));
        assert!(!info(None, Some("x"), 10).same_content_as(&info(None, Some("y"), 10)));
    }

    #[test]
    fn checkpoint_roundtrip() {
        let cp = Checkpoint {
            version: 1,
            url: "https://e.com/f".into(),
            remote: info(Some("\"e\""), None, 100),
            completed: RangeSet::from_ranges([
                crate::ByteRange::new(0, 10),
                crate::ByteRange::new(50, 60),
            ]),
            updated_at_ms: 5,
        };
        let s = serde_json::to_string(&cp).unwrap();
        assert_eq!(serde_json::from_str::<Checkpoint>(&s).unwrap(), cp);
    }
}
