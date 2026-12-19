//! Resource inspection.
//!
//! HEAD is unreliable in the wild (blocked, wrong lengths, different redirect
//! behaviour), so we probe with `GET` + `Range: bytes=0-0`:
//! * `206` with `Content-Range: bytes 0-0/N` ⇒ ranges supported, length N.
//! * `200` ⇒ server ignored the range; length from `Content-Length`.
//!   The body is dropped immediately (connection closed, ~1 RTT wasted).
//! * `416` ⇒ typically an empty file; retried without a range.

use crate::client::map_reqwest_error;
use crate::policy::NetworkPolicy;
use reqwest::{header, Client, Response, StatusCode};
use velocity_core::{
    retry::parse_retry_after,
    sanitize::{filename_from_content_disposition, filename_from_url},
    RemoteInfo, VelocityError,
};

pub async fn inspect(
    client: &Client,
    policy: &NetworkPolicy,
    url: &str,
) -> Result<RemoteInfo, VelocityError> {
    let parsed = policy
        .parse_and_check(url)
        .map_err(|v| VelocityError::Blocked(v.0))?;
    let resp = client
        .get(parsed.clone())
        .header(header::RANGE, "bytes=0-0")
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(map_reqwest_error)?;

    let resp = if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        client
            .get(parsed)
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(map_reqwest_error)?
    } else {
        resp
    };
    info_from_probe(resp)
}

pub fn status_error(resp: &Response) -> VelocityError {
    let retry_after_ms = resp
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after);
    VelocityError::HttpStatus {
        status: resp.status().as_u16(),
        retry_after_ms,
    }
}

fn header_str(resp: &Response, name: header::HeaderName) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Parse `bytes a-b/total`. Returns (start, end_inclusive, total).
pub fn parse_content_range(v: &str) -> Option<(u64, u64, Option<u64>)> {
    let v = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = v.split_once('/')?;
    let (a, b) = range.split_once('-')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    let (a, b): (u64, u64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    if b < a || total.is_some_and(|t| b >= t) {
        return None;
    }
    Some((a, b, total))
}

fn info_from_probe(resp: Response) -> Result<RemoteInfo, VelocityError> {
    let status = resp.status();
    let final_url = resp.url().to_string();
    let (total, ranges) = match status {
        StatusCode::PARTIAL_CONTENT => {
            let cr = header_str(&resp, header::CONTENT_RANGE)
                .ok_or_else(|| VelocityError::Protocol("206 without Content-Range".into()))?;
            let (a, _b, total) = parse_content_range(&cr)
                .ok_or_else(|| VelocityError::Protocol(format!("bad Content-Range '{cr}'")))?;
            if a != 0 {
                return Err(VelocityError::Protocol(format!(
                    "probe asked for 0-0, got '{cr}'"
                )));
            }
            (total, total.is_some())
        }
        s if s.is_success() => (resp.content_length(), false),
        _ => return Err(status_error(&resp)),
    };

    let suggested_filename = header_str(&resp, header::CONTENT_DISPOSITION)
        .and_then(|cd| filename_from_content_disposition(&cd))
        .or_else(|| filename_from_url(&final_url));

    Ok(RemoteInfo {
        final_url,
        total_bytes: total,
        accepts_ranges: ranges,
        etag: header_str(&resp, header::ETAG),
        last_modified: header_str(&resp, header::LAST_MODIFIED),
        content_type: header_str(&resp, header::CONTENT_TYPE),
        suggested_filename,
    })
    // `resp` dropped here: any unread body closes the connection.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parsing() {
        assert_eq!(
            parse_content_range("bytes 0-0/1234"),
            Some((0, 0, Some(1234)))
        );
        assert_eq!(parse_content_range("bytes 10-19/*"), Some((10, 19, None)));
        assert_eq!(parse_content_range("bytes 10-9/100"), None);
        assert_eq!(parse_content_range("bytes 0-100/100"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(parse_content_range("bytes x-1/2"), None);
    }
}
