//! VELOCITY transfer engine.
//!
//! One `Engine` per process. Each download runs as a tokio task that:
//! 1. inspects the resource (with retries),
//! 2. reconciles any checkpoint with the partial file on disk,
//! 3. runs N range workers fed by a work-stealing [`pool::WorkPool`],
//!    sized by the [`controller::AdaptiveController`] (or a fixed N),
//! 4. streams bytes to a dedicated [`writer`] thread (positioned writes,
//!    bounded channel = backpressure),
//! 5. checkpoints durable ranges periodically,
//! 6. verifies coverage (and optionally SHA-256), then atomically renames
//!    the partial file into place.
//!
//! Pause is a graceful stop with a final checkpoint; resume is simply
//! starting the same target again, which exercises the exact code path used
//! for crash recovery.

pub mod checkpoint;
pub mod controller;
pub mod pool;
pub mod writer;

use bytes::{Buf, BytesMut};
use checkpoint::{Paths, Reconciled};
use controller::AdaptiveController;
use futures_util::StreamExt;
use pool::WorkPool;
use reqwest::{header, Client, StatusCode};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering::*},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{watch, OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
    time::timeout,
};
use velocity_core::{
    sanitize::sanitize_filename, ByteRange, Checkpoint, ConcurrencyMode, DownloadId,
    DownloadOptions, DownloadOutcome, DownloadState, ErrorClass, ProgressSnapshot, RangeSet,
    RemoteInfo, SchedulerDecision, VelocityError,
};
use velocity_network::{
    build_client, inspect::status_error, map_reqwest_error, ClientConfig, NetworkPolicy,
};
use writer::{Msg, WriterHandle};

pub use velocity_core;
pub use velocity_network;

/// Where a download goes.
#[derive(Debug, Clone)]
pub enum Target {
    /// Pick a (sanitized, unique) filename inside `dir`.
    Dir {
        dir: PathBuf,
        filename: Option<String>,
    },
    /// Exact final path (used to resume a previously resolved download).
    File(PathBuf),
}

#[derive(Debug, Clone)]
pub struct DownloadRequest {
    pub id: DownloadId,
    pub url: String,
    pub target: Target,
    pub options: DownloadOptions,
    /// Extra request headers (e.g. Referer/Cookie from an extractor). Kept in
    /// the backend only and never logged.
    pub headers: Vec<(String, String)>,
    /// Starting connection count learned from previous downloads of this host.
    pub concurrency_hint: Option<usize>,
}

impl DownloadRequest {
    pub fn new(url: impl Into<String>, target: Target) -> Self {
        Self {
            id: DownloadId::new_v4(),
            url: url.into(),
            target,
            options: DownloadOptions::default(),
            headers: Vec::new(),
            concurrency_hint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Run,
    Pause,
    Cancel,
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub remote: RemoteInfo,
    pub final_path: PathBuf,
    pub resumed_bytes: u64,
}

/// Engine-wide connection limits (global and per host).
#[derive(Debug)]
pub struct Limits {
    global: Arc<Semaphore>,
    per_host: usize,
    hosts: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl Limits {
    pub fn new(global: usize, per_host: usize) -> Self {
        Self {
            global: Arc::new(Semaphore::new(global)),
            per_host,
            hosts: Mutex::new(HashMap::new()),
        }
    }

    fn try_acquire(&self, host: &str) -> Option<(OwnedSemaphorePermit, OwnedSemaphorePermit)> {
        let h = self
            .hosts
            .lock()
            .unwrap()
            .entry(host.to_string())
            .or_insert_with(|| Arc::new(Semaphore::new(self.per_host)))
            .clone();
        let hp = h.try_acquire_owned().ok()?;
        let gp = self.global.clone().try_acquire_owned().ok()?;
        Some((hp, gp))
    }
}

#[derive(Clone)]
pub struct Engine {
    client: Client,
    policy: NetworkPolicy,
    limits: Arc<Limits>,
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub client: ClientConfig,
    pub max_connections_global: usize,
    pub max_connections_per_host: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            client: ClientConfig::default(),
            max_connections_global: 64,
            max_connections_per_host: 16,
        }
    }
}

/// Cloneable pause/cancel switch for a running download.
#[derive(Clone)]
pub struct ControlHandle(Arc<watch::Sender<Control>>);

impl ControlHandle {
    pub fn pause(&self) {
        let _ = self.0.send(Control::Pause);
    }
    pub fn cancel(&self) {
        let _ = self.0.send(Control::Cancel);
    }
}

pub struct DownloadHandle {
    pub id: DownloadId,
    control: Arc<watch::Sender<Control>>,
    pub progress: watch::Receiver<ProgressSnapshot>,
    pub state: watch::Receiver<DownloadState>,
    pub resolved: watch::Receiver<Option<Resolved>>,
    pub decisions: Arc<Mutex<Vec<SchedulerDecision>>>,
    join: tokio::task::JoinHandle<Result<DownloadOutcome, VelocityError>>,
}

impl DownloadHandle {
    pub fn pause(&self) {
        let _ = self.control.send(Control::Pause);
    }
    pub fn cancel(&self) {
        let _ = self.control.send(Control::Cancel);
    }
    pub fn control_handle(&self) -> ControlHandle {
        ControlHandle(self.control.clone())
    }
    pub fn snapshot(&self) -> ProgressSnapshot {
        self.progress.borrow().clone()
    }
    pub async fn wait(self) -> Result<DownloadOutcome, VelocityError> {
        self.join
            .await
            .map_err(|e| VelocityError::Other(format!("download task panicked: {e}")))?
    }
}

impl Engine {
    pub fn new(cfg: EngineConfig) -> Result<Self, VelocityError> {
        Ok(Self {
            client: build_client(&cfg.client)?,
            policy: cfg.client.policy.clone(),
            limits: Arc::new(Limits::new(
                cfg.max_connections_global,
                cfg.max_connections_per_host,
            )),
        })
    }

