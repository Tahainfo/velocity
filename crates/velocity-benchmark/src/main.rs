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
    /// Run this many downloads of the profile at the same time.
    parallel: usize,
    /// Kill the tool after this many seconds, then restart it to resume.
    interrupt_after_s: Option<f64>,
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
    Aria2 {
        conns: usize,
    },
    /// Native browser download (Chrome via Playwright); time measured in-page.
    Chrome,
}

impl Tool {
    fn label(&self) -> String {
        match self {
            Tool::Velocity { label, .. } => label.clone(),
            Tool::Curl => "curl".into(),
            Tool::Wget => "wget".into(),
            Tool::Aria2 { conns } => format!("aria2-x{conns}"),
            Tool::Chrome => "chrome-native".into(),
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

/// Competitor set for the comparison lab. `with_browser` adds Chrome's
/// native downloader (cannot resume or run headless in parallel cheaply).
fn comp_tools(with_browser: bool) -> Vec<Tool> {
    let mut t = vec![
        adaptive(),
        fixed(8),
        Tool::Aria2 { conns: 16 },
        Tool::Aria2 { conns: 1 },
        Tool::Curl,
    ];
    if with_browser {
        t.push(Tool::Chrome);
    }
    t
}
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
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "link-100mbit-40ms",
            description: "100 Mbit/s shared link, 40 ms TTFB per request",
            size: s(50 * MB),
            query: format!("pool=l100&pool_rate={}&latency_ms=40", 100.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "link-500mbit-20ms",
            description: "500 Mbit/s shared link, 20 ms TTFB per request",
            size: s(200 * MB),
            query: format!("pool=l500&pool_rate={}&latency_ms=20", 500.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "link-1gbit-10ms",
            description: "1 Gbit/s shared link, 10 ms TTFB per request",
            size: s(400 * MB),
            query: format!("pool=l1000&pool_rate={}&latency_ms=10", 1000.0 * MBIT),
            tools: vec![fixed(1), fixed(4), fixed(8), adaptive(), Tool::Curl],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "per-conn-capped-12mbit",
            description: "100 Mbit/s link but the server caps each connection at 12 Mbit/s (common for file hosts/CDNs)",
            size: s(25 * MB),
            query: format!("pool=pc&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: all_conn(),
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "server-max-4-conns",
            description: "per-connection cap 12 Mbit/s and the server answers 429 above 4 concurrent connections",
            size: s(25 * MB),
            query: format!("pool=m4&max_conns=4&rate={}&latency_ms=30", 12.0 * MBIT),
            tools: vec![fixed(4), fixed(8), fixed(16), adaptive()],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "unstable-100mbit",
            description: "100 Mbit/s link, 20% of bodies cut mid-transfer, 5% HTTP 500",
            size: s(50 * MB),
            query: format!("pool=un&pool_rate={}&latency_ms=40&cut_rate=0.2&err_rate=0.05", 100.0 * MBIT),
            tools: vec![fixed(1), fixed(8), adaptive(), Tool::Curl, Tool::Wget],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        // ---- competitive lab: VELOCITY vs aria2 / curl / Chrome ----
        Profile {
            name: "comp-small-1m",
            description: "small file: 1 MiB over a 100 Mbit/s link, 30 ms TTFB (start-up overhead dominates)",
            size: s(MB),
            query: format!("pool=cs&pool_rate={}&latency_ms=30", 100.0 * MBIT),
            tools: comp_tools(true),
            trials: None,
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-home-100m",
            description: "typical home line: shared 100 Mbit/s, 40 ms TTFB, 50 MiB",
            size: s(50 * MB),
            query: format!("pool=ch&pool_rate={}&latency_ms=40", 100.0 * MBIT),
            tools: comp_tools(true),
            trials: None,
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-high-latency",
            description: "slow, far server: shared 30 Mbit/s, 200 ms TTFB, 25 MiB",
            size: s(25 * MB),
            query: format!("pool=cl&pool_rate={}&latency_ms=200", 30.0 * MBIT),
            tools: comp_tools(true),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-per-conn-capped",
            description: "server caps each connection at 12 Mbit/s on a 100 Mbit/s link, 25 MiB",
            size: s(25 * MB),
            query: format!("pool=cp&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: comp_tools(true),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-single-conn-server",
            description: "server without range support (single stream only), 100 Mbit/s, 50 MiB",
            size: s(50 * MB),
            query: format!("pool=cn&pool_rate={}&latency_ms=30&ranges=0", 100.0 * MBIT),
            tools: comp_tools(true),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-conn-limited",
            description: "server answers 429 above 4 concurrent connections, 12 Mbit/s each, 25 MiB",
            size: s(25 * MB),
            query: format!("pool=cq&max_conns=4&rate={}&latency_ms=30", 12.0 * MBIT),
            tools: comp_tools(false),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-unstable",
            description: "100 Mbit/s with 20 % of responses cut mid-body and 5 % HTTP 500, 50 MiB",
            size: s(50 * MB),
            query: format!("pool=cu&pool_rate={}&latency_ms=40&cut_rate=0.2&err_rate=0.05", 100.0 * MBIT),
            tools: comp_tools(true),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-resume",
            description: "killed after 2 s, then restarted (curl -C -, aria2 -c, VELOCITY checkpoint), 100 Mbit/s, 50 MiB",
            size: s(50 * MB),
            query: format!("pool=cr&pool_rate={}&latency_ms=30", 100.0 * MBIT),
            tools: comp_tools(false),
            trials: Some(6),
            parallel: 1,
            interrupt_after_s: Some(2.0),
        },
        Profile {
            name: "comp-4-simultaneous",
            description: "4 downloads at once sharing a 100 Mbit/s link, 12 Mbit/s per connection, 4 x 25 MiB",
            size: s(25 * MB),
            query: format!("pool=cm&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: comp_tools(false),
            trials: Some(5),
            parallel: 4,
            interrupt_after_s: None,
        },
        Profile {
            name: "comp-large-1g",
            description: "large file: 1 GiB over a 1 Gbit/s link",
            size: s(1024 * MB),
            query: format!("pool=cg&pool_rate={}&latency_ms=10", 1000.0 * MBIT),
            tools: comp_tools(true),
            trials: Some(5),
            parallel: 1,
            interrupt_after_s: None,
        },
        // ---- optimization experiment: adaptive window length ----
        Profile {
            name: "exp-window-per-conn",
            description: "EXPERIMENT adaptive window length; per-connection 12 Mbit/s cap, 100 Mbit/s link",
            size: s(25 * MB),
            query: format!("pool=ew1&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250), fixed(8)],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "exp-window-per-conn-200m",
            description: "EXPERIMENT adaptive window length; per-connection 12 Mbit/s cap, 100 Mbit/s link, longer transfer",
            size: s(200 * MB),
            query: format!("pool=ew4&pool_rate={}&rate={}&latency_ms=30", 100.0 * MBIT, 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), fixed(8)],
            parallel: 1,
            interrupt_after_s: None,
            trials: Some(5),
        },
        Profile {
            name: "exp-window-shared-link",
            description: "EXPERIMENT adaptive window length; shared 100 Mbit/s link (more connections cannot help)",
            size: s(50 * MB),
            query: format!("pool=ew2&pool_rate={}&latency_ms=40", 100.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250)],
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "exp-window-max4",
            description: "EXPERIMENT adaptive window length; 429 above 4 connections",
            size: s(25 * MB),
            query: format!("pool=ew3&max_conns=4&rate={}&latency_ms=30", 12.0 * MBIT),
            tools: vec![adaptive_w(1000), adaptive_w(500), adaptive_w(250)],
            parallel: 1,
            interrupt_after_s: None,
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
            parallel: 1,
            interrupt_after_s: None,
            trials: None,
        },
        Profile {
            name: "unthrottled-loopback-5g",
            description: "no shaping, 5 GiB file",
            size: s(5 * 1024 * MB),
            query: String::new(),
            tools: vec![fixed(8), adaptive(), Tool::Curl],
            parallel: 1,
            interrupt_after_s: None,
            trials: Some(2),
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
    /// bytes the server sent / file size (1.0 = nothing downloaded twice)
    transferred_ratio: Option<f64>,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Command line for one tool. Every tool, VELOCITY included, runs as a child
/// process so wall time, CPU and peak memory are measured the same way.
fn command_for(tool: &Tool, url: &str, dir: &Path, resume: bool) -> (PathBuf, Vec<String>) {
    let d = dir.display().to_string();
    let out = dir.join("out.bin").display().to_string();
    match tool {
        Tool::Velocity {
            mode,
            buffer,
            window_ms,
            ..
        } => {
            let bin = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join(exe("velocity-dl"))))
                .unwrap_or_else(|| PathBuf::from(exe("velocity-dl")));
            let conns = match mode {
                ConcurrencyMode::Fixed { n } => n.to_string(),
                ConcurrencyMode::Adaptive { .. } => "adaptive".into(),
            };
            let args = vec![
                "get".into(),
                url.into(),
                "--dir".into(),
                d,
                "--name".into(),
                "out.bin".into(),
                "--conns".into(),
                conns,
                "--allow-private".into(),
                "--no-hash".into(),
                "--buffer-kb".into(),
                (buffer / 1024).to_string(),
                "--window-ms".into(),
                window_ms.to_string(),
            ];
            (bin, args)
        }
        Tool::Curl => {
            let mut a: Vec<String> = vec!["-sS".into(), "--fail".into()];
            if resume {
                a.extend(["-C".into(), "-".into()]);
            }
            a.extend(["-o".into(), out, url.into()]);
            (PathBuf::from(exe("curl")), a)
        }
        Tool::Chrome => {
            let script = std::env::var("VELOCITY_CHROME_SCRIPT")
                .unwrap_or_else(|_| "tools/bench-browser/chrome-download.mjs".into());
            (PathBuf::from(exe("node")), vec![script, url.into(), d])
        }
        Tool::Wget => (
            PathBuf::from(exe("wget")),
            vec![
                "-q".into(),
                "--tries=20".into(),
                "--retry-connrefused".into(),
                "-O".into(),
                out,
                url.into(),
            ],
        ),
        Tool::Aria2 { conns } => (
            PathBuf::from(exe("aria2c")),
            vec![
                "-x".into(),
                conns.to_string(),
                "-s".into(),
                conns.to_string(),
                "-k".into(),
                "1M".into(),
                "--file-allocation=none".into(),
                "--allow-overwrite=true".into(),
                "--auto-file-renaming=false".into(),
                "--console-log-level=error".into(),
                "--summary-interval=0".into(),
                "--download-result=hide".into(),
                "-q".into(),
                "-c".into(),
                "-d".into(),
                d,
                "-o".into(),
                "out.bin".into(),
                url.into(),
            ],
        ),
    }
}

fn tool_available(tool: &Tool) -> bool {
    let (prog, args) = command_for(tool, "http://x/", Path::new("."), false);
    match tool {
        Tool::Velocity { .. } => prog.is_file(),
        Tool::Chrome => {
            Path::new(&args[0]).is_file()
                && std::process::Command::new(&prog)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
        }
        _ => std::process::Command::new(&prog)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
    }
}

struct ChildRun {
    ok: bool,
    stdout: String,
    error: Option<String>,
    cpu_seconds: Option<f64>,
    max_rss_mb: Option<f64>,
}

#[cfg(unix)]
async fn run_child(program: &Path, args: &[String]) -> ChildRun {
    let program = program.to_path_buf();
    let args = args.to_vec();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut child = match std::process::Command::new(&program)
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return ChildRun {
                    ok: false,
                    stdout: String::new(),
                    error: Some(e.to_string()),
                    cpu_seconds: None,
                    max_rss_mb: None,
                }
            }
        };
        let mut so = child.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = so.read_to_string(&mut s);
            s
        });
        // wait4 gives this child's own CPU time and peak RSS
        let mut status: libc::c_int = 0;
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::wait4(child.id() as libc::pid_t, &mut status, 0, &mut ru) };
        let stdout = reader.join().unwrap_or_default();
        let exited_ok = r > 0 && libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0;
        let cpu = ru.ru_utime.tv_sec as f64
            + ru.ru_utime.tv_usec as f64 / 1e6
            + ru.ru_stime.tv_sec as f64
            + ru.ru_stime.tv_usec as f64 / 1e6;
        ChildRun {
            ok: exited_ok,
            error: (!exited_ok).then(|| format!("exit status {}", libc::WEXITSTATUS(status))),
            stdout,
            cpu_seconds: Some(cpu),
            max_rss_mb: Some(ru.ru_maxrss as f64 / 1024.0),
        }
    })
    .await
    .unwrap_or(ChildRun {
        ok: false,
        stdout: String::new(),
        error: Some("join".into()),
        cpu_seconds: None,
        max_rss_mb: None,
    })
}

