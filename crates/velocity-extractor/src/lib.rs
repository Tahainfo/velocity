//! yt-dlp provider.
//!
//! * Arguments are passed as an argv array (never through a shell) and the
//!   URL is always placed after `--`, so a "URL" beginning with `-` cannot be
//!   interpreted as an option.
//! * Metadata comes from `-J` (structured JSON), progress from a JSON
//!   `--progress-template`, the final path from `--print after_move:`.
//! * Options that make yt-dlp run commands (`--exec`, ...) are never used.
//! * Direct media URLs and request headers returned by yt-dlp stay in the
//!   backend: [`MediaInfo`] is what the UI sees and holds no signed URLs.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::{mpsc, watch},
};
use velocity_network::NetworkPolicy;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum ExtractError {
    #[error("yt-dlp was not found (install it or set its path in Settings)")]
    NotInstalled,
    #[error("blocked: {0}")]
    Blocked(String),
    #[error("this site or URL is not supported")]
    Unsupported,
    #[error("the content requires signing in or is private")]
    AuthRequired,
    #[error("the content is DRM-protected; VELOCITY does not circumvent DRM")]
    Drm,
    #[error("the content is unavailable (removed, region-locked or age-restricted)")]
    Unavailable,
    #[error("the site is rate limiting requests (HTTP 429); try again later")]
    RateLimited,
    #[error("network error: {0}")]
    Network(String),
    #[error("timed out")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
    #[error("yt-dlp failed: {0}")]
    Failed(String),
}

