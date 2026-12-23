//! Media processing: FFmpeg/FFprobe wrappers and a native HLS downloader.

pub mod ffmpeg;
pub mod hls;

pub use ffmpeg::{Ffmpeg, MediaProbe};
pub use hls::{HlsDownloader, HlsError, HlsProgress};

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

static TOOL_ENV: RwLock<Vec<(OsString, OsString)>> = RwLock::new(Vec::new());

/// Environment for yt-dlp and FFmpeg processes. Android needs it: the tools
/// there load their libraries from the app's private folder.
pub fn set_tool_env(vars: Vec<(OsString, OsString)>) {
    *TOOL_ENV.write().unwrap() = vars;
}

pub fn apply_tool_env(cmd: &mut tokio::process::Command) {
    cmd.envs(TOOL_ENV.read().unwrap().iter().cloned());
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// Locate an executable: explicit path → env var → sidecar dir → PATH.
pub fn discover_binary(
    base: &str,
    explicit: Option<&Path>,
    env_var: &str,
    sidecar_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = explicit.filter(|p| p.is_file()) {
        return Some(p.to_path_buf());
    }
    if let Some(p) = std::env::var_os(env_var)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let name = exe_name(base);
    if let Some(d) = sidecar_dir {
        let p = d.join(&name);
        if p.is_file() {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(&name))
            .find(|p| p.is_file())
    })
}
