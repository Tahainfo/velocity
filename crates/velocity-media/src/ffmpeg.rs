//! FFmpeg / FFprobe wrapper. Stream copy (remux) only — VELOCITY never
//! re-encodes unless a future explicit "convert" feature asks for it.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum FfmpegError {
    #[error("ffmpeg/ffprobe not found")]
    NotInstalled,
    #[error("ffmpeg failed: {0}")]
    Failed(String),
    #[error("output verification failed: {0}")]
    Verify(String),
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StreamInfo {
    pub codec_type: String,
    pub codec_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MediaProbe {
    pub format_name: String,
    pub duration_secs: Option<f64>,
    pub streams: Vec<StreamInfo>,
}

impl MediaProbe {
    pub fn has(&self, kind: &str) -> bool {
        self.streams.iter().any(|s| s.codec_type == kind)
    }
}

#[derive(Debug, Clone)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn cmd(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    crate::apply_tool_env(&mut c);
    c.kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    c
}

/// Containers that can hold these codecs without re-encoding.
pub fn choose_container(vcodec: Option<&str>, acodec: Option<&str>) -> &'static str {
    let v_mp4 = vcodec.is_none_or(|v| {
        ["h264", "hevc", "av1", "mpeg4"]
            .iter()
            .any(|c| v.starts_with(c))
    });
    let a_mp4 = acodec.is_none_or(|a| {
        ["aac", "mp3", "ac3", "eac3", "alac", "opus", "flac"]
            .iter()
            .any(|c| a.starts_with(c))
    });
    let v_webm =
        vcodec.is_none_or(|v| v.starts_with("vp8") || v.starts_with("vp9") || v.starts_with("av1"));
    let a_webm = acodec.is_none_or(|a| a.starts_with("opus") || a.starts_with("vorbis"));
    if v_mp4 && a_mp4 {
        "mp4"
    } else if v_webm && a_webm {
        "webm"
    } else {
        "mkv"
    }
}

impl Ffmpeg {
    pub fn discover(sidecar_dir: Option<&Path>) -> Result<Self, FfmpegError> {
        let ffmpeg = crate::discover_binary("ffmpeg", None, "VELOCITY_FFMPEG", sidecar_dir)
            .ok_or(FfmpegError::NotInstalled)?;
        let ffprobe = crate::discover_binary("ffprobe", None, "VELOCITY_FFPROBE", sidecar_dir)
            .or_else(|| {
                ffmpeg
                    .parent()
                    .map(|d| {
                        d.join(if cfg!(windows) {
                            "ffprobe.exe"
                        } else {
                            "ffprobe"
                        })
                    })
                    .filter(|p| p.is_file())
            })
            .ok_or(FfmpegError::NotInstalled)?;
        Ok(Self { ffmpeg, ffprobe })
    }

