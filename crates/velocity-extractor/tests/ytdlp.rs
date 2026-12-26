//! Runs the real yt-dlp binary against locally served media (generic
//! extractor). Platform extractors (YouTube etc.) need internet access and
//! are exercised manually; see docs/BENCHMARKS.md for verification status.

use std::time::Duration;
use tokio::sync::{mpsc, watch};
use velocity_extractor::{ExtractError, MediaDownloadRequest, Probe, QualityPreset, YtDlp};
use velocity_media::Ffmpeg;
use velocity_network::NetworkPolicy;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn probe_and_download_local_media() {
    let Ok(y) = YtDlp::discover(None, None, NetworkPolicy::permissive_local()) else {
        eprintln!("SKIP: no yt-dlp");
        return;
    };
    let Ok(ff) = Ffmpeg::discover(None) else {
        eprintln!("SKIP: no ffmpeg");
        return;
    };
    assert!(!y.version().await.unwrap().is_empty());

    let root = tempfile::tempdir().unwrap();
    ff.generate_test_clip(&root.path().join("clip.mp4"), 4, true, true)
        .await
        .unwrap();
    ff.make_hls(&root.path().join("clip.mp4"), &root.path().join("vod"), 1)
        .await
        .unwrap();
    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();

    // direct file
    let info = y
        .probe(&srv.url("/static/clip.mp4"), Duration::from_secs(60))
        .await
        .unwrap();
    assert!(!info.formats.is_empty());
    assert!(info.presets.contains(&QualityPreset::Best));

    let out = tempfile::tempdir().unwrap();
    for (name, url) in [
        ("mp4", srv.url("/static/clip.mp4")),
        ("hls", srv.url("/static/vod/index.m3u8")),
    ] {
        let (tx, mut rx) = mpsc::channel(256);
        let (_c, cancel) = watch::channel(false);
        let req = MediaDownloadRequest {
            url,
            selector: QualityPreset::Best.selector(),
            out_dir: out.path().join(name),
            audio_only_extract: false,
            concurrent_fragments: 4,
            embed_subtitles: false,
            timeout: Some(Duration::from_secs(120)),
        };
        let path = y
            .download(&req, tx, cancel)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut events = 0;
        while rx.try_recv().is_ok() {
            events += 1;
        }
        assert!(events > 0, "{name}: no progress events");
        let p = ff.probe(&path).await.unwrap();
        assert!(p.has("video") && p.has("audio"), "{name}: {p:?}");
        assert!(
            (p.duration_secs.unwrap() - 4.0).abs() < 0.6,
            "{name}: {:?}",
            p.duration_secs
        );
    }
}

#[tokio::test]
async fn missing_url_is_classified() {
    let Ok(y) = YtDlp::discover(None, None, NetworkPolicy::permissive_local()) else {
        return;
    };
    let srv = velocity_bench_server::spawn("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let e = y
        .probe(&srv.url("/does-not-exist"), Duration::from_secs(60))
        .await
        .unwrap_err();
    assert!(!matches!(e, ExtractError::NotInstalled), "{e:?}");
}

/// A podcast-style feed is the simplest playlist the real yt-dlp reads offline.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inspects_playlists_and_single_videos() {
    let Ok(y) = YtDlp::discover(None, None, NetworkPolicy::permissive_local()) else {
        eprintln!("SKIP: no yt-dlp");
        return;
    };
    let Ok(ff) = Ffmpeg::discover(None) else {
        eprintln!("SKIP: no ffmpeg");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    ff.generate_test_clip(&root.path().join("clip.mp4"), 2, true, true)
        .await
        .unwrap();
    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();
    let clip = srv.url("/static/clip.mp4");
    let feed = |n: usize| {
        let items: String = (1..=n)
            .map(|i| format!("<item><title>Part {i}</title><link>{clip}?n={i}</link></item>"))
            .collect();
        format!("<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Show</title>{items}</channel></rss>")
    };
    std::fs::write(root.path().join("three.xml"), feed(3)).unwrap();
    std::fs::write(root.path().join("one.xml"), feed(1)).unwrap();
    let t = Duration::from_secs(60);

    let Probe::Playlist(p) = y
        .inspect(&srv.url("/static/three.xml"), false, None, t)
        .await
        .unwrap()
    else {
        panic!("expected a playlist");
    };
    assert_eq!(p.title, "Show");
    assert_eq!(p.entries.len(), 3);
    assert_eq!(p.entries[2].title.as_deref(), Some("Part 3"));
    assert_eq!(p.entries[2].url, format!("{clip}?n=3"));

    for url in [clip.clone(), srv.url("/static/one.xml")] {
        let Probe::Video(i) = y.inspect(&url, false, None, t).await.unwrap() else {
            panic!("expected one video for {url}");
        };
        assert!(!i.formats.is_empty(), "{url}");
    }
}

/// The final path travels from yt-dlp through a pipe. On Windows that pipe is
/// not UTF-8 by default, which lost every title outside the local code page.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn titles_in_any_language_are_downloaded() {
    let Ok(y) = YtDlp::discover(None, None, NetworkPolicy::permissive_local()) else {
        eprintln!("SKIP: no yt-dlp");
        return;
    };
    let Ok(ff) = Ffmpeg::discover(None) else {
        eprintln!("SKIP: no ffmpeg");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    ff.generate_test_clip(&root.path().join("clip.mp4"), 2, true, true)
        .await
        .unwrap();
    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();
    let title = "Vidéo élève عربي 测试？";
    std::fs::write(
        root.path().join("page.html"),
        format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body><video src=\"clip.mp4\"></video></body></html>"),
    )
    .unwrap();
    let url = srv.url("/static/page.html");
    let info = y.probe(&url, Duration::from_secs(60)).await.unwrap();
    // yt-dlp may number the videos of a page: "title (1)"
    assert!(info.title.starts_with(title), "{}", info.title);
    let out = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel(256);
    let (_c, cancel) = watch::channel(false);
    let path = y
        .download(
            &MediaDownloadRequest {
                url,
                selector: QualityPreset::Best.selector(),
                out_dir: out.path().join("dossier été"),
                audio_only_extract: false,
                concurrent_fragments: 2,
                embed_subtitles: false,
                timeout: Some(Duration::from_secs(60)),
            },
            tx,
            cancel,
        )
        .await
        .unwrap();
    assert!(path.is_file());
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with(title), "{name}");
}

