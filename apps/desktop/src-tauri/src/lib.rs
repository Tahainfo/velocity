//! Tauri shell. All product logic lives in `velocity-app`; this crate only
//! wires the platform to it: windows and tray on the desktop, the foreground
//! service and bundled tools on Android.

use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::State;
use velocity_app::{AppCore, AppError};

#[cfg(target_os = "android")]
mod android;
#[cfg(desktop)]
mod desktop;

struct Core(Arc<AppCore>);

/// The single IPC entry point. `cmd` names a command of the core dispatch
/// table; `args` is validated by serde inside the core.
#[tauri::command]
async fn velocity(app: tauri::AppHandle, cmd: String, args: Value, core: State<'_, Core>) -> Result<Value, AppError> {
    #[cfg(target_os = "android")]
    if let Some(r) = android::before_dispatch(&app, &cmd, &args).await {
        return r;
    }
    #[cfg(desktop)]
    if cmd == "window_theme" {
        desktop::set_theme(&app, args["theme"].as_str().unwrap_or_default());
        return Ok(Value::Null);
    }
    core.0.dispatch(&cmd, args).await
}

/// Log to `velocity.log` in `dir` and return that path.
fn start_logging(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let (writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::never(dir, "velocity.log"));
    // keep the guard alive for the whole process
    Box::leak(Box::new(guard));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(std::env::var("VELOCITY_LOG").unwrap_or_else(|_| "info,velocity=debug".into()))
        .with_ansi(false)
        .with_writer(writer)
        .try_init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "VELOCITY starting");
    Ok(dir.join("velocity.log"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "android")]
    android::run();
    #[cfg(desktop)]
    desktop::run();
}
