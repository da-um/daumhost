#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WindowEvent};

struct DaemonChild(Mutex<Option<Child>>);

fn daemon_ui_url() -> String {
    let port = std::env::var("DAUMHOST_UI_PORT").unwrap_or_else(|_| "7799".into());
    format!("http://127.0.0.1:{port}")
}

fn daemon_is_listening(port: u16) -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(150)).is_ok()
}

fn spawn_local_daemon() -> Option<Child> {
    let port: u16 = std::env::var("DAUMHOST_UI_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7799);
    if daemon_is_listening(port) {
        return None;
    }

    let exe_name = if cfg!(windows) {
        "daumhostd.exe"
    } else {
        "daumhostd"
    };
    let candidate = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exe_name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| exe_name.into());

    let child = Command::new(candidate).spawn().ok()?;
    for _ in 0..30 {
        if daemon_is_listening(port) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Some(child)
}

fn main() {
    let child = spawn_local_daemon();
    let ui_url = daemon_ui_url();

    tauri::Builder::default()
        .manage(DaemonChild(Mutex::new(child)))
        .setup(move |app| {
            let open_item = MenuItem::with_id(app, "open", "打开 Daumhost", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            let mut tray = TrayIconBuilder::new().menu(&menu).on_menu_event(|app, event| {
                match event.id.as_ref() {
                    "open" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        if let Some(state) = app.try_state::<DaemonChild>() {
                            if let Ok(mut guard) = state.0.lock() {
                                if let Some(mut c) = guard.take() {
                                    let _ = c.kill();
                                }
                            }
                        }
                        app.exit(0);
                    }
                    _ => {}
                }
            });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            let _ = tray.build(app);

            if let Some(win) = app.get_webview_window("main") {
                if let Ok(parsed) = ui_url.parse() {
                    let _ = win.navigate(parsed);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Daumhost desktop application");
}
