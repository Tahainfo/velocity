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
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, watch},
};
use velocity_network::NetworkPolicy;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum ExtractError {
    #[error("yt-dlp was not found (install it or set its path in Settings)")]
    NotInstalled,
    #[error("blocked: {0}")]
    Blocked(String),
    #[error("no video that VELOCITY can download was found on this page")]
    Unsupported,
    #[error("this content needs an account: it is private, for members only, or requires signing in. VELOCITY does not sign in to websites")]
    AuthRequired,
    #[error("this content is age-restricted and the site asks for a signed-in account")]
    AgeRestricted,
    #[error("the site asked to confirm that you are not a bot. Wait a while before trying again; a VPN or shared network often causes this")]
    BotCheck,
    #[error("this content is DRM-protected; VELOCITY does not circumvent DRM")]
    Drm,
    #[error("this content is not available in your country")]
    RegionLocked,
    #[error("this content is unavailable: it was removed or the link is wrong")]
    Unavailable,
    #[error("this live stream or premiere has not started yet")]
    NotStarted,
    #[error("the site refused the request (HTTP 403)")]
    Refused,
    #[error("the site refused the request and seems to accept only browsers")]
    BrowserOnly,
    #[error("the site is limiting requests (HTTP 429); try again later")]
    RateLimited,
    #[error("network error: {0}")]
    Network(String),
    #[error("the site took too long to answer")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
    #[error("yt-dlp could not read this page: {0}")]
    Failed(String),
}

impl ExtractError {
    /// Stable identifier used by the UI to pick a title and advice.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotInstalled => "ytdlp_missing",
            Self::Blocked(_) => "blocked",
            Self::Unsupported => "unsupported",
            Self::AuthRequired => "auth_required",
            Self::AgeRestricted => "age_restricted",
            Self::BotCheck => "bot_check",
            Self::Drm => "drm",
            Self::RegionLocked => "region_locked",
            Self::Unavailable => "unavailable",
            Self::NotStarted => "not_started",
            Self::Refused => "refused",
            Self::BrowserOnly => "browser_only",
            Self::RateLimited => "rate_limited",
            Self::Network(_) => "network",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::Failed(_) => "extractor",
        }
    }
}

fn is_warning(line: &str) -> bool {
    line.trim_start().starts_with("WARNING")
}

/// The last yt-dlp error line without the parts meant for bug reports.
fn error_line(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| {
            stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty() && !is_warning(l))
        })
        .unwrap_or("")
        .trim();
    let line = line.strip_prefix("ERROR:").unwrap_or(line).trim();
    let end = [
        "; please report",
        ". please report",
        " please report this issue",
    ]
    .iter()
    .filter_map(|m| line.to_ascii_lowercase().find(m))
    .min()
    .unwrap_or(line.len());
    line[..end].trim().to_string()
}

