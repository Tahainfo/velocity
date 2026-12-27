//! End-to-end engine tests against the in-process fault-injecting server.

use std::{path::PathBuf, sync::atomic::Ordering::Relaxed, time::Duration};
use velocity_bench_server::RunningServer;
use velocity_core::{ConcurrencyMode, DownloadState, VelocityError};
use velocity_engine::{sha256_file, DownloadRequest, Engine, EngineConfig, Target};
use velocity_network::{ClientConfig, NetworkPolicy};

async fn server() -> RunningServer {
    velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap()
}

fn engine() -> Engine {
    Engine::new(EngineConfig {
        client: ClientConfig {
            policy: NetworkPolicy::permissive_local(),
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap()
}

fn req(url: String, dir: &std::path::Path, mode: ConcurrencyMode) -> DownloadRequest {
    let mut r = DownloadRequest::new(
        url,
        Target::Dir {
            dir: dir.to_path_buf(),
            filename: None,
        },
    );
    r.options.concurrency = mode;
    r.options.min_segment_bytes = 256 * 1024;
    r.options.retry.base_delay_ms = 20;
    r.options.retry.max_delay_ms = 200;
    r.options.read_timeout_ms = 5_000;
    r
}

fn assert_content(path: &str, seed: u64, size: u64) {
    let p = PathBuf::from(path);
    assert_eq!(std::fs::metadata(&p).unwrap().len(), size);
    assert_eq!(
        sha256_file(&p).unwrap(),
        velocity_fixtures::sha256(seed, size),
        "content mismatch"
    );
}

fn no_leftovers(dir: &std::path::Path) {
    for e in std::fs::read_dir(dir).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !n.ends_with(".velocity.part") && !n.ends_with(".velocity.json"),
            "leftover {n}"
        );
    }
}

const FIXED8: ConcurrencyMode = ConcurrencyMode::Fixed { n: 8 };
const ADAPTIVE: ConcurrencyMode = ConcurrencyMode::Adaptive { min: 2, max: 16 };

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn single_stream_without_range_support() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 5_000_003;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?ranges=0&seed=3")),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap();
    assert_eq!(o.state, DownloadState::Completed);
    assert_eq!(o.max_connections_used, 1, "must fall back to one stream");
    assert_content(o.path.as_ref().unwrap(), 3, size);
    assert!(
        o.path.unwrap().ends_with("fixture-3-5000003.bin"),
        "Content-Disposition name"
    );
    no_leftovers(d.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_fixed_connections() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 20 * 1024 * 1024 + 17;
    let mut r = req(
        s.url(&format!("/file/{size}?seed=9&rate=4000000")),
        d.path(),
        FIXED8,
    );
    r.options.compute_sha256 = true;
    let o = engine().start(r).wait().await.unwrap();
    assert_content(o.path.as_ref().unwrap(), 9, size);
    assert_eq!(
        o.sha256.as_deref(),
        Some(velocity_fixtures::sha256(9, size).as_str())
    );
    let max = s.state.stats.max_active_bodies.load(Relaxed);
    assert!(
        (6..=9).contains(&max),
        "expected ~8 concurrent bodies, saw {max}"
    );
    no_leftovers(d.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adaptive_climbs_when_per_connection_is_capped() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 48 * 1024 * 1024;
    // 2 MB/s per connection, no link cap -> more connections help.
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?rate=2000000")),
            d.path(),
            ADAPTIVE,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 1, size);
    assert!(
        o.max_connections_used >= 8,
        "controller should climb, used {}: {:?}",
        o.max_connections_used,
        o.decisions
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adaptive_stays_low_when_link_is_the_bottleneck() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 24 * 1024 * 1024;
    // shared 4 MB/s link, no per-connection cap -> extra connections are useless
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?pool=link&pool_rate=4000000")),
            d.path(),
            ADAPTIVE,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 1, size);
    let decisions = o
        .decisions
        .iter()
        .map(|d| format!("{}->{} {}", d.from, d.to, d.reason))
        .collect::<Vec<_>>();
    let last = o.decisions.last().map(|d| d.to).unwrap_or(2);
    assert!(
        last <= 4,
        "should release useless connections: {decisions:#?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unknown_length_stream() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 3_333_333;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?no_length=1&seed=4")),
            d.path(),
            ADAPTIVE,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 4, size);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn empty_file() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let o = engine()
        .start(req(s.url("/file/0"), d.path(), ADAPTIVE))
        .wait()
        .await
        .unwrap();
    assert_eq!(o.state, DownloadState::Completed);
    assert_eq!(std::fs::metadata(o.path.unwrap()).unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follows_redirects() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 2_000_000;
    let o = engine()
        .start(req(
            s.url(&format!("/redirect/3/file/{size}?seed=5")),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 5, size);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn default_policy_blocks_local_targets() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let strict = Engine::new(EngineConfig::default()).unwrap();
    let e = strict
        .start(req(s.url("/file/100"), d.path(), FIXED8))
        .wait()
        .await
        .unwrap_err();
    assert!(matches!(e, VelocityError::Blocked(_)), "{e:?}");
    // a public-looking hostname that resolves to loopback is blocked at DNS time
    let e = strict
        .start(req(
            format!(
                "http://localhost.localdomain.test:{}/file/100",
                s.addr.port()
            ),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap_err();
    assert!(!matches!(e, VelocityError::HttpStatus { .. }), "{e:?}");
    assert_eq!(
        s.state.stats.requests.load(Relaxed),
        0,
        "no request may reach a local server"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn survives_server_errors_and_cut_connections() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 12 * 1024 * 1024;
    // With 20 % 500s and 50 % cut bodies, about one run in 400 had a worker
    // hit 9 consecutive failures without progress, which the default policy
    // (8 retries, user-configurable) correctly treats as fatal. This test is
    // about surviving faults, so give it a larger budget.
    let mut r = req(
        s.url(&format!(
            "/file/{size}?seed=6&err_rate=0.2&cut_rate=0.5&rate=8000000&cut_after=16384&cut_times=3"
        )),
        d.path(),
        FIXED8,
    );
    r.options.retry.max_attempts = 20;
    let o = engine().start(r).wait().await.unwrap();
    assert_content(o.path.as_ref().unwrap(), 6, size);
    let cuts = s.state.stats.cuts.load(Relaxed);
    assert!(cuts > 0, "no cut happened");
    let st = &s.state.stats;
    assert!(
        o.retries > 0,
        "faults were injected, retries expected (cuts {cuts}, 500s {}, requests {})",
        st.errors_500.load(Relaxed),
        st.requests.load(Relaxed)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inspection_retries_are_counted() {
    // The first two requests (both inspection attempts) get a 500: those
    // retries must show in the outcome (they were silently dropped before).
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 4 * 1024 * 1024;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?seed=12&err_times=2&pool=ir")),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 12, size);
    assert_eq!(s.state.stats.errors_500.load(Relaxed), 2);
    assert_eq!(o.retries, 2, "both failed inspection attempts are retries");
}

/// A server that takes only 4 connections: when more are refused, the refused
/// ones must leave. They used to keep their places and wait, while connections
/// that were downloading left instead.
#[tokio::test(flavor = "multi_thread")]
async fn refused_connections_leave_and_working_ones_stay() {
    // refusals at the same time, and one after the other: a connection that is
    // downloading must not leave while refusals are still on their way
    for spread in [0, 0, 20, 60] {
        let s = server().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!(
            "/file/12000000?seed=8&max_conns=4&rate=1500000&latency_ms=30&refuse_spread_ms={spread}"
        );
        let mode = ConcurrencyMode::Adaptive { min: 2, max: 16 };
        let o = engine()
            .start(req(s.url(&url), dir.path(), mode))
            .wait()
            .await
            .unwrap();
        assert_content(&o.path.unwrap(), 8, 12_000_000);
        assert!(o.max_connections_used > 4, "the limit was never reached");
        // counted when a refused connection keeps its place and waits
        assert_eq!(o.retries, 0, "spread {spread} ms: {:?}", o.decisions);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn backs_off_on_429() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 8 * 1024 * 1024;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?seed=7&max_conns=3&rate=4000000")),
            d.path(),
            ConcurrencyMode::Adaptive { min: 1, max: 16 },
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 7, size);
    assert!(s.state.stats.max_active_bodies.load(Relaxed) <= 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn non_range_retry_restarts_and_skips() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 4 * 1024 * 1024;
    // Bodies #0..#2 are cut after 1 MB; server cannot seek. Body #0 is the
    // inspection probe, which the engine now streams as the first attempt
    // instead of discarding it, so the transfer sees all 3 cuts.
    let o = engine()
        .start(req(
            s.url(&format!(
                "/file/{size}?ranges=0&cut_after=1048576&cut_times=3&seed=8"
            )),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 8, size);
    assert_eq!(o.retries, 3);
}

async fn wait_for_bytes(h: &velocity_engine::DownloadHandle, n: u64) {
    let mut rx = h.progress.clone();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if rx.borrow().downloaded_bytes >= n {
                break;
            }
            rx.changed().await.unwrap();
        }
    })
    .await
    .expect("download made no progress");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_and_resume_without_redownloading() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 16 * 1024 * 1024;
    // ~4 s in total, so the pause cannot race the end of the download (at
    // 3 MB/s per connection the whole file took 0.7 s and a slower machine
    // finished before the pause was handled).
    let url = s.url(&format!("/file/{size}?seed=11&rate=500000"));
    let e = engine();
    let h = e.start(req(url.clone(), d.path(), FIXED8));
    wait_for_bytes(&h, size / 3).await;
    let asked = std::time::Instant::now();
    h.pause();
    let o = h.wait().await.unwrap();
    let took = asked.elapsed();
    assert_eq!(o.state, DownloadState::Paused);
    assert!(took < Duration::from_secs(1), "pause took {took:?}");
    let final_path = PathBuf::from(o.path.unwrap());
    let ck = PathBuf::from(format!("{}.velocity.json", final_path.display()));
    let saved: velocity_core::Checkpoint =
        serde_json::from_slice(&std::fs::read(&ck).unwrap()).unwrap();
    let paused_at = saved.completed.covered();
    assert!(
        paused_at >= size / 3 && paused_at < size,
        "checkpoint covers {paused_at}"
    );
    let sent_before = s.state.stats.bytes_sent.load(Relaxed);

    let mut r = req(url, d.path(), FIXED8);
    r.target = Target::File(final_path.clone());
    let h = e.start(r);
    let o = h.wait().await.unwrap();
    assert_eq!(o.state, DownloadState::Completed);
    assert_content(o.path.as_ref().unwrap(), 11, size);
    let resent = s.state.stats.bytes_sent.load(Relaxed) - sent_before;
    // allow overlap from data in flight at pause time (bounded by buffers)
    assert!(
        resent <= size - paused_at + 8 * 1024 * 1024,
        "re-downloaded {resent} of {}",
        size - paused_at
    );
    no_leftovers(d.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_restarts_when_source_changed() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 8 * 1024 * 1024;
    let e = engine();
    let h = e.start(req(
        s.url(&format!("/file/{size}?seed=12&rate=2000000&etag=v1")),
        d.path(),
        FIXED8,
    ));
    wait_for_bytes(&h, size / 4).await;
    h.pause();
    let path = PathBuf::from(h.wait().await.unwrap().path.unwrap());
    // the server now publishes different content under the same URL path
    let mut r = req(
        s.url(&format!("/file/{size}?seed=13&etag=v2")),
        d.path(),
        FIXED8,
    );
    r.target = Target::File(path);
    let h = e.start(r);
    let mut resolved = h.resolved.clone();
    let o = h.wait().await.unwrap();
    assert_eq!(
        resolved.borrow_and_update().as_ref().unwrap().resumed_bytes,
        0,
        "must not reuse stale bytes"
    );
    assert_content(o.path.as_ref().unwrap(), 13, size);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn content_change_mid_download_is_detected() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let e = engine()
        .start(req(s.url("/file/8000000?etag_rotate=1"), d.path(), FIXED8))
        .wait()
        .await
        .unwrap_err();
    assert!(matches!(e, VelocityError::SourceChanged), "{e:?}");
    no_leftovers(d.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn truncated_partial_file_is_not_trusted() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 6 * 1024 * 1024;
    let url = s.url(&format!("/file/{size}?seed=14&rate=250000"));
    let e = engine();
    let h = e.start(req(url.clone(), d.path(), FIXED8));
    wait_for_bytes(&h, size / 2).await;
    h.pause();
    let path = PathBuf::from(h.wait().await.unwrap().path.unwrap());
    // simulate a crash/disk problem: the partial file lost its tail
    let part = PathBuf::from(format!("{}.velocity.part", path.display()));
    std::fs::OpenOptions::new()
        .write(true)
        .open(&part)
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();
    let mut r = req(url, d.path(), FIXED8);
    r.target = Target::File(path);
    let o = e.start(r).wait().await.unwrap();
    assert_content(o.path.as_ref().unwrap(), 14, size);
}

/// Seen on Android: every byte was on disk, but the last save of the progress
/// file was refused ("File exists"), and the finished download failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_complete_download_does_not_need_its_progress_file() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    // a folder with the name of the progress file: it can never be saved
    let blocked = dir.path().join("fixture-9-3000000.bin.velocity.json");
    std::fs::create_dir(&blocked).unwrap();
    let mut r = req(
        s.url("/file/3000000?seed=9"),
        dir.path(),
        ConcurrencyMode::Fixed { n: 4 },
    );
    r.options.checkpoint_interval_ms = 20;
    let out = engine().start(r).wait().await.unwrap();
    assert_eq!(out.state, DownloadState::Completed);
    assert_content(&out.path.unwrap(), 9, 3_000_000);
}

/// Seen on a Windows test machine: while the disk was slow to secure the data,
/// a pause was not noticed for seconds and no connection was added.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_disk_does_not_hold_up_progress_or_pause() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    // writing to a named pipe waits until somebody reads it: a disk that hangs
    let pipe = dir.path().join("fixture-9-60000000.bin.velocity.json.tmp");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let mut r = req(
        s.url("/file/60000000?seed=9&rate=1000000"),
        dir.path(),
        ConcurrencyMode::Fixed { n: 4 },
    );
    r.options.checkpoint_interval_ms = 50;
    let h = engine().start(r);
    let progress = h.progress.clone();
    let now = || progress.borrow().downloaded_bytes;
    tokio::time::sleep(Duration::from_millis(1000)).await; // the save hangs by now
    let before = now();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let during = now();

    h.pause();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let sent = s.state.stats.bytes_sent.load(Relaxed);
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let sent_later = s.state.stats.bytes_sent.load(Relaxed);

    let read = tokio::task::spawn_blocking(move || std::fs::read(pipe)); // the disk works again
    let o = h.wait().await.unwrap();
    read.await.unwrap().unwrap();
    assert!(during > before, "progress stood still at {before} bytes");
    assert_eq!(sent, sent_later, "still downloading 0.5 s after the pause");
    assert_eq!(o.state, DownloadState::Paused);
    // what was saved last is the state at the pause, not the save that hung
    let ck = format!("{}.velocity.json", o.path.unwrap());
    let saved: velocity_core::Checkpoint =
        serde_json::from_slice(&std::fs::read(ck).unwrap()).unwrap();
    assert_eq!(saved.completed.covered(), o.bytes);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_removes_partial_files() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let h = engine().start(req(s.url("/file/50000000?rate=2000000"), d.path(), FIXED8));
    wait_for_bytes(&h, 1_000_000).await;
    h.cancel();
    assert!(matches!(h.wait().await, Err(VelocityError::Cancelled)));
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checksum_mismatch_is_reported() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let mut r = req(s.url("/file/100000"), d.path(), FIXED8);
    r.options.expected_sha256 = Some("00".repeat(32));
    let e = engine().start(r).wait().await.unwrap_err();
    assert!(matches!(e, VelocityError::Integrity(_)), "{e:?}");
    assert!(
        !d.path().join("fixture-1-100000.bin").exists(),
        "corrupt file must not be finalized"
    );
    no_leftovers(d.path()); // and must not stay resumable either
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn not_found_fails_fast() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let t = std::time::Instant::now();
    let e = engine()
        .start(req(s.url("/nope"), d.path(), FIXED8))
        .wait()
        .await
        .unwrap_err();
    assert!(
        matches!(e, VelocityError::HttpStatus { status: 404, .. }),
        "{e:?}"
    );
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn existing_file_is_never_overwritten() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("fixture-1-1000.bin"), b"user data").unwrap();
    let o = engine()
        .start(req(s.url("/file/1000"), d.path(), FIXED8))
        .wait()
        .await
        .unwrap();
    assert!(o.path.unwrap().ends_with("fixture-1-1000 (2).bin"));
    assert_eq!(
        std::fs::read(d.path().join("fixture-1-1000.bin")).unwrap(),
        b"user data"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inspection_response_is_reused_no_extra_round_trip() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 3_000_000;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?seed=31")),
            d.path(),
            ConcurrencyMode::Fixed { n: 1 },
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 31, size);
    assert_eq!(
        s.state.stats.requests.load(Relaxed),
        1,
        "probe + transfer must be a single request"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn server_answering_open_range_with_200_still_gets_parallel() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 16 * 1024 * 1024;
    let o = engine()
        .start(req(
            s.url(&format!(
                "/file/{size}?seed=32&open_range_200=1&rate=4000000"
            )),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 32, size);
    assert!(
        o.max_connections_used >= 6,
        "range support must still be detected, used {}",
        o.max_connections_used
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn request_headers_are_sent_on_inspection_too() {
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let mut r = req(
        s.url("/file/2000000?seed=33&require_header=x-token:abc"),
        d.path(),
        FIXED8,
    );
    r.headers = vec![("x-token".into(), "abc".into())];
    let o = engine().start(r).wait().await.unwrap();
    assert_content(o.path.as_ref().unwrap(), 33, 2_000_000);
    let e = engine()
        .start(req(
            s.url("/file/2000000?seed=33&require_header=x-token:abc"),
            d.path(),
            FIXED8,
        ))
        .wait()
        .await
        .unwrap_err();
    assert!(
        matches!(e, VelocityError::HttpStatus { status: 403, .. }),
        "{e:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn slow_connections_are_measured_not_read_as_zero() {
    // 40 KB/s per connection: a worker fills its 256 KiB write buffer only
    // every ~6 s. Rates used to be counted at flush time, so the controller
    // saw 0 bit/s and probed blindly (seen on a real ~4 Mbit/s Windows line).
    let s = server().await;
    let d = tempfile::tempdir().unwrap();
    let size = 1024 * 1024;
    let o = engine()
        .start(req(
            s.url(&format!("/file/{size}?seed=21&rate=40000&pool=slow")),
            d.path(),
            ADAPTIVE,
        ))
        .wait()
        .await
        .unwrap();
    assert_content(o.path.as_ref().unwrap(), 21, size);
    let first = o.decisions.first().expect("controller made a decision");
    assert!(
        first.throughput_bps > 0.0,
        "first decision measured 0 bit/s: {:#?}",
        o.decisions
    );
}
