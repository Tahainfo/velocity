//! `velocity-bench` — reproducible download benchmarks.
//!
//! Runs every (profile × tool) scenario `--trials` times against a
//! `velocity-bench-server` started separately (so client CPU is measured
//! without the server in the same process). Each downloaded file is checked
//! against the fixture SHA-256; a corrupt or failed run is recorded as a
//! failure, never as a timing. Results: JSON (raw), CSV (raw) and a Markdown
//! summary with median / p95 / stddev.

use anyhow::{bail, Context, Result};
use clap::Parser;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use velocity_core::{ConcurrencyMode, DownloadOptions};
use velocity_engine::{DownloadRequest, Engine, EngineConfig, Target};
use velocity_network::{ClientConfig, NetworkPolicy};

#[derive(Parser)]
struct Args {
    /// Base URL of a running velocity-bench-server.
    #[arg(long, default_value = "http://127.0.0.1:8090")]
    server: String,
    #[arg(long, default_value = "benchmarks/results")]
    out: PathBuf,
    /// Scratch directory for downloaded files (deleted after each trial).
    #[arg(long, default_value = "benchmarks/scratch")]
    scratch: PathBuf,
    #[arg(long, default_value_t = 10)]
    trials: usize,
    /// Comma-separated profile names to run (default: all).
    #[arg(long)]
    only: Option<String>,
    /// Shrink sizes for a smoke run.
    #[arg(long)]
    quick: bool,
}

