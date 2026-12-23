//! Android shell. The Kotlin class `VelocityPlugin` does what only Android's
//! own API can do: unpack the bundled tools, keep the app alive while it
//! downloads, open files and receive links shared by other apps.

use crate::{start_logging, Core};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};
use tauri::{
    plugin::{Builder as PluginBuilder, PluginHandle},
    AppHandle, Emitter, Manager, Wry,
};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::watch;
use velocity_app::{AppCore, AppError, EventSink, EV_CHANGED, EV_NOTIFY};

struct Native(PluginHandle<Wry>);
/// Turns true once yt-dlp and FFmpeg are unpacked (or could not be).
struct ToolsReady(watch::Receiver<bool>);

struct AndroidSink {
    app: AppHandle,
}

impl EventSink for AndroidSink {
    fn emit(&self, event: &str, payload: Value) {
        if event == EV_NOTIFY {
            let title = payload["title"].as_str().unwrap_or("VELOCITY").to_string();
            let body = payload["body"].as_str().unwrap_or("").to_string();
            let _ = self.app.notification().builder().title(title).body(body).show();
        }
        if event == EV_CHANGED && payload["state"] == "completed" {
            if let Some(p) = payload["finalPath"].as_str() {
                // make the file appear in the gallery and music apps
                call(&self.app, "scan", json!({ "path": p }));
            }
        }
        let _ = self.app.emit(event, payload);
    }

    fn open(&self, path: &Path, reveal: bool) -> Option<Result<(), String>> {
        let args = json!({ "path": path.display().to_string(), "folder": reveal || !path.is_file() });
        Some(self.app.state::<Native>().0.run_mobile_plugin::<Value>("open", args).map(|_| ()).map_err(|e| e.to_string()))
    }
}

/// Call the Kotlin side without waiting for its answer.
fn call(app: &AppHandle, command: &'static str, args: Value) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = app.state::<Native>().0.run_mobile_plugin_async::<Value>(command, args).await {
            tracing::warn!(command, error = %e, "Android call failed");
        }
    });
}

#[derive(Deserialize)]
struct Shared {
    url: Option<String>,
}

/// Commands that Android answers itself, or that must wait for the tools.
pub async fn before_dispatch(app: &AppHandle, cmd: &str) -> Option<Result<Value, AppError>> {
    match cmd {
        "take_shared_url" => {
            let r = app.state::<Native>().0.run_mobile_plugin_async::<Shared>("takeShared", ()).await;
            Some(r.map(|s| json!(s.url)).map_err(|e| AppError::new("io", e.to_string())))
        }
        "media_probe" | "add_media_download" | "add_media_batch" | "diagnostics" => {
            let mut ready = app.state::<ToolsReady>().0.clone();
            let _ = ready.wait_for(|r| *r).await;
            None
        }
        _ => None,
    }
}

#[derive(Deserialize)]
struct Prepared {
    env: HashMap<String, String>,
}

async fn prepare_tools(app: &AppHandle, dir: String) {
    let started = std::time::Instant::now();
    match app.state::<Native>().0.run_mobile_plugin_async::<Prepared>("prepare", json!({ "dir": dir })).await {
        Ok(p) => {
            velocity_media::set_tool_env(p.env.into_iter().map(|(k, v)| (k.into(), v.into())).collect());
            tracing::info!(ms = started.elapsed().as_millis() as u64, "tools ready");
        }
        Err(e) => tracing::error!(error = %e, "yt-dlp and FFmpeg could not be prepared"),
    }
}

/// Keep Android's foreground service in step with the queue. Without it the
/// system stops the app's work soon after the user leaves it.
async fn follow_queue(app: AppHandle, core: Arc<AppCore>) {
    let mut shown: Option<String> = None;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(s) = core.dispatch("stats", Value::Null).await else { continue };
        let (active, queued) = (s["activeDownloads"].as_u64().unwrap_or(0), s["queued"].as_u64().unwrap_or(0));
        let now = (active + queued > 0).then(|| {
            let speed = s["totalSpeedBps"].as_f64().unwrap_or(0.0) / 1_048_576.0;
            let waiting = if queued > 0 { format!(", {queued} waiting") } else { String::new() };
            format!("{active} downloading{waiting} · {speed:.1} MB/s")
        });
        if now != shown {
            let args = json!({ "active": now.is_some(), "text": now.clone().unwrap_or_default() });
            match app.state::<Native>().0.run_mobile_plugin_async::<Value>("service", args).await {
                Ok(_) => shown = now,
                // Refused while the app is in the background: tried again until it is allowed.
                Err(e) => {
                    tracing::warn!(error = %e, "foreground service");
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
            }
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(
            PluginBuilder::<Wry>::new("velocity-android")
                .setup(|app, api| {
                    app.manage(Native(api.register_android_plugin("com.velocity.downloader", "VelocityPlugin")?));
                    Ok(())
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            let log = start_logging(&app.path().app_log_dir()?)?;
            let tools = data_dir.join("tools");
            let core = AppCore::new(data_dir, Some(tools.clone()), Some(log), Arc::new(AndroidSink { app: handle.clone() }))
                .map_err(|e| Box::new(std::io::Error::other(e.message)) as Box<dyn std::error::Error>)?;
            app.manage(Core(core.clone()));
            let (tx, rx) = watch::channel(false);
            app.manage(ToolsReady(rx.clone()));

            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                prepare_tools(&h, tools.display().to_string()).await;
                let _ = tx.send(true);
            });
            tauri::async_runtime::spawn(async move {
                // Unpacking takes a few seconds after an install or update, and
                // almost nothing later. File downloads do not need the tools.
                let mut ready = rx;
                let _ = tokio::time::timeout(Duration::from_secs(2), ready.wait_for(|r| *r)).await;
                core.start_background();
                follow_queue(handle, core).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![crate::velocity])
        .run(tauri::generate_context!())
        .expect("error while running VELOCITY");
}