/// Classify yt-dlp stderr into actionable errors.
pub fn classify_stderr(stderr: &str) -> ExtractError {
    let s = stderr.to_ascii_lowercase();
    let last = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .unwrap_or("")
        .trim()
        .to_string();
    if s.contains("unsupported url") {
        ExtractError::Unsupported
    } else if s.contains("drm") {
        ExtractError::Drm
    } else if s.contains("http error 429") || s.contains("too many requests") {
        ExtractError::RateLimited
    } else if s.contains("sign in")
        || s.contains("login required")
        || s.contains("private video")
        || s.contains("requires authentication")
        || s.contains("cookies")
    {
        ExtractError::AuthRequired
    } else if s.contains("video unavailable")
        || s.contains("is not available")
        || s.contains("has been removed")
        || s.contains("geo restrict")
        || s.contains("not available in your country")
        || s.contains("age-restricted")
        || s.contains("age restricted")
    {
        ExtractError::Unavailable
    } else if s.contains("unable to download webpage")
        || s.contains("connection")
        || s.contains("timed out")
        || s.contains("name or service not known")
        || s.contains("proxy")
    {
        ExtractError::Network(last)
    } else {
        ExtractError::Failed(if last.is_empty() {
            stderr.lines().last().unwrap_or("").to_string()
        } else {
            last
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormat {
    pub format_id: String,
    pub ext: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub tbr: Option<f64>,
    pub filesize: Option<u64>,
    pub protocol: Option<String>,
    pub has_video: bool,
    pub has_audio: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub id: String,
    pub title: String,
    pub webpage_url: String,
    pub extractor: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<f64>,
    pub thumbnail: Option<String>,
    pub formats: Vec<MediaFormat>,
    pub subtitles: Vec<String>,
    pub is_live: bool,
    /// Quality presets that are actually achievable with the formats present.
    pub presets: Vec<QualityPreset>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    Best,
    P2160,
    P1440,
    P1080,
    P720,
    P480,
    AudioOnly,
}

impl QualityPreset {
    pub fn height(self) -> Option<u32> {
        match self {
            Self::P2160 => Some(2160),
            Self::P1440 => Some(1440),
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
            _ => None,
        }
    }

    /// yt-dlp format selector. Prefers separate best video+audio (merged
    /// without re-encoding), falling back to the best single file.
    pub fn selector(self) -> String {
        match self {
            Self::Best => "bv*+ba/b".into(),
            Self::AudioOnly => "ba/b".into(),
            p => {
                let h = p.height().unwrap();
                format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
            }
        }
    }
}

fn opt_str(v: &serde_json::Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(str::to_string)
}
fn opt_f(v: &serde_json::Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}
fn codec_present(c: &Option<String>) -> bool {
    c.as_deref().is_some_and(|c| c != "none")
}

/// Parse `yt-dlp -J` output.
pub fn parse_info(json: &str) -> Result<MediaInfo, ExtractError> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| ExtractError::Failed(format!("invalid JSON from yt-dlp: {e}")))?;
    if v.get("_type").and_then(|t| t.as_str()) == Some("playlist") {
        return Err(ExtractError::Failed(
            "playlists are not supported yet; paste a single item URL".into(),
        ));
    }
    let raw_formats: Vec<serde_json::Value> = match v.get("formats").and_then(|f| f.as_array()) {
        Some(a) => a.clone(),
        None => vec![v.clone()], // single-format result
    };
    let mut formats = Vec::new();
    for f in &raw_formats {
        let Some(id) = opt_str(f, "format_id") else {
            continue;
        };
        let vcodec = opt_str(f, "vcodec");
        let acodec = opt_str(f, "acodec");
        let width = opt_f(f, "width").map(|x| x as u32);
        let height = opt_f(f, "height").map(|x| x as u32);
        // The generic extractor reports direct files with unknown (null) codecs
        // and often no resolution. Classify those by container instead of
        // dropping them.
        let ext = opt_str(f, "ext").unwrap_or_default().to_ascii_lowercase();
        let unknown = vcodec.is_none() && acodec.is_none();
        let audio_container = [
            "m4a", "mp3", "aac", "opus", "ogg", "oga", "flac", "wav", "weba",
        ]
        .contains(&ext.as_str());
        let has_video = codec_present(&vcodec)
            || (vcodec.is_none() && height.is_some())
            || (unknown && !audio_container);
        let has_audio = codec_present(&acodec) || unknown;
        if f.get("has_drm").and_then(|d| d.as_bool()) == Some(true) {
            continue; // never offer DRM formats
        }
        if opt_str(f, "protocol").as_deref() == Some("mhtml") {
            continue; // storyboards
        }
        formats.push(MediaFormat {
            format_id: id,
            ext: opt_str(f, "ext"),
            width,
            height,
            fps: opt_f(f, "fps"),
            vcodec,
            acodec,
            tbr: opt_f(f, "tbr"),
            filesize: opt_f(f, "filesize")
                .or_else(|| opt_f(f, "filesize_approx"))
                .map(|x| x as u64),
            protocol: opt_str(f, "protocol"),
            has_video,
            has_audio,
            note: opt_str(f, "format_note"),
        });
    }
    let max_h = formats
        .iter()
        .filter(|f| f.has_video)
        .filter_map(|f| f.height)
        .max();
    let any_audio = formats.iter().any(|f| f.has_audio);
    let mut presets = vec![QualityPreset::Best];
    for p in [
        QualityPreset::P2160,
        QualityPreset::P1440,
        QualityPreset::P1080,
        QualityPreset::P720,
        QualityPreset::P480,
    ] {
        let h = p.height().unwrap();
        // offer a cap only if something at least that tall exists (otherwise it equals Best)
        if formats.iter().any(|f| f.has_video && f.height == Some(h))
            || max_h.is_some_and(|m| m > h)
        {
            presets.push(p);
        }
    }
    if any_audio {
        presets.push(QualityPreset::AudioOnly);
    }
    let mut subtitles: Vec<String> = v
        .get("subtitles")
        .and_then(|s| s.as_object())
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    subtitles.sort();
    Ok(MediaInfo {
        id: opt_str(&v, "id").unwrap_or_default(),
        title: opt_str(&v, "title").unwrap_or_else(|| "untitled".into()),
        webpage_url: opt_str(&v, "webpage_url")
            .or_else(|| opt_str(&v, "original_url"))
            .unwrap_or_default(),
        extractor: opt_str(&v, "extractor_key")
            .or_else(|| opt_str(&v, "extractor"))
            .unwrap_or_default(),
        uploader: opt_str(&v, "uploader").or_else(|| opt_str(&v, "channel")),
        duration_secs: opt_f(&v, "duration"),
        thumbnail: opt_str(&v, "thumbnail"),
        formats,
        subtitles,
        is_live: v.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false),
        presets,
    })
}

/// Progress event parsed from our JSON `--progress-template`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaProgress {
    pub status: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_secs: Option<f64>,
    pub fragment_index: Option<u64>,
    pub fragment_count: Option<u64>,
    /// "download", "merge", "postprocess"
    pub phase: String,
}