    pub async fn version(&self) -> Result<String, FfmpegError> {
        let out = cmd(&self.ffmpeg)
            .arg("-version")
            .output()
            .await
            .map_err(|_| FfmpegError::NotInstalled)?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_string())
    }

    pub async fn probe(&self, file: &Path) -> Result<MediaProbe, FfmpegError> {
        let out = cmd(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
                "--",
            ])
            .arg(file)
            .output()
            .await
            .map_err(|_| FfmpegError::NotInstalled)?;
        if !out.status.success() {
            return Err(FfmpegError::Verify(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        let v: serde_json::Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| FfmpegError::Verify(format!("ffprobe json: {e}")))?;
        let streams = v["streams"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|s| StreamInfo {
                        codec_type: s["codec_type"].as_str().unwrap_or("").to_string(),
                        codec_name: s["codec_name"].as_str().map(str::to_string),
                        width: s["width"].as_u64().map(|x| x as u32),
                        height: s["height"].as_u64().map(|x| x as u32),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(MediaProbe {
            format_name: v["format"]["format_name"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            duration_secs: v["format"]["duration"]
                .as_str()
                .and_then(|d| d.parse().ok()),
            streams,
        })
    }

    async fn run(&self, args: &[&std::ffi::OsStr]) -> Result<(), FfmpegError> {
        let out = cmd(&self.ffmpeg)
            .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"])
            .args(args)
            .output()
            .await
            .map_err(|_| FfmpegError::NotInstalled)?;
        if !out.status.success() {
            return Err(FfmpegError::Failed(
                String::from_utf8_lossy(&out.stderr)
                    .trim()
                    .chars()
                    .take(2000)
                    .collect(),
            ));
        }
        Ok(())
    }

    /// Write to `<out>.tmp.<ext>` then rename, so an interrupted ffmpeg never
    /// leaves a truncated file at the final name.
    fn tmp_for(out: &Path) -> PathBuf {
        let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("mkv");
        out.with_extension(format!("velocity-tmp.{ext}"))
    }

    /// Merge separate video and audio files (stream copy).
    pub async fn merge(
        &self,
        video: &Path,
        audio: &Path,
        out: &Path,
    ) -> Result<MediaProbe, FfmpegError> {
        let tmp = Self::tmp_for(out);
        let r = self
            .run(&[
                "-i".as_ref(),
                video.as_os_str(),
                "-i".as_ref(),
                audio.as_os_str(),
                "-map".as_ref(),
                "0:v:0".as_ref(),
                "-map".as_ref(),
                "1:a:0".as_ref(),
                "-c".as_ref(),
                "copy".as_ref(),
                tmp.as_os_str(),
            ])
            .await;
        self.finish(r, &tmp, out, true, true).await
    }

    /// Change container without re-encoding (e.g. TS → MP4).
    pub async fn remux(&self, input: &Path, out: &Path) -> Result<MediaProbe, FfmpegError> {
        let tmp = Self::tmp_for(out);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "-i".as_ref(),
            input.as_os_str(),
            "-map".as_ref(),
            "0".as_ref(),
            "-c".as_ref(),
            "copy".as_ref(),
        ];
        if out.extension().is_some_and(|e| e == "mp4") {
            // (ffmpeg's mp4 muxer inserts aac_adtstoasc automatically for TS input)
            let extra: [&std::ffi::OsStr; 2] = ["-movflags".as_ref(), "+faststart".as_ref()];
            args.extend(extra);
        }
        args.push(tmp.as_os_str());
        let r = self.run(&args).await;
        self.finish(r, &tmp, out, false, false).await
    }

    async fn finish(
        &self,
        r: Result<(), FfmpegError>,
        tmp: &Path,
        out: &Path,
        need_v: bool,
        need_a: bool,
    ) -> Result<MediaProbe, FfmpegError> {
        if let Err(e) = r {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        let probe = match self.probe(tmp).await {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_file(tmp);
                return Err(e);
            }
        };
        if (need_v && !probe.has("video"))
            || (need_a && !probe.has("audio"))
            || probe.streams.is_empty()
        {
            let _ = std::fs::remove_file(tmp);
            return Err(FfmpegError::Verify(format!(
                "output is missing streams: {:?}",
                probe.streams
            )));
        }
        std::fs::rename(tmp, out)?;
        Ok(probe)
    }

    /// Generate a synthetic test clip (used by tests and the benchmark lab).
    pub async fn generate_test_clip(
        &self,
        out: &Path,
        secs: u32,
        with_audio: bool,
        video: bool,
    ) -> Result<(), FfmpegError> {
        let d = secs.to_string();
        let mut a: Vec<String> = vec![];
        if video {
            a.extend(
                [
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("testsrc=size=320x240:rate=25:duration={d}"),
                ]
                .map(String::from),
            );
        }
        if with_audio {
            a.extend(
                [
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency=440:duration={d}"),
                ]
                .map(String::from),
            );
        }
        if video {
            a.extend(
                [
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                    "-g",
                    "25",
                ]
                .map(String::from),
            );
        }
        if with_audio {
            a.extend(["-c:a", "aac", "-b:a", "64k"].map(String::from));
        }
        a.push(out.display().to_string());
        let os: Vec<&std::ffi::OsStr> = a.iter().map(|s| s.as_ref()).collect();
        self.run(&os).await
    }

    /// Package a clip as an HLS VOD (MPEG-TS segments).
    pub async fn make_hls(
        &self,
        input: &Path,
        dir: &Path,
        seg_secs: u32,
    ) -> Result<PathBuf, FfmpegError> {
        std::fs::create_dir_all(dir)?;
        let playlist = dir.join("index.m3u8");
        let seg = dir.join("seg_%03d.ts");
        let t = seg_secs.to_string();
        self.run(&[
            "-i".as_ref(),
            input.as_os_str(),
            "-c".as_ref(),
            "copy".as_ref(),
            "-f".as_ref(),
            "hls".as_ref(),
            "-hls_time".as_ref(),
            t.as_ref(),
            "-hls_playlist_type".as_ref(),
            "vod".as_ref(),
            "-hls_segment_filename".as_ref(),
            seg.as_os_str(),
            playlist.as_os_str(),
        ])
        .await?;
        Ok(playlist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers() {
        assert_eq!(choose_container(Some("h264"), Some("aac")), "mp4");
        assert_eq!(choose_container(Some("vp9"), Some("opus")), "webm");
        assert_eq!(choose_container(Some("vp9"), Some("aac")), "mkv");
        assert_eq!(choose_container(None, Some("aac")), "mp4");
    }

    #[tokio::test]
    async fn merge_and_remux_real_files() {
        let Ok(f) = Ffmpeg::discover(None) else {
            eprintln!("SKIP: ffmpeg not installed");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let v = d.path().join("v.mp4");
        let a = d.path().join("a.m4a");
        f.generate_test_clip(&v, 2, false, true).await.unwrap();
        f.generate_test_clip(&a, 2, true, false).await.unwrap();
        let out = d.path().join("merged.mp4");
        let p = f.merge(&v, &a, &out).await.unwrap();
        assert!(p.has("video") && p.has("audio"));
        assert!((p.duration_secs.unwrap() - 2.0).abs() < 0.3);
        let mkv = d.path().join("remuxed.mkv");
        let p2 = f.remux(&out, &mkv).await.unwrap();
        assert!(p2.format_name.contains("matroska"));
        // a broken input must not produce an output file
        std::fs::write(d.path().join("junk.mp4"), b"not a video").unwrap();
        let bad = d.path().join("bad.mkv");
        assert!(f.remux(&d.path().join("junk.mp4"), &bad).await.is_err());
        assert!(!bad.exists());
        assert!(std::fs::read_dir(d.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("velocity-tmp")));
    }
}
