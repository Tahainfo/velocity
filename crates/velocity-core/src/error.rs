use serde::{Deserialize, Serialize};

/// Whether an error is worth retrying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    /// Network blip, timeout, 5xx: retry with backoff.
    Transient,
    /// Server asked us to slow down (429 / 503 with Retry-After).
    RateLimited,
    /// Will not succeed by retrying (404, 403, policy violation, disk full...).
    Permanent,
}

#[derive(Debug, thiserror::Error)]
pub enum VelocityError {
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("blocked by network policy: {0}")]
    Blocked(String),
    #[error("http status {status}")]
    HttpStatus {
        status: u16,
        retry_after_ms: Option<u64>,
    },
    #[error("network error: {0}")]
    Network(String),
    #[error("timed out: {0}")]
    Timeout(String),
    #[error("server sent an invalid response: {0}")]
    Protocol(String),
    #[error("remote content changed since the download started")]
    SourceChanged,
    #[error("integrity check failed: {0}")]
    Integrity(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cancelled")]
    Cancelled,
    #[error("paused")]
    Paused,
    #[error("{0}")]
    Other(String),
}

impl VelocityError {
    pub fn class(&self) -> ErrorClass {
        match self {
            Self::HttpStatus { status, .. } => classify_status(*status),
            Self::Network(_) | Self::Timeout(_) => ErrorClass::Transient,
            Self::Protocol(_) => ErrorClass::Transient,
            Self::Io(e) => match e.kind() {
                std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::TimedOut => ErrorClass::Transient,
                _ => ErrorClass::Permanent,
            },
            _ => ErrorClass::Permanent,
        }
    }

    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::HttpStatus { retry_after_ms, .. } => *retry_after_ms,
            _ => None,
        }
    }
}

pub fn classify_status(status: u16) -> ErrorClass {
    match status {
        429 => ErrorClass::RateLimited,
        503 => ErrorClass::RateLimited,
        408 | 425 | 500 | 502 | 504 | 520..=524 => ErrorClass::Transient,
        _ => ErrorClass::Permanent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_classes() {
        assert_eq!(classify_status(429), ErrorClass::RateLimited);
        assert_eq!(classify_status(502), ErrorClass::Transient);
        assert_eq!(classify_status(404), ErrorClass::Permanent);
        assert_eq!(classify_status(403), ErrorClass::Permanent);
        assert_eq!(VelocityError::Cancelled.class(), ErrorClass::Permanent);
        assert_eq!(
            VelocityError::Network("x".into()).class(),
            ErrorClass::Transient
        );
    }
}