pub const PROGRESS_PREFIX: &str = "VELOCITY-PROGRESS ";
pub const PATH_PREFIX: &str = "VELOCITY-PATH ";

pub fn parse_progress_line(line: &str) -> Option<MediaProgress> {
    let json = line.trim().strip_prefix(PROGRESS_PREFIX)?;
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let n = |k: &str| v.get(k).and_then(|x| x.as_f64());
    Some(MediaProgress {
        status: v
            .get("status")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        downloaded_bytes: n("downloaded_bytes").unwrap_or(0.0) as u64,
        total_bytes: n("total_bytes")
            .or_else(|| n("total_bytes_estimate"))
            .map(|x| x as u64),
        speed_bps: n("speed"),
        eta_secs: n("eta"),
        fragment_index: n("fragment_index").map(|x| x as u64),
        fragment_count: n("fragment_count").map(|x| x as u64),
        phase: "download".into(),
    })
}

#[derive(Debug, Clone)]
pub struct YtDlp {
    pub exe: PathBuf,
    pub ffmpeg_dir: Option<PathBuf>,
    pub policy: NetworkPolicy,
}

#[derive(Debug, Clone)]
pub struct MediaDownloadRequest {
    pub url: String,
    pub selector: String,
    pub out_dir: PathBuf,
    pub audio_only_extract: bool,
    /// Concurrent fragment downloads for HLS/DASH (yt-dlp `-N`).
    pub concurrent_fragments: u32,
    pub embed_subtitles: bool,
    pub timeout: Option<Duration>,
}

pub use velocity_media::discover_binary;

/// Resolves when cancellation is requested (no watch guard held across awaits).
async fn cancelled(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|c| *c).await;
}

impl YtDlp {
    pub fn discover(
        explicit: Option<&Path>,
        sidecar_dir: Option<&Path>,
        policy: NetworkPolicy,
    ) -> Result<Self, ExtractError> {
        let exe = discover_binary("yt-dlp", explicit, "VELOCITY_YTDLP", sidecar_dir)
            .ok_or(ExtractError::NotInstalled)?;
        let ffmpeg_dir = discover_binary("ffmpeg", None, "VELOCITY_FFMPEG", sidecar_dir)
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Ok(Self {
            exe,
            ffmpeg_dir,
            policy,
        })
    }