#[cfg(not(unix))]
async fn run_child(program: &Path, args: &[String]) -> ChildRun {
    match tokio::process::Command::new(program)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
        .await
    {
        Ok(o) => ChildRun {
            ok: o.status.success(),
            error: (!o.status.success()).then(|| format!("exit status {}", o.status)),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            cpu_seconds: None,
            max_rss_mb: None,
        },
        Err(e) => ChildRun {
            ok: false,
            stdout: String::new(),
            error: Some(e.to_string()),
            cpu_seconds: None,
            max_rss_mb: None,
        },
    }
}

fn sha_file(p: &Path) -> Option<String> {
    velocity_engine::sha256_file(p).ok()
}

async fn server_bytes_sent(server: &str) -> Option<u64> {
    let txt = reqwest::get(format!("{server}/stats"))
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let v: serde_json::Value = serde_json::from_str(&txt).ok()?;
    v["bytes_sent"].as_u64()
}

/// One download by one tool; `k` distinguishes simultaneous copies.
struct Single {
    ok: bool,
    error: Option<String>,
    seconds: f64,
    cpu: Option<f64>,
    rss: Option<f64>,
    json: serde_json::Value,
}

async fn one_download(
    tool: &Tool,
    url: &str,
    dir: &Path,
    expected_sha: &str,
    interrupt_after_s: Option<f64>,
) -> Single {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let start = Instant::now();
    if let Some(secs) = interrupt_after_s {
        // first attempt is killed hard (no graceful shutdown), like a crash or a dropped session
        let (prog, args) = command_for(tool, url, dir, false);
        if let Ok(mut c) = tokio::process::Command::new(&prog)
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs_f64(secs)) => { let _ = c.kill().await; }
                _ = c.wait() => {}
            }
        }
    }
    let (prog, args) = command_for(tool, url, dir, interrupt_after_s.is_some());
    let run = run_child(&prog, &args).await;
    let mut seconds = start.elapsed().as_secs_f64();
    let json: serde_json::Value =
        serde_json::from_str(run.stdout.lines().last().unwrap_or("{}")).unwrap_or_default();
    let file = if run.ok {
        match tool {
            Tool::Velocity { .. } => json["path"].as_str().map(PathBuf::from),
            _ => Some(dir.join("out.bin")),
        }
    } else {
        None
    };
    if let (Tool::Chrome, Some(s)) = (tool, json["seconds"].as_f64()) {
        seconds = s; // in-page time: excludes browser start-up
    }
    let mut out = Single {
        ok: false,
        error: run.error.clone(),
        seconds,
        cpu: run.cpu_seconds,
        rss: run.max_rss_mb,
        json,
    };
    if matches!(tool, Tool::Chrome) {
        out.cpu = None; // a browser's process tree is not comparable
        out.rss = None;
    }
    match file {
        Some(f) if sha_file(&f).as_deref() == Some(expected_sha) => out.ok = true,
        Some(_) => out.error = Some("SHA-256 mismatch".into()),
        None => {
            if out.error.is_none() {
                out.error = Some("failed".into());
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    out
}

async fn run_trial(server: &str, p: &Profile, tool: &Tool, trial: usize, scratch: &Path) -> Trial {
    let copies = p.parallel.max(1);
    let mut t = Trial {
        profile: p.name.into(),
        tool: tool.label(),
        trial,
        size_bytes: p.size * copies as u64,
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
        transferred_ratio: None,
    };
    let sent0 = server_bytes_sent(server).await;
    let start = Instant::now();
    let jobs = (0..copies).map(|k| {
        let seed = 1000 + (trial * 10 + k) as u64; // fresh content each trial
        let url = format!(
            "{server}/file/{}?seed={seed}&{}",
            p.size,
            p.query.replace("{k}", &k.to_string())
        );
        let dir = scratch.join(format!("{}-{}-{trial}-{k}", p.name, tool.label()));
        let expected = velocity_fixtures::sha256(seed, p.size);
        let interrupt = p.interrupt_after_s;
        async move { one_download(tool, &url, &dir, &expected, interrupt).await }
    });
    let results = futures_util::future::join_all(jobs).await;
    t.seconds = if copies == 1 {
        results[0].seconds
    } else {
        start.elapsed().as_secs_f64()
    };
    t.ok = results.iter().all(|r| r.ok);
    t.integrity_ok = t.ok;
    t.error = results
        .iter()
        .find_map(|r| r.error.clone())
        .filter(|_| !t.ok);
    t.cpu_seconds = results.iter().map(|r| r.cpu).sum::<Option<f64>>();
    t.rss_mb = results.iter().filter_map(|r| r.rss).reduce(f64::max);
    let j = &results[0].json;
    match tool {
        Tool::Velocity { .. } => {
            t.peak_mbit_s = j["peak_mbit_s"].as_f64();
            t.ttfb_ms = j["ttfb_ms"].as_u64();
            t.connections = j["max_connections"].as_u64().map(|n| n as usize);
            t.retries = Some(
                results
                    .iter()
                    .filter_map(|r| r.json["retries"].as_u64())
                    .sum(),
            );
        }
        Tool::Aria2 { conns } => t.connections = Some(*conns),
        _ => t.connections = Some(1),
    }
    if let (Some(a), Some(b)) = (sent0, server_bytes_sent(server).await) {
        t.transferred_ratio = Some(b.saturating_sub(a) as f64 / t.size_bytes as f64);
    }
    if t.ok {
        t.avg_mbit_s = t.size_bytes as f64 * 8.0 / 1e6 / t.seconds;
    }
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
    median_rss_mb: Option<f64>,
    median_transferred_ratio: Option<f64>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

fn med(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(percentile(&v, 0.5))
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
                median_rss_mb: med(ok.iter().filter_map(|t| t.rss_mb).collect()),
                median_transferred_ratio: med(g
                    .iter()
                    .filter_map(|t| t.transferred_ratio)
                    .collect()),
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
    m.insert(
        "unavailable_tools",
        std::env::var("VELOCITY_BENCH_UNAVAILABLE").unwrap_or_default(),
    );
    for (k, cmd) in [
        ("curl", "curl"),
        ("wget", "wget"),
        ("aria2", "aria2c"),
        ("node", "node"),
    ] {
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
    // tools that are not installed are reported, never counted as failures
    let mut unavailable: Vec<String> = Vec::new();
    let profiles: Vec<Profile> = profiles
        .into_iter()
        .map(|mut p| {
            p.tools.retain(|t| {
                let ok = tool_available(t);
                if !ok && !unavailable.contains(&t.label()) {
                    unavailable.push(t.label());
                }
                ok
            });
            p
        })
        .filter(|p| !p.tools.is_empty())
        .collect();
    if !unavailable.is_empty() {
        eprintln!("unavailable tools (skipped): {}", unavailable.join(", "));
    }
    std::env::set_var("VELOCITY_BENCH_UNAVAILABLE", unavailable.join(","));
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
        eprintln!(
            "== {} ({} MiB, {} trials): {}",
            p.name,
            p.size / MB,
            trials,
            p.description
        );
        // warm-up (not recorded)
        let _ = run_trial(
            &args.server,
            &Profile {
                size: p.size.min(4 * MB),
                parallel: 1,
                interrupt_after_s: None,
                ..p.clone()
            },
            &p.tools[0],
            999,
            &args.scratch,
        )
        .await;
        #[allow(clippy::needless_range_loop)]
        for i in 0..trials {
            // rotate tool order each trial so no tool always runs first/last
            let n = p.tools.len();
            for k in 0..n {
                let tool = &p.tools[(k + i) % n];
                let t = run_trial(&args.server, p, tool, i, &args.scratch).await;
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
        md.push_str("| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
        for s in rows {
            md.push_str(&format!(
                "| {} | {} | {} | {:.2} | {:.2} | {:.3} | {:.1} | {} | {} | {} | {} | {} |\n",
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
                s.median_rss_mb
                    .map(|c| format!("{c:.0}"))
                    .unwrap_or("–".into()),
                s.median_connections
                    .map(|c| c.to_string())
                    .unwrap_or("–".into()),
                s.total_retries,
                s.median_transferred_ratio
                    .map(|c| format!("{c:.2}"))
                    .unwrap_or("–".into())
            ));
        }
    }
    std::fs::write(out.join("summary.md"), md)?;
    Ok(())
}
