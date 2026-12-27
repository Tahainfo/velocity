//! Controlled HTTP/1.1 server for reproducible download tests.
//!
//! `GET /file/<bytes>?<options>` serves deterministic content (see
//! `velocity-fixtures`) of the given size. Options (all optional):
//!
//! | param         | meaning                                                           |
//! |---------------|-------------------------------------------------------------------|
//! | `seed`        | content seed (default 1)                                          |
//! | `rate`        | per-connection cap, bytes/s                                       |
//! | `pool`        | name of a shared bandwidth pool (models the link)                 |
//! | `pool_rate`   | shared cap for that pool, bytes/s                                 |
//! | `latency_ms`  | delay before response headers (TTFB / RTT model)                  |
//! | `ranges=0`    | ignore `Range`, no `Accept-Ranges`                                |
//! | `no_length=1` | chunked body without `Content-Length` (implies ranges=0)          |
//! | `max_conns`   | concurrent body streams allowed per pool; extra → 429             |
//! | `refuse_spread_ms` | each 429 comes this much later than the one before           |
//! | `err_rate`    | probability of a 500 response                                     |
//! | `err_times`   | the first N requests of this pool get a 500                       |
//! | `cut_rate`    | probability a body is cut mid-way                                 |
//! | `cut_after`   | cut each body after this many bytes...                            |
//! | `cut_times`   | ...but only for the first N bodies of this pool                   |
//! | `etag`        | static ETag value (default derived from seed/size)                |
//! | `etag_rotate=1` | ETag changes on every request (content "changes")              |
//! | `no_validators=1` | send neither ETag nor Last-Modified                          |
//! | `open_range_200=1` | answer `bytes=0-` with a full `200` (still serves other ranges) |
//! | `require_header=K:V` | 403 unless the request carries header K with value V       |
//!
//! `GET /static/<path>?latency_ms=` serves a file of `--static-root`.
//! `GET /redirect/<n>/<rest>` redirects n times then to `/<rest>`.
//! `GET /sha256/<bytes>?seed=` returns the expected SHA-256.
//! `GET /stats` returns JSON counters; `POST /reset` clears them.

use bytes::Bytes;
use futures_util::stream;
use http_body_util::{combinators::BoxBody, BodyExt, Full, StreamBody};
use hyper::{body::Frame, header, service::service_fn, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rand::Rng;
use std::{
    collections::HashMap,
    convert::Infallible,
    net::SocketAddr,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering::*},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::net::TcpListener;

type Body = BoxBody<Bytes, std::io::Error>;

/// GCRA-style token bucket. `reserve(n)` returns how long to wait so that
/// the long-run rate stays at `rate` bytes/s with a small burst.
pub struct Bucket {
    rate: f64,
    burst: f64,
    tat: Mutex<Instant>,
}

impl Bucket {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            burst: (rate * 0.05).max(64.0 * 1024.0),
            tat: Mutex::new(Instant::now()),
        }
    }
    pub async fn take(&self, n: usize) {
        let wait = {
            let now = Instant::now();
            let mut tat = self.tat.lock().unwrap();
            let start = (*tat).max(now);
            *tat = start + Duration::from_secs_f64(n as f64 / self.rate);
            let allowed = *tat - Duration::from_secs_f64(self.burst / self.rate);
            allowed.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

#[derive(Default)]
struct PoolState {
    bucket: Option<Arc<Bucket>>,
    active: Arc<AtomicUsize>,
    bodies: AtomicU64,
    file_requests: AtomicU64,
}

#[derive(Default)]
pub struct Stats {
    pub requests: AtomicU64,
    pub range_requests: AtomicU64,
    pub active_bodies: AtomicUsize,
    pub max_active_bodies: AtomicUsize,
    pub bytes_sent: AtomicU64,
    pub rejected_429: AtomicU64,
    pub errors_500: AtomicU64,
    pub cuts: AtomicU64,
    pub etag_counter: AtomicU64,
}

#[derive(Default)]
pub struct ServerState {
    pub stats: Stats,
    /// Root for `GET /static/<path>` (fixtures such as HLS playlists).
    pub static_root: Option<std::path::PathBuf>,
    pools: Mutex<HashMap<String, Arc<PoolState>>>,
}

impl ServerState {
    fn pool(&self, name: &str, rate: Option<f64>) -> Arc<PoolState> {
        let mut m = self.pools.lock().unwrap();
        let p = m.entry(name.to_string()).or_insert_with(|| {
            Arc::new(PoolState {
                bucket: rate.map(|r| Arc::new(Bucket::new(r))),
                ..Default::default()
            })
        });
        p.clone()
    }

    pub fn stats_json(&self) -> String {
        let s = &self.stats;
        format!(
            "{{\"requests\":{},\"range_requests\":{},\"active_bodies\":{},\"max_active_bodies\":{},\"bytes_sent\":{},\"rejected_429\":{},\"errors_500\":{},\"cuts\":{}}}",
            s.requests.load(Relaxed),
            s.range_requests.load(Relaxed),
            s.active_bodies.load(Relaxed),
            s.max_active_bodies.load(Relaxed),
            s.bytes_sent.load(Relaxed),
            s.rejected_429.load(Relaxed),
            s.errors_500.load(Relaxed),
            s.cuts.load(Relaxed)
        )
    }

    pub fn reset(&self) {
        let s = &self.stats;
        for a in [
            &s.requests,
            &s.range_requests,
            &s.bytes_sent,
            &s.rejected_429,
            &s.errors_500,
            &s.cuts,
        ] {
            a.store(0, Relaxed);
        }
        s.max_active_bodies
            .store(s.active_bodies.load(Relaxed), Relaxed);
        self.pools.lock().unwrap().clear();
    }
}

pub struct RunningServer {
    pub addr: SocketAddr,
    pub state: Arc<ServerState>,
    task: tokio::task::JoinHandle<()>,
}

impl RunningServer {
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn spawn(addr: SocketAddr) -> std::io::Result<RunningServer> {
    spawn_with_root(addr, None).await
}

pub async fn spawn_with_root(
    addr: SocketAddr,
    static_root: Option<std::path::PathBuf>,
) -> std::io::Result<RunningServer> {
    let listener = TcpListener::bind(addr).await?;
    let addr = listener.local_addr()?;
    let state = Arc::new(ServerState {
        static_root,
        ..Default::default()
    });
    let st = state.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                continue;
            };
            let _ = sock.set_nodelay(true);
            let st = st.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req| {
                    let st = st.clone();
                    async move { Ok::<_, Infallible>(handle(st, req).await) }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .keep_alive(true)
                    .serve_connection(TokioIo::new(sock), svc)
                    .await;
            });
        }
    });
    Ok(RunningServer { addr, state, task })
}

