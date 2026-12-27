//! Android shell. The Kotlin class `VelocityPlugin` does what only Android's
//! own API can do: unpack the bundled tools, keep the app alive while it
//! downloads, open files and receive links shared by other apps.

use crate::{start_logging, Core};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tauri::{
    plugin::{Builder as PluginBuilder, PluginHandle},
    AppHandle, Emitter, Manager, RunEvent, WebviewWindowBuilder, Wry,
};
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
            STATUS.lock().unwrap().notices.push(Notice { title, body });
        }
        if event == EV_CHANGED && payload["state"] == "completed" {
            if let Some(p) = payload["finalPath"].as_str() {
                // Make the file appear in the gallery and music apps. Tauri can call
                // Kotlin only while there is a window; the service needs none.
                STATUS.lock().unwrap_or_else(|e| e.into_inner()).files.push(p.to_string());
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

#[derive(Deserialize, Serialize)]
struct Shared {
    id: Option<i32>,
    url: Option<String>,
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// `MainActivity.sharedArrived()` in Kotlin. A page that is not ready yet asks
/// for the link by itself when it starts.
#[no_mangle]
pub extern "system" fn Java_com_velocity_downloader_MainActivity_sharedArrived<'a>(_env: jni::JNIEnv<'a>, _this: jni::objects::JObject<'a>) {
    if let Some(app) = APP.get() {
        let _ = app.emit("velocity://shared", json!({}));
    }
}

/// Commands that Android answers itself, or that must wait for the tools.
pub async fn before_dispatch(app: &AppHandle, cmd: &str, args: &Value) -> Option<Result<Value, AppError>> {
    match cmd {
        "window_theme" => {
            let r = app.state::<Native>().0.run_mobile_plugin_async::<Value>("setTheme", args.clone()).await;
            Some(r.map(|_| Value::Null).map_err(|e| AppError::new("io", e.to_string())))
        }
        "shared_url_done" => {
            let r = app.state::<Native>().0.run_mobile_plugin_async::<Value>("sharedDone", args.clone()).await;
            Some(r.map(|_| Value::Null).map_err(|e| AppError::new("io", e.to_string())))
        }
        "shared_url" => {
            let r = app.state::<Native>().0.run_mobile_plugin_async::<Shared>("getShared", ()).await;
            Some(r.map(|s| if s.url.is_some() { json!(s) } else { Value::Null }).map_err(|e| AppError::new("io", e.to_string())))
        }
        "media_probe" | "media_warm_up" | "add_media_download" | "add_media_batch" | "diagnostics" => {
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

/// What the foreground service shows. The service asks for it every second, so
/// it also works while the app has no window.
#[derive(Default, Serialize)]
struct Status {
    /// Progress line; empty when nothing is downloading.
    text: String,
    /// "Download complete" and similar, each handed over once.
    notices: Vec<Notice>,
    /// Finished files that Android's media library must know, each handed over once.
    files: Vec<String>,
}

#[derive(Serialize)]
struct Notice {
    title: String,
    body: String,
}

static STATUS: Mutex<Status> = Mutex::new(Status { text: String::new(), notices: Vec::new(), files: Vec::new() });

/// `DownloadService.poll()` in Kotlin.
#[no_mangle]
pub extern "system" fn Java_com_velocity_downloader_DownloadService_poll<'a>(env: jni::JNIEnv<'a>, _this: jni::objects::JObject<'a>) -> jni::objects::JString<'a> {
    let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    let json = serde_json::to_string(&*s).unwrap_or_default();
    s.notices.clear();
    s.files.clear();
    env.new_string(json).unwrap_or_default()
}

/// Run Android's foreground service while there is work. Without it the system
/// stops the app soon after the user leaves it.
async fn follow_queue(app: AppHandle, core: Arc<AppCore>) {
    let mut started = false;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(s) = core.dispatch("stats", Value::Null).await else { continue };
        let (active, queued) = (s["activeDownloads"].as_u64().unwrap_or(0), s["queued"].as_u64().unwrap_or(0));
        let busy = active + queued > 0;
        STATUS.lock().unwrap().text = if busy {
            let speed = s["totalSpeedBps"].as_f64().unwrap_or(0.0) / 1_048_576.0;
            let waiting = if queued > 0 { format!(", {queued} waiting") } else { String::new() };
            format!("{active} downloading{waiting} · {speed:.1} MB/s")
        } else {
            String::new()
        };
        if busy && !started {
            match app.state::<Native>().0.run_mobile_plugin_async::<Value>("startService", ()).await {
                Ok(_) => started = true,
                // Android refuses this while the app is in the background: try again.
                Err(e) => {
                    tracing::warn!(error = %e, "foreground service");
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
            }
        }
        started &= busy; // the service ends by itself when the text is empty
    }
}

pub fn run() {
    tauri::Builder::default()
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
            let _ = APP.set(handle.clone());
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
        .build(tauri::generate_context!())
        .expect("error while starting VELOCITY")
        .run(|app, event| match event {
            // Swiping the app away closes its window. Downloads go on, held by the
            // foreground service; an idle process is ended by Android when it wants.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            // Opened again after that: give the new activity its window.
            RunEvent::ActivityRequested { activity_id, .. } => {
                let window = &app.config().app.windows[0];
                let r = WebviewWindowBuilder::from_config(app, window).and_then(|b| b.activity_id(activity_id).build());
                if let Err(e) = r {
                    tracing::error!(error = %e, "could not open the window again");
                }
            }
            _ => {}
        });
}