    fn base_cmd(&self) -> Command {
        let mut c = Command::new(&self.exe);
        c.kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args([
                "--ignore-config",
                "--no-playlist",
                "--no-warnings",
                "--color",
                "never",
            ]);
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW: no console flashing up from the GUI app
            c.creation_flags(0x0800_0000);
        }
        c
    }

    fn check_url(&self, url: &str) -> Result<(), ExtractError> {
        self.policy
            .parse_and_check(url)
            .map(|_| ())
            .map_err(|v| ExtractError::Blocked(v.0))
    }

    pub async fn version(&self) -> Result<String, ExtractError> {
        let out = self
            .base_cmd()
            .arg("--version")
            .output()
            .await
            .map_err(|_| ExtractError::NotInstalled)?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub async fn probe(&self, url: &str, timeout: Duration) -> Result<MediaInfo, ExtractError> {
        self.check_url(url)?;
        let mut c = self.base_cmd();
        c.args(["-J", "--skip-download", "--"]).arg(url);
        let out = tokio::time::timeout(timeout, c.output())
            .await
            .map_err(|_| ExtractError::Timeout)?
            .map_err(|_| ExtractError::NotInstalled)?;
        if !out.status.success() {
            return Err(classify_stderr(&String::from_utf8_lossy(&out.stderr)));
        }
        parse_info(&String::from_utf8_lossy(&out.stdout))
    }

    /// Run a download. Progress is sent on `progress`; flipping `cancel` to
    /// true kills the process. Returns the final file path.
    pub async fn download(
        &self,
        req: &MediaDownloadRequest,
        progress: mpsc::Sender<MediaProgress>,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<PathBuf, ExtractError> {
        self.check_url(&req.url)?;
        std::fs::create_dir_all(&req.out_dir).map_err(|e| ExtractError::Failed(e.to_string()))?;
        let mut c = self.base_cmd();
        // --print implies --quiet; --progress keeps the progress template output
        c.args(["--newline", "--progress"])
            .args([
                "--progress-template",
                &format!("download:{PROGRESS_PREFIX}%(progress)j"),
            ])
            .args(["--print", &format!("after_move:{PATH_PREFIX}%(filepath)s")])
            .args(["-f", &req.selector])
            .args(["-N", &req.concurrent_fragments.clamp(1, 16).to_string()])
            .arg("-P")
            .arg(&req.out_dir)
            .args(["-o", "%(title).150B [%(id)s].%(ext)s"])
            .args(["--windows-filenames", "--no-mtime", "--no-part"]);
        if req.audio_only_extract {
            c.args(["-x"]);
        }
        if req.embed_subtitles {
            c.args(["--embed-subs", "--sub-langs", "all,-live_chat"]);
        }
        if let Some(d) = &self.ffmpeg_dir {
            c.arg("--ffmpeg-location").arg(d);
        }
        c.arg("--").arg(&req.url);
        let mut child = c.spawn().map_err(|_| ExtractError::NotInstalled)?;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let err_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            let mut buf = String::new();
            while let Ok(Some(l)) = lines.next_line().await {
                if buf.len() < 64 * 1024 {
                    buf.push_str(&l);
                    buf.push('\n');
                }
            }
            buf
        });
        let mut lines = BufReader::new(stdout).lines();
        let mut final_path: Option<PathBuf> = None;
        let deadline = req.timeout.map(|t| tokio::time::Instant::now() + t);
        loop {
            let next = async {
                match deadline {
                    Some(d) => tokio::time::timeout_at(d, lines.next_line())
                        .await
                        .map_err(|_| ()),
                    None => Ok(lines.next_line().await),
                }
            };
            tokio::select! {
                l = next => match l {
                    Err(()) => { let _ = child.kill().await; return Err(ExtractError::Timeout); }
                    Ok(Ok(Some(line))) => {
                        if let Some(p) = parse_progress_line(&line) {
                            let _ = progress.try_send(p);
                        } else if let Some(p) = line.trim().strip_prefix(PATH_PREFIX) {
                            final_path = Some(PathBuf::from(p));
                        } else if line.contains("[Merger]") || line.contains("[ExtractAudio]") || line.contains("[FixupM3u8]") {
                            let _ = progress.try_send(MediaProgress { status: "processing".into(), phase: "merge".into(), ..Default::default() });
                        }
                    }
                    Ok(Ok(None)) | Ok(Err(_)) => break,
                },
                _ = cancelled(&mut cancel) => {
                    let _ = child.kill().await;
                    return Err(ExtractError::Cancelled);
                }
            }
        }
        let status = child
            .wait()
            .await
            .map_err(|e| ExtractError::Failed(e.to_string()))?;
        let stderr = err_task.await.unwrap_or_default();
        if !status.success() {
            return Err(classify_stderr(&stderr));
        }
        let p = final_path
            .ok_or_else(|| ExtractError::Failed("yt-dlp did not report an output file".into()))?;
        // the reported path must be inside the requested folder
        let canon_dir = std::fs::canonicalize(&req.out_dir).unwrap_or(req.out_dir.clone());
        let canon = std::fs::canonicalize(&p)
            .map_err(|e| ExtractError::Failed(format!("output missing: {e}")))?;
        let Ok(rel) = canon.strip_prefix(&canon_dir) else {
            return Err(ExtractError::Failed(
                "output escaped the download folder".into(),
            ));
        };
        // Report the path in the form the caller gave the folder in: on
        // Windows `canonicalize` returns `\\?\C:\...` (verbatim) paths, which
        // Explorer's "show in folder" and users do not expect.
        if req.out_dir.is_absolute() {
            Ok(req.out_dir.join(rel))
        } else {
            Ok(canon)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "id":"abc","title":"Sample clip","webpage_url":"https://example.com/v/abc","extractor_key":"Example",
      "uploader":"Someone","duration":12.5,"thumbnail":"https://example.com/t.jpg","is_live":false,
      "subtitles":{"en":[],"fr":[]},
      "formats":[
        {"format_id":"sb0","protocol":"mhtml","ext":"mhtml"},
        {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a.40.2","tbr":129.5,"filesize":200000},
        {"format_id":"137","ext":"mp4","vcodec":"avc1.640028","acodec":"none","height":1080,"width":1920,"fps":30,"tbr":4000},
        {"format_id":"22","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":720,"width":1280},
        {"format_id":"drm1","ext":"mp4","vcodec":"avc1","acodec":"none","height":2160,"has_drm":true}
      ]}"#;

    #[test]
    fn parses_metadata_and_only_offers_real_presets() {
        let i = parse_info(SAMPLE).unwrap();
        assert_eq!(i.title, "Sample clip");
        assert_eq!(i.formats.len(), 3, "storyboard and DRM formats removed");
        assert_eq!(i.subtitles, vec!["en", "fr"]);
        assert_eq!(
            i.presets,
            vec![
                QualityPreset::Best,
                QualityPreset::P1080,
                QualityPreset::P720,
                QualityPreset::P480,
                QualityPreset::AudioOnly
            ]
        );
        assert!(
            !i.presets.contains(&QualityPreset::P2160),
            "2160p only exists as DRM"
        );
        let a = i.formats.iter().find(|f| f.format_id == "140").unwrap();
        assert!(a.has_audio && !a.has_video);
    }

    #[test]
    fn generic_direct_file_is_offered() {
        // shape of `yt-dlp -J` for a plain https://host/clip.mp4
        let i = parse_info(r#"{"id":"clip","title":"clip","extractor_key":"Generic","formats":[{"format_id":"mp4","ext":"mp4","url":"http://x/clip.mp4","protocol":"http"}]}"#).unwrap();
        assert_eq!(i.formats.len(), 1);
        assert!(i.formats[0].has_video && i.formats[0].has_audio);
        assert_eq!(
            i.presets,
            vec![QualityPreset::Best, QualityPreset::AudioOnly]
        );
        let a = parse_info(r#"{"id":"s","title":"s","formats":[{"format_id":"0","ext":"mp3"}]}"#)
            .unwrap();
        assert!(a.formats[0].has_audio && !a.formats[0].has_video);
    }

    #[test]
    fn selectors() {
        assert_eq!(
            QualityPreset::P720.selector(),
            "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b"
        );
        assert_eq!(QualityPreset::Best.selector(), "bv*+ba/b");
    }

    #[test]
    fn progress_lines() {
        let p = parse_progress_line(r#"VELOCITY-PROGRESS {"status":"downloading","downloaded_bytes":1024,"total_bytes":4096,"speed":512.0,"eta":6,"fragment_index":3,"fragment_count":10}"#).unwrap();
        assert_eq!(
            (p.downloaded_bytes, p.total_bytes, p.fragment_index),
            (1024, Some(4096), Some(3))
        );
        assert!(parse_progress_line("[download] 10%").is_none());
        assert!(parse_progress_line("VELOCITY-PROGRESS {broken").is_none());
    }

    #[test]
    fn error_classification() {
        assert_eq!(
            classify_stderr("ERROR: Unsupported URL: https://x"),
            ExtractError::Unsupported
        );
        assert_eq!(
            classify_stderr("ERROR: [youtube] x: Sign in to confirm your age"),
            ExtractError::AuthRequired
        );
        assert_eq!(
            classify_stderr("ERROR: This video is DRM protected"),
            ExtractError::Drm
        );
        assert_eq!(
            classify_stderr("ERROR: HTTP Error 429: Too Many Requests"),
            ExtractError::RateLimited
        );
        assert!(matches!(
            classify_stderr("ERROR: Unable to download webpage: timed out"),
            ExtractError::Network(_)
        ));
        assert_eq!(
            classify_stderr("ERROR: [x] 1: This video is age-restricted"),
            ExtractError::Unavailable
        );
        assert_eq!(classify_stderr("ERROR: The uploader has not made this video available in your country; geo restricted"), ExtractError::Unavailable);
    }

    #[tokio::test]
    async fn rejects_option_injection_and_local_urls() {
        let y = YtDlp {
            exe: PathBuf::from("yt-dlp"),
            ffmpeg_dir: None,
            policy: NetworkPolicy::default(),
        };
        assert!(matches!(
            y.probe("--exec=calc.exe", Duration::from_secs(1)).await,
            Err(ExtractError::Blocked(_))
        ));
        assert!(matches!(
            y.probe("http://127.0.0.1/x", Duration::from_secs(1)).await,
            Err(ExtractError::Blocked(_))
        ));
        assert!(matches!(
            y.probe("file:///etc/passwd", Duration::from_secs(1)).await,
            Err(ExtractError::Blocked(_))
        ));
    }
}
