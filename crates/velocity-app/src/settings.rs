use serde::{Deserialize, Serialize};
use velocity_core::{ConcurrencyMode, DownloadOptions};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationProfile {
    /// Adaptive 2..16 connections.
    Balanced,
    /// Adaptive 4..32 connections, larger buffers.
    MaxSpeed,
    /// Fixed 2 connections; polite to servers and shared networks.
    Gentle,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub download_dir: String,
    pub max_concurrent_downloads: usize,
    pub max_connections_per_download: usize,
    pub max_connections_per_host: usize,
    pub max_connections_global: usize,
    pub profile: OptimizationProfile,
    pub write_buffer_kb: usize,
    pub retry_max_attempts: u32,
    pub notifications: bool,
    pub verify_sha256: bool,
    /// Allow LAN / localhost targets (off by default: SSRF protection).
    pub allow_private_network: bool,
    pub ytdlp_path: Option<String>,
    pub ffmpeg_path: Option<String>,
    pub concurrent_fragments: u32,
    pub theme: String,
    pub auto_resume_on_start: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let dir = if cfg!(target_os = "android") {
            // the shared Download folder: visible in every file manager
            std::path::PathBuf::from("/storage/emulated/0/Download/VELOCITY")
        } else {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                .unwrap_or_else(|| std::path::PathBuf::from("Downloads"))
        };
        Self {
            download_dir: dir.display().to_string(),
            max_concurrent_downloads: 3,
            max_connections_per_download: 16,
            max_connections_per_host: 16,
            max_connections_global: 64,
            profile: OptimizationProfile::Balanced,
            write_buffer_kb: 256,
            retry_max_attempts: 8,
            notifications: true,
            verify_sha256: false,
            allow_private_network: false,
            ytdlp_path: None,
            ffmpeg_path: None,
            concurrent_fragments: 4,
            theme: "dark".into(),
            auto_resume_on_start: false,
        }
    }
}

impl Settings {
    /// Clamp user input to sane bounds.
    pub fn normalized(mut self) -> Self {
        self.max_concurrent_downloads = self.max_concurrent_downloads.clamp(1, 20);
        self.max_connections_per_download = self.max_connections_per_download.clamp(1, 64);
        self.max_connections_per_host = self.max_connections_per_host.clamp(1, 64);
        self.max_connections_global = self.max_connections_global.clamp(1, 256);
        self.write_buffer_kb = self.write_buffer_kb.clamp(16, 8192);
        self.retry_max_attempts = self.retry_max_attempts.clamp(0, 50);
        self.concurrent_fragments = self.concurrent_fragments.clamp(1, 16);
        self
    }

    pub fn download_options(&self) -> DownloadOptions {
        let max = self.max_connections_per_download;
        let concurrency = match self.profile {
            OptimizationProfile::Balanced => ConcurrencyMode::Adaptive {
                min: 2.min(max),
                max,
            },
            OptimizationProfile::MaxSpeed => ConcurrencyMode::Adaptive {
                min: 4.min(max),
                max,
            },
            OptimizationProfile::Gentle => ConcurrencyMode::Fixed { n: 2.min(max) },
        };
        let mut o = DownloadOptions {
            concurrency,
            write_buffer_bytes: self.write_buffer_kb * 1024,
            compute_sha256: self.verify_sha256,
            ..Default::default()
        };
        o.retry.max_attempts = self.retry_max_attempts;
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults_and_values_are_clamped() {
        let s: Settings =
            serde_json::from_str(r#"{"maxConcurrentDownloads": 999, "profile": "gentle"}"#)
                .unwrap();
        let s = s.normalized();
        assert_eq!(s.max_concurrent_downloads, 20);
        assert_eq!(
            s.download_options().concurrency,
            ConcurrencyMode::Fixed { n: 2 }
        );
        assert!(!s.allow_private_network);
    }
}
