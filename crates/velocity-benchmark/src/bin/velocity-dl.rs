//! `velocity-dl` — command-line front end to the same engine and extractor
//! the desktop app uses. Used by the Windows validation script and handy for
//! scripting.
//!
//! ```text
//! velocity-dl get   <url> --dir D [--name N] [--conns N|adaptive] [--sha256 HEX] [--allow-private]
//! velocity-dl probe <url> [--allow-private]
//! velocity-dl media <url> --dir D [--preset best|p1080|p720|p480|audio_only] [--selector S] [--subs] [--allow-private]
//! ```
//! Prints progress lines to stderr and one JSON result line to stdout.
//! Exit code 0 on success, 1 on failure, 2 on bad usage.

use serde_json::json;
use std::{path::PathBuf, process::ExitCode, time::Duration};
use velocity_core::ConcurrencyMode;
use velocity_engine::{DownloadRequest, Engine, EngineConfig, Target};
use velocity_extractor::{MediaDownloadRequest, Probe, QualityPreset, YtDlp};
use velocity_network::{ClientConfig, NetworkPolicy};

struct Args {
    cmd: String,
    url: String,
    dir: PathBuf,
    name: Option<String>,
    conns: Option<String>,
    sha256: Option<String>,
    allow_private: bool,
    preset: Option<String>,
    selector: Option<String>,
    subs: bool,
    no_hash: bool,
    buffer_kb: Option<usize>,
    window_ms: Option<u64>,
    min_seg_kb: Option<u64>,
    ckpt_ms: Option<u64>,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or("missing command (get|probe|media)")?;
    let url = it.next().ok_or("missing url")?;
    let mut a = Args {
        cmd,
        url,
        dir: PathBuf::from("."),
        name: None,
        conns: None,
        sha256: None,
        allow_private: false,
        preset: None,
        selector: None,
        subs: false,
        no_hash: false,
        buffer_kb: None,
        window_ms: None,
        min_seg_kb: None,
        ckpt_ms: None,
    };
    while let Some(f) = it.next() {
        let mut val = || it.next().ok_or(format!("{f} needs a value"));
        match f.as_str() {
            "--dir" => a.dir = PathBuf::from(val()?),
            "--name" => a.name = Some(val()?),
            "--conns" => a.conns = Some(val()?),
            "--sha256" => a.sha256 = Some(val()?),
            "--preset" => a.preset = Some(val()?),
            "--selector" => a.selector = Some(val()?),
            "--allow-private" => a.allow_private = true,
            "--subs" => a.subs = true,
            "--no-hash" => a.no_hash = true,
            "--buffer-kb" => a.buffer_kb = Some(val()?.parse().map_err(|_| "bad --buffer-kb")?),
            "--checkpoint-ms" => {
                a.ckpt_ms = Some(val()?.parse().map_err(|_| "bad --checkpoint-ms")?)
            }
            "--min-seg-kb" => a.min_seg_kb = Some(val()?.parse().map_err(|_| "bad --min-seg-kb")?),
            "--window-ms" => a.window_ms = Some(val()?.parse().map_err(|_| "bad --window-ms")?),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    Ok(a)
}

fn preset(s: &str) -> Option<QualityPreset> {
    serde_json::from_value(json!(s)).ok()
}

#[tokio::main]
async fn main() -> ExitCode {
    let a = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("usage error: {e}");
            return ExitCode::from(2);
        }
    };
    let policy = NetworkPolicy {
        allow_private: a.allow_private,
    };
    let result = match a.cmd.as_str() {
        "get" => get(&a, policy).await,
        "probe" => probe(&a, policy).await,
        "media" => media(&a, policy).await,
        c => Err(format!("unknown command {c}")),
    };
    match result {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", json!({ "ok": false, "error": e }));
            ExitCode::from(1)
        }
    }
}

