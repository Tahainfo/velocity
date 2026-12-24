//! VELOCITY application core.
//!
//! Owns the engine, the SQLite store, the download queue and the live
//! progress pump. UI shells (Tauri, or the dev bridge) call [`AppCore::dispatch`]
//! with a command name and JSON arguments and receive events through an
//! [`EventSink`]. Keeping this crate free of Tauri means the whole product
//! logic is testable headlessly.

pub mod settings;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use settings::Settings;
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use velocity_core::{DownloadState, ProgressSnapshot, SchedulerDecision, VelocityError};
use velocity_engine::{ControlHandle, DownloadRequest, Engine, EngineConfig, Target};
use velocity_extractor::{
    ExtractError, MediaDownloadRequest, MediaProgress, Probe, QualityPreset, WarmProbe, YtDlp,
};
use velocity_media::Ffmpeg;
use velocity_network::{ClientConfig, NetworkPolicy};
use velocity_storage::{now_ms, DownloadRecord, MediaMeta, StorageError, Store};

pub const EV_PROGRESS: &str = "velocity://progress";
pub const EV_CHANGED: &str = "velocity://download-changed";
pub const EV_REMOVED: &str = "velocity://download-removed";
pub const EV_NOTIFY: &str = "velocity://notify";

pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: Value);

    /// Open a file, or show it in its folder. Shells return `None` to use the
    /// desktop's own way; Android has a different one.
    fn open(&self, _path: &Path, _reveal: bool) -> Option<Result<(), String>> {
        None
    }
}

/// Error shape sent to the UI.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<StorageError> for AppError {
    fn from(e: StorageError) -> Self {
        Self::new("storage", e.to_string())
    }
}
impl From<VelocityError> for AppError {
    fn from(e: VelocityError) -> Self {
        let code = match &e {
            VelocityError::Blocked(_) => "blocked",
            VelocityError::InvalidUrl(_) => "invalid_url",
            VelocityError::HttpStatus { .. } => "http",
            VelocityError::Network(_) | VelocityError::Timeout(_) => "network",
            _ => "engine",
        };
        Self::new(code, e.to_string())
    }
}
impl From<ExtractError> for AppError {
    fn from(e: ExtractError) -> Self {
        Self::new(e.code(), e.to_string())
    }
}
impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::new("bad_request", e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LiveProgress {
    pub id: String,
    pub state: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub active_connections: usize,
    pub target_connections: usize,
    pub retries: u64,
    pub phase: Option<String>,
    pub fragments_done: Option<u64>,
    pub fragments_total: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadView {
    #[serde(flatten)]
    pub record: DownloadRecord,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub live: Option<LiveProgress>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StatSample {
    pub t_ms: u64,
    pub speed_bps: f64,
    pub active: usize,
    pub connections: usize,
    pub cpu_percent: f32,
    pub memory_mb: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UserStop {
    Pause,
    Cancel,
    Remove,
}

enum Kind {
    Http {
        control: ControlHandle,
        progress: watch::Receiver<ProgressSnapshot>,
        state: watch::Receiver<DownloadState>,
        decisions: Arc<Mutex<Vec<SchedulerDecision>>>,
    },
    Media {
        cancel: Arc<watch::Sender<bool>>,
        progress: Arc<Mutex<MediaProgress>>,
    },
}

struct Running {
    kind: Kind,
    stop: Option<UserStop>,
    label: String,
    started: Instant,
}

/// (title, thumbnail) for media downloads.
type TitleThumb = (Option<String>, Option<String>);

pub struct AppCore {
    engine: RwLock<Engine>,
    store: Mutex<Store>,
    settings: RwLock<Settings>,
    running: Mutex<HashMap<String, Running>>,
    /// Held while queued work is being started, so that nothing starts twice.
    starting: Mutex<()>,
    sink: Arc<dyn EventSink>,
    data_dir: PathBuf,
    log_path: Option<PathBuf>,
    sidecar_dir: Option<PathBuf>,
    sys: Mutex<sysinfo::System>,
    cpu_prev: Mutex<Option<(Instant, cpu_time::ProcessTime)>>,
    samples: Mutex<VecDeque<StatSample>>,
    meta: Mutex<HashMap<String, TitleThumb>>,
    /// yt-dlp, loaded and waiting for the next link
    warm: Mutex<Option<(Instant, WarmProbe)>>,
    started: Instant,
}

/// How long a loaded yt-dlp waits (about 40 MB of memory) before it is ended.
const WARM_FOR: Duration = Duration::from_secs(180);

const SETTINGS_KEY: &str = "settings";

fn engine_for(s: &Settings) -> AppResult<Engine> {
    Ok(Engine::new(EngineConfig {
        client: ClientConfig {
            policy: NetworkPolicy {
                allow_private: s.allow_private_network,
            },
            ..Default::default()
        },
        max_connections_global: s.max_connections_global,
        max_connections_per_host: s.max_connections_per_host,
    })?)
}

/// Hide query strings and fragments (signed tokens) when a URL is shown or logged.
pub fn redact_url(u: &str) -> String {
    match url::Url::parse(u) {
        Ok(mut p) => {
            let had = p.query().is_some();
            p.set_query(None);
            p.set_fragment(None);
            let _ = p.set_username("");
            let _ = p.set_password(None);
            let mut s = p.to_string();
            if had {
                s.push_str("?…");
            }
            s
        }
        Err(_) => "<invalid url>".into(),
    }
}

fn arg<T: for<'de> Deserialize<'de>>(args: &Value, key: &str) -> AppResult<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| AppError::new("bad_request", format!("argument '{key}': {e}")))
}

fn opt_arg<T: for<'de> Deserialize<'de>>(args: &Value, key: &str) -> AppResult<Option<T>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| AppError::new("bad_request", format!("argument '{key}': {e}"))),
    }
}

