mod service;
mod ui_server;

use daumhost_core::protocol::{DEFAULT_UI_PORT, DEFAULT_WORKER_PORT};
use daumhost_platform::NativePlatform;
use daumhost_transport::local_http::serve_local_http;
use daumhost_transport::via_proxy::run_via_proxy;
use service::DaemonApp;
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "daumhost_daemon=info,daumhost_transport=info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();

    if matches!(args.first().map(|s| s.as_str()), Some("--version" | "-V")) {
        println!("daumhostd {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.first().map(|s| s.as_str()) == Some("via") {
        let Some(url) = args.get(1) else {
            eprintln!("usage: daumhostd via http://<host>/<token>");
            std::process::exit(2);
        };
        if let Err(e) = run_via_proxy(url).await {
            eprintln!("via: {e}");
            std::process::exit(1);
        }
        return;
    }

    let worker_only = args.first().map(|s| s.as_str()) == Some("worker");
    let worker_port = parse_u16_flag(&args, "--port")
        .or_else(|| parse_u16_flag(&args, "--worker-port"))
        .or_else(|| env_u16("DAUMHOST_PORT"))
        .unwrap_or(DEFAULT_WORKER_PORT);
    let ui_port = parse_u16_flag(&args, "--ui-port")
        .or_else(|| env_u16("DAUMHOST_UI_PORT"))
        .unwrap_or(DEFAULT_UI_PORT);
    let root_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let data_dir = parse_path_flag(&args, "--data-dir")
        .or_else(|| env_path("DAUMHOST_DATA_DIR"))
        .unwrap_or_else(|| root_dir.join(".tools/remote"));
    let web_dist = parse_path_flag(&args, "--web-dist")
        .or_else(|| env_path("DAUMHOST_WEB_DIST"))
        .unwrap_or_else(|| root_dir.join("apps/web/dist"));

    let platform = Arc::new(NativePlatform::new());
    let app = DaemonApp::new(root_dir, data_dir, platform);

    if worker_only {
        tracing::info!("daumhostd worker listening on 127.0.0.1:{worker_port}");
        if let Err(e) = serve_local_http(worker_port, app.clone(), app.sessions.clone()).await {
            eprintln!("worker failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    app.start_telemetry_loop();
    app.start_tunnel(worker_port);
    app.start_relay(worker_port);
    app.note(
        "daumhost",
        &format!("daumhostd 已启动，任务服务 127.0.0.1:{worker_port}，窗口地址 http://127.0.0.1:{ui_port}"),
    );

    let worker_app = app.clone();
    let worker_sessions = app.sessions.clone();
    let worker_task = tokio::spawn(async move {
        if let Err(e) = serve_local_http(worker_port, worker_app, worker_sessions).await {
            tracing::error!("worker HTTP server exited: {e}");
        }
    });

    let ui_task = tokio::spawn(async move {
        if let Err(e) = ui_server::serve_ui(ui_port, app, web_dist).await {
            tracing::error!("UI HTTP server exited: {e}");
        }
    });

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            tracing::info!("received Ctrl-C, shutting down daumhostd");
        }
        _ = worker_task => {}
        _ = ui_task => {}
    }
}

fn parse_u16_flag(args: &[String], flag: &str) -> Option<u16> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .and_then(|w| w[1].parse::<u16>().ok())
}

fn parse_path_flag(args: &[String], flag: &str) -> Option<PathBuf> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| PathBuf::from(&w[1]))
}

fn env_u16(key: &str) -> Option<u16> {
    std::env::var(key).ok().and_then(|v| v.parse::<u16>().ok())
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
}