async fn get(a: &Args, policy: NetworkPolicy) -> Result<serde_json::Value, String> {
    let engine = Engine::new(EngineConfig {
        client: ClientConfig {
            policy,
            ..Default::default()
        },
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    let mut r = DownloadRequest::new(
        a.url.clone(),
        Target::Dir {
            dir: a.dir.clone(),
            filename: a.name.clone(),
        },
    );
    r.options.compute_sha256 = !a.no_hash;
    r.options.expected_sha256 = a.sha256.clone();
    if let Some(kb) = a.buffer_kb {
        r.options.write_buffer_bytes = kb * 1024;
    }
    if let Some(ms) = a.ckpt_ms {
        r.options.checkpoint_interval_ms = ms.max(50);
    }
    if let Some(kb) = a.min_seg_kb {
        r.options.min_segment_bytes = kb * 1024;
    }
    if let Some(ms) = a.window_ms {
        r.options.adaptive_window_ms = ms;
    }
    match a.conns.as_deref() {
        None | Some("adaptive") => {}
        Some(n) => {
            r.options.concurrency = ConcurrencyMode::Fixed {
                n: n.parse().map_err(|_| "bad --conns")?,
            }
        }
    }
    let h = engine.start(r);
    let mut p = h.progress.clone();
    let resolved = h.resolved.clone();
    let printer = tokio::spawn(async move {
        let mut announced = false;
        loop {
            if !announced {
                if let Some(r) = resolved.borrow().clone() {
                    eprintln!(
                        "target {} (resuming {} bytes)",
                        r.final_path.display(),
                        r.resumed_bytes
                    );
                    announced = true;
                }
            }
            if p.changed().await.is_err() {
                break;
            }
            let s = p.borrow().clone();
            eprintln!(
                "progress {} / {} bytes  {:.1} Mbit/s  conns {}/{}",
                s.downloaded_bytes,
                s.total_bytes.map(|t| t.to_string()).unwrap_or("?".into()),
                s.speed_bps * 8.0 / 1e6,
                s.active_connections,
                s.target_connections
            );
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
    let o = h.wait().await.map_err(|e| e.to_string())?;
    printer.abort();
    Ok(json!({
        "ok": true, "state": o.state, "path": o.path, "bytes": o.bytes, "sha256": o.sha256,
        "elapsed_ms": o.elapsed_ms, "avg_mbit_s": o.avg_bps * 8.0 / 1e6, "peak_mbit_s": o.peak_bps * 8.0 / 1e6, "ttfb_ms": o.ttfb_ms,
        "max_connections": o.max_connections_used, "retries": o.retries,
        "decisions": o.decisions.iter().map(|d| format!("{:>6}ms {}->{} {}", d.at_ms, d.from, d.to, d.reason)).collect::<Vec<_>>(),
    }))
}

fn ytdlp(policy: NetworkPolicy) -> Result<YtDlp, String> {
    YtDlp::discover(None, None, policy).map_err(|e| e.to_string())
}

async fn probe(a: &Args, policy: NetworkPolicy) -> Result<serde_json::Value, String> {
    let i = match ytdlp(policy)?
        .inspect(&a.url, false, None, Duration::from_secs(120))
        .await
        .map_err(|e| e.to_string())?
    {
        Probe::Video(i) => i,
        Probe::Playlist(p) => {
            return Ok(json!({
                "ok": true, "kind": "playlist", "title": p.title, "extractor": p.extractor,
                "entries": p.entries.len(), "truncated": p.truncated,
                "with_duration": p.entries.iter().filter(|e| e.duration_secs.is_some()).count(),
                "unavailable": p.entries.iter().filter(|e| e.unavailable).count(),
                "nested_lists": p.entries.iter().filter(|e| e.is_playlist).count(),
                "first": p.entries.first(),
            }))
        }
    };
    Ok(json!({
        "ok": true, "kind": "video", "title": i.title, "extractor": i.extractor, "duration_secs": i.duration_secs,
        "formats": i.formats.len(),
        "video_formats": i.formats.iter().filter(|f| f.has_video).count(),
        "audio_only_formats": i.formats.iter().filter(|f| f.has_audio && !f.has_video).count(),
        "max_height": i.formats.iter().filter_map(|f| f.height).max(),
        "presets": i.presets, "subtitles": i.subtitles, "is_live": i.is_live,
    }))
}

async fn media(a: &Args, policy: NetworkPolicy) -> Result<serde_json::Value, String> {
    let y = ytdlp(policy)?;
    let p = a
        .preset
        .as_deref()
        .map(|s| preset(s).ok_or(format!("bad preset {s}")))
        .transpose()?;
    let selector = a
        .selector
        .clone()
        .unwrap_or_else(|| p.unwrap_or(QualityPreset::Best).selector());
    let req = MediaDownloadRequest {
        url: a.url.clone(),
        selector,
        out_dir: a.dir.clone(),
        audio_only_extract: p == Some(QualityPreset::AudioOnly),
        concurrent_fragments: 4,
        embed_subtitles: a.subs,
        timeout: Some(Duration::from_secs(900)),
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel::<velocity_extractor::MediaProgress>(256);
    let (_c, cancel) = tokio::sync::watch::channel(false);
    let t = std::time::Instant::now();
    let printer = tokio::spawn(async move {
        let mut last = std::time::Instant::now();
        while let Some(p) = rx.recv().await {
            if last.elapsed() > Duration::from_millis(700) || p.phase == "merge" {
                eprintln!(
                    "media {} {} / {:?} bytes",
                    p.phase, p.downloaded_bytes, p.total_bytes
                );
                last = std::time::Instant::now();
            }
        }
    });
    let path = y
        .download(&req, tx, cancel)
        .await
        .map_err(|e| e.to_string())?;
    printer.abort();
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let probe = match velocity_media::Ffmpeg::discover(None) {
        Ok(f) => f.probe(&path).await.ok(),
        Err(_) => None,
    };
    Ok(json!({
        "ok": true, "path": path, "bytes": bytes, "elapsed_ms": t.elapsed().as_millis() as u64,
        "streams": probe.as_ref().map(|p| p.streams.iter().map(|s| json!({"type": s.codec_type, "codec": s.codec_name, "height": s.height})).collect::<Vec<_>>()),
        "duration_secs": probe.as_ref().and_then(|p| p.duration_secs),
        "container": probe.as_ref().map(|p| p.format_name.clone()),
    }))
}
