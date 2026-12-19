//! Tauri shell. All product logic lives in `velocity-app`; this file only
//! wires windows, tray, notifications, logging and the single IPC command.

use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_notification::NotificationExt;
use velocity_app::{AppCore, AppError, EventSink, EV_NOTIFY};

struct TauriSink {
    app: AppHandle,
}

impl EventSink for TauriSink {
    fn emit(&self, event: &str, payload: Value) {
        if event == EV_NOTIFY {
            let title = payload["title"].as_str().unwrap_or("VELOCITY").to_string();
            let body = payload["body"].as_str().unwrap_or("").to_string();
            let _ = self.app.notification().builder().title(title).body(body).show();
        }
        let _ = self.app.emit(event, payload);
    }
}

struct Core(Arc<AppCore>);
struct Quitting(AtomicBool);

/// The single IPC entry point. `cmd` names a command of the core dispatch
/// table; `args` is validated by serde inside the core.
#[tauri::command]
async fn velocity(cmd: String, args: Value, core: State<'_, Core>) -> Result<Value, AppError> {
    core.0.dispatch(&cmd, args).await
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(Quitting(AtomicBool::new(false)))
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            let log_dir = app.path().app_log_dir()?;
            std::fs::create_dir_all(&log_dir)?;
            let file = tracing_appender::rolling::never(&log_dir, "velocity.log");
            let (writer, guard) = tracing_appender::non_blocking(file);
            // keep the guard alive for the whole process
            Box::leak(Box::new(guard));
            let _ = tracing_subscriber::fmt()
                .with_env_filter(std::env::var("VELOCITY_LOG").unwrap_or_else(|_| "info,velocity=debug".into()))
                .with_ansi(false)
                .with_writer(writer)
                .try_init();
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "VELOCITY starting");

            // sidecars (yt-dlp, ffmpeg) are placed next to the executable by the bundler
            let sidecar_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let core = AppCore::new(data_dir, sidecar_dir, Some(log_dir.join("velocity.log")), Arc::new(TauriSink { app: handle.clone() }))
                .map_err(|e| Box::new(std::io::Error::other(e.message)) as Box<dyn std::error::Error>)?;
            tauri::async_runtime::block_on(async { core.start_background() });
            app.manage(Core(core));

            let show = MenuItem::with_id(app, "show", "Open VELOCITY", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause_all", "Pause all", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &pause, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("VELOCITY")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show_main(app),
                    "pause_all" => {
                        let core = app.state::<Core>().0.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = core.dispatch("pause_all", Value::Null).await;
                        });
                    }
                    "quit" => {
                        app.state::<Quitting>().0.store(true, Ordering::SeqCst);
                        let core = app.state::<Core>().0.clone();
                        let app = app.clone();
                        // pause running transfers so they checkpoint cleanly, then exit
                        tauri::async_runtime::spawn(async move {
                            let _ = core.dispatch("pause_all", Value::Null).await;
                            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                            app.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = e {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.state::<Quitting>().0.load(Ordering::SeqCst) {
                    return;
                }
                let core = app.state::<Core>().0.clone();
                let busy = core.list_downloads().map(|l| l.iter().any(|d| d.record.state.is_active())).unwrap_or(false);
                if busy {
                    // keep transfers running in the tray instead of killing them
                    api.prevent_close();
                    let _ = window.hide();
                    let _ = app.notification().builder().title("VELOCITY is still downloading").body("Downloads continue in the background. Use the tray icon to reopen or quit.").show();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![velocity])
        .run(tauri::generate_context!())
        .expect("error while running VELOCITY");
}