/// Files that must never be launched from the app, only revealed.
fn is_executable_like(p: &Path) -> bool {
    const RISKY: &[&str] = &[
        "exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "pif", "ps1", "psm1", "vbs",
        "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "url", "reg", "jar", "cpl", "dll", "sys",
        "sh", "app", "command", "desktop", "apk", "apks", "apkm", "xapk",
    ];
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RISKY.contains(&e.to_ascii_lowercase().as_str()))
}

impl AppCore {
    pub fn new(
        data_dir: PathBuf,
        sidecar_dir: Option<PathBuf>,
        log_path: Option<PathBuf>,
        sink: Arc<dyn EventSink>,
    ) -> AppResult<Arc<Self>> {
        std::fs::create_dir_all(&data_dir).map_err(|e| AppError::new("io", e.to_string()))?;
        let mut store = Store::open(&data_dir.join("velocity.db"))?;
        let recovered = store.recover_after_crash()?;
        if !recovered.is_empty() {
            tracing::warn!(
                count = recovered.len(),
                "recovered downloads interrupted by an unclean shutdown"
            );
        }
        let settings = match store.get_setting::<Settings>(SETTINGS_KEY) {
            Ok(Some(s)) => s.normalized(),
            _ => {
                let s = Settings::default();
                store.set_setting(SETTINGS_KEY, &s)?;
                s
            }
        };
        let engine = engine_for(&settings)?;
        let core = Arc::new(Self {
            engine: RwLock::new(engine),
            store: Mutex::new(store),
            settings: RwLock::new(settings.clone()),
            running: Mutex::new(HashMap::new()),
            starting: Mutex::new(()),
            sink,
            data_dir,
            log_path,
            sidecar_dir,
            sys: Mutex::new(sysinfo::System::new()),
            cpu_prev: Mutex::new(None),
            samples: Mutex::new(VecDeque::new()),
            meta: Mutex::new(HashMap::new()),
            warm: Mutex::new(None),
            started: Instant::now(),
        });
        if settings.auto_resume_on_start {
            for id in recovered {
                let _ = core
                    .store
                    .lock()
                    .unwrap()
                    .set_state(&id, DownloadState::Queued, None);
            }
        }
        Ok(core)
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    /// Spawn the progress/queue pump. Call once, inside a tokio runtime.
    pub fn start_background(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut n: u64 = 0;
            loop {
                tick.tick().await;
                let Some(core) = me.upgrade() else { break };
                n += 1;
                core.pump();
                core.emit_progress(n.is_multiple_of(4), n.is_multiple_of(12));
            }
        });
    }

    // ------------------------------------------------------------------ dispatch

    pub async fn dispatch(self: &Arc<Self>, cmd: &str, args: Value) -> AppResult<Value> {
        let v = match cmd {
            "app_info" => json!({
                "name": "VELOCITY",
                "version": env!("CARGO_PKG_VERSION"),
                "platform": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "dataDir": self.data_dir.display().to_string(),
            }),
            "get_settings" => serde_json::to_value(self.settings())?,
            "save_settings" => {
                let s: Settings = arg(&args, "settings")?;
                serde_json::to_value(self.save_settings(s)?)?
            }
            "inspect_url" => self.inspect_url(&arg::<String>(&args, "url")?).await?,
            "add_download" => {
                let url: String = arg(&args, "url")?;
                let dir: Option<String> = opt_arg(&args, "destDir")?;
                let name: Option<String> = opt_arg(&args, "filename")?;
                serde_json::to_value(self.add_download(&url, dir, name, "http", None, None)?)?
            }
            "list_downloads" => serde_json::to_value(self.list_downloads()?)?,
            "pause" => {
                self.pause(&arg::<String>(&args, "id")?)?;
                Value::Null
            }
            "resume" | "retry" => {
                self.resume(&arg::<String>(&args, "id")?)?;
                Value::Null
            }
            "cancel" => {
                self.cancel(&arg::<String>(&args, "id")?)?;
                Value::Null
            }
            "remove" => {
                self.remove(
                    &arg::<String>(&args, "id")?,
                    opt_arg::<bool>(&args, "deleteFile")?.unwrap_or(false),
                )?;
                Value::Null
            }
            "pause_all" => {
                let ids: Vec<String> = self
                    .list_downloads()?
                    .into_iter()
                    .filter(|d| {
                        d.record.state.is_active() || d.record.state == DownloadState::Queued
                    })
                    .map(|d| d.record.id)
                    .collect();
                for id in ids {
                    let _ = self.pause(&id);
                }
                Value::Null
            }
            "resume_all" => {
                let ids: Vec<String> = self
                    .list_downloads()?
                    .into_iter()
                    .filter(|d| {
                        matches!(
                            d.record.state,
                            DownloadState::Paused | DownloadState::Failed
                        )
                    })
                    .map(|d| d.record.id)
                    .collect();
                for id in ids {
                    let _ = self.resume(&id);
                }
                Value::Null
            }
            "set_priority" => {
                let id: String = arg(&args, "id")?;
                let p: i64 = arg(&args, "priority")?;
                let pos = self.store.lock().unwrap().get(&id)?.queue_position;
                self.store
                    .lock()
                    .unwrap()
                    .set_priority(&id, p.clamp(-10, 10), pos)?;
                self.changed(&id);
                Value::Null
            }
            "reorder" => {
                let ids: Vec<String> = arg(&args, "ids")?;
                self.store.lock().unwrap().reorder(&ids)?;
                for id in &ids {
                    self.changed(id);
                }
                Value::Null
            }
            "history" => serde_json::to_value(
                self.store
                    .lock()
                    .unwrap()
                    .history(opt_arg::<u32>(&args, "limit")?.unwrap_or(500))?,
            )?,
            "remove_history" => {
                self.store
                    .lock()
                    .unwrap()
                    .remove_history(arg(&args, "id")?)?;
                Value::Null
            }
            "media_probe" => {
                let whole = opt_arg::<bool>(&args, "playlist")?.unwrap_or(false);
                serde_json::to_value(
                    self.media_probe(&arg::<String>(&args, "url")?, whole)
                        .await?,
                )?
            }
            "media_warm_up" => {
                self.media_warm_up();
                Value::Null
            }
            "add_media_download" => self.add_media(&args)?,
            "add_media_batch" => self.add_media_batch(&args)?,
            "stats" => self.stats_json(true),
            "performance" => self.performance_json(),
            "diagnostics" => self.diagnostics().await,
            "export_diagnostics" => {
                let d = self.diagnostics().await;
                let p = self
                    .data_dir
                    .join(format!("velocity-diagnostics-{}.json", now_ms()));
                std::fs::write(&p, serde_json::to_vec_pretty(&d)?)
                    .map_err(|e| AppError::new("io", e.to_string()))?;
                json!({ "path": p.display().to_string() })
            }
            "recent_logs" => {
                json!({ "lines": self.recent_logs(opt_arg::<usize>(&args, "lines")?.unwrap_or(200)) })
            }
            "open_path" => {
                self.open_path(
                    &arg::<String>(&args, "id")?,
                    opt_arg::<bool>(&args, "reveal")?.unwrap_or(false),
                )?;
                Value::Null
            }
            "open_folder" => {
                let dir = self.settings().download_dir;
                self.open_native(Path::new(&dir), false)?;
                Value::Null
            }
            _ => {
                return Err(AppError::new(
                    "unknown_command",
                    format!("unknown command '{cmd}'"),
                ))
            }
        };
        Ok(v)
    }

    // ------------------------------------------------------------------ settings

    fn save_settings(&self, s: Settings) -> AppResult<Settings> {
        let s = s.normalized();
        if s.download_dir.trim().is_empty() {
            return Err(AppError::new(
                "bad_request",
                "download folder must not be empty",
            ));
        }
        self.store.lock().unwrap().set_setting(SETTINGS_KEY, &s)?;
        let old = std::mem::replace(&mut *self.settings.write().unwrap(), s.clone());
        if old.allow_private_network != s.allow_private_network
            || old.max_connections_global != s.max_connections_global
            || old.max_connections_per_host != s.max_connections_per_host
        {
            // running downloads keep their engine clone; new ones use the new limits/policy
            *self.engine.write().unwrap() = engine_for(&s)?;
        }
        Ok(s)
    }

    // ------------------------------------------------------------------ inspection

    async fn inspect_url(&self, url: &str) -> AppResult<Value> {
        let engine = self.engine.read().unwrap().clone();
        let info = engine.inspect(url).await?;
        let host = url::Url::parse(&info.final_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string));
        Ok(json!({
            "filename": info.suggested_filename,
            "totalBytes": info.total_bytes,
            "acceptsRanges": info.accepts_ranges,
            "resumable": info.accepts_ranges && (info.etag.is_some() || info.last_modified.is_some()),
            "contentType": info.content_type,
            "host": host,
            "finalUrl": redact_url(&info.final_url),
        }))
    }

    /// Load yt-dlp before it is needed, so that the next link is answered sooner.
    fn media_warm_up(self: &Arc<Self>) {
        let mut slot = self.warm.lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() < WARM_FOR / 2)
        {
            return;
        }
        // without yt-dlp the request itself explains what is wrong
        let Ok(Ok(w)) = self.ytdlp().map(|y| y.warm_up()) else {
            return;
        };
        let at = Instant::now();
        *slot = Some((at, w));
        let core = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(WARM_FOR).await;
            if let Some(core) = core.upgrade() {
                let mut slot = core.warm.lock().unwrap();
                if slot.as_ref().is_some_and(|(t, _)| *t == at) {
                    *slot = None;
                }
            }
        });
    }

    async fn media_probe(&self, url: &str, whole_playlist: bool) -> AppResult<Probe> {
        let y = self.ytdlp()?;
        let warm = if whole_playlist {
            None
        } else {
            self.warm.lock().unwrap().take()
        };
        let (started, was_warm) = (Instant::now(), warm.is_some());
        let r = y
            .inspect(
                url,
                whole_playlist,
                warm.map(|(_, w)| w),
                Duration::from_secs(90),
            )
            .await;
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            was_warm,
            ok = r.is_ok(),
            "link checked"
        );
        match r {
            Err(ExtractError::Unsupported) if self.shows_foreign_frame(url).await => {
                Err(AppError::new(
                    "embedded",
                    "no video that VELOCITY can download was found on this page. The page shows \
                     content from another website, which may be where the video is",
                ))
            }
            r => Ok(r?),
        }
    }

    async fn shows_foreign_frame(&self, url: &str) -> bool {
        let policy = NetworkPolicy {
            allow_private: self.settings().allow_private_network,
        };
        let Ok(client) = velocity_network::build_client(&velocity_network::ClientConfig {
            policy: policy.clone(),
            ..Default::default()
        }) else {
            return false;
        };
        tokio::time::timeout(
            Duration::from_secs(10),
            velocity_network::shows_foreign_frame(&client, &policy, url),
        )
        .await
        .unwrap_or(false)
    }

    fn ytdlp(&self) -> AppResult<YtDlp> {
        let s = self.settings();
        Ok(YtDlp::discover(
            s.ytdlp_path.as_deref().map(Path::new),
            self.sidecar_dir.as_deref(),
            NetworkPolicy {
                allow_private: s.allow_private_network,
            },
        )?)
    }

    fn ffmpeg(&self) -> Option<Ffmpeg> {
        let s = self.settings();
        if let Some(p) = s
            .ffmpeg_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        {
            if let Some(d) = p.parent() {
                return Ffmpeg::discover(Some(d)).ok();
            }
        }
        Ffmpeg::discover(self.sidecar_dir.as_deref()).ok()
    }

    // ------------------------------------------------------------------ queue

    fn add_download(
        &self,
        url: &str,
        dest_dir: Option<String>,
        filename: Option<String>,
        kind: &str,
        selector: Option<String>,
        meta: Option<(Option<String>, Option<String>)>,
    ) -> AppResult<DownloadView> {
        let s = self.settings();
        // validate early so a bad URL never enters the queue
        NetworkPolicy {
            allow_private: s.allow_private_network,
        }
        .parse_and_check(url)
        .map_err(|v| AppError::new("blocked", v.0))?;
        let dir = dest_dir
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(s.download_dir.clone());
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::new("io", format!("cannot use folder '{dir}': {e}")))?;
        let store = self.store.lock().unwrap();
        let now = now_ms();
        let rec = DownloadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            url: url.trim().to_string(),
            kind: kind.into(),
            state: DownloadState::Queued,
            dest_dir: dir,
            final_path: None,
            filename: filename.map(|f| velocity_core::sanitize::sanitize_filename(&f)),
            total_bytes: None,
            downloaded_bytes: 0,
            format_selector: selector,
            priority: 0,
            queue_position: store.next_queue_position()?,
            error: None,
            sha256: None,
            avg_bps: None,
            created_at_ms: now,
            updated_at_ms: now,
            completed_at_ms: None,
        };
        store.insert_download(&rec)?;
        drop(store);
        if let Some(m) = meta {
            self.meta.lock().unwrap().insert(rec.id.clone(), m);
        }
        let view = self.view(&rec.id)?;
        self.sink
            .emit(EV_CHANGED, serde_json::to_value(&view).unwrap_or_default());
        Ok(view)
    }

    fn add_media(&self, args: &Value) -> AppResult<Value> {
        let url: String = arg(args, "url")?;
        let preset: Option<QualityPreset> = opt_arg(args, "preset")?;
        let format_id: Option<String> = opt_arg(args, "formatId")?;
        let has_audio: bool = opt_arg(args, "formatHasAudio")?.unwrap_or(true);
        let audio_only = preset == Some(QualityPreset::AudioOnly);
        let selector = match (format_id, preset) {
            (Some(f), _) => {
                if f.is_empty()
                    || f.len() > 64
                    || !f
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                {
                    return Err(AppError::new("bad_request", "invalid format id"));
                }
                if has_audio {
                    f
                } else {
                    format!("{f}+ba/{f}")
                }
            }
            (None, p) => p.unwrap_or(QualityPreset::Best).selector(),
        };
        let selector = if audio_only {
            format!("audio:{selector}")
        } else {
            selector
        };
        let title: Option<String> = opt_arg(args, "title")?;
        let thumb: Option<String> = opt_arg(args, "thumbnail")?;
        let view = self.add_download(
            &url,
            opt_arg(args, "destDir")?,
            None,
            "media",
            Some(selector),
            Some((title.clone(), thumb.clone())),
        )?;
        let info_json = args
            .get("info")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "{}".into());
        let _ = self.store.lock().unwrap().save_media_metadata(
            &view.record.id,
            &MediaMeta {
                title: title.as_deref(),
                thumbnail: thumb.as_deref(),
                info_json: &info_json,
                ..Default::default()
            },
        );
        Ok(serde_json::to_value(view)?)
    }

    /// Queue several videos of a playlist with one quality preset.
    fn add_media_batch(&self, args: &Value) -> AppResult<Value> {
        let items: Vec<Value> = arg(args, "items")?;
        let preset: QualityPreset = arg(args, "preset")?;
        let folder: Option<String> = opt_arg(args, "folder")?;
        if items.is_empty() || items.len() > velocity_extractor::PLAYLIST_LIMIT {
            return Err(AppError::new(
                "bad_request",
                format!(
                    "choose between 1 and {} videos",
                    velocity_extractor::PLAYLIST_LIMIT
                ),
            ));
        }
        // One path component, whatever the site called its playlist.
        let dest = folder.filter(|f| !f.trim().is_empty()).map(|f| {
            Path::new(&self.settings().download_dir)
                .join(velocity_core::sanitize::sanitize_filename(&f))
                .display()
                .to_string()
        });
        let mut added = 0;
        let mut failed = Vec::new();
        for item in &items {
            let mut one = item.clone();
            let Some(o) = one.as_object_mut() else {
                return Err(AppError::new("bad_request", "invalid playlist item"));
            };
            o.insert("preset".into(), serde_json::to_value(preset)?);
            o.insert("destDir".into(), json!(dest));
            o.remove("formatId");
            match self.add_media(&one) {
                Ok(_) => added += 1,
                Err(e) => failed.push(json!({
                    "title": item.get("title").and_then(|t| t.as_str()),
                    "message": e.message,
                })),
            }
        }
        Ok(json!({ "added": added, "failed": failed }))
    }

    pub fn list_downloads(&self) -> AppResult<Vec<DownloadView>> {
        let recs = self.store.lock().unwrap().list()?;
        Ok(recs.into_iter().map(|r| self.decorate(r)).collect())
    }

    fn decorate(&self, record: DownloadRecord) -> DownloadView {
        let (title, thumbnail) = self
            .meta
            .lock()
            .unwrap()
            .get(&record.id)
            .cloned()
            .unwrap_or_default();
        let live = self.live_for(&record.id);
        DownloadView {
            record,
            title,
            thumbnail,
            live,
        }
    }

    fn view(&self, id: &str) -> AppResult<DownloadView> {
        let r = self.store.lock().unwrap().get(id)?;
        Ok(self.decorate(r))
    }

    fn changed(&self, id: &str) {
        if let Ok(v) = self.view(id) {
            self.sink
                .emit(EV_CHANGED, serde_json::to_value(v).unwrap_or_default());
        }
    }

    /// Start queued downloads while slots are free (priority, then position).
    /// Start queued downloads up to the limit. The background tick and `resume`
    /// may call this at the same time.
    fn pump(self: &Arc<Self>) {
        let _starting = self.starting.lock().unwrap();
        let max = self.settings().max_concurrent_downloads;
        let active = self.running.lock().unwrap().len();
        if active >= max {
            return;
        }
        let queued: Vec<DownloadRecord> = match self.store.lock().unwrap().list() {
            Ok(l) => l
                .into_iter()
                .filter(|r| r.state == DownloadState::Queued)
                .collect(),
            Err(_) => return,
        };
        for rec in queued.into_iter().take(max - active) {
            if self.running.lock().unwrap().contains_key(&rec.id) {
                continue;
            }
            let r = if rec.kind == "media" {
                self.start_media(rec.clone())
            } else {
                self.start_http(rec.clone())
            };
            if let Err(e) = r {
                let _ = self
                    .store
                    .lock()
                    .unwrap()
                    .record_failure(&rec.id, &e.message);
                self.changed(&rec.id);
            }
        }
    }

    fn start_http(self: &Arc<Self>, rec: DownloadRecord) -> AppResult<()> {
        let s = self.settings();
        let target = match rec.final_path.as_ref() {
            Some(p) => Target::File(PathBuf::from(p)),
            None => Target::Dir {
                dir: PathBuf::from(&rec.dest_dir),
                filename: rec.filename.clone(),
            },
        };
        let mut req = DownloadRequest::new(rec.url.clone(), target);
        if let Ok(u) = uuid::Uuid::parse_str(&rec.id) {
            req.id = u;
        }
        req.options = s.download_options();
        let host = url::Url::parse(&rec.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        if let Ok(Some(p)) = self.store.lock().unwrap().host_profile(&host) {
            req.concurrency_hint = Some(p.best_connections as usize);
        }
        self.store
            .lock()
            .unwrap()
            .set_state(&rec.id, DownloadState::Downloading, None)?;
        let engine = self.engine.read().unwrap().clone();
        let handle = engine.start(req);
        let label = rec.filename.clone().unwrap_or_else(|| redact_url(&rec.url));
        self.running.lock().unwrap().insert(
            rec.id.clone(),
            Running {
                kind: Kind::Http {
                    control: handle.control_handle(),
                    progress: handle.progress.clone(),
                    state: handle.state.clone(),
                    decisions: handle.decisions.clone(),
                },
                stop: None,
                started: Instant::now(),
                label,
            },
        );
        self.changed(&rec.id);
        let me = self.clone();
        let id = rec.id.clone();
        let mut resolved = handle.resolved.clone();
        tokio::spawn(async move {
            // persist the resolved final path as soon as it is known (resume needs it)
            let me2 = me.clone();
            let id2 = id.clone();
            let watcher = tokio::spawn(async move {
                if resolved.wait_for(|r| r.is_some()).await.is_ok() {
                    let r = resolved.borrow().clone().unwrap();
                    let p = r.final_path.display().to_string();
                    let _ = me2
                        .store
                        .lock()
                        .unwrap()
                        .set_resolved(&id2, &p, r.remote.total_bytes);
                    if let Some(run) = me2.running.lock().unwrap().get_mut(&id2) {
                        run.label = r
                            .final_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                    }
                    me2.changed(&id2);
                }
            });
            let result = handle.wait().await;
            watcher.abort();
            me.finish_http(&id, &host, result);
        });
        Ok(())
    }

    fn finish_http(
        self: &Arc<Self>,
        id: &str,
        host: &str,
        result: Result<velocity_core::DownloadOutcome, VelocityError>,
    ) {
        let run = self.running.lock().unwrap().remove(id);
        let stop = run.as_ref().and_then(|r| r.stop);
        let label = run.map(|r| r.label).unwrap_or_default();
        let mut removed = false;
        {
            let mut store = self.store.lock().unwrap();
            match result {
                Ok(o) if o.state == DownloadState::Completed => {
                    let path = o.path.clone().unwrap_or_default();
                    match store.mark_completed(id, &path, o.bytes, o.sha256.as_deref(), o.avg_bps) {
                        Ok(()) => {
                            let final_conns = o
                                .decisions
                                .last()
                                .map(|d| d.to)
                                .unwrap_or(o.max_connections_used)
                                .max(1);
                            let rl = o
                                .decisions
                                .iter()
                                .any(|d| d.reason.contains("rate-limited"));
                            let _ =
                                store.record_host_result(host, final_conns as u32, rl, o.avg_bps);
                            drop(store);
                            self.notify("Download complete", &label, "completed");
                        }
                        Err(e) => {
                            let _ = store.record_failure(id, &e.to_string());
                        }
                    }
                }
                Ok(_) | Err(VelocityError::Paused) => {
                    let _ = store.set_state(id, DownloadState::Paused, None);
                }
                Err(VelocityError::Cancelled) => {
                    if stop == Some(UserStop::Remove) {
                        let _ = store.delete_download(id);
                        removed = true;
                    } else {
                        let _ = store.set_state(id, DownloadState::Cancelled, None);
                    }
                }
                Err(e) => {
                    let msg = e.to_string();
                    tracing::warn!(download = id, error = %msg, "download failed");
                    let _ = store.record_failure(id, &msg);
                    drop(store);
                    self.notify("Download failed", &format!("{label}: {msg}"), "failed");
                }
            }
        }
        if removed {
            self.sink.emit(EV_REMOVED, json!({ "id": id }));
        } else {
            self.changed(id);
        }
    }

    fn start_media(self: &Arc<Self>, rec: DownloadRecord) -> AppResult<()> {
        let y = self.ytdlp()?;
        let s = self.settings();
        let sel = rec
            .format_selector
            .clone()
            .unwrap_or_else(|| QualityPreset::Best.selector());
        let (audio_only, selector) = match sel.strip_prefix("audio:") {
            Some(x) => (true, x.to_string()),
            None => (false, sel),
        };
        let req = MediaDownloadRequest {
            url: rec.url.clone(),
            selector,
            out_dir: PathBuf::from(&rec.dest_dir),
            audio_only_extract: audio_only,
            concurrent_fragments: s.concurrent_fragments,
            embed_subtitles: false,
            timeout: None,
        };
        self.store
            .lock()
            .unwrap()
            .set_state(&rec.id, DownloadState::Downloading, None)?;
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let progress = Arc::new(Mutex::new(MediaProgress::default()));
        let title = self
            .meta
            .lock()
            .unwrap()
            .get(&rec.id)
            .and_then(|m| m.0.clone());
        self.running.lock().unwrap().insert(
            rec.id.clone(),
            Running {
                kind: Kind::Media {
                    cancel: Arc::new(cancel_tx),
                    progress: progress.clone(),
                },
                stop: None,
                started: Instant::now(),
                label: title.unwrap_or_else(|| redact_url(&rec.url)),
            },
        );
        self.changed(&rec.id);
        let (tx, mut rx) = mpsc::channel::<MediaProgress>(256);
        let me = self.clone();
        let id = rec.id.clone();
        let p2 = progress.clone();
        let me_p = self.clone();
        let id_p = rec.id.clone();
        tokio::spawn(async move {
            let mut processing = false;
            while let Some(p) = rx.recv().await {
                if p.phase == "merge" && !processing {
                    processing = true;
                    let _ = me_p.store.lock().unwrap().set_state(
                        &id_p,
                        DownloadState::Processing,
                        None,
                    );
                    me_p.changed(&id_p);
                }
                let mut cur = p2.lock().unwrap();
                if p.phase == "merge" {
                    cur.phase = "merge".into();
                    cur.status = "processing".into();
                } else {
                    // yt-dlp reports per-file progress (video, then audio): keep monotonic per file
                    *cur = p;
                }
            }
        });
        tokio::spawn(async move {
            let r = y.download(&req, tx, cancel_rx).await;
            me.finish_media(&id, r);
        });
        Ok(())
    }

    fn finish_media(self: &Arc<Self>, id: &str, result: Result<PathBuf, ExtractError>) {
        let run = self.running.lock().unwrap().remove(id);
        let stop = run.as_ref().and_then(|r| r.stop);
        let secs = run
            .as_ref()
            .map_or(0.0, |r| r.started.elapsed().as_secs_f64())
            .max(0.001);
        let label = run.map(|r| r.label).unwrap_or_default();
        let mut removed = false;
        {
            let mut store = self.store.lock().unwrap();
            match result {
                Ok(path) => {
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    let _ = store.set_resolved(id, &path.display().to_string(), Some(size));
                    match store.mark_completed(
                        id,
                        &path.display().to_string(),
                        size,
                        None,
                        size as f64 / secs,
                    ) {
                        Ok(()) => {
                            drop(store);
                            self.notify("Download complete", &label, "completed");
                        }
                        Err(e) => {
                            let _ = store.record_failure(id, &e.to_string());
                        }
                    }
                }
                Err(ExtractError::Cancelled) => match stop {
                    Some(UserStop::Pause) => {
                        let _ = store.set_state(id, DownloadState::Paused, None);
                    }
                    Some(UserStop::Remove) => {
                        let _ = store.delete_download(id);
                        removed = true;
                    }
                    _ => {
                        let _ = store.set_state(id, DownloadState::Cancelled, None);
                    }
                },
                Err(e) => {
                    let _ = store.record_failure(id, &e.to_string());
                    drop(store);
                    self.notify("Download failed", &format!("{label}: {e}"), "failed");
                }
            }
        }
        if removed {
            self.sink.emit(EV_REMOVED, json!({ "id": id }));
        } else {
            self.changed(id);
        }
    }

    fn stop_running(&self, id: &str, why: UserStop) -> bool {
        let mut running = self.running.lock().unwrap();
        let Some(r) = running.get_mut(id) else {
            return false;
        };
        r.stop = Some(why);
        match &r.kind {
            Kind::Http { control, .. } => {
                if why == UserStop::Pause {
                    control.pause()
                } else {
                    control.cancel()
                }
            }
            Kind::Media { cancel, .. } => {
                let _ = cancel.send(true);
            }
        }
        true
    }

    fn pause(&self, id: &str) -> AppResult<()> {
        if !self.stop_running(id, UserStop::Pause) {
            let st = self.store.lock().unwrap().get(id)?.state;
            if st == DownloadState::Queued {
                self.store
                    .lock()
                    .unwrap()
                    .set_state(id, DownloadState::Paused, None)?;
                self.changed(id);
            }
        }
        Ok(())
    }

    fn resume(self: &Arc<Self>, id: &str) -> AppResult<()> {
        let st = self.store.lock().unwrap().get(id)?.state;
        match st {
            DownloadState::Paused | DownloadState::Failed => {
                self.store
                    .lock()
                    .unwrap()
                    .set_state(id, DownloadState::Queued, None)?;
                self.changed(id);
                self.pump();
                Ok(())
            }
            DownloadState::Queued => Ok(()),
            s => Err(AppError::new(
                "bad_state",
                format!("cannot resume a download that is {}", s.as_str()),
            )),
        }
    }

    fn remove_partials(rec: &DownloadRecord) {
        if let Some(p) = &rec.final_path {
            let _ =
                std::fs::remove_file(format!("{p}{}", velocity_engine::checkpoint::PART_SUFFIX));
            let _ =
                std::fs::remove_file(format!("{p}{}", velocity_engine::checkpoint::CKPT_SUFFIX));
        }
    }

    fn cancel(&self, id: &str) -> AppResult<()> {
        if self.stop_running(id, UserStop::Cancel) {
            return Ok(());
        }
        let rec = self.store.lock().unwrap().get(id)?;
        if !rec.state.is_terminal() {
            Self::remove_partials(&rec);
            self.store
                .lock()
                .unwrap()
                .set_state(id, DownloadState::Cancelled, None)?;
            self.changed(id);
        }
        Ok(())
    }

    fn remove(&self, id: &str, delete_file: bool) -> AppResult<()> {
        if self.stop_running(id, UserStop::Remove) {
            return Ok(());
        }
        let rec = self.store.lock().unwrap().get(id)?;
        if rec.state != DownloadState::Completed {
            Self::remove_partials(&rec);
        } else if delete_file {
            if let Some(p) = &rec.final_path {
                // only ever delete the exact file this download produced
                let _ = std::fs::remove_file(p);
            }
        }
        self.store.lock().unwrap().delete_download(id)?;
        self.meta.lock().unwrap().remove(id);
        self.sink.emit(EV_REMOVED, json!({ "id": id }));
        Ok(())
    }

    fn open_path(&self, id: &str, reveal: bool) -> AppResult<()> {
        let rec = self.store.lock().unwrap().get(id)?;
        let p = rec.final_path.map(PathBuf::from).filter(|p| p.exists());
        match p {
            Some(p) => self.open_native(&p, reveal || is_executable_like(&p)),
            None => self.open_native(Path::new(&rec.dest_dir), false),
        }
    }

    fn open_native(&self, p: &Path, reveal: bool) -> AppResult<()> {
        match self.sink.open(p, reveal) {
            Some(r) => r.map_err(|e| AppError::new("io", e)),
            None if reveal => opener::reveal(p).map_err(|e| AppError::new("io", e.to_string())),
            None => opener::open(p).map_err(|e| AppError::new("io", e.to_string())),
        }
    }

    fn notify(&self, title: &str, body: &str, kind: &str) {
        if self.settings().notifications {
            self.sink.emit(
                EV_NOTIFY,
                json!({ "title": title, "body": body, "kind": kind }),
            );
        }
    }

    // ------------------------------------------------------------------ live data

    fn live_for(&self, id: &str) -> Option<LiveProgress> {
        let running = self.running.lock().unwrap();
        let r = running.get(id)?;
        Some(match &r.kind {
            Kind::Http {
                progress, state, ..
            } => {
                let p = progress.borrow().clone();
                LiveProgress {
                    id: id.into(),
                    state: state.borrow().as_str().into(),
                    downloaded_bytes: p.downloaded_bytes,
                    total_bytes: p.total_bytes,
                    speed_bps: p.speed_bps,
                    eta_secs: p.eta_secs,
                    active_connections: p.active_connections,
                    target_connections: p.target_connections,
                    retries: p.retries,
                    phase: None,
                    fragments_done: None,
                    fragments_total: None,
                }
            }
            Kind::Media { progress, .. } => {
                let p = progress.lock().unwrap().clone();
                LiveProgress {
                    id: id.into(),
                    state: if p.phase == "merge" {
                        "processing".into()
                    } else {
                        "downloading".into()
                    },
                    downloaded_bytes: p.downloaded_bytes,
                    total_bytes: p.total_bytes,
                    speed_bps: p.speed_bps.unwrap_or(0.0),
                    eta_secs: p.eta_secs,
                    active_connections: 1,
                    target_connections: 1,
                    retries: 0,
                    phase: Some(p.phase.clone()).filter(|s| !s.is_empty()),
                    fragments_done: p.fragment_index,
                    fragments_total: p.fragment_count,
                }
            }
        })
    }

    /// Process CPU (% of one core) from process CPU time over wall time, and
    /// resident memory. (sysinfo's per-process CPU figure read 0 in testing.)
    fn sample_system(&self) -> (f32, f64) {
        let now = (Instant::now(), cpu_time::ProcessTime::try_now().ok());
        let mut prev = self.cpu_prev.lock().unwrap();
        let cpu = match (&*prev, now.1) {
            (Some((t0, c0)), Some(c1)) => {
                let wall = now.0.duration_since(*t0).as_secs_f64();
                let used = c1.duration_since(*c0).as_secs_f64();
                if wall > 0.0 {
                    (used / wall * 100.0) as f32
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        *prev = now.1.map(|c| (now.0, c));
        let mut sys = self.sys.lock().unwrap();
        let mem = sysinfo::get_current_pid()
            .ok()
            .and_then(|pid| {
                sys.refresh_processes_specifics(
                    sysinfo::ProcessesToUpdate::Some(&[pid]),
                    true,
                    sysinfo::ProcessRefreshKind::new().with_memory(),
                );
                sys.process(pid).map(|p| p.memory() as f64 / 1_048_576.0)
            })
            .unwrap_or(0.0);
        (cpu, mem)
    }

    fn emit_progress(&self, sample_now: bool, persist: bool) {
        let ids: Vec<String> = self.running.lock().unwrap().keys().cloned().collect();
        let items: Vec<LiveProgress> = ids.iter().filter_map(|id| self.live_for(id)).collect();
        let speed: f64 = items.iter().map(|i| i.speed_bps).sum();
        let conns: usize = items.iter().map(|i| i.active_connections).sum();
        if persist {
            let store = self.store.lock().unwrap();
            for i in &items {
                let _ = store.set_progress(&i.id, i.downloaded_bytes, i.total_bytes);
            }
        }
        if sample_now {
            let (cpu, mem) = self.sample_system();
            let mut s = self.samples.lock().unwrap();
            s.push_back(StatSample {
                t_ms: now_ms(),
                speed_bps: speed,
                active: items.len(),
                connections: conns,
                cpu_percent: cpu,
                memory_mb: mem,
            });
            while s.len() > 300 {
                s.pop_front();
            }
        }
        let stats = self.stats_json(false);
        self.sink
            .emit(EV_PROGRESS, json!({ "items": items, "stats": stats }));
    }

    fn stats_json(&self, with_history: bool) -> Value {
        let (queued, completed, failed) = self
            .store
            .lock()
            .unwrap()
            .list()
            .map(|l| {
                (
                    l.iter()
                        .filter(|r| r.state == DownloadState::Queued)
                        .count(),
                    l.iter()
                        .filter(|r| r.state == DownloadState::Completed)
                        .count(),
                    l.iter()
                        .filter(|r| r.state == DownloadState::Failed)
                        .count(),
                )
            })
            .unwrap_or_default();
        let total = self
            .store
            .lock()
            .unwrap()
            .total_completed_bytes()
            .unwrap_or(0);
        let last = self
            .samples
            .lock()
            .unwrap()
            .back()
            .cloned()
            .unwrap_or_default();
        let ids: Vec<String> = self.running.lock().unwrap().keys().cloned().collect();
        let items: Vec<LiveProgress> = ids.iter().filter_map(|id| self.live_for(id)).collect();
        let mut v = json!({
            "totalSpeedBps": items.iter().map(|i| i.speed_bps).sum::<f64>(),
            "activeDownloads": items.len(),
            "activeConnections": items.iter().map(|i| i.active_connections).sum::<usize>(),
            "queued": queued,
            "completed": completed,
            "failed": failed,
            "totalDownloadedBytes": total,
            "cpuPercent": last.cpu_percent,
            "memoryMb": last.memory_mb,
            "uptimeSecs": self.started.elapsed().as_secs(),
        });
        if with_history {
            v["history"] = serde_json::to_value(
                self.samples
                    .lock()
                    .unwrap()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default();
        }
        v
    }

    fn performance_json(&self) -> Value {
        let running = self.running.lock().unwrap();
        let per: Vec<Value> = running
            .iter()
            .map(|(id, r)| match &r.kind {
                Kind::Http { progress, decisions, .. } => {
                    let p = progress.borrow().clone();
                    let d = decisions.lock().unwrap();
                    json!({
                        "id": id, "label": r.label, "kind": "http",
                        "speedBps": p.speed_bps, "instantBps": p.instant_bps,
                        "activeConnections": p.active_connections, "targetConnections": p.target_connections,
                        "retries": p.retries,
                        "decisions": d.iter().rev().take(30).cloned().collect::<Vec<_>>(),
                    })
                }
                Kind::Media { progress, .. } => {
                    let p = progress.lock().unwrap();
                    json!({ "id": id, "label": r.label, "kind": "media", "speedBps": p.speed_bps.unwrap_or(0.0), "activeConnections": 1, "targetConnections": 1, "retries": 0, "decisions": [] })
                }
            })
            .collect();
        drop(running);
        let mut stats = self.stats_json(true);
        stats["downloads"] = Value::Array(per);
        stats
    }

    fn recent_logs(&self, n: usize) -> Vec<String> {
        let Some(p) = &self.log_path else {
            return vec![];
        };
        let Ok(s) = std::fs::read_to_string(p) else {
            return vec![];
        };
        let lines: Vec<&str> = s.lines().collect();
        lines[lines.len().saturating_sub(n.min(2000))..]
            .iter()
            .map(|l| l.to_string())
            .collect()
    }

    async fn diagnostics(&self) -> Value {
        let s = self.settings();
        let yt = match self.ytdlp() {
            Ok(y) => {
                json!({ "found": true, "path": y.exe.display().to_string(), "version": y.version().await.ok() })
            }
            Err(e) => json!({ "found": false, "error": e.message }),
        };
        let ff = match self.ffmpeg() {
            Some(f) => {
                json!({ "found": true, "path": f.ffmpeg.display().to_string(), "version": f.version().await.ok() })
            }
            None => json!({ "found": false }),
        };
        let schema = self.store.lock().unwrap().schema_version().unwrap_or(0);
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        json!({
            "appVersion": env!("CARGO_PKG_VERSION"),
            "engineVersion": env!("CARGO_PKG_VERSION"),
            "os": sysinfo::System::long_os_version(),
            "kernel": sysinfo::System::kernel_version(),
            "arch": std::env::consts::ARCH,
            "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
            "totalMemoryMb": sys.total_memory() / 1_048_576,
            "dataDir": self.data_dir.display().to_string(),
            "logPath": self.log_path.as_ref().map(|p| p.display().to_string()),
            "dbSchemaVersion": schema,
            "ytdlp": yt,
            "ffmpeg": ff,
            "networkPolicy": { "allowPrivateNetwork": s.allow_private_network },
            "recentErrors": self.store.lock().unwrap().history(50).unwrap_or_default().into_iter()
                .filter(|h| h.error.is_some())
                .map(|h| json!({ "url": redact_url(&h.url), "error": h.error, "at": h.finished_at_ms }))
                .collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redaction() {
        assert_eq!(
            redact_url("https://u:p@cdn.x.com/a/b.mp4?sig=SECRET#t"),
            "https://cdn.x.com/a/b.mp4?…"
        );
        assert_eq!(redact_url("https://x.com/f"), "https://x.com/f");
    }

    #[test]
    fn risky_extensions() {
        assert!(is_executable_like(Path::new("C:/x/setup.EXE")));
        assert!(is_executable_like(Path::new("a.ps1")));
        assert!(is_executable_like(Path::new("app.apk")));
        assert!(!is_executable_like(Path::new("movie.mp4")));
    }
}
