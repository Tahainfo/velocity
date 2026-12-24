//! Headless end-to-end test of the application core: queue → engine →
//! SQLite → events, through the same `dispatch` API the UI uses.

use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use velocity_app::{AppCore, EventSink};

#[derive(Default)]
struct Collect(Mutex<Vec<(String, Value)>>);
impl EventSink for Collect {
    fn emit(&self, e: &str, p: Value) {
        self.0.lock().unwrap().push((e.to_string(), p));
    }
}

async fn wait_state(core: &Arc<AppCore>, id: &str, want: &str, secs: u64) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let list = core.dispatch("list_downloads", Value::Null).await.unwrap();
        let d = list
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == id)
            .cloned()
            .unwrap_or(Value::Null);
        if d["state"] == want {
            return d;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timeout waiting for {want}, last: {d}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn queue_download_pause_resume_history() {
    let srv = velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let sink = Arc::new(Collect::default());
    let core = AppCore::new(data.path().to_path_buf(), None, None, sink.clone()).unwrap();
    core.start_background();

    // default policy blocks loopback targets
    let e = core
        .dispatch("add_download", json!({"url": srv.url("/file/1000")}))
        .await
        .unwrap_err();
    assert_eq!(e.code, "blocked");

    let mut s = core.dispatch("get_settings", Value::Null).await.unwrap();
    s["allowPrivateNetwork"] = json!(true);
    s["downloadDir"] = json!(dl.path().display().to_string());
    s["maxConcurrentDownloads"] = json!(1);
    core.dispatch("save_settings", json!({"settings": s}))
        .await
        .unwrap();

    let info = core
        .dispatch(
            "inspect_url",
            json!({"url": srv.url("/file/4000000?sig=SECRET")}),
        )
        .await
        .unwrap();
    assert_eq!(info["totalBytes"], 4000000);
    assert_eq!(info["acceptsRanges"], true);
    assert!(
        !info["finalUrl"].as_str().unwrap().contains("SECRET"),
        "signed query must be redacted"
    );

    let size = 12 * 1024 * 1024;
    let a = core
        .dispatch(
            "add_download",
            json!({"url": srv.url(&format!("/file/{size}?rate=3000000&seed=21"))}),
        )
        .await
        .unwrap();
    let b = core
        .dispatch(
            "add_download",
            json!({"url": srv.url("/file/2000000?seed=22"), "filename": "../../evil.bin"}),
        )
        .await
        .unwrap();
    let (a, b) = (
        a["id"].as_str().unwrap().to_string(),
        b["id"].as_str().unwrap().to_string(),
    );

    wait_state(&core, &a, "downloading", 5).await;
    // max 1 concurrent: b must wait
    tokio::time::sleep(Duration::from_millis(600)).await;
    let list = core.dispatch("list_downloads", Value::Null).await.unwrap();
    assert_eq!(
        list.as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == b)
            .unwrap()["state"],
        "queued"
    );

    core.dispatch("pause", json!({"id": a})).await.unwrap();
    let paused = wait_state(&core, &a, "paused", 10).await;
    assert!(
        paused["finalPath"].is_string(),
        "resolved path persisted for resume"
    );
    // b can now run
    let done_b = wait_state(&core, &b, "completed", 20).await;
    assert!(
        done_b["finalPath"]
            .as_str()
            .unwrap()
            .ends_with("_.._evil.bin"),
        "{}",
        done_b["finalPath"]
    );
    assert!(std::path::Path::new(done_b["finalPath"].as_str().unwrap()).starts_with(dl.path()));

    core.dispatch("resume", json!({"id": a})).await.unwrap();
    let done_a = wait_state(&core, &a, "completed", 30).await;
    let path = done_a["finalPath"].as_str().unwrap();
    assert_eq!(
        velocity_engine::sha256_file(std::path::Path::new(path)).unwrap(),
        velocity_fixtures::sha256(21, size)
    );

    let hist = core
        .dispatch("history", json!({"limit": 10}))
        .await
        .unwrap();
    assert_eq!(hist.as_array().unwrap().len(), 2);
    let stats = core.dispatch("stats", Value::Null).await.unwrap();
    assert_eq!(stats["completed"], 2);

    {
        let ev = sink.0.lock().unwrap();
        assert!(ev.iter().any(|(e, _)| e == velocity_app::EV_PROGRESS));
        assert!(ev
            .iter()
            .any(|(e, p)| e == velocity_app::EV_NOTIFY && p["kind"] == "completed"));
    }

    core.dispatch("remove", json!({"id": a, "deleteFile": true}))
        .await
        .unwrap();
    assert!(!std::path::Path::new(path).exists());
    assert_eq!(
        core.dispatch("list_downloads", Value::Null)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        core.dispatch("nope", Value::Null).await.unwrap_err().code,
        "unknown_command"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_recovers_interrupted_downloads() {
    let srv = velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let size: u64 = 20_000_000;
    let url = srv.url(&format!("/file/{size}?rate=2000000&seed=31"));
    let data = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let (data_p, dl_p) = (data.path().to_path_buf(), dl.path().to_path_buf());

    // Session 1 runs on its own runtime, which is then torn down abruptly:
    // every task dies mid-flight with no pause/flush — like a killed process.
    let id = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let id = rt.block_on(async {
            let core = AppCore::new(data_p, None, None, Arc::new(Collect::default())).unwrap();
            core.start_background();
            let mut s = core.dispatch("get_settings", Value::Null).await.unwrap();
            s["allowPrivateNetwork"] = json!(true);
            s["downloadDir"] = json!(dl_p.display().to_string());
            s["profile"] = json!("gentle"); // fixed 2 connections: ~4 MB/s, 5 s total
            core.dispatch("save_settings", json!({"settings": s}))
                .await
                .unwrap();
            let d = core
                .dispatch("add_download", json!({"url": url}))
                .await
                .unwrap();
            let id = d["id"].as_str().unwrap().to_string();
            wait_state(&core, &id, "downloading", 5).await;
            tokio::time::sleep(Duration::from_millis(2600)).await; // >= 2 checkpoints
            id
        });
        rt.shutdown_background();
        id
    })
    .join()
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent_before = srv
        .state
        .stats
        .bytes_sent
        .load(std::sync::atomic::Ordering::Relaxed);
    assert!(
        sent_before < size,
        "session 1 must have been interrupted (sent {sent_before})"
    );

    // Session 2: fresh core on the same data dir.
    let core = AppCore::new(
        data.path().to_path_buf(),
        None,
        None,
        Arc::new(Collect::default()),
    )
    .unwrap();
    core.start_background();
    let d = wait_state(&core, &id, "paused", 2).await;
    assert!(d["error"].as_str().unwrap().contains("interrupted"));
    assert!(d["finalPath"].is_string());
    core.dispatch("resume", json!({"id": id})).await.unwrap();
    let d = wait_state(&core, &id, "completed", 30).await;
    assert_eq!(
        velocity_engine::sha256_file(std::path::Path::new(d["finalPath"].as_str().unwrap()))
            .unwrap(),
        velocity_fixtures::sha256(31, size)
    );
    let resent = srv
        .state
        .stats
        .bytes_sent
        .load(std::sync::atomic::Ordering::Relaxed)
        - sent_before;
    // must reuse checkpointed bytes (slack: data in flight since the last checkpoint)
    assert!(
        resent < size * 3 / 4,
        "resume re-downloaded {resent} of {size} bytes"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn playlist_is_listed_queued_in_a_folder_and_pages_are_explained() {
    if velocity_extractor::discover_binary("yt-dlp", None, "VELOCITY_YTDLP", None).is_none() {
        eprintln!("SKIP: no yt-dlp");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();
    let item = |i: u32| {
        format!(
            "<item><title>Part {i}</title><link>{}</link></item>",
            srv.url(&format!("/static/missing-{i}.mp4"))
        )
    };
    std::fs::write(
        root.path().join("feed.xml"),
        format!("<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Show</title>{}{}</channel></rss>", item(1), item(2)),
    )
    .unwrap();
    std::fs::write(
        root.path().join("plain.html"),
        "<html><body>text</body></html>",
    )
    .unwrap();
    std::fs::write(
        root.path().join("frame.html"),
        "<html><body><iframe src=\"https://player.invalid/e/1\"></iframe></body></html>",
    )
    .unwrap();

    let data = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    // no start_background(): items stay queued, so nothing is downloaded
    let core = AppCore::new(
        data.path().to_path_buf(),
        None,
        None,
        Arc::new(Collect::default()),
    )
    .unwrap();
    let mut s = core.dispatch("get_settings", Value::Null).await.unwrap();
    s["allowPrivateNetwork"] = json!(true);
    s["downloadDir"] = json!(dl.path().display().to_string());
    core.dispatch("save_settings", json!({ "settings": s }))
        .await
        .unwrap();

    let p = core
        .dispatch("media_probe", json!({"url": srv.url("/static/feed.xml")}))
        .await
        .unwrap();
    assert_eq!(
        (p["kind"].as_str(), p["title"].as_str()),
        (Some("playlist"), Some("Show"))
    );
    let entries = p["entries"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 2);

    for (page, code) in [("plain.html", "unsupported"), ("frame.html", "embedded")] {
        let e = core
            .dispatch(
                "media_probe",
                json!({"url": srv.url(&format!("/static/{page}"))}),
            )
            .await
            .unwrap_err();
        assert_eq!(e.code, code, "{page}: {}", e.message);
    }

    let mut items = entries;
    items.push(json!({"url": "file:///etc/passwd", "title": "bad"}));
    let r = core
        .dispatch(
            "add_media_batch",
            json!({"items": items, "preset": "p480", "folder": "../../My: show"}),
        )
        .await
        .unwrap();
    assert_eq!(r["added"], 2);
    assert_eq!(r["failed"][0]["title"], "bad");
    let list = core.dispatch("list_downloads", Value::Null).await.unwrap();
    for d in list.as_array().unwrap() {
        let dir = std::path::PathBuf::from(d["destDir"].as_str().unwrap());
        assert_eq!(
            dir.parent().unwrap(),
            dl.path(),
            "stays in the download folder"
        );
        assert_eq!(d["state"], "queued");
    }
    assert_eq!(list[0]["title"], "Part 1");
    for bad in [json!([]), json!(["x"])] {
        assert!(core
            .dispatch("add_media_batch", json!({"items": bad, "preset": "best"}))
            .await
            .is_err());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn media_average_speed_covers_the_whole_download() {
    if velocity_extractor::discover_binary("yt-dlp", None, "VELOCITY_YTDLP", None).is_none() {
        eprintln!("SKIP: no yt-dlp");
        return;
    }
    let srv = velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let core = AppCore::new(
        data.path().to_path_buf(),
        None,
        None,
        Arc::new(Collect::default()),
    )
    .unwrap();
    core.start_background();
    let mut s = core.dispatch("get_settings", Value::Null).await.unwrap();
    s["allowPrivateNetwork"] = json!(true);
    s["downloadDir"] = json!(dl.path().display().to_string());
    core.dispatch("save_settings", json!({ "settings": s }))
        .await
        .unwrap();
    // 2 MB at 400 kB/s: 5 s, longer than the 3 s between progress saves, which
    // used to reset the clock and report many times the real speed.
    let d = core
        .dispatch(
            "add_media_download",
            json!({"url": srv.url("/file/2000000?rate=400000&seed=3&pool=avg"), "preset": "best"}),
        )
        .await
        .unwrap();
    let done = wait_state(&core, d["id"].as_str().unwrap(), "completed", 60).await;
    let avg = done["avgBps"].as_f64().unwrap();
    assert!((50_000.0..500_000.0).contains(&avg), "average {avg} B/s");
}

/// The background tick and a resume can both look for queued work at the same
/// moment. Each download must still be started once: a second run of a finished
/// download used to be recorded as a failure.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn resuming_at_the_same_time_starts_each_download_once() {
    let srv = velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let sink = Arc::new(Collect::default());
    let core = AppCore::new(data.path().to_path_buf(), None, None, sink.clone()).unwrap();
    let mut s = core.dispatch("get_settings", Value::Null).await.unwrap();
    s["allowPrivateNetwork"] = json!(true);
    s["downloadDir"] = json!(dl.path().display().to_string());
    s["maxConcurrentDownloads"] = json!(8);
    core.dispatch("save_settings", json!({"settings": s}))
        .await
        .unwrap();

    const ROUNDS: usize = 10;
    const AT_ONCE: usize = 8;
    for round in 0..ROUNDS {
        // no background tick here: they stay queued until they are paused
        let mut ids = Vec::new();
        for i in 0..AT_ONCE {
            let url = srv.url(&format!("/file/50000?seed={}", round * AT_ONCE + i));
            let d = core
                .dispatch("add_download", json!({"url": url}))
                .await
                .unwrap();
            let id = d["id"].as_str().unwrap().to_string();
            core.dispatch("pause", json!({"id": id})).await.unwrap();
            ids.push(id);
        }
        let gate = Arc::new(tokio::sync::Barrier::new(AT_ONCE));
        let resumes: Vec<_> = ids
            .iter()
            .cloned()
            .map(|id| {
                let (core, gate) = (core.clone(), gate.clone());
                tokio::spawn(async move {
                    gate.wait().await;
                    core.dispatch("resume", json!({"id": id})).await.unwrap();
                })
            })
            .collect();
        for r in resumes {
            r.await.unwrap();
        }
        for id in &ids {
            wait_state(&core, id, "completed", 20).await;
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let list = core.dispatch("list_downloads", Value::Null).await.unwrap();
    for d in list.as_array().unwrap() {
        assert_eq!(d["state"], "completed", "{d}");
    }
    let finished = sink
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(e, _)| e == "velocity://notify")
        .count();
    assert_eq!(finished, ROUNDS * AT_ONCE);
}