    pub fn policy(&self) -> &NetworkPolicy {
        &self.policy
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub async fn inspect(&self, url: &str) -> Result<RemoteInfo, VelocityError> {
        velocity_network::inspect(&self.client, &self.policy, url).await
    }

    pub fn start(&self, req: DownloadRequest) -> DownloadHandle {
        let (control_tx, control_rx) = watch::channel(Control::Run);
        let (progress_tx, progress_rx) = watch::channel(ProgressSnapshot::default());
        let (state_tx, state_rx) = watch::channel(DownloadState::Queued);
        let (resolved_tx, resolved_rx) = watch::channel(None);
        let decisions = Arc::new(Mutex::new(Vec::new()));
        let id = req.id;
        let job = Job {
            engine: self.clone(),
            req,
            control: control_rx,
            progress: progress_tx,
            state: state_tx.clone(),
            resolved: resolved_tx,
            decisions: decisions.clone(),
        };
        let join = tokio::spawn(async move {
            let r = job.run().await;
            let final_state = match &r {
                Ok(o) => o.state,
                Err(VelocityError::Cancelled) => DownloadState::Cancelled,
                Err(_) => DownloadState::Failed,
            };
            let _ = state_tx.send(final_state);
            r
        });
        DownloadHandle {
            id,
            control: Arc::new(control_tx),
            progress: progress_rx,
            state: state_rx,
            resolved: resolved_rx,
            decisions,
            join,
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct Job {
    engine: Engine,
    req: DownloadRequest,
    control: watch::Receiver<Control>,
    progress: watch::Sender<ProgressSnapshot>,
    state: watch::Sender<DownloadState>,
    resolved: watch::Sender<Option<Resolved>>,
    decisions: Arc<Mutex<Vec<SchedulerDecision>>>,
}

/// Shared by all workers of one download.
struct Ctx {
    client: Client,
    url: String,
    headers: Vec<(String, String)>,
    opts: DownloadOptions,
    ranged: bool,
    total: Option<u64>,
    etag: Option<String>,
    pool: Mutex<WorkPool>,
    writer: tokio::sync::mpsc::Sender<Msg>,
    stop: watch::Sender<bool>,
    live: AtomicUsize,
    target: AtomicUsize,
    /// live workers whose request the server has not accepted yet
    waiting: AtomicUsize,
    fetched: AtomicU64,
    /// Bytes received from the network (before the disk writer). Used for
    /// rates: `fetched` only moves when a worker flushes its buffer, which on
    /// a slow connection is seconds apart and made 250 ms windows read 0.
    received: AtomicU64,
    retries: AtomicU64,
    rate_limited: AtomicU64,
    started: Instant,
    first_byte_ms: OnceLock<u64>,
    /// The inspection response, still open at byte 0: whoever claims the
    /// range starting at 0 streams it instead of making a new request.
    preopened: Mutex<Option<reqwest::Response>>,
    /// worker → main loop: something needs attention now (e.g. a 429)
    wake: tokio::sync::Notify,
    /// main loop → workers: the connection target changed
    target_changed: tokio::sync::Notify,
}

impl Ctx {
    /// Atomically give up this worker's slot if there are more live workers
    /// than the controller wants. `others` is how many workers can leave
    /// instead and should.
    fn try_retire(&self, others: usize) -> bool {
        let mut n = self.live.load(Acquire);
        loop {
            if n.saturating_sub(others) <= self.target.load(Acquire) {
                return false;
            }
            match self.live.compare_exchange(n, n - 1, AcqRel, Acquire) {
                Ok(_) => return true,
                Err(x) => n = x,
            }
        }
    }
}

/// Counts a worker while the server has not accepted its request. When the
/// target drops, these leave first: a refusal may still be on its way, and a
/// connection that is downloading is worth more than one that may be refused.
struct Waiting<'a> {
    ctx: &'a Ctx,
    on: bool,
}

impl<'a> Waiting<'a> {
    fn new(ctx: &'a Ctx) -> Self {
        Self { ctx, on: false }
    }

    fn set(&mut self, on: bool) {
        if on && !self.on {
            self.ctx.waiting.fetch_add(1, AcqRel);
        } else if !on && self.on {
            self.ctx.waiting.fetch_sub(1, AcqRel);
        }
        self.on = on;
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.set(false);
    }
}

enum SegEnd {
    Done,
    Retired,
    Stopped,
}

enum EndReason {
    Complete,
    Pause,
    Cancel,
    Fatal(VelocityError),
}

impl Job {
    fn wait_control(&self) -> Control {
        *self.control.borrow()
    }

    /// Returns the inspection result, the open response (see `inspect_open`)
    /// and how many times inspection was retried (counted in the outcome).
    async fn inspect_with_retry(
        &mut self,
    ) -> Result<(RemoteInfo, Option<reqwest::Response>, u64), VelocityError> {
        let policy = self.req.options.retry.clone();
        let mut attempt = 0;
        loop {
            let r = velocity_network::inspect_open(
                &self.engine.client,
                &self.engine.policy,
                &self.req.url,
                &self.req.headers,
            )
            .await;
            match r {
                Ok((info, body)) => return Ok((info, body, attempt as u64)),
                Err(e) if e.class() != ErrorClass::Permanent && attempt < policy.max_attempts => {
                    let d = policy.delay(attempt, e.retry_after_ms());
                    tracing::warn!(error = %e, delay_ms = d.as_millis() as u64, "inspection failed, retrying");
                    attempt += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(d) => {}
                        _ = self.control.changed() => {}
                    }
                    match self.wait_control() {
                        Control::Run => {}
                        Control::Pause => return Err(VelocityError::Paused),
                        Control::Cancel => return Err(VelocityError::Cancelled),
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn resolve_paths(&self, remote: &RemoteInfo) -> Result<Paths, VelocityError> {
        match &self.req.target {
            Target::File(p) => {
                let parent = p.parent().filter(|d| !d.as_os_str().is_empty());
                if let Some(d) = parent {
                    if !d.is_dir() {
                        return Err(VelocityError::Other(format!(
                            "folder does not exist: {}",
                            d.display()
                        )));
                    }
                }
                Ok(Paths::for_final(p.clone()))
            }
            Target::Dir { dir, filename } => {
                std::fs::create_dir_all(dir)?;
                let name = filename
                    .as_deref()
                    .map(sanitize_filename)
                    .or_else(|| remote.suggested_filename.clone())
                    .unwrap_or_else(|| "download".into());
                // Same name with a resumable checkpoint? reuse it.
                let direct = Paths::for_final(dir.join(&name));
                if direct.part.exists() && direct.checkpoint.exists() && !direct.final_path.exists()
                {
                    return Ok(direct);
                }
                Ok(Paths::for_final(checkpoint::unique_final(dir, &name)))
            }
        }
    }

    async fn run(mut self) -> Result<DownloadOutcome, VelocityError> {
        let started = Instant::now();
        let _ = self.state.send(DownloadState::Inspecting);
        let (remote, probe_body, inspect_retries) = self.inspect_with_retry().await?;
        let paths = self.resolve_paths(&remote)?;
        let opts = self.req.options.clone();

        let ranged = remote.accepts_ranges && remote.total_bytes.is_some();
        let total = remote.total_bytes;

        // --- reconcile checkpoint with partial file ---------------------------------
        let ck = checkpoint::load(&paths.checkpoint);
        let part_len = std::fs::metadata(&paths.part).ok().map(|m| m.len());
        let done = match checkpoint::reconcile(ck.as_ref(), part_len, &remote) {
            Reconciled::Resume(s) => {
                tracing::info!(resumed = s.covered(), "resuming from checkpoint");
                s
            }
            Reconciled::Restart(why) => {
                if part_len.is_some() {
                    tracing::info!(reason = why, "discarding partial file");
                }
                RangeSet::new()
            }
        };
        let _ = self.resolved.send(Some(Resolved {
            remote: remote.clone(),
            final_path: paths.final_path.clone(),
            resumed_bytes: done.covered(),
        }));

        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(done.is_empty())
            .open(&paths.part)?;
        if ranged && opts.preallocate {
            let t = total.unwrap();
            if file.metadata()?.len() != t {
                file.set_len(t)?;
            }
        }

        let gaps = match (ranged, total) {
            (true, Some(t)) => done.gaps(t),
            (_, Some(t)) => vec![ByteRange::new(0, t)],
            (_, None) => vec![ByteRange::new(0, u64::MAX)],
        };
        let min_split = if ranged {
            opts.min_segment_bytes
        } else {
            u64::MAX
        };
        let capacity = (opts.max_inflight_write_bytes / opts.write_buffer_bytes.max(1)).max(4);
        let writer = WriterHandle::spawn(file, done.clone(), capacity);

        let (stop_tx, _) = watch::channel(false);
        let ctx = Arc::new(Ctx {
            client: self.engine.client.clone(),
            url: remote.final_url.clone(),
            headers: self.req.headers.clone(),
            opts: opts.clone(),
            ranged,
            total,
            etag: remote.etag.clone(),
            pool: Mutex::new(WorkPool::new(gaps, min_split)),
            writer: writer.tx.clone(),
            stop: stop_tx,
            live: AtomicUsize::new(0),
            target: AtomicUsize::new(1),
            waiting: AtomicUsize::new(0),
            fetched: AtomicU64::new(0),
            received: AtomicU64::new(0),
            retries: AtomicU64::new(inspect_retries),
            rate_limited: AtomicU64::new(0),
            started,
            first_byte_ms: OnceLock::new(),
            // only useful if byte 0 still has to be downloaded
            preopened: Mutex::new(
                probe_body.filter(|_| !done.contains_range(ByteRange::new(0, 1))),
            ),
            wake: tokio::sync::Notify::new(),
            target_changed: tokio::sync::Notify::new(),
        });

        let mut controller = match (ranged, opts.concurrency) {
            (false, _) => None,
            (true, ConcurrencyMode::Fixed { n }) => {
                ctx.target.store(n.max(1), Release);
                None
            }
            (true, ConcurrencyMode::Adaptive { min, max }) => {
                let c = AdaptiveController::new(min, max, self.req.concurrency_hint)
                    .with_external_settle();
                ctx.target.store(c.target(), Release);
                Some(c)
            }
        };

        let host = url::Url::parse(&remote.final_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let _ = self.state.send(DownloadState::Downloading);

        let resumed = done.covered();
        let mut workers: JoinSet<(u64, Result<SegEnd, VelocityError>)> = JoinSet::new();
        let mut next_worker = 0u64;
        let mut max_used = 0usize;
        let tick = Duration::from_millis(
            250.min(opts.adaptive_window_ms.clamp(100, 10_000) / 2)
                .max(50),
        );
        let window = Duration::from_millis(opts.adaptive_window_ms.clamp(100, 10_000));
        let mut ticker = tokio::time::interval(tick);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_tick = (Instant::now(), 0u64);
        let mut last_window = (Instant::now(), 0u64);
        let mut last_change = Instant::now();
        let mut measuring: Option<(Instant, u64)> = None;
        let mut last_was_reduction = false;
        let mut last_ckpt = Instant::now();
        let mut saving: Option<tokio::task::JoinHandle<std::io::Result<()>>> = None;
        let mut ema: f64 = 0.0;
        let mut peak: f64 = 0.0;
        let mut seen_rate_limits = 0u64;

        let reason = loop {
            // ---- spawn workers up to target ----
            while ctx.live.load(Acquire) < ctx.target.load(Acquire)
                && ctx.pool.lock().unwrap().has_claimable()
            {
                let Some(permits) = self.engine.limits.try_acquire(&host) else {
                    break;
                };
                ctx.live.fetch_add(1, AcqRel);
                let id = next_worker;
                next_worker += 1;
                let c = ctx.clone();
                workers.spawn(async move {
                    let r = worker(c.clone(), id).await;
                    drop(permits);
                    (id, r)
                });
            }
            max_used = max_used.max(ctx.live.load(Acquire));

            if ctx.pool.lock().unwrap().is_done() && workers.is_empty() {
                break EndReason::Complete;
            }

            tokio::select! {
                _ = ticker.tick() => {}
                Some(res) = workers.join_next(), if !workers.is_empty() => {
                    match res {
                        Ok((_, Err(e))) => break EndReason::Fatal(e),
                        Err(join_err) => break EndReason::Fatal(VelocityError::Other(format!("worker panicked: {join_err}"))),
                        Ok((_, Ok(_))) => continue,
                    }
                }
                _ = self.control.changed() => {}
                _ = ctx.wake.notified() => {}
            }
            match self.wait_control() {
                Control::Run => {}
                Control::Pause => break EndReason::Pause,
                Control::Cancel => break EndReason::Cancel,
            }

            let now = Instant::now();
            // network bytes (live); never less than what reached the disk
            let fetched = ctx.received.load(Acquire).max(ctx.fetched.load(Acquire));
            // ---- progress (~4 Hz) ----
            let dt = now.duration_since(last_tick.0).as_secs_f64();
            if dt >= tick.as_secs_f64() * 0.9 {
                let inst = (fetched - last_tick.1) as f64 / dt;
                ema = if ema == 0.0 {
                    inst
                } else {
                    ema * 0.7 + inst * 0.3
                };
                last_tick = (now, fetched);
                if ctx.ranged {
                    // Split a range only if its second half would still take
                    // several round trips at the current per-connection rate.
                    let live = ctx.live.load(Acquire).max(1) as f64;
                    let ttfb_s = ctx.first_byte_ms.get().copied().unwrap_or(0) as f64 / 1000.0;
                    let worth = if ttfb_s > 0.0 && ema > 0.0 {
                        (ema / live * ttfb_s * 8.0) as u64
                    } else {
                        u64::MAX
                    };
                    ctx.pool.lock().unwrap().set_split_threshold(worth);
                }
                let mut downloaded = resumed + fetched;
                if let Some(t) = total {
                    downloaded = downloaded.min(t);
                }
                let _ = self.progress.send(ProgressSnapshot {
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    speed_bps: ema,
                    instant_bps: inst,
                    active_connections: ctx.live.load(Acquire),
                    target_connections: ctx.target.load(Acquire),
                    retries: ctx.retries.load(Acquire),
                    eta_secs: total
                        .filter(|_| ema > 1.0)
                        .map(|t| t.saturating_sub(downloaded) as f64 / ema),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
            }
            // ---- adaptive control ----
            // After every change the engine waits max(window, 3 × TTFB) before
            // measuring: new connections need handshakes and slow start, which
            // take longer on high-latency links than on a LAN.
            let rl = ctx.rate_limited.load(Acquire);
            let wdt = now.duration_since(last_window.0);
            if wdt >= window {
                peak = peak.max((fetched - last_window.1) as f64 / wdt.as_secs_f64());
                last_window = (now, fetched);
            }
            if let Some(c) = controller.as_mut() {
                let at = started.elapsed().as_millis() as u64;
                let ttfb = ctx.first_byte_ms.get().copied().unwrap_or(0);
                let settle = window.max(Duration::from_millis(3 * ttfb));
                let decision = if rl > seen_rate_limits {
                    seen_rate_limits = rl;
                    // 429s that arrive while still settling after a reduction
                    // are echoes of the same overshoot: react once, not per response.
                    if now.duration_since(last_change) < settle && last_was_reduction {
                        None
                    } else {
                        c.on_rate_limited(at, ema)
                    }
                } else if now.duration_since(last_change) < settle {
                    measuring = None;
                    None
                } else {
                    match measuring {
                        None => {
                            measuring = Some((now, fetched));
                            None
                        }
                        // A window must hold enough data to mean something: on
                        // slow links bytes arrive in bursts seconds apart and a
                        // 250 ms window reads 0 or a spike.
                        Some((t0, f0))
                            if now.duration_since(t0) >= window
                                && (fetched - f0 >= MIN_WINDOW_BYTES
                                    || now.duration_since(t0) >= MAX_WINDOW) =>
                        {
                            let tput = (fetched - f0) as f64 / now.duration_since(t0).as_secs_f64();
                            measuring = Some((now, fetched));
                            let cap = ctx.pool.lock().unwrap().useful_parallelism();
                            c.on_window(tput, cap, at)
                        }
                        Some(_) => None,
                    }
                };
                if let Some(d) = decision {
                    tracing::debug!(from = d.from, to = d.to, reason = %d.reason, "concurrency change");
                    last_was_reduction = d.to < d.from;
                    ctx.target.store(d.to, Release);
                    ctx.target_changed.notify_waiters();
                    last_change = now;
                    measuring = None;
                    self.decisions.lock().unwrap().push(d);
                }
            }
            // ---- checkpoint ----
            // Beside this loop, one at a time: a slow disk can need seconds, and
            // pause, progress and new connections must not wait for it.
            if let Some(done) = saving.take_if(|s| s.is_finished()) {
                if let Ok(Err(e)) = done.await {
                    break EndReason::Fatal(VelocityError::Io(e));
                }
            }
            if ranged
                && saving.is_none()
                && last_ckpt.elapsed() >= Duration::from_millis(opts.checkpoint_interval_ms)
            {
                last_ckpt = Instant::now();
                let synced = writer.sync();
                let (url, remote) = (self.req.url.clone(), remote.clone());
                let path = paths.checkpoint.clone();
                saving = Some(tokio::spawn(async move {
                    let cp = make_checkpoint(&url, &remote, synced.await?);
                    let _ = tokio::task::spawn_blocking(move || checkpoint::save(&path, &cp)).await;
                    Ok(())
                }));
            }
        };

        // ---- shut workers down ----
        let _ = ctx.stop.send(true);
        let mut fatal = match reason {
            EndReason::Fatal(e) => Some(e),
            _ => None,
        };
        while let Some(r) = workers.join_next().await {
            if let Ok((_, Err(e))) = r {
                fatal.get_or_insert(e);
            }
        }
        // A save that is still running must not replace the last one below, or
        // bring back a file that is removed. A failed writer shows in `finish`.
        if let Some(s) = saving {
            let _ = s.await;
        }
        let retries = ctx.retries.load(Acquire);
        let fetched = ctx.fetched.load(Acquire);
        let ttfb = ctx.first_byte_ms.get().copied();
        drop(ctx);
        let written = writer.finish().await;

        let is_cancel = matches!(self.wait_control(), Control::Cancel);
        if is_cancel {
            let _ = std::fs::remove_file(&paths.part);
            let _ = std::fs::remove_file(&paths.checkpoint);
            return Err(VelocityError::Cancelled);
        }
        let written = written?;
        let source_changed = matches!(fatal, Some(VelocityError::SourceChanged));
        if ranged && !source_changed {
            let cp = make_checkpoint(&self.req.url, &remote, written.clone());
            if let Err(e) = checkpoint::save(&paths.checkpoint, &cp) {
                // Every byte is on disk: the file is only to be verified and
                // renamed. After another error, that one is the reason to report.
                if fatal.is_none() && !reason_complete(&written, total) {
                    return Err(e.into());
                }
                tracing::warn!(error = %e, "progress file not saved");
            }
        }
        if let Some(e) = fatal {
            if source_changed {
                let _ = std::fs::remove_file(&paths.part);
                let _ = std::fs::remove_file(&paths.checkpoint);
            }
            return Err(e);
        }
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let session_avg = fetched as f64 / (elapsed_ms.max(1) as f64 / 1000.0);
        let decisions = self.decisions.lock().unwrap().clone();
        if matches!(self.wait_control(), Control::Pause) && !reason_complete(&written, total) {
            let _ = self.state.send(DownloadState::Paused);
            return Ok(DownloadOutcome {
                state: DownloadState::Paused,
                path: Some(paths.final_path.display().to_string()),
                bytes: written.covered(),
                elapsed_ms,
                avg_bps: session_avg,
                peak_bps: peak.max(session_avg),
                ttfb_ms: ttfb,
                sha256: None,
                retries,
                max_connections_used: max_used,
                decisions,
            });
        }

        // ---- verify ----
        let _ = self.state.send(DownloadState::Verifying);
        let size = match total {
            Some(t) => {
                if !written.gaps(t).is_empty() || written.covered() != t {
                    return Err(VelocityError::Integrity(format!(
                        "only {} of {t} bytes on disk ({} gaps)",
                        written.covered(),
                        written.gaps(t).len()
                    )));
                }
                t
            }
            None => {
                let end = written.max_end();
                if written.covered() != end {
                    return Err(VelocityError::Integrity(
                        "stream of unknown length has holes".into(),
                    ));
                }
                end
            }
        };
        let part = paths.part.clone();
        let meta_len = std::fs::metadata(&part)?.len();
        if meta_len != size {
            if meta_len > size {
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&part)?
                    .set_len(size)?;
            } else {
                return Err(VelocityError::Integrity(format!(
                    "file is {meta_len} bytes, expected {size}"
                )));
            }
        }
        let sha = if opts.compute_sha256 || opts.expected_sha256.is_some() {
            let p = part.clone();
            Some(
                tokio::task::spawn_blocking(move || sha256_file(&p))
                    .await
                    .map_err(|e| VelocityError::Other(e.to_string()))??,
            )
        } else {
            None
        };
        if let (Some(want), Some(got)) = (&opts.expected_sha256, &sha) {
            if !want.eq_ignore_ascii_case(got) {
                // The bytes on disk are known to be wrong: never leave them
                // resumable, or a retry would "complete" the same bad file.
                let _ = std::fs::remove_file(&paths.part);
                let _ = std::fs::remove_file(&paths.checkpoint);
                return Err(VelocityError::Integrity(format!(
                    "sha256 mismatch: expected {want}, got {got}"
                )));
            }
        }

        // ---- finalize atomically ----
        let mut final_path = paths.final_path.clone();
        if final_path.exists() {
            let dir = final_path.parent().map(PathBuf::from).unwrap_or_default();
            let name = final_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            final_path = checkpoint::unique_final(&dir, &name);
        }
        std::fs::rename(&part, &final_path)?;
        let _ = std::fs::remove_file(&paths.checkpoint);
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let avg = fetched as f64 / (elapsed_ms.max(1) as f64 / 1000.0);
        let _ = self.progress.send(ProgressSnapshot {
            downloaded_bytes: size,
            total_bytes: Some(size),
            speed_bps: 0.0,
            instant_bps: 0.0,
            active_connections: 0,
            target_connections: 0,
            retries,
            eta_secs: Some(0.0),
            elapsed_ms,
        });
        Ok(DownloadOutcome {
            state: DownloadState::Completed,
            path: Some(final_path.display().to_string()),
            bytes: size,
            elapsed_ms,
            avg_bps: avg,
            peak_bps: peak.max(avg),
            ttfb_ms: ttfb,
            sha256: sha,
            retries,
            max_connections_used: max_used,
            decisions,
        })
    }
}

fn reason_complete(written: &RangeSet, total: Option<u64>) -> bool {
    total.is_some_and(|t| written.covered() == t)
}

fn make_checkpoint(url: &str, remote: &RemoteInfo, completed: RangeSet) -> Checkpoint {
    Checkpoint {
        version: 1,
        url: url.to_string(),
        remote: remote.clone(),
        completed,
        updated_at_ms: now_ms(),
    }
}

pub fn sha256_file(path: &std::path::Path) -> Result<String, VelocityError> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

// ============================== workers =========================================

async fn worker(ctx: Arc<Ctx>, id: u64) -> Result<SegEnd, VelocityError> {
    let mut stop = ctx.stop.subscribe();
    let result = loop {
        if is_stopped(&stop) {
            break Ok(SegEnd::Stopped);
        }
        if ctx.pool.lock().unwrap().claim(id).is_none() {
            break Ok(SegEnd::Done);
        }
        match segment(&ctx, id, &mut stop).await {
            Ok(SegEnd::Done) => continue,
            other => break other,
        }
    };
    match &result {
        Ok(SegEnd::Retired) => {} // slot already given up in try_retire
        Ok(_) => {
            ctx.live.fetch_sub(1, AcqRel);
        }
        Err(_) => {
            ctx.pool.lock().unwrap().release(id);
            ctx.live.fetch_sub(1, AcqRel);
        }
    }
    if let Ok(SegEnd::Stopped) = result {
        ctx.pool.lock().unwrap().release(id);
    }
    result
}

async fn segment(
    ctx: &Ctx,
    id: u64,
    stop: &mut watch::Receiver<bool>,
) -> Result<SegEnd, VelocityError> {
    let policy = &ctx.opts.retry;
    let mut attempts = 0u32;
    let mut waiting = Waiting::new(ctx);
    loop {
        waiting.set(true);
        // others count on this worker to leave if there are too many
        if attempts > 0 && ctx.try_retire(0) {
            ctx.pool.lock().unwrap().release(id);
            return Ok(SegEnd::Retired);
        }
        let a = ctx.pool.lock().unwrap().get(id).expect("claimed");
        if a.pos >= a.end {
            ctx.pool.lock().unwrap().finish(id);
            return Ok(SegEnd::Done);
        }
        match stream_once(ctx, id, a.pos, stop, &mut waiting).await {
            Ok(SegEnd::Done) => {
                ctx.pool.lock().unwrap().finish(id);
                return Ok(SegEnd::Done);
            }
            Ok(SegEnd::Retired) => {
                ctx.pool.lock().unwrap().release(id);
                return Ok(SegEnd::Retired);
            }
            Ok(SegEnd::Stopped) => return Ok(SegEnd::Stopped),
            Err((e, progressed)) => {
                if progressed {
                    attempts = 0;
                }
                match e.class() {
                    ErrorClass::Permanent => return Err(e),
                    ErrorClass::RateLimited => {
                        // Wake the controller now (not at its next tick) and wait
                        // briefly for the reduced target; surplus workers leave
                        // instead of retrying into the server's limit.
                        let changed = ctx.target_changed.notified();
                        tokio::pin!(changed);
                        changed.as_mut().enable();
                        ctx.rate_limited.fetch_add(1, AcqRel);
                        ctx.wake.notify_one();
                        // The target may already be lower, after another refusal: then
                        // leave at once, or a working connection leaves instead.
                        let mut surplus = ctx.try_retire(0);
                        if !surplus {
                            let _ = tokio::time::timeout(Duration::from_millis(300), changed).await;
                            surplus = ctx.try_retire(0);
                        }
                        if surplus {
                            ctx.pool.lock().unwrap().release(id);
                            return Ok(SegEnd::Retired);
                        }
                    }
                    ErrorClass::Transient => {}
                }
                if attempts >= policy.max_attempts {
                    return Err(e);
                }
                let d = policy.delay(attempts, e.retry_after_ms());
                attempts += 1;
                ctx.retries.fetch_add(1, AcqRel);
                tracing::debug!(worker = id, error = %e, delay_ms = d.as_millis() as u64, "segment retry");
                tokio::select! {
                    _ = tokio::time::sleep(d) => {}
                    _ = stopped(stop) => return Ok(SegEnd::Stopped),
                }
            }
        }
    }
}

type StreamErr = (VelocityError, bool);

/// Resolves once the download is asked to stop. (Wrapped so no watch guard
/// is ever held across an await point.)
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|s| *s).await;
}

fn is_stopped(stop: &watch::Receiver<bool>) -> bool {
    let v = *stop.borrow();
    v
}

/// Hand buffered bytes to the writer, trimming anything past our (possibly
/// shrunk) end. Returns whether this worker's range is now complete.
async fn flush(ctx: &Ctx, id: u64, pos: &mut u64, buf: &mut BytesMut) -> Result<bool, StreamErr> {
    let (data, end) = {
        let mut pool = ctx.pool.lock().unwrap();
        let end = pool.end_of(id);
        let room = end.saturating_sub(*pos);
        let take = (buf.len() as u64).min(room) as usize;
        let data = buf.split_to(take).freeze();
        buf.clear();
        pool.advance(id, *pos + take as u64);
        (data, end)
    };
    if !data.is_empty() {
        let n = data.len() as u64;
        ctx.writer
            .send(Msg::Data { offset: *pos, data })
            .await
            .map_err(|_| (VelocityError::Other("disk writer stopped".into()), true))?;
        *pos += n;
        ctx.fetched.fetch_add(n, AcqRel);
    }
    Ok(*pos >= end)
}

/// Smallest amount of data a controller measurement window must contain
/// (unless it reaches MAX_WINDOW). Fast links reach it well inside 250 ms.
const MIN_WINDOW_BYTES: u64 = 1024 * 1024;
const MAX_WINDOW: Duration = Duration::from_secs(4);

/// Longest a worker keeps received bytes in memory before handing them to
/// the disk writer.
const FLUSH_EVERY: Duration = Duration::from_millis(500);

async fn stream_once(
    ctx: &Ctx,
    id: u64,
    start: u64,
    stop: &mut watch::Receiver<bool>,
    waiting: &mut Waiting<'_>,
) -> Result<SegEnd, StreamErr> {
    let read_timeout = Duration::from_millis(ctx.opts.read_timeout_ms);
    // The inspection response is already open at byte 0: use it (saves a
    // round trip before the first byte). Otherwise make a request.
    let probe = if start == 0 {
        ctx.preopened.lock().unwrap().take()
    } else {
        None
    };
    let from_probe = probe.is_some();
    let resp = match probe {
        Some(r) => r,
        None => {
            let mut req = ctx
                .client
                .get(&ctx.url)
                .header(header::ACCEPT_ENCODING, "identity");
            for (k, v) in &ctx.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            let end_now = ctx.pool.lock().unwrap().end_of(id);
            if ctx.ranged {
                req = req.header(header::RANGE, ByteRange::new(start, end_now).http_header());
            }
            let resp = tokio::select! {
                r = timeout(read_timeout, velocity_network::send_idempotent(req)) => r,
                _ = stopped(stop) => return Ok(SegEnd::Stopped),
            };
            match resp {
                Err(_) => {
                    return Err((VelocityError::Timeout("no response headers".into()), false))
                }
                Ok(Err(e)) => return Err((map_reqwest_error(e), false)),
                Ok(Ok(r)) => r,
            }
        }
    };

    let mut skip = 0u64;
    if ctx.ranged && !from_probe {
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(if resp.status().is_success() {
                (
                    VelocityError::Protocol(format!(
                        "expected 206 for range request, got {}",
                        resp.status()
                    )),
                    false,
                )
            } else {
                (status_error(&resp), false)
            });
        }
        let cr = resp
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        match velocity_network::inspect::parse_content_range(cr) {
            Some((s, _e, t)) if s == start && t == ctx.total => {}
            _ => {
                return Err((
                    VelocityError::Protocol(format!(
                        "unexpected Content-Range '{cr}' for offset {start}"
                    )),
                    false,
                ))
            }
        }
        if let (Some(want), Some(got)) = (
            &ctx.etag,
            resp.headers()
                .get(header::ETAG)
                .and_then(|v| v.to_str().ok()),
        ) {
            if want != got {
                return Err((VelocityError::SourceChanged, false));
            }
        }
    } else {
        if !resp.status().is_success() {
            return Err((status_error(&resp), false));
        }
        skip = start; // server cannot seek: re-read and discard what we already have
    }

    waiting.set(false); // accepted
    let wb = ctx.opts.write_buffer_bytes.max(16 * 1024);
    let mut buf = BytesMut::with_capacity(wb);
    let mut last_flush = Instant::now();
    let mut pos = start;
    let mut progressed = false;
    let mut stream = resp.bytes_stream();
    loop {
        let next = tokio::select! {
            n = timeout(read_timeout, stream.next()) => n,
            _ = stopped(stop) => {
                flush(ctx, id, &mut pos, &mut buf).await?;
                return Ok(SegEnd::Stopped);
            }
        };
        match next {
            Err(_) => {
                flush(ctx, id, &mut pos, &mut buf).await?;
                return Err((
                    VelocityError::Timeout("read stalled".into()),
                    progressed || pos > start,
                ));
            }
            Ok(None) => {
                flush(ctx, id, &mut pos, &mut buf).await?;
                let mut pool = ctx.pool.lock().unwrap();
                let end = pool.end_of(id);
                if end == u64::MAX {
                    pool.set_end(id, pos);
                    return Ok(SegEnd::Done);
                }
                if pos >= end {
                    return Ok(SegEnd::Done);
                }
                return Err((
                    VelocityError::Protocol(format!("connection closed early at {pos} of {end}")),
                    pos > start,
                ));
            }
            Ok(Some(Err(e))) => {
                flush(ctx, id, &mut pos, &mut buf).await?;
                return Err((map_reqwest_error(e), pos > start));
            }
            Ok(Some(Ok(mut chunk))) => {
                let _ = ctx
                    .first_byte_ms
                    .set(ctx.started.elapsed().as_millis() as u64);
                if skip > 0 {
                    let n = (skip as usize).min(chunk.len());
                    chunk.advance(n);
                    skip -= n as u64;
                }
                ctx.received.fetch_add(chunk.len() as u64, AcqRel);
                buf.extend_from_slice(&chunk);
                // Flush on size, or after FLUSH_EVERY on slow connections so
                // checkpoints, work stealing and resume see recent data.
                if buf.len() >= wb || (!buf.is_empty() && last_flush.elapsed() >= FLUSH_EVERY) {
                    last_flush = Instant::now();
                    if flush(ctx, id, &mut pos, &mut buf).await? {
                        return Ok(SegEnd::Done);
                    }
                    progressed = true;
                    if ctx.try_retire(ctx.waiting.load(Acquire)) {
                        return Ok(SegEnd::Retired);
                    }
                }
            }
        }
    }
}