fn full(status: StatusCode, body: impl Into<Bytes>) -> Response<Body> {
    let mut r = Response::new(Full::new(body.into()).map_err(|e| match e {}).boxed());
    *r.status_mut() = status;
    r
}

fn typed(mut r: Response<Body>, ct: &'static str) -> Response<Body> {
    r.headers_mut()
        .insert(header::CONTENT_TYPE, ct.parse().unwrap());
    r
}

fn query(req: &Request<hyper::body::Incoming>) -> HashMap<String, String> {
    req.uri()
        .query()
        .map(|q| {
            url::form_urlencoded::parse(q.as_bytes())
                .into_owned()
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a single `bytes=` range against `size`. Err(()) → 416.
#[allow(clippy::result_unit_err)]
pub fn parse_range(h: &str, size: u64) -> Result<(u64, u64), ()> {
    let spec = h.trim().strip_prefix("bytes=").ok_or(())?;
    if spec.contains(',') {
        return Err(());
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end_incl) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().map_err(|_| ())?;
            if n == 0 {
                return Err(());
            }
            (size.saturating_sub(n), size.checked_sub(1).ok_or(())?)
        }
        (a, "") => (a.parse().map_err(|_| ())?, size.checked_sub(1).ok_or(())?),
        (a, b) => (
            a.parse().map_err(|_| ())?,
            b.parse::<u64>()
                .map_err(|_| ())?
                .min(size.saturating_sub(1)),
        ),
    };
    if start >= size || end_incl < start {
        return Err(());
    }
    Ok((start, end_incl + 1))
}

async fn handle(st: Arc<ServerState>, req: Request<hyper::body::Incoming>) -> Response<Body> {
    st.stats.requests.fetch_add(1, Relaxed);
    let path = req.uri().path().to_string();
    let q = query(&req);
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segs.as_slice() {
        ["stats"] => typed(full(StatusCode::OK, st.stats_json()), "application/json"),
        ["reset"] => {
            st.reset();
            full(StatusCode::OK, "ok")
        }
        ["sha256", size] => match size.parse::<u64>() {
            Ok(n) => full(
                StatusCode::OK,
                velocity_fixtures::sha256(qnum(&q, "seed").unwrap_or(1.0) as u64, n),
            ),
            Err(_) => full(StatusCode::BAD_REQUEST, "bad size"),
        },
        ["redirect", n, rest @ ..] => {
            let n: u32 = n.parse().unwrap_or(0);
            let qs = req
                .uri()
                .query()
                .map(|q| format!("?{q}"))
                .unwrap_or_default();
            let loc = if n <= 1 {
                format!("/{}{}", rest.join("/"), qs)
            } else {
                format!("/redirect/{}/{}{}", n - 1, rest.join("/"), qs)
            };
            let mut r = full(StatusCode::FOUND, "");
            r.headers_mut()
                .insert(header::LOCATION, loc.parse().unwrap());
            r
        }
        ["static", rest @ ..] => {
            if let Some(ms) = qnum(&q, "latency_ms") {
                tokio::time::sleep(Duration::from_millis(ms as u64)).await;
            }
            serve_static(&st, rest).await
        }
        ["file", size] => match size.parse::<u64>() {
            Ok(n) => serve_file(st, &req, &q, n).await,
            Err(_) => full(StatusCode::BAD_REQUEST, "bad size"),
        },
        _ => full(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn serve_static(st: &ServerState, rest: &[&str]) -> Response<Body> {
    let Some(root) = &st.static_root else {
        return full(StatusCode::NOT_FOUND, "no static root");
    };
    // only plain path components: no traversal, no absolute paths, no drive letters
    if rest.is_empty()
        || rest
            .iter()
            .any(|c| c.is_empty() || *c == "." || *c == ".." || c.contains(['\\', ':']))
    {
        return full(StatusCode::BAD_REQUEST, "bad path");
    }
    let p = rest.iter().fold(root.clone(), |acc, c| acc.join(c));
    match tokio::fs::read(&p).await {
        Ok(data) => {
            let ct = match p.extension().and_then(|e| e.to_str()) {
                Some("m3u8") => "application/vnd.apple.mpegurl",
                Some("ts") => "video/mp2t",
                Some("mp4") | Some("m4s") => "video/mp4",
                Some("html") => "text/html; charset=utf-8",
                Some("mpd") => "application/dash+xml",
                _ => "application/octet-stream",
            };
            let mut r = full(StatusCode::OK, data);
            r.headers_mut()
                .insert(header::CONTENT_TYPE, ct.parse().unwrap());
            r
        }
        Err(_) => full(StatusCode::NOT_FOUND, "not found"),
    }
}

fn qnum(q: &HashMap<String, String>, k: &str) -> Option<f64> {
    q.get(k).and_then(|v| v.parse().ok())
}

fn qflag(q: &HashMap<String, String>, k: &str) -> bool {
    q.get(k).is_some_and(|v| v == "1" || v == "true")
}

async fn serve_file(
    st: Arc<ServerState>,
    req: &Request<hyper::body::Incoming>,
    q: &HashMap<String, String>,
    size: u64,
) -> Response<Body> {
    let seed = qnum(q, "seed").unwrap_or(1.0) as u64;
    let pool_name = q.get("pool").cloned().unwrap_or_else(|| "default".into());
    let pool = st.pool(&pool_name, qnum(q, "pool_rate").filter(|r| *r > 0.0));
    if let Some((k, v)) = q.get("require_header").and_then(|r| r.split_once(':')) {
        if req.headers().get(k).and_then(|h| h.to_str().ok()) != Some(v) {
            return full(StatusCode::FORBIDDEN, "missing required header");
        }
    }
    if let Some(ms) = qnum(q, "latency_ms") {
        tokio::time::sleep(Duration::from_millis(ms as u64)).await;
    }
    let req_no = pool.file_requests.fetch_add(1, Relaxed);
    let forced_err = qnum(q, "err_times").is_some_and(|n| (req_no as f64) < n);
    if forced_err
        || qnum(q, "err_rate").is_some_and(|p| rand::thread_rng().gen_bool(p.clamp(0.0, 1.0)))
    {
        st.stats.errors_500.fetch_add(1, Relaxed);
        return full(StatusCode::INTERNAL_SERVER_ERROR, "injected error");
    }
    // Reserve the pool slot atomically: check-then-increment would let
    // simultaneous requests slip past the limit.
    let slot = Slot::reserve(pool.active.clone());
    if let Some(max) = qnum(q, "max_conns") {
        if slot.prev >= max as usize {
            let before = st.stats.rejected_429.fetch_add(1, Relaxed);
            drop(slot);
            if let Some(ms) = qnum(q, "refuse_spread_ms") {
                tokio::time::sleep(Duration::from_millis(ms as u64 * before)).await;
            }
            let mut r = full(StatusCode::TOO_MANY_REQUESTS, "too many connections");
            r.headers_mut()
                .insert(header::RETRY_AFTER, "1".parse().unwrap());
            return r;
        }
    }

    let no_length = qflag(q, "no_length");
    let ranges = !no_length && q.get("ranges").map(|v| v != "0").unwrap_or(true);
    let etag = if qflag(q, "etag_rotate") {
        format!("\"rot-{}\"", st.stats.etag_counter.fetch_add(1, Relaxed))
    } else {
        q.get("etag")
            .cloned()
            .unwrap_or_else(|| format!("\"{seed:x}-{size:x}\""))
    };

    let (start, end, status) = match (
        ranges,
        req.headers()
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok()),
    ) {
        (true, Some(h)) => match parse_range(h, size) {
            Ok((a, b)) => {
                st.stats.range_requests.fetch_add(1, Relaxed);
                (a, b, StatusCode::PARTIAL_CONTENT)
            }
            Err(()) => {
                let mut r = full(StatusCode::RANGE_NOT_SATISFIABLE, "");
                r.headers_mut().insert(
                    header::CONTENT_RANGE,
                    format!("bytes */{size}").parse().unwrap(),
                );
                return r;
            }
        },
        _ => (0, size, StatusCode::OK),
    };

    // cut decision for this body
    let body_no = pool.bodies.fetch_add(1, Relaxed);
    let mut cut_at: Option<u64> = None;
    if let Some(after) = qnum(q, "cut_after") {
        let times = qnum(q, "cut_times").map(|t| t as u64).unwrap_or(u64::MAX);
        if body_no < times && (after as u64) < end - start {
            cut_at = Some(start + after as u64);
        }
    }
    if cut_at.is_none()
        && qnum(q, "cut_rate").is_some_and(|p| rand::thread_rng().gen_bool(p.clamp(0.0, 1.0)))
    {
        let len = end - start;
        if len > 1 {
            cut_at = Some(start + rand::thread_rng().gen_range(1..len));
        }
    }

    let per_conn = qnum(q, "rate")
        .filter(|r| *r > 0.0)
        .map(|r| Arc::new(Bucket::new(r)));
    let shared = pool.bucket.clone();

    let guard = ActiveGuard::new(st.clone(), slot);
    const CHUNK: u64 = 64 * 1024;
    let stream = stream::unfold((start, guard), move |(pos, guard)| {
        let per_conn = per_conn.clone();
        let shared = shared.clone();
        async move {
            if pos >= end {
                return None;
            }
            if let Some(c) = cut_at {
                if pos >= c {
                    guard.st.stats.cuts.fetch_add(1, Relaxed);
                    let e =
                        std::io::Error::new(std::io::ErrorKind::ConnectionReset, "injected cut");
                    return Some((Err(e), (end, guard)));
                }
            }
            let mut n = CHUNK.min(end - pos);
            if let Some(c) = cut_at {
                n = n.min(c - pos).max(1);
            }
            if let Some(b) = &per_conn {
                b.take(n as usize).await;
            }
            if let Some(b) = &shared {
                b.take(n as usize).await;
            }
            let mut buf = vec![0u8; n as usize];
            velocity_fixtures::fill(seed, pos, &mut buf);
            guard.st.stats.bytes_sent.fetch_add(n, Relaxed);
            Some((Ok(Frame::data(Bytes::from(buf))), (pos + n, guard)))
        }
    });

    let mut r = Response::new(BodyExt::boxed(StreamBody::new(stream)));
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().unwrap(),
    );
    if !no_length {
        h.insert(
            header::CONTENT_LENGTH,
            (end - start).to_string().parse().unwrap(),
        );
    }
    if ranges {
        h.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
    }
    if status == StatusCode::PARTIAL_CONTENT {
        h.insert(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", start, end - 1, size)
                .parse()
                .unwrap(),
        );
    }
    if !qflag(q, "no_validators") {
        h.insert(header::ETAG, etag.parse().unwrap());
        h.insert(
            header::LAST_MODIFIED,
            "Tue, 01 Dec 2026 00:00:00 GMT".parse().unwrap(),
        );
    }
    h.insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"fixture-{seed}-{size}.bin\"")
            .parse()
            .unwrap(),
    );
    r
}