/// A loaded yt-dlp gives the same answer, sooner; one that has died in the
/// meantime costs only the usual start.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn warm_probe_answers_like_a_cold_one() {
    let Ok(y) = YtDlp::discover(None, None, NetworkPolicy::permissive_local()) else {
        eprintln!("SKIP: no yt-dlp");
        return;
    };
    let Ok(ff) = Ffmpeg::discover(None) else {
        eprintln!("SKIP: no ffmpeg");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    ff.generate_test_clip(&root.path().join("clip.mp4"), 2, true, true)
        .await
        .unwrap();
    std::fs::write(
        root.path().join("page.html"),
        "<html><head><title>One video</title></head><body><video src=\"clip.mp4\"></video></body></html>",
    )
    .unwrap();
    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();
    let limit = Duration::from_secs(60);
    for page in ["/static/clip.mp4", "/static/page.html"] {
        let url = srv.url(page);
        let t = std::time::Instant::now();
        let Ok(Probe::Video(cold)) = y.inspect(&url, false, None, limit).await else {
            panic!("{page}: cold")
        };
        let cold_ms = t.elapsed().as_millis();
        let warm = y.warm_up().unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let t = std::time::Instant::now();
        let Ok(Probe::Video(hot)) = y.inspect(&url, false, Some(warm), limit).await else {
            panic!("{page}: warm")
        };
        eprintln!(
            "{page}: cold {cold_ms} ms, warm {} ms",
            t.elapsed().as_millis()
        );
        assert_eq!(cold.title, hot.title);
        assert_eq!(cold.formats.len(), hot.formats.len());
        assert!(!hot.formats.is_empty());
    }

    // the same error either way
    let gone = srv.url("/static/nothing.html");
    let warm = y.warm_up().unwrap();
    let a = y
        .inspect(&gone, false, Some(warm), limit)
        .await
        .unwrap_err();
    let b = y.inspect(&gone, false, None, limit).await.unwrap_err();
    assert_eq!(a.code(), b.code());

    // a link must stay one line of input
    let e = y
        .inspect(&format!("{gone}\nhttp://example.com/"), false, None, limit)
        .await;
    assert!(e.is_err());
}

/// The waiting process can be ended by the system at any time.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dead_warm_probe_is_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("yt-dlp");
    // ends at once the first time, answers the second time
    let flag = dir.path().join("second");
    std::fs::write(
        &exe,
        format!(
            "#!/bin/sh\nif [ ! -e '{f}' ]; then touch '{f}'; exit 137; fi\nread url\necho \"{{\\\"title\\\":\\\"$url\\\",\\\"formats\\\":[]}}\"\n",
            f = flag.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let y = YtDlp::discover(Some(&exe), None, NetworkPolicy::permissive_local()).unwrap();
    let warm = y.warm_up().unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let r = y
        .inspect(
            "http://127.0.0.1/v",
            false,
            Some(warm),
            Duration::from_secs(10),
        )
        .await;
    let Ok(Probe::Video(v)) = r else {
        panic!("{:?}", r.err())
    };
    assert_eq!(v.title, "http://127.0.0.1/v");
}

/// The warning about impersonation must get from yt-dlp to the error code. A
/// stand-in program answers like yt-dlp, which hides it after `--no-warnings`.
#[cfg(unix)]
#[tokio::test]
async fn missing_impersonation_is_recognised_from_a_run() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("yt-dlp");
    std::fs::write(
        &exe,
        r#"#!/bin/sh
case " $* " in *" --no-warnings "*) ;; *) echo "WARNING: [Example] The extractor is attempting impersonation, but no impersonate target is available." >&2;; esac
cat > /dev/null
echo "ERROR: [Example] 123: Unable to download webpage: HTTP Error 403: Forbidden (caused by <HTTPError 403: Forbidden>)" >&2
exit 1
"#,
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let y = YtDlp::discover(Some(&exe), None, NetworkPolicy::permissive_local()).unwrap();
    let e = y
        .probe("http://127.0.0.1:9/video", Duration::from_secs(20))
        .await
        .unwrap_err();
    assert_eq!(e, ExtractError::BrowserOnly);
}
