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
        .inspect(&srv.url("/static/three.xml"), false, t)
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
        let Probe::Video(i) = y.inspect(&url, false, t).await.unwrap() else {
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
