//! Native HLS (VOD) downloader.
//!
//! Fragments are fetched concurrently with bounded parallelism, each with its
//! own retry/backoff; every fragment URL (which comes from remote content) is
//! checked against the network policy. Fragments are written to a work
//! directory as `NNNNN.frag` via temp+rename, so a restart skips finished
//! fragments. After all fragments are present they are concatenated in order
//! (with the `EXT-X-MAP` init segment first for fMP4) and remuxed by FFmpeg.
//!
//! Not supported, by design: encrypted streams (`EXT-X-KEY` other than
//! `NONE`) — including SAMPLE-AES/DRM — and live playlists.

use crate::ffmpeg::Ffmpeg;
use futures_util::{stream, StreamExt};
use reqwest::Client;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
};
use tokio::sync::{mpsc, watch};
use url::Url;
use velocity_core::RetryPolicy;
use velocity_network::NetworkPolicy;

#[derive(Debug, thiserror::Error)]
pub enum HlsError {
    #[error("blocked: {0}")]
    Blocked(String),
    #[error("encrypted HLS streams are not supported")]
    Encrypted,
    #[error("live streams are not supported (no EXT-X-ENDLIST)")]
    Live,
    #[error("invalid playlist: {0}")]
    Playlist(String),
    #[error("fragment {index} failed: {reason}")]
    Fragment { index: usize, reason: String },
    #[error("cancelled")]
    Cancelled,
    #[error("ffmpeg: {0}")]
    Ffmpeg(#[from] crate::ffmpeg::FfmpegError),
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("http: {0}")]
    Http(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub uri: String,
    pub bandwidth: u64,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlaylist {
    pub init: Option<String>,
    pub segments: Vec<(String, f64)>,
    pub ended: bool,
    pub encrypted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Playlist {
    Master(Vec<Variant>),
    Media(MediaPlaylist),
}

fn attr(line: &str, key: &str) -> Option<String> {
    // attribute lists: KEY=VALUE or KEY="VALUE", comma separated
    let mut rest = line.split_once(':')?.1;
    while !rest.is_empty() {
        let (k, after) = rest.split_once('=')?;
        let (v, next) = if let Some(stripped) = after.strip_prefix('"') {
            let end = stripped.find('"')?;
            (
                &stripped[..end],
                stripped[end + 1..].trim_start_matches(','),
            )
        } else {
            match after.split_once(',') {
                Some((v, n)) => (v, n),
                None => (after, ""),
            }
        };
        if k.trim() == key {
            return Some(v.to_string());
        }
        rest = next;
    }
    None
}

pub fn parse_playlist(text: &str) -> Result<Playlist, HlsError> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    if lines.next() != Some("#EXTM3U") {
        return Err(HlsError::Playlist("missing #EXTM3U".into()));
    }
    let mut variants = Vec::new();
    let mut media = MediaPlaylist {
        init: None,
        segments: Vec::new(),
        ended: false,
        encrypted: false,
    };
    let mut pending_dur: Option<f64> = None;
    while let Some(l) = lines.next() {
        if l.starts_with("#EXT-X-STREAM-INF") {
            let bandwidth = attr(l, "BANDWIDTH")
                .and_then(|b| b.parse().ok())
                .unwrap_or(0);
            let height = attr(l, "RESOLUTION")
                .and_then(|r| r.split_once('x').and_then(|(_, h)| h.parse().ok()));
            if let Some(uri) = lines.next().filter(|u| !u.starts_with('#')) {
                variants.push(Variant {
                    uri: uri.to_string(),
                    bandwidth,
                    height,
                });
            }
        } else if let Some(d) = l.strip_prefix("#EXTINF:") {
            pending_dur = d
                .split(',')
                .next()
                .and_then(|x| x.trim().parse().ok())
                .or(Some(0.0));
        } else if l.starts_with("#EXT-X-KEY") {
            if attr(l, "METHOD").as_deref() != Some("NONE") {
                media.encrypted = true;
            }
        } else if l.starts_with("#EXT-X-SESSION-KEY") {
            media.encrypted = true;
        } else if l.starts_with("#EXT-X-MAP") {
            media.init = attr(l, "URI");
        } else if l == "#EXT-X-ENDLIST" {
            media.ended = true;
        } else if !l.starts_with('#') {
            if let Some(d) = pending_dur.take() {
                media.segments.push((l.to_string(), d));
            }
        }
    }
    if !variants.is_empty() {
        return Ok(Playlist::Master(variants));
    }
    Ok(Playlist::Media(media))
}

#[derive(Debug, Clone, Default)]
pub struct HlsProgress {
    pub fragments_done: u64,
    pub fragments_total: u64,
    pub bytes: u64,
}

pub struct HlsDownloader {
    pub client: Client,
    pub policy: NetworkPolicy,
    pub concurrency: usize,
    pub retry: RetryPolicy,
    pub max_height: Option<u32>,
    pub ffmpeg: Option<Ffmpeg>,
}

impl HlsDownloader {
    async fn get_text(&self, url: &Url) -> Result<String, HlsError> {
        self.policy
            .check_url(url)
            .map_err(|v| HlsError::Blocked(v.0))?;
        let r = self
            .client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| HlsError::Http(e.to_string()))?;
        if !r.status().is_success() {
            return Err(HlsError::Http(format!("{} for playlist", r.status())));
        }
        r.text().await.map_err(|e| HlsError::Http(e.to_string()))
    }

    /// Resolve master → media playlist and return (media url, playlist).
    pub async fn resolve(&self, url: &str) -> Result<(Url, MediaPlaylist), HlsError> {
        let mut u = self
            .policy
            .parse_and_check(url)
            .map_err(|v| HlsError::Blocked(v.0))?;
        for _ in 0..3 {
            match parse_playlist(&self.get_text(&u).await?)? {
                Playlist::Media(m) => {
                    if m.encrypted {
                        return Err(HlsError::Encrypted);
                    }
                    if !m.ended {
                        return Err(HlsError::Live);
                    }
                    if m.segments.is_empty() {
                        return Err(HlsError::Playlist("no segments".into()));
                    }
                    return Ok((u, m));
                }
                Playlist::Master(vs) => {
                    let best = vs
                        .iter()
                        .filter(|v| {
                            self.max_height
                                .is_none_or(|m| v.height.is_none_or(|h| h <= m))
                        })
                        .max_by_key(|v| (v.height.unwrap_or(0), v.bandwidth))
                        .or_else(|| vs.iter().min_by_key(|v| v.bandwidth))
                        .ok_or_else(|| HlsError::Playlist("no variants".into()))?;
                    u = u
                        .join(&best.uri)
                        .map_err(|e| HlsError::Playlist(e.to_string()))?;
                }
            }
        }
        Err(HlsError::Playlist(
            "too many nested master playlists".into(),
        ))
    }

    async fn fetch_fragment(&self, url: &Url, dest: &Path, index: usize) -> Result<u64, HlsError> {
        self.policy
            .check_url(url)
            .map_err(|v| HlsError::Blocked(v.0))?;
        let mut attempt = 0;
        loop {
            let res = async {
                let r = self
                    .client
                    .get(url.clone())
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                if !r.status().is_success() {
                    return Err(format!("HTTP {}", r.status()));
                }
                let expected = r.content_length();
                let body = r.bytes().await.map_err(|e| e.to_string())?;
                if body.is_empty() || expected.is_some_and(|n| n != body.len() as u64) {
                    return Err(format!(
                        "truncated fragment ({} bytes, expected {:?})",
                        body.len(),
                        expected
                    ));
                }
                Ok(body)
            }
            .await;
            match res {
                Ok(body) => {
                    let tmp = dest.with_extension("frag.tmp");
                    tokio::fs::write(&tmp, &body).await?;
                    tokio::fs::rename(&tmp, dest).await?;
                    return Ok(body.len() as u64);
                }
                Err(reason)
                    if attempt + 1 >= self.retry.max_attempts
                        || reason.starts_with("HTTP 4") && !reason.contains("429") =>
                {
                    return Err(HlsError::Fragment { index, reason });
                }
                Err(_) => {
                    tokio::time::sleep(self.retry.delay(attempt, None)).await;
                    attempt += 1;
                }
            }
        }
    }

    /// Download a VOD playlist into `out` (extension decides the container).
    pub async fn download(
        &self,
        url: &str,
        out: &Path,
        progress: Option<mpsc::Sender<HlsProgress>>,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<PathBuf, HlsError> {
        let (base, pl) = self.resolve(url).await?;
        let work = out.with_extension("velocity-hls");
        tokio::fs::create_dir_all(&work).await?;
        let mut jobs: Vec<(usize, Url, PathBuf)> = Vec::new();
        if let Some(init) = &pl.init {
            jobs.push((
                0,
                base.join(init)
                    .map_err(|e| HlsError::Playlist(e.to_string()))?,
                work.join("00000.init"),
            ));
        }
        for (i, (uri, _)) in pl.segments.iter().enumerate() {
            let u = base
                .join(uri)
                .map_err(|e| HlsError::Playlist(e.to_string()))?;
            jobs.push((i + 1, u, work.join(format!("{:05}.frag", i + 1))));
        }
        let total = jobs.len() as u64;
        let done = Arc::new(AtomicU64::new(0));
        let bytes = Arc::new(AtomicU64::new(0));
        let todo: Vec<_> = jobs
            .iter()
            .filter(|(_, _, p)| !p.exists())
            .cloned()
            .collect();
        done.store(total - todo.len() as u64, Relaxed);

        let fetches = stream::iter(todo.into_iter().map(|(i, u, p)| {
            let done = done.clone();
            let bytes = bytes.clone();
            let progress = progress.clone();
            async move {
                let n = self.fetch_fragment(&u, &p, i).await?;
                let d = done.fetch_add(1, Relaxed) + 1;
                let b = bytes.fetch_add(n, Relaxed) + n;
                if let Some(tx) = &progress {
                    let _ = tx.try_send(HlsProgress {
                        fragments_done: d,
                        fragments_total: total,
                        bytes: b,
                    });
                }
                Ok::<_, HlsError>(())
            }
        }))
        .buffer_unordered(self.concurrency.clamp(1, 32));
        tokio::pin!(fetches);
        loop {
            tokio::select! {
                n = fetches.next() => match n {
                    Some(r) => r?,
                    None => break,
                },
                _ = async { let _ = cancel.wait_for(|c| *c).await; } => return Err(HlsError::Cancelled),
            }
        }

        // every fragment must exist before assembly
        for (i, _, p) in &jobs {
            if !p.exists() {
                return Err(HlsError::Fragment {
                    index: *i,
                    reason: "missing after download".into(),
                });
            }
        }
        let joined = work.join("joined.bin");
        {
            use tokio::io::AsyncWriteExt;
            let mut f = tokio::fs::File::create(&joined).await?;
            for (_, _, p) in &jobs {
                let data = tokio::fs::read(p).await?;
                f.write_all(&data).await?;
            }
            f.sync_all().await?;
        }
        let result = match &self.ffmpeg {
            Some(ff) => {
                let probe = ff.remux(&joined, out).await?;
                let expected: f64 = pl.segments.iter().map(|(_, d)| d).sum();
                if let Some(d) = probe.duration_secs {
                    if (d - expected).abs() > 1.0 + expected * 0.02 {
                        let _ = std::fs::remove_file(out);
                        return Err(HlsError::Playlist(format!(
                            "duration {d:.2}s does not match playlist {expected:.2}s"
                        )));
                    }
                }
                out.to_path_buf()
            }
            None => {
                let ts = out.with_extension(if pl.init.is_some() { "mp4" } else { "ts" });
                tokio::fs::rename(&joined, &ts).await?;
                ts
            }
        };
        let _ = tokio::fs::remove_dir_all(&work).await;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_master_and_media() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"\nlow/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720\nhi/index.m3u8\n";
        match parse_playlist(master).unwrap() {
            Playlist::Master(v) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0].height, Some(360));
                assert_eq!(
                    v[1],
                    Variant {
                        uri: "hi/index.m3u8".into(),
                        bandwidth: 2_500_000,
                        height: Some(720)
                    }
                );
            }
            p => panic!("{p:?}"),
        }
        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:2.0,\na.m4s\n#EXTINF:1.5,\nb.m4s\n#EXT-X-ENDLIST\n";
        match parse_playlist(media).unwrap() {
            Playlist::Media(m) => {
                assert_eq!(m.init.as_deref(), Some("init.mp4"));
                assert_eq!(
                    m.segments,
                    vec![("a.m4s".into(), 2.0), ("b.m4s".into(), 1.5)]
                );
                assert!(m.ended && !m.encrypted);
            }
            p => panic!("{p:?}"),
        }
        let enc = "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:2,\na.ts\n#EXT-X-ENDLIST";
        assert!(matches!(parse_playlist(enc).unwrap(), Playlist::Media(m) if m.encrypted));
        assert!(parse_playlist("not a playlist").is_err());
    }
}
