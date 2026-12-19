//! Runs the real yt-dlp binary against locally served media (generic
//! extractor). Platform extractors (YouTube etc.) need internet access and
//! are exercised manually; see docs/BENCHMARKS.md for verification status.

use std::time::Duration;
use tokio::sync::{mpsc, watch};
use velocity_extractor::{ExtractError, MediaDownloadRequest, QualityPreset, YtDlp};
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