/// One reserved concurrent-body slot in a pool; released on drop.
struct Slot {
    active: Arc<AtomicUsize>,
    prev: usize,
}

impl Slot {
    fn reserve(active: Arc<AtomicUsize>) -> Self {
        let prev = active.fetch_add(1, SeqCst);
        Self { active, prev }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.active.fetch_sub(1, SeqCst);
    }
}

struct ActiveGuard {
    st: Arc<ServerState>,
    _slot: Slot,
}

impl ActiveGuard {
    fn new(st: Arc<ServerState>, slot: Slot) -> Self {
        let n = st.stats.active_bodies.fetch_add(1, Relaxed) + 1;
        st.stats.max_active_bodies.fetch_max(n, Relaxed);
        Self { st, _slot: slot }
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.st.stats.active_bodies.fetch_sub(1, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-0", 10), Ok((0, 1)));
        assert_eq!(parse_range("bytes=5-", 10), Ok((5, 10)));
        assert_eq!(parse_range("bytes=-3", 10), Ok((7, 10)));
        assert_eq!(parse_range("bytes=2-100", 10), Ok((2, 10)));
        assert_eq!(parse_range("bytes=10-", 10), Err(()));
        assert_eq!(parse_range("bytes=0-0", 0), Err(()));
        assert_eq!(parse_range("bytes=0-1,3-4", 10), Err(()));
    }
}