/// Classify yt-dlp stderr into actionable errors.
pub fn classify_stderr(stderr: &str) -> ExtractError {
    let last = error_line(stderr);
    // Only error lines count, and never the URLs in them: a page address may
    // well contain words such as "drm" or "login".
    let errors: Vec<&str> = stderr.lines().filter(|l| l.contains("ERROR")).collect();
    let text = if errors.is_empty() {
        let other: Vec<&str> = stderr.lines().filter(|l| !is_warning(l)).collect();
        other.join("\n")
    } else {
        errors.join("\n")
    };
    let s = text
        .split_whitespace()
        .filter(|w| !w.contains("://"))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
        .replace('\u{2019}', "'");
    let has = |needles: &[&str]| needles.iter().any(|n| s.contains(n));
    let word = |w: &str| {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t == w)
    };
    // The one warning that counts: yt-dlp wanted to appear as a browser for this
    // site and could not (it lacks curl_cffi, as on Android). 410 is included
    // because some sites answer so instead of 403.
    let no_browser = stderr
        .lines()
        .any(|l| is_warning(l) && l.contains("no impersonate target is available"));
    if no_browser && has(&["http error 403", "http error 410"]) {
        ExtractError::BrowserOnly
    } else if has(&[
        "unsupported url",
        "no video formats found",
        "no media found",
        "there is no video",
        "there's no video",
    ]) {
        ExtractError::Unsupported
    } else if word("drm") {
        ExtractError::Drm
    } else if has(&["http error 429", "too many requests"]) {
        ExtractError::RateLimited
    } else if has(&["not a bot"]) {
        ExtractError::BotCheck
    } else if has(&["confirm your age", "age-restricted", "age restricted"]) {
        ExtractError::AgeRestricted
    } else if has(&[
        "premieres in",
        "live event will begin",
        "has not started",
        "is offline",
        "not currently live",
    ]) {
        ExtractError::NotStarted
    } else if has(&[
        "geo restrict",
        "geo-restrict",
        "your country",
        "your location",
    ]) {
        ExtractError::RegionLocked
    } else if has(&[
        "sign in",
        "login required",
        "log in",
        "logged-in",
        "private video",
        "video is private",
        "requires authentication",
        "members-only",
        "members only",
        "subscribers",
        "cookies",
    ]) {
        ExtractError::AuthRequired
    } else if has(&[
        "unavailable",
        "is not available",
        "has been removed",
        "no longer available",
        "does not exist",
        "http error 404",
        "http error 410",
    ]) {
        ExtractError::Unavailable
    } else if has(&["http error 403"]) {
        ExtractError::Refused
    } else if has(&[
        "unable to download",
        "connection",
        "timed out",
        "name or service not known",
        "getaddrinfo failed",
        "proxy",
    ]) {
        ExtractError::Network(last)
    } else {
        ExtractError::Failed(last)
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
    if is_playlist(&v) {
        // A page with one embedded video is reported as a playlist of one.
        return match v.get("entries").and_then(|e| e.as_array()) {
            Some(e) if e.len() == 1 => parse_info(&e[0].to_string()),
            Some(e) if e.is_empty() => Err(ExtractError::Unsupported),
            _ => Err(ExtractError::Failed(
                "this link contains several videos; inspect it as a playlist".into(),
            )),
        };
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

/// Most playlist entries listed in one inspection.
pub const PLAYLIST_LIMIT: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub url: String,
    pub title: Option<String>,
    pub duration_secs: Option<f64>,
    pub thumbnail: Option<String>,
    pub uploader: Option<String>,
    /// The entry is itself a list (for example a channel's "Videos" tab).
    pub is_playlist: bool,
    /// Listed by the site but private or deleted.
    pub unavailable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    pub title: String,
    pub webpage_url: String,
    pub extractor: String,
    pub uploader: Option<String>,
    pub entries: Vec<PlaylistEntry>,
    /// Number of items according to the site, when it says so.
    pub total_count: Option<u64>,
    /// More than [`PLAYLIST_LIMIT`] items exist; only the first ones are listed.
    pub truncated: bool,
}

/// What a link turned out to be.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Probe {
    Video(MediaInfo),
    Playlist(PlaylistInfo),
}

fn is_playlist(v: &serde_json::Value) -> bool {
    matches!(
        v.get("_type").and_then(|t| t.as_str()),
        Some("playlist" | "multi_video")
    )
}

fn collect_entries(v: &serde_json::Value, page: &str, out: &mut Vec<PlaylistEntry>, depth: u8) {
    for e in v
        .get("entries")
        .and_then(|e| e.as_array())
        .into_iter()
        .flatten()
    {
        if is_playlist(e) && depth < 3 {
            collect_entries(e, page, out, depth + 1);
            continue;
        }
        let is_link = matches!(
            e.get("_type").and_then(|t| t.as_str()),
            Some("url" | "url_transparent")
        );
        // For a fully extracted item "url" would be a direct, possibly signed
        // media address; only its page address may leave the backend.
        let url = if is_link {
            opt_str(e, "url")
        } else {
            opt_str(e, "webpage_url").filter(|u| u != page)
        };
        let Some(url) = url.filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        else {
            continue;
        };
        let title = opt_str(e, "title");
        let ie = opt_str(e, "ie_key")
            .unwrap_or_default()
            .to_ascii_lowercase();
        out.push(PlaylistEntry {
            url,
            unavailable: matches!(
                title.as_deref(),
                Some("[Private video]" | "[Deleted video]")
            ),
            title,
            duration_secs: opt_f(e, "duration"),
            thumbnail: opt_str(e, "thumbnail").or_else(|| {
                e.get("thumbnails")
                    .and_then(|t| t.as_array())
                    .and_then(|t| t.last())
                    .and_then(|t| opt_str(t, "url"))
            }),
            uploader: opt_str(e, "uploader").or_else(|| opt_str(e, "channel")),
            is_playlist: ["tab", "playlist", "channel", "album"]
                .iter()
                .any(|k| ie.ends_with(k)),
        });
    }
}