#[derive(Clone, Debug, Serialize)]
struct Profile {
    name: &'static str,
    description: &'static str,
    size: u64,
    /// query string for the server (rate limits, latency, faults)
    query: String,
    tools: Vec<Tool>,
    trials: Option<usize>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
enum Tool {
    Velocity {
        label: String,
        mode: ConcurrencyMode,
        buffer: usize,
        window_ms: u64,
    },
    Curl,
    Wget,
}

impl Tool {
    fn label(&self) -> String {
        match self {
            Tool::Velocity { label, .. } => label.clone(),
            Tool::Curl => "curl".into(),
            Tool::Wget => "wget".into(),
        }
    }
}

fn v(label: &str, mode: ConcurrencyMode) -> Tool {
    Tool::Velocity {
        label: label.into(),
        mode,
        buffer: 256 * 1024,
        window_ms: DownloadOptions::default().adaptive_window_ms,
    }
}
fn adaptive_w(ms: u64) -> Tool {
    Tool::Velocity {
        label: format!("velocity-adaptive-w{ms}"),
        mode: ConcurrencyMode::Adaptive { min: 2, max: 16 },
        buffer: 256 * 1024,
        window_ms: ms,
    }
}
fn fixed(n: usize) -> Tool {
    v(&format!("velocity-fixed-{n}"), ConcurrencyMode::Fixed { n })
}
fn adaptive() -> Tool {
    v(
        "velocity-adaptive",
        ConcurrencyMode::Adaptive { min: 2, max: 16 },
    )
}

const MB: u64 = 1024 * 1024;
const MBIT: f64 = 1_000_000.0 / 8.0; // bytes/s per Mbit/s

fn profiles(quick: bool) -> Vec<Profile> {
    let s = |n: u64| if quick { (n / 10).max(MB) } else { n };
    let all_conn = || {
        vec![
            fixed(1),
            fixed(2),
            fixed(4),
            fixed(8),
            fixed(16),
            adaptive(),
            Tool::Curl,
        ]
    };
    vec![
        Profile {
            name: "link-10mbit-80ms",
            description: "10 Mbit/s shared link, 80 ms TTFB per request",
            size: s(5 * MB),
            query: format!("pool=l10&pool_rate={}&latency_ms=80", 10.0 * MBIT),
            tools: vec![fixed(1), fixed(8), adaptive(), Tool::Curl],
            trials: None,
        },
        Profile {
            name: "link-100mbit-40ms",
            description: "100 Mbit/s shared link, 40 ms TTFB per request",
            size: s(50 * MB),
            query: format!("pool=l100&pool_rate={}&latency_ms=40", 100.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            trials: None,
        },
        Profile {
            name: "link-500mbit-20ms",
            description: "500 Mbit/s shared link, 20 ms TTFB per request",
            size: s(200 * MB),
            query: format!("pool=l500&pool_rate={}&latency_ms=20", 500.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            trials: None,
        },
        Profile {
            name: "link-1gbit-10ms",
            description: "1 Gbit/s shared link, 10 ms TTFB per request",
            size: s(400 * MB),
            query: format!("pool=l1000&pool_rate={}&latency_ms=10", 1000.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            trials: None,
        },
        Profile {
            name: "per-conn-capped-12mbit",
            description: "100 Mbit/s link but the server caps each connection at 12 Mbit/s (common for file hosts/CDNs)",
            size: s(25 * MB),
            query: format!("pool=pc&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: all_conn(),
            trials: None,
        },
        Profile {
            name: "server-max-4-conns",
            description: "per-connection cap 12 Mbit/s and the server answers 429 above 4 concurrent connections",
            size: s(25 * MB),
            query: format!("pool=m4&max_conns=4&rate={}&latency_ms=30", 12.0 * MBIT),
            tools: vec![fixed(4), fixed(8), fixed(16), adaptive()],
            trials: None,
        },
        Profile {
            name: "unstable-100mbit",
            description: "100 Mbit/s link, 20% of bodies cut mid-transfer, 5% HTTP 500",
            size: s(50 * MB),
            query: format!("pool=un&pool_rate={}&latency_ms=40&cut_rate=0.2&err_rate=0.05", 100.0 * MBIT),
            tools: vec![fixed(1), fixed(8), adaptive(), Tool::Curl, Tool::Wget],
            trials: None,
        },
        // ---- optimization experiment: adaptive window length ----
        Profile {
            name: "exp-window-per-conn",
            description: "EXPERIMENT adaptive window length; per-connection 12 Mbit/s cap, 100 Mbit/s link",
            size: s(25 * MB),
            query: format!("pool=ew1&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250), fixed(8)],
            trials: None,
        },
        Profile {
            name: "exp-window-per-conn-200m",
            description: "EXPERIMENT adaptive window length; per-connection 12 Mbit/s cap, 100 Mbit/s link, longer transfer",
            size: s(200 * MB),
            query: format!("pool=ew4&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), fixed(8)],
            trials: Some(5),
        },
        Profile {
            name: "exp-window-shared-link",
            description: "EXPERIMENT adaptive window length; shared 100 Mbit/s link (more connections cannot help)",
            size: s(50 * MB),
            query: format!("pool=ew2&pool_rate={}&latency_ms=40", 100.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250)],
            trials: None,
        },
        Profile {
            name: "exp-window-max4",
            description: "EXPERIMENT adaptive window length; 429 above 4 connections",
            size: s(25 * MB),
            query: format!("pool=ew3&max_conns=4&rate={}&latency_ms=30", 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250)],
            trials: None,
        },
        Profile {
            name: "unthrottled-loopback-1g",
            description: "no shaping: measures engine + disk overhead ceiling on this machine",
            size: s(1024 * MB),
            query: String::new(),
            tools: vec![
                fixed(1),
                fixed(4),
                fixed(8),
                adaptive(),
                Tool::Velocity { label: "velocity-fixed-8-buf64k".into(), mode: ConcurrencyMode::Fixed { n: 8 }, buffer: 64 * 1024, window_ms: 1000 },
                Tool::Velocity { label: "velocity-fixed-8-buf1m".into(), mode: ConcurrencyMode::Fixed { n: 8 }, buffer: 1024 * 1024, window_ms: 1000 },
                Tool::Curl,
            ],
            trials: None,
        },
        Profile {
            name: "unthrottled-loopback-5g",
            description: "no shaping, 5 GiB file",
            size: s(5 * 1024 * MB),
            query: String::new(),
            tools: vec![fixed(8), adaptive(), Tool::Curl],
            trials: Some(3),
        },
    ]
}

#[derive(Debug, Serialize, Clone)]
struct Trial {
    profile: String,
    tool: String,
    trial: usize,
    size_bytes: u64,
    ok: bool,
    error: Option<String>,
    seconds: f64,
    avg_mbit_s: f64,
    peak_mbit_s: Option<f64>,
    ttfb_ms: Option<u64>,
    connections: Option<usize>,
    retries: Option<u64>,
    cpu_seconds: Option<f64>,
    rss_mb: Option<f64>,
    integrity_ok: bool,
}

#[cfg(unix)]
fn cpu_seconds_self() -> Option<f64> {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    (unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } == 0).then(|| {
        u.ru_utime.tv_sec as f64
            + u.ru_utime.tv_usec as f64 / 1e6
            + u.ru_stime.tv_sec as f64
            + u.ru_stime.tv_usec as f64 / 1e6
    })
}
#[cfg(unix)]
fn cpu_seconds_children() -> Option<f64> {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    (unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut u) } == 0).then(|| {
        u.ru_utime.tv_sec as f64
            + u.ru_utime.tv_usec as f64 / 1e6
            + u.ru_stime.tv_sec as f64
            + u.ru_stime.tv_usec as f64 / 1e6
    })
}
#[cfg(not(unix))]
fn cpu_seconds_self() -> Option<f64> {
    None
}
#[cfg(not(unix))]
fn cpu_seconds_children() -> Option<f64> {
    None
}

fn rss_mb() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}

fn sha_file(p: &Path) -> Option<String> {
    velocity_engine::sha256_file(p).ok()
}

async fn run_trial(
    engine: &Engine,
    server: &str,
    p: &Profile,
    tool: &Tool,
    trial: usize,
    scratch: &Path,
    expected_sha: &str,
) -> Trial {
    let seed = 1000 + trial as u64; // fresh content each trial (no cache effects)
    let url = format!("{server}/file/{}?seed={seed}&{}", p.size, p.query);
    let dir = scratch.join(format!("{}-{}-{trial}", p.name, tool.label()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = Trial {
        profile: p.name.into(),
        tool: tool.label(),
        trial,
        size_bytes: p.size,
        ok: false,
        error: None,
        seconds: 0.0,
        avg_mbit_s: 0.0,
        peak_mbit_s: None,
        ttfb_ms: None,
        connections: None,
        retries: None,
        cpu_seconds: None,
        rss_mb: None,
        integrity_ok: false,
    };
    let start = Instant::now();
    let file: Option<PathBuf> = match tool {
        Tool::Velocity {
            mode,
            buffer,
            window_ms,
            ..
        } => {
            let cpu0 = cpu_seconds_self();
            let mut r = DownloadRequest::new(
                url,
                Target::Dir {
                    dir: dir.clone(),
                    filename: Some("out.bin".into()),
                },
            );
            r.options = DownloadOptions {
                concurrency: *mode,
                write_buffer_bytes: *buffer,
                adaptive_window_ms: *window_ms,
                ..Default::default()
            };
            r.options.retry.max_attempts = 12;
            let res = engine.start(r).wait().await;
            t.seconds = start.elapsed().as_secs_f64();
            t.cpu_seconds = cpu0.zip(cpu_seconds_self()).map(|(a, b)| b - a);
            t.rss_mb = rss_mb();
            match res {
                Ok(o) => {
                    t.peak_mbit_s = Some(o.peak_bps * 8.0 / 1e6);
                    t.ttfb_ms = o.ttfb_ms;
                    t.connections = Some(o.max_connections_used);
                    t.retries = Some(o.retries);
                    o.path.map(PathBuf::from)
                }
                Err(e) => {
                    t.error = Some(e.to_string());
                    None
                }
            }
        }
        Tool::Curl | Tool::Wget => {
            let out = dir.join("out.bin");
            let cpu0 = cpu_seconds_children();
            let mut c = if *tool == Tool::Curl {
                let mut c = tokio::process::Command::new("curl");
                c.args(["-sS", "--fail", "-o"]).arg(&out).arg(&url);
                c
            } else {
                let mut c = tokio::process::Command::new("wget");
                c.args(["-q", "--tries=20", "--retry-connrefused", "-O"])
                    .arg(&out)
                    .arg(&url);
                c
            };
            let status = c.status().await;
            t.seconds = start.elapsed().as_secs_f64();
            t.cpu_seconds = cpu0.zip(cpu_seconds_children()).map(|(a, b)| b - a);
            t.connections = Some(1);
            match status {
                Ok(s) if s.success() => Some(out),
                Ok(s) => {
                    t.error = Some(format!("exit status {s}"));
                    None
                }
                Err(e) => {
                    t.error = Some(e.to_string());
                    None
                }
            }
        }
    };
    if let Some(f) = file {
        t.integrity_ok = sha_file(&f).as_deref() == Some(expected_sha);
        t.ok = t.integrity_ok;
        if !t.integrity_ok {
            t.error = Some("SHA-256 mismatch".into());
        }
    }
    if t.ok {
        t.avg_mbit_s = p.size as f64 * 8.0 / 1e6 / t.seconds;
    }
    let _ = std::fs::remove_dir_all(&dir);
    t
}

#[derive(Serialize)]
struct Summary {
    profile: String,
    tool: String,
    runs: usize,
    failures: usize,
    median_s: f64,
    p95_s: f64,
    mean_s: f64,
    stddev_s: f64,
    median_mbit_s: f64,
    median_cpu_s: Option<f64>,
    median_connections: Option<usize>,
    total_retries: u64,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

fn summarize(trials: &[Trial]) -> Vec<Summary> {
    let mut groups: Vec<(String, String)> = Vec::new();
    for t in trials {
        let k = (t.profile.clone(), t.tool.clone());
        if !groups.contains(&k) {
            groups.push(k);
        }
    }
    groups
        .into_iter()
        .map(|(profile, tool)| {
            let g: Vec<&Trial> = trials
                .iter()
                .filter(|t| t.profile == profile && t.tool == tool)
                .collect();
            let ok: Vec<&Trial> = g.iter().copied().filter(|t| t.ok).collect();
            let mut secs: Vec<f64> = ok.iter().map(|t| t.seconds).collect();
            secs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mean = secs.iter().sum::<f64>() / secs.len().max(1) as f64;
            let var = secs.iter().map(|s| (s - mean).powi(2)).sum::<f64>()
                / (secs.len().max(2) - 1) as f64;
            let mut mbit: Vec<f64> = ok.iter().map(|t| t.avg_mbit_s).collect();
            mbit.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mut cpu: Vec<f64> = ok.iter().filter_map(|t| t.cpu_seconds).collect();
            cpu.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mut conns: Vec<usize> = ok.iter().filter_map(|t| t.connections).collect();
            conns.sort();
            Summary {
                profile,
                tool,
                runs: g.len(),
                failures: g.len() - ok.len(),
                median_s: percentile(&secs, 0.5),
                p95_s: percentile(&secs, 0.95),
                mean_s: mean,
                stddev_s: var.sqrt(),
                median_mbit_s: percentile(&mbit, 0.5),
                median_cpu_s: (!cpu.is_empty()).then(|| percentile(&cpu, 0.5)),
                median_connections: conns.get(conns.len() / 2).copied(),
                total_retries: ok.iter().filter_map(|t| t.retries).sum(),
            }
        })
        .collect()
}

fn machine_info() -> HashMap<&'static str, String> {
    let mut m = HashMap::new();
    m.insert("os", std::env::consts::OS.to_string());
    m.insert("arch", std::env::consts::ARCH.to_string());
    m.insert(
        "cpus",
        std::thread::available_parallelism()
            .map(|n| n.to_string())
            .unwrap_or_default(),
    );
    if let Ok(s) = std::fs::read_to_string("/proc/cpuinfo") {
        if let Some(l) = s.lines().find(|l| l.starts_with("model name")) {
            m.insert("cpu", l.split(':').nth(1).unwrap_or("").trim().to_string());
        }
    }
    if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
        if let Some(l) = s.lines().next() {
            m.insert("memory", l.replace("MemTotal:", "").trim().to_string());
        }
    }
    for (k, cmd) in [("curl", "curl"), ("wget", "wget")] {
        if let Ok(o) = std::process::Command::new(cmd).arg("--version").output() {
            m.insert(
                k,
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string(),
            );
        }
    }
    m.insert("velocity", env!("CARGO_PKG_VERSION").to_string());
    m
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    // the server must be up
    reqwest::get(format!("{}/stats", args.server))
        .await
        .context("bench server not reachable")?;
    let engine = Engine::new(EngineConfig {
        client: ClientConfig {
            policy: NetworkPolicy::permissive_local(),
            ..Default::default()
        },
        ..Default::default()
    })?;
    let filter: Option<Vec<String>> = args
        .only
        .as_ref()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let profiles: Vec<Profile> = profiles(args.quick)
        .into_iter()
        .filter(|p| {
            filter
                .as_ref()
                .is_none_or(|f| f.iter().any(|n| n == p.name))
        })
        .collect();
    // VELOCITY_BENCH_TOOLS=label1,label2 limits which tools run (A/B experiments)
    let profiles: Vec<Profile> = match std::env::var("VELOCITY_BENCH_TOOLS") {
        Ok(f) => {
            let keep: Vec<String> = f.split(',').map(|x| x.trim().to_string()).collect();
            profiles
                .into_iter()
                .map(|mut p| {
                    p.tools.retain(|t| keep.contains(&t.label()));
                    p
                })
                .filter(|p| !p.tools.is_empty())
                .collect()
        }
        Err(_) => profiles,
    };
    if profiles.is_empty() {
        bail!("no profile matched");
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let out = args.out.join(format!("run-{stamp}"));
    std::fs::create_dir_all(&out)?;
    std::fs::create_dir_all(&args.scratch)?;
    let mut all = Vec::new();

    for p in &profiles {
        let trials = p.trials.unwrap_or(args.trials);
        let expected: Vec<String> = (0..trials)
            .map(|i| velocity_fixtures::sha256(1000 + i as u64, p.size))
            .collect();
        eprintln!(
            "== {} ({} MiB, {} trials): {}",
            p.name,
            p.size / MB,
            trials,
            p.description
        );
        // warm-up (not recorded)
        let _ = run_trial(
            &engine,
            &args.server,
            &Profile {
                size: p.size.min(4 * MB),
                ..p.clone()
            },
            &p.tools[0],
            999,
            &args.scratch,
            "",
        )
        .await;
        #[allow(clippy::needless_range_loop)]
        for i in 0..trials {
            // rotate tool order each trial so no tool always runs first/last
            let n = p.tools.len();
            for k in 0..n {
                let tool = &p.tools[(k + i) % n];
                let t = run_trial(
                    &engine,
                    &args.server,
                    p,
                    tool,
                    i,
                    &args.scratch,
                    &expected[i],
                )
                .await;
                eprintln!(
                    "   {:<28} #{i:<2} {} {:>7.2}s {:>8.1} Mbit/s conns={:?} retries={:?}{}",
                    t.tool,
                    if t.ok { "ok  " } else { "FAIL" },
                    t.seconds,
                    t.avg_mbit_s,
                    t.connections,
                    t.retries,
                    t.error
                        .as_ref()
                        .map(|e| format!(" err={e}"))
                        .unwrap_or_default()
                );
                all.push(t);
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        // write incrementally so partial runs are not lost
        write_reports(&out, &profiles, &all)?;
    }
    write_reports(&out, &profiles, &all)?;
    eprintln!("results in {}", out.display());
    Ok(())
}

fn write_reports(out: &Path, profiles: &[Profile], all: &[Trial]) -> Result<()> {
    let summary = summarize(all);
    let doc = serde_json::json!({ "machine": machine_info(), "profiles": profiles, "summary": summary, "trials": all });
    std::fs::write(out.join("results.json"), serde_json::to_vec_pretty(&doc)?)?;
    let mut csv = String::from("profile,tool,trial,size_bytes,ok,seconds,avg_mbit_s,peak_mbit_s,ttfb_ms,connections,retries,cpu_seconds,rss_mb,error\n");
    for t in all {
        let o = |x: Option<String>| x.unwrap_or_default();
        csv.push_str(&format!(
            "{},{},{},{},{},{:.4},{:.2},{},{},{},{},{},{},{}\n",
            t.profile,
            t.tool,
            t.trial,
            t.size_bytes,
            t.ok,
            t.seconds,
            t.avg_mbit_s,
            o(t.peak_mbit_s.map(|v| format!("{v:.2}"))),
            o(t.ttfb_ms.map(|v| v.to_string())),
            o(t.connections.map(|v| v.to_string())),
            o(t.retries.map(|v| v.to_string())),
            o(t.cpu_seconds.map(|v| format!("{v:.3}"))),
            o(t.rss_mb.map(|v| format!("{v:.1}"))),
            t.error.clone().unwrap_or_default().replace(',', ";")
        ));
    }
    std::fs::write(out.join("trials.csv"), csv)?;
    let mut md = String::from("# VELOCITY benchmark summary\n\n");
    let m = machine_info();
    let mut keys: Vec<_> = m.keys().collect();
    keys.sort();
    for k in keys {
        md.push_str(&format!("- **{k}**: {}\n", m[k]));
    }
    for p in profiles {
        let rows: Vec<&Summary> = summary.iter().filter(|s| s.profile == p.name).collect();
        if rows.is_empty() {
            continue;
        }
        md.push_str(&format!(
            "\n## {} — {} MiB\n\n{}\n\nServer query: `{}`\n\n",
            p.name,
            p.size / MB,
            p.description,
            p.query
        ));
        md.push_str("| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |\n|---|---|---|---|---|---|---|---|---|---|\n");
        for s in rows {
            md.push_str(&format!(
                "| {} | {} | {} | {:.2} | {:.2} | {:.3} | {:.1} | {} | {} | {} |\n",
                s.tool,
                s.runs,
                s.failures,
                s.median_s,
                s.p95_s,
                s.stddev_s,
                s.median_mbit_s,
                s.median_cpu_s
                    .map(|c| format!("{c:.2}"))
                    .unwrap_or("–".into()),
                s.median_connections
                    .map(|c| c.to_string())
                    .unwrap_or("–".into()),
                s.total_retries
            ));
        }
    }
    std::fs::write(out.join("summary.md"), md)?;
    Ok(())
}
