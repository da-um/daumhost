#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WindowEvent};

const EXIT_CODE_RESTART: i32 = 42;

struct DaemonSupervisor {
    child: Arc<Mutex<Option<Child>>>,
    shutting_down: Arc<AtomicBool>,
}

fn daemon_ui_port() -> u16 {
    std::env::var("DAUMHOST_UI_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7799)
}

fn daemon_ui_url() -> String {
    format!("http://127.0.0.1:{}", daemon_ui_port())
}

fn daemon_is_listening(port: u16) -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(150)).is_ok()
}

fn wait_for_daemon(port: u16, attempts: usize) -> bool {
    for _ in 0..attempts {
        if daemon_is_listening(port) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn resolve_daemon_binary() -> PathBuf {
    if let Ok(explicit) = std::env::var("DAUMHOST_DAEMON_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.exists() {
            return p;
        }
    }
    let exe_name = if cfg!(windows) {
        "daumhostd.exe"
    } else {
        "daumhostd"
    };
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let candidates = [
                dir.join(exe_name),
                dir.join("resources").join(exe_name),
                dir.join("../lib/daumhost").join(exe_name),
            ];
            for c in candidates {
                if c.exists() {
                    return c;
                }
            }
        }
    }
    PathBuf::from(exe_name)
}

fn spawn_daemon_process(port: u16) -> Option<Child> {
    let bin = resolve_daemon_binary();
    let child = Command::new(&bin)
        .env("DAUMHOST_SUPERVISED", "1")
        .spawn()
        .ok()?;
    wait_for_daemon(port, 40);
    Some(child)
}

fn spawn_local_daemon_if_needed() -> Option<Child> {
    let port = daemon_ui_port();
    if daemon_is_listening(port) {
        return None;
    }
    spawn_daemon_process(port)
}

fn main() {
    let child_arc = Arc::new(Mutex::new(spawn_local_daemon_if_needed()));
    let shutting_down = Arc::new(AtomicBool::new(false));
    let ui_url = daemon_ui_url();

    let sup_child = child_arc.clone();
    let sup_stop = shutting_down.clone();

    tauri::Builder::default()
        .manage(DaemonSupervisor {
            child: child_arc.clone(),
            shutting_down: shutting_down.clone(),
        })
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
                        if let Some(state) = app.try_state::<DaemonSupervisor>() {
                            state.shutting_down.store(true, Ordering::SeqCst);
                            if let Ok(mut guard) = state.child.lock() {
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

            // Supervise daemon child: if daumhostd exits with code 42 after applying an update,
            // respawn the updated binary and reload the WebView automatically.
            let handle = app.handle().clone();
            let reload_url = ui_url.clone();
            std::thread::spawn(move || {
                let port = daemon_ui_port();
                loop {
                    std::thread::sleep(Duration::from_millis(400));
                    if sup_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let restart_needed = {
                        let mut guard = match sup_child.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        match guard.as_mut() {
                            Some(child) => match child.try_wait() {
                                Ok(Some(status)) => {
                                    *guard = None;
                                    status.code() == Some(EXIT_CODE_RESTART)
                                }
                                _ => false,
                            },
                            None => false,
                        }
                    };
                    if restart_needed && !sup_stop.load(Ordering::SeqCst) {
                        if let Some(new_child) = spawn_daemon_process(port) {
                            if let Ok(mut guard) = sup_child.lock() {
                                *guard = Some(new_child);
                            }
                            if let Some(win) = handle.get_webview_window("main") {
                                if let Ok(parsed) = reload_url.parse() {
                                    let _ = win.navigate(parsed);
                                }
                            }
                        }
                    }
                }
            });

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