/// Parse `yt-dlp --flat-playlist -J` output for a playlist.
fn parse_playlist(v: &serde_json::Value) -> Result<PlaylistInfo, ExtractError> {
    let webpage_url = opt_str(v, "webpage_url").unwrap_or_default();
    let mut entries = Vec::new();
    collect_entries(v, &webpage_url, &mut entries, 0);
    if entries.is_empty() {
        let listed = v
            .get("entries")
            .and_then(|e| e.as_array())
            .is_some_and(|e| !e.is_empty());
        return Err(ExtractError::Failed(
            if listed {
                "this page has several videos without a link of their own"
            } else {
                "this playlist is empty"
            }
            .into(),
        ));
    }
    let truncated = entries.len() > PLAYLIST_LIMIT;
    entries.truncate(PLAYLIST_LIMIT);
    Ok(PlaylistInfo {
        title: opt_str(v, "title").unwrap_or_else(|| "Playlist".into()),
        webpage_url,
        extractor: opt_str(v, "extractor_key").unwrap_or_default(),
        uploader: opt_str(v, "uploader").or_else(|| opt_str(v, "channel")),
        entries,
        total_count: v.get("playlist_count").and_then(|c| c.as_u64()),
        truncated,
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

/// What to ask yt-dlp about a link.
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    /// The video itself, with all its formats.
    Video,
    /// A video, or the list of a page that has several.
    Page,
    /// The playlist that a video link belongs to.
    WholePlaylist,
}

/// A loaded yt-dlp that waits for a link, see [`YtDlp::warm_up`].
/// It ends when dropped.
pub struct WarmProbe {
    child: Child,
    exe: PathBuf,
}

impl ExtractError {
    /// The short route to YouTube may fail where the full one works.
    fn may_need_full_route(&self) -> bool {
        matches!(
            self,
            Self::Failed(_) | Self::Refused | Self::BrowserOnly | Self::Unavailable
        )
    }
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
        // On Android yt-dlp is a Python program next to its own interpreter.
        let beside = |name: &str| self.exe.with_file_name(name);
        let python = beside("velocity-python");
        let mut c = if python.is_file() {
            let mut c = Command::new(python);
            c.arg(&self.exe);
            c
        } else {
            Command::new(&self.exe)
        };
        velocity_media::apply_tool_env(&mut c);
        c.kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // warnings stay on: `classify_stderr` needs one of them
            .args(["--ignore-config", "--color", "never"]);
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
        parse_info(&self.dump_json(url, Scope::Video, None, timeout).await?)
    }

    /// Inspect a link that may be one video or a list. Lists are read without
    /// opening every item, so large playlists stay fast. `whole_playlist`
    /// decides what a link to a video *inside* a playlist means.
    pub async fn inspect(
        &self,
        url: &str,
        whole_playlist: bool,
        warm: Option<WarmProbe>,
        timeout: Duration,
    ) -> Result<Probe, ExtractError> {
        self.check_url(url)?;
        let scope = if whole_playlist {
            Scope::WholePlaylist
        } else {
            Scope::Page
        };
        let json = self.dump_json(url, scope, warm, timeout).await?;
        let v: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| ExtractError::Failed(format!("invalid JSON from yt-dlp: {e}")))?;
        if !is_playlist(&v) {
            return parse_info(&json).map(Probe::Video);
        }
        let count = v
            .get("entries")
            .and_then(|e| e.as_array())
            .map_or(0, Vec::len);
        if count == 1 && !whole_playlist {
            if let Ok(p) = parse_playlist(&v) {
                if p.entries.iter().any(|e| e.is_playlist) {
                    return Ok(Probe::Playlist(p));
                }
            }
            return self.probe(url, timeout).await.map(Probe::Video);
        }
        parse_playlist(&v).map(Probe::Playlist)
    }

    /// The JavaScript engine that comes with the Android app. yt-dlp needs one
    /// for some YouTube formats; elsewhere it finds the user's own.
    fn js_engine(&self) -> Option<PathBuf> {
        Some(self.exe.with_file_name("velocity-qjs")).filter(|p| p.is_file())
    }

    fn with_js(&self, c: &mut Command) {
        if let Some(qjs) = self.js_engine() {
            c.arg("--js-runtimes")
                .arg(format!("quickjs:{}", qjs.display()));
        }
    }

    /// Start yt-dlp so that it loads and then waits on stdin for a link.
    fn spawn_probe(&self, scope: Scope, js: bool) -> Result<Child, ExtractError> {
        let mut c = self.base_cmd();
        if js {
            self.with_js(&mut c);
        }
        c.stdin(Stdio::piped()).arg(match scope {
            Scope::WholePlaylist => "--yes-playlist",
            _ => "--no-playlist",
        });
        if scope != Scope::Video {
            c.args(["--flat-playlist", "-I"])
                .arg(format!("1:{}", PLAYLIST_LIMIT + 1));
        }
        c.args(["-J", "--skip-download", "--batch-file", "-"]);
        c.spawn().map_err(|_| ExtractError::NotInstalled)
    }

    /// Load yt-dlp ahead of time. Loading takes a good part of the time that a
    /// short request needs, most of all on phones.
    pub fn warm_up(&self) -> Result<WarmProbe, ExtractError> {
        Ok(WarmProbe {
            child: self.spawn_probe(Scope::Page, false)?,
            exe: self.exe.clone(),
        })
    }

    /// Hand the link to a started process. `Ok(None)`: it ended without a word,
    /// for example because the system needed its memory.
    async fn ask(
        mut child: Child,
        url: &str,
        timeout: Duration,
    ) -> Result<Option<String>, ExtractError> {
        let run = async {
            if let Some(mut stdin) = child.stdin.take() {
                // a process that is already gone shows in its exit status
                let _ = stdin.write_all(format!("{url}\n").as_bytes()).await;
            }
            child.wait_with_output().await
        };
        let out = tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| ExtractError::Timeout)?
            .map_err(|_| ExtractError::NotInstalled)?;
        if out.status.success() {
            return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("ERROR") {
            return Err(classify_stderr(&stderr));
        }
        Ok(None)
    }

    /// Ask yt-dlp about a link and return its JSON.
    ///
    /// The first try goes without the bundled JavaScript engine: yt-dlp then
    /// takes a route to YouTube with fewer requests and no script to run. That
    /// is enough to show a video. The full route follows if this fails, and is
    /// always used for the download itself.
    async fn dump_json(
        &self,
        url: &str,
        scope: Scope,
        warm: Option<WarmProbe>,
        timeout: Duration,
    ) -> Result<String, ExtractError> {
        let url = url.trim();
        // the link becomes a line of input
        if url.contains(|c: char| c.is_control() || c.is_whitespace()) {
            return Err(ExtractError::Unsupported);
        }
        if let Some(w) = warm.filter(|w| scope == Scope::Page && w.exe == self.exe) {
            match Self::ask(w.child, url, timeout).await {
                Ok(Some(json)) => return Ok(json),
                Ok(None) => {}
                Err(e) if self.js_engine().is_some() && e.may_need_full_route() => {
                    return self.full_route(url, scope, timeout).await
                }
                Err(e) => return Err(e),
            }
        }
        let child = self.spawn_probe(scope, false)?;
        match Self::ask(child, url, timeout).await {
            Ok(Some(json)) => Ok(json),
            Err(e) if self.js_engine().is_some() && e.may_need_full_route() => {
                self.full_route(url, scope, timeout).await
            }
            Ok(None) => Err(ExtractError::Failed("it stopped without an answer".into())),
            Err(e) => Err(e),
        }
    }

    async fn full_route(
        &self,
        url: &str,
        scope: Scope,
        timeout: Duration,
    ) -> Result<String, ExtractError> {
        let child = self.spawn_probe(scope, true)?;
        Self::ask(child, url, timeout)
            .await?
            .ok_or_else(|| ExtractError::Failed("it stopped without an answer".into()))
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
        self.with_js(&mut c);
        // --print implies --quiet; --progress keeps the progress template output
        c.args(["--no-playlist", "--newline", "--progress"])
            .args([
                "--progress-template",
                &format!("download:{PROGRESS_PREFIX}%(progress)j"),
            ])
            // As JSON (`j`), because it is plain ASCII: a Windows pipe drops
            // the characters its code page lacks, and the file is then lost.
            .args(["--print", &format!("after_move:{PATH_PREFIX}%(filepath)j")])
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
            let mut lines = BufReader::new(stderr).split(b'\n');
            let mut buf = String::new();
            while let Ok(Some(l)) = lines.next_segment().await {
                let l = String::from_utf8_lossy(&l);
                if buf.len() < 64 * 1024 {
                    buf.push_str(&l);
                    buf.push('\n');
                }
            }
            buf
        });
        // not `lines()`: it stops at the first byte that is not UTF-8
        let mut lines = BufReader::new(stdout).split(b'\n');
        let mut final_path: Option<PathBuf> = None;
        let deadline = req.timeout.map(|t| tokio::time::Instant::now() + t);
        loop {
            let next = async {
                match deadline {
                    Some(d) => tokio::time::timeout_at(d, lines.next_segment())
                        .await
                        .map_err(|_| ()),
                    None => Ok(lines.next_segment().await),
                }
            };
            tokio::select! {
                l = next => match l {
                    Err(()) => { let _ = child.kill().await; return Err(ExtractError::Timeout); }
                    Ok(Ok(Some(line))) => {
                        let line = String::from_utf8_lossy(&line);
                        if let Some(p) = parse_progress_line(&line) {
                            let _ = progress.try_send(p);
                        } else if let Some(p) = line.trim().strip_prefix(PATH_PREFIX) {
                            final_path = serde_json::from_str::<String>(p).ok().map(PathBuf::from);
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
            ExtractError::AgeRestricted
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
            ExtractError::AgeRestricted
        );
        assert_eq!(classify_stderr("ERROR: The uploader has not made this video available in your country; geo restricted"), ExtractError::RegionLocked);
        for (line, want) in [
            (
                "ERROR: [youtube] x: Sign in to confirm you\u{2019}re not a bot. Use --cookies",
                ExtractError::BotCheck,
            ),
            (
                "ERROR: [youtube] x: Private video. Sign in if you've been granted access",
                ExtractError::AuthRequired,
            ),
            (
                "ERROR: [youtube] x: Premieres in 3 hours",
                ExtractError::NotStarted,
            ),
            (
                "ERROR: [generic] Unable to download webpage: HTTP Error 404: Not Found",
                ExtractError::Unavailable,
            ),
            (
                "ERROR: [generic] Unable to download webpage: HTTP Error 403: Forbidden",
                ExtractError::Refused,
            ),
        ] {
            assert_eq!(classify_stderr(line), want, "{line}");
        }
    }

    #[test]
    fn urls_and_warnings_do_not_decide_the_error() {
        assert!(matches!(
            classify_stderr("WARNING: cookies are old\nERROR: [x] Unable to parse https://site.example/drm/login"),
            ExtractError::Failed(_)
        ));
        assert_eq!(
            classify_stderr("ERROR: [x] 1: Something broke; please report this issue on https://github.com/yt-dlp"),
            ExtractError::Failed("[x] 1: Something broke".into())
        );
    }

    /// What yt-dlp 2026.12.12 printed on a phone and on a PC without
    /// `curl_cffi`; only the name of the site and the id are changed.
    const NO_TARGET: &str = "WARNING: [Example] The extractor is attempting impersonation, but no impersonate target is available. If you encounter errors, then see  https://github.com/yt-dlp/yt-dlp#impersonation  for information on installing the required dependencies";
    const FORBIDDEN: &str = "ERROR: [Example] 123: Unable to download webpage: HTTP Error 403: Forbidden (caused by <HTTPError 403: Forbidden>)";
    const GONE: &str = "ERROR: [Example] 123: Unable to download webpage: HTTP Error 410: Gone (caused by <HTTPError 410: Gone>)";

    #[test]
    fn refusal_without_impersonation_has_its_own_error() {
        for error in [FORBIDDEN, GONE] {
            let e = classify_stderr(&format!("{NO_TARGET}\n{error}\n"));
            assert_eq!(e.code(), "browser_only", "{error}");
        }
        // both are needed: the warning and the refusal
        assert_eq!(classify_stderr(FORBIDDEN), ExtractError::Refused);
        assert_eq!(classify_stderr(GONE), ExtractError::Unavailable);
        let other = "ERROR: [Example] 123: Unable to download webpage: HTTP Error 404: Not Found";
        assert_eq!(
            classify_stderr(&format!("{NO_TARGET}\n{other}")),
            ExtractError::Unavailable
        );
        assert!(matches!(
            classify_stderr(&format!(
                "{NO_TARGET}\nERROR: [Example] 123: Unable to download webpage: timed out"
            )),
            ExtractError::Network(_)
        ));
    }

    #[test]
    fn a_warning_alone_is_not_the_reason() {
        let e = classify_stderr("WARNING: [Example] Sign in to get more formats\nkilled");
        assert_eq!(e, ExtractError::Failed("killed".into()));
    }

    #[test]
    fn playlist_entries_hide_direct_media_urls() {
        let v = serde_json::json!({
        "_type": "playlist", "title": "L", "webpage_url": "https://s.example/list", "playlist_count": 9,
        "entries": [
            {"_type":"url","ie_key":"Youtube","url":"https://s.example/v/1","title":"One","duration":61,
             "thumbnails":[{"url":"https://s.example/a.jpg"},{"url":"https://s.example/b.jpg"}]},
            {"_type":"url","ie_key":"Youtube","url":"https://s.example/v/2","title":"[Private video]"},
            {"_type":"url","ie_key":"YoutubeTab","url":"https://s.example/shorts","title":"Shorts"},
            {"title":"direct","url":"https://cdn.example/x.mp4?sig=SECRET","webpage_url":"https://s.example/list"},
            {"_type":"url","url":"file:///etc/passwd","title":"bad"},
            {"_type":"playlist","entries":[{"_type":"url","url":"https://s.example/v/3"}]}
        ]});
        let p = parse_playlist(&v).unwrap();
        let urls: Vec<_> = p.entries.iter().map(|e| e.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://s.example/v/1",
                "https://s.example/v/2",
                "https://s.example/shorts",
                "https://s.example/v/3"
            ]
        );
        assert_eq!(
            p.entries[0].thumbnail.as_deref(),
            Some("https://s.example/b.jpg")
        );
        assert!(p.entries[1].unavailable && p.entries[2].is_playlist);
        assert_eq!((p.total_count, p.truncated), (Some(9), false));
        assert!(!serde_json::to_string(&p).unwrap().contains("SECRET"));
    }

    #[test]
    fn long_playlists_are_cut_and_say_so() {
        let entries: Vec<_> = (0..=PLAYLIST_LIMIT)
            .map(|i| serde_json::json!({"_type":"url","url":format!("https://s.example/{i}")}))
            .collect();
        let p = parse_playlist(&serde_json::json!({"_type":"playlist","entries":entries})).unwrap();
        assert_eq!((p.entries.len(), p.truncated), (PLAYLIST_LIMIT, true));
        assert!(parse_playlist(&serde_json::json!({"_type":"playlist","entries":[]})).is_err());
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
