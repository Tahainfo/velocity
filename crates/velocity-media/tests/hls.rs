//! Real HLS round trip: ffmpeg-generated VOD served over HTTP, downloaded with
//! concurrent fragments, reassembled and remuxed, then verified with ffprobe.

use std::sync::atomic::Ordering::Relaxed;
use tokio::sync::{mpsc, watch};
use velocity_core::RetryPolicy;
use velocity_media::{Ffmpeg, HlsDownloader};
use velocity_network::{build_client, ClientConfig, NetworkPolicy};

fn downloader(ff: Ffmpeg, policy: NetworkPolicy) -> HlsDownloader {
    let client = build_client(&ClientConfig {
        policy: policy.clone(),
        ..Default::default()
    })
    .unwrap();
    HlsDownloader {
        client,
        policy,
        concurrency: 6,
        retry: RetryPolicy {
            base_delay_ms: 10,
            ..Default::default()
        },
        max_height: None,
        ffmpeg: Some(ff),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hls_vod_roundtrip_and_resume() {
    let Ok(ff) = Ffmpeg::discover(None) else {
        eprintln!("SKIP: no ffmpeg");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let clip = root.path().join("clip.mp4");
    ff.generate_test_clip(&clip, 8, true, true).await.unwrap();
    ff.make_hls(&clip, &root.path().join("vod"), 1)
        .await
        .unwrap();
    let nseg = std::fs::read_dir(root.path().join("vod"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "ts")
        })
        .count();
    assert!(nseg >= 6, "expected several segments, got {nseg}");

    let srv = velocity_bench_server::spawn_with_root(
        "127.0.0.1:0".parse().unwrap(),
        Some(root.path().to_path_buf()),
    )
    .await
    .unwrap();
    let url = srv.url("/static/vod/index.m3u8");
    let out_dir = tempfile::tempdir().unwrap();
    let out = out_dir.path().join("video.mp4");

    // pre-place a finished fragment to prove resume skips it
    let work = out.with_extension("velocity-hls");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::copy(root.path().join("vod/seg_000.ts"), work.join("00001.frag")).unwrap();

    let (tx, mut rx) = mpsc::channel(64);
    let (_c, cancel) = watch::channel(false);
    let d = downloader(ff.clone(), NetworkPolicy::permissive_local());
    let path = d.download(&url, &out, Some(tx), cancel).await.unwrap();
    let mut last = None;
    while let Ok(p) = rx.try_recv() {
        last = Some(p);
    }
    let last = last.unwrap();
    assert_eq!(last.fragments_done, nseg as u64);
    // 1 playlist + (nseg - 1) fragments: the pre-placed one was not fetched again
    assert_eq!(srv.state.stats.requests.load(Relaxed), nseg as u64);

    let probe = ff.probe(&path).await.unwrap();
    assert!(probe.has("video") && probe.has("audio"));
    assert!(
        (probe.duration_secs.unwrap() - 8.0).abs() < 0.6,
        "{:?}",
        probe.duration_secs
    );
    assert!(!work.exists(), "work dir cleaned up");
}

#[tokio::test]
async fn hls_policy_blocks_local_fragments() {
    let Ok(ff) = Ffmpeg::discover(None) else {
        return;
    };
    let d = downloader(ff, NetworkPolicy::default());
    let (_c, cancel) = watch::channel(false);
    let e = d
        .download(
            "http://127.0.0.1:1/x.m3u8",
            std::path::Path::new("/tmp/never.mp4"),
            None,
            cancel,
        )
        .await
        .unwrap_err();
    assert!(matches!(e, velocity_media::HlsError::Blocked(_)), "{e:?}");
}
