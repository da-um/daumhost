use async_trait::async_trait;
use base64::Engine;
use daumhost_core::config::RelayConfig;
use daumhost_core::device::DeviceIdentity;
use daumhost_core::error::{CoreError, CoreResult};
use daumhost_core::session::ControlService;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportStatus {
    pub kind: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayPeer {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub role: String,
    pub pubkey: String,
    pub fingerprint: String,
    pub online: bool,
    pub connected_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RelayFrame {
    #[serde(rename = "type")]
    pub frame_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pubkey: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub headers: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_b64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_b64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<RelayPeer>,
}

#[derive(Debug, Clone)]
pub enum RelayEvent {
    StateChanged(TransportStatus),
    PeersUpdated(Vec<RelayPeer>),
    Log { kind: String, text: String },
}

/// Extension point for alternative transports (Go Relay, future Daumsg messaging bus, QUIC, WebSocket).
#[async_trait]
pub trait TransportAdapter: Send + Sync {
    fn kind(&self) -> &'static str;
    fn status(&self) -> TransportStatus;
    async fn start(&self, service: Arc<dyn ControlService>) -> CoreResult<()>;
    async fn stop(&self);
}

struct ActiveSender {
    tx: mpsc::UnboundedSender<RelayFrame>,
    pending_ping: Arc<Mutex<HashMap<String, oneshot::Sender<i64>>>>,
    pending_peers: Arc<Mutex<HashMap<String, oneshot::Sender<Vec<RelayPeer>>>>>,
}

/// Persistent bidirectional relay supervisor connecting a local device daemon to a cloud
/// `daumhost-bridge` (`Upgrade: daumhost-relay`) with Ed25519 challenge-response auth.
#[derive(Clone)]
pub struct RelaySupervisor {
    status: Arc<RwLock<TransportStatus>>,
    peers: Arc<RwLock<Vec<RelayPeer>>>,
    cfg_tx: watch::Sender<(RelayConfig, bool, u64)>,
    active: Arc<RwLock<Option<ActiveSender>>>,
}

impl RelaySupervisor {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        worker_port: u16,
        device_id: String,
        device_name: String,
        platform: String,
        identity: DeviceIdentity,
        initial_cfg: RelayConfig,
        paused: bool,
        events: mpsc::UnboundedSender<RelayEvent>,
    ) -> Self {
        let init_status = TransportStatus {
            kind: "relay".into(),
            state: if initial_cfg.enabled && !paused {
                "connecting".into()
            } else {
                "off".into()
            },
            endpoint: if initial_cfg.url.is_empty() {
                None
            } else {
                Some(initial_cfg.url.clone())
            },
            message: None,
        };
        let status = Arc::new(RwLock::new(init_status));
        let peers = Arc::new(RwLock::new(Vec::new()));
        let active: Arc<RwLock<Option<ActiveSender>>> = Arc::new(RwLock::new(None));
        let (cfg_tx, cfg_rx) = watch::channel((initial_cfg, paused, 0u64));

        let st_clone = status.clone();
        let peers_clone = peers.clone();
        let active_clone = active.clone();
        tokio::spawn(async move {
            run_relay_loop(
                worker_port,
                device_id,
                device_name,
                platform,
                identity,
                cfg_rx,
                st_clone,
                peers_clone,
                active_clone,
                events,
            )
            .await;
        });

        Self {
            status,
            peers,
            cfg_tx,
            active,
        }
    }

    pub fn status(&self) -> TransportStatus {
        self.status.read().unwrap().clone()
    }

    pub fn peers(&self) -> Vec<RelayPeer> {
        self.peers.read().unwrap().clone()
    }

    pub fn reconfigure(&self, cfg: RelayConfig, paused: bool) {
        let gen = self.cfg_tx.borrow().2 + 1;
        let _ = self.cfg_tx.send((cfg, paused, gen));
    }

    pub fn reconnect(&self) {
        let (cfg, paused, gen) = self.cfg_tx.borrow().clone();
        let _ = self.cfg_tx.send((cfg, paused, gen + 1));
    }

    pub fn stop(&self) {
        let (mut cfg, _, gen) = self.cfg_tx.borrow().clone();
        cfg.enabled = false;
        let _ = self.cfg_tx.send((cfg, true, gen + 1));
    }

    /// Bidirectional Device -> Cloud ping over the live authenticated relay tunnel.
    pub async fn ping_cloud(&self) -> CoreResult<i64> {
        let sender = self
            .active
            .read()
            .unwrap()
            .as_ref()
            .map(|a| (a.tx.clone(), a.pending_ping.clone()))
            .ok_or_else(|| CoreError::Internal("relay tunnel is not connected".into()))?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let (tx, rx) = oneshot::channel();
        sender.1.lock().unwrap().insert(id.clone(), tx);
        sender
            .0
            .send(RelayFrame {
                frame_type: "ping".into(),
                id: Some(id.clone()),
                ..Default::default()
            })
            .map_err(|_| CoreError::Internal("relay write channel closed".into()))?;
        tokio::time::timeout(Duration::from_secs(10), rx)
            .await
            .map_err(|_| CoreError::Internal("relay ping timed out".into()))?
            .map_err(|_| CoreError::Internal("relay disconnected during ping".into()))
    }

    /// Bidirectional Device -> Cloud query for all authenticated peer devices.
    pub async fn fetch_peers(&self) -> CoreResult<Vec<RelayPeer>> {
        let sender = self
            .active
            .read()
            .unwrap()
            .as_ref()
            .map(|a| (a.tx.clone(), a.pending_peers.clone()))
            .ok_or_else(|| CoreError::Internal("relay tunnel is not connected".into()))?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let (tx, rx) = oneshot::channel();
        sender.1.lock().unwrap().insert(id.clone(), tx);
        sender
            .0
            .send(RelayFrame {
                frame_type: "list_devices".into(),
                id: Some(id),
                ..Default::default()
            })
            .map_err(|_| CoreError::Internal("relay write channel closed".into()))?;
        tokio::time::timeout(Duration::from_secs(10), rx)
            .await
            .map_err(|_| CoreError::Internal("relay list_devices timed out".into()))?
            .map_err(|_| CoreError::Internal("relay disconnected".into()))
    }
}

fn parse_relay_url(raw_url: &str, token: &str) -> CoreResult<(String, u16, String)> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.starts_with("https://") || trimmed.starts_with("wss://") {
        return Err(CoreError::InvalidInput(
            "direct TLS relay URL is not supported yet; terminate TLS at a local proxy or SSH tunnel and connect via http://".into(),
        ));
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("ws://"))
        .unwrap_or(trimmed);
    let default_port = 80;
    let (host_port, existing_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if host_port.is_empty() {
        return Err(CoreError::InvalidInput("relay URL missing host".into()));
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => {
            let parsed = p
                .parse::<u16>()
                .map_err(|_| CoreError::InvalidInput("invalid relay port".into()))?;
            (h.to_string(), parsed)
        }
        None => (host_port.to_string(), default_port),
    };
    let path = if !existing_path.is_empty() && existing_path != "/" {
        existing_path.to_string()
    } else if !token.trim().is_empty() {
        format!("/{}", token.trim())
    } else {
        return Err(CoreError::InvalidInput(
            "relay token missing (set token or include /<token> in URL)".into(),
        ));
    };
    if host.chars().any(|c| c.is_control() || c.is_whitespace())
        || path.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(CoreError::InvalidInput("relay URL or token contains invalid characters".into()));
    }
    Ok((host, port, path))
}

async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, f: &RelayFrame) -> CoreResult<()> {
    let bytes = serde_json::to_vec(f)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(CoreError::InvalidInput("relay frame too large".into()));
    }
    let len = (bytes.len() as u32).to_be_bytes();
    w.write_all(&len).await?;
    w.write_all(&bytes).await?;
    w.flush().await?;
    Ok(())
}

async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> CoreResult<RelayFrame> {
    let mut hdr = [0u8; 4];
    r.read_exact(&mut hdr).await?;
    let len = u32::from_be_bytes(hdr) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(CoreError::InvalidInput(format!(
            "invalid relay frame length: {len}"
        )));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    let frame: RelayFrame = serde_json::from_slice(&buf)?;
    Ok(frame)
}

#[allow(clippy::too_many_arguments)]
async fn run_relay_loop(
    worker_port: u16,
    device_id: String,
    device_name: String,
    platform: String,
    identity: DeviceIdentity,
    mut cfg_rx: watch::Receiver<(RelayConfig, bool, u64)>,
    status: Arc<RwLock<TransportStatus>>,
    peers: Arc<RwLock<Vec<RelayPeer>>>,
    active: Arc<RwLock<Option<ActiveSender>>>,
    events: mpsc::UnboundedSender<RelayEvent>,
) {
    let http_client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let set_status = |state: &str, endpoint: Option<String>, message: Option<String>| {
        let next = TransportStatus {
            kind: "relay".into(),
            state: state.into(),
            endpoint,
            message,
        };
        *status.write().unwrap() = next.clone();
        let _ = events.send(RelayEvent::StateChanged(next));
    };

    loop {
        let (cfg, paused, _gen) = cfg_rx.borrow().clone();
        if paused || !cfg.enabled || cfg.url.trim().is_empty() {
            *active.write().unwrap() = None;
            peers.write().unwrap().clear();
            set_status("off", None, None);
            if cfg_rx.changed().await.is_err() {
                return;
            }
            continue;
        }

        let endpoint_label = Some(cfg.url.clone());
        set_status("connecting", endpoint_label.clone(), None);

        let parsed = match parse_relay_url(&cfg.url, &cfg.token) {
            Ok(v) => v,
            Err(e) => {
                set_status("error", endpoint_label.clone(), Some(e.to_string()));
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    _ = cfg_rx.changed() => {}
                }
                continue;
            }
        };

        let (host, port, path) = parsed;
        let conn_res = tokio::select! {
            res = connect_and_serve(
                &host,
                port,
                &path,
                worker_port,
                &device_id,
                &device_name,
                &platform,
                &identity,
                &cfg.pair_token,
                &http_client,
                &status,
                &peers,
                &active,
                &events,
            ) => Some(res),
            _ = cfg_rx.changed() => None,
        };

        *active.write().unwrap() = None;
        if let Some(Err(e)) = conn_res {
            let err_str = e.to_string();
            let st_name = if err_str.contains("not authorized") {
                "denied"
            } else {
                "error"
            };
            set_status(st_name, endpoint_label, Some(err_str.clone()));
            let _ = events.send(RelayEvent::Log {
                kind: "relay".into(),
                text: format!("中继连接中断：{err_str}"),
            });
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                _ = cfg_rx.changed() => {}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_and_serve(
    host: &str,
    port: u16,
    path: &str,
    worker_port: u16,
    device_id: &str,
    device_name: &str,
    platform: &str,
    identity: &DeviceIdentity,
    pair_token: &str,
    http_client: &reqwest::Client,
    status: &Arc<RwLock<TransportStatus>>,
    peers: &Arc<RwLock<Vec<RelayPeer>>>,
    active: &Arc<RwLock<Option<ActiveSender>>>,
    events: &mpsc::UnboundedSender<RelayEvent>,
) -> CoreResult<()> {
    let mut stream = TcpStream::connect((host, port)).await?;
    let _ = stream.set_nodelay(true);

    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}:{port}\r\n\
         Connection: Upgrade\r\n\
         Upgrade: daumhost-relay\r\n\
         X-Daumhost-Device-Id: {device_id}\r\n\
         X-Daumhost-PubKey: {}\r\n\r\n",
        identity.pubkey_hex
    );
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    // Read HTTP 101 response header up to \r\n\r\n
    let mut header_buf = Vec::with_capacity(512);
    let mut b = [0u8; 1];
    loop {
        stream.read_exact(&mut b).await?;
        header_buf.push(b[0]);
        if header_buf.len() > 8192 {
            return Err(CoreError::Internal("relay upgrade response too large".into()));
        }
        if header_buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let first_line = header_str.lines().next().unwrap_or("");
    if !first_line.contains(" 101 ") {
        return Err(CoreError::Denied(format!(
            "relay rejected upgrade: {first_line}"
        )));
    }

    // 1. Read challenge frame
    let challenge = read_frame(&mut stream).await?;
    if challenge.frame_type != "challenge" {
        return Err(CoreError::Internal("expected relay challenge frame".into()));
    }
    let nonce = challenge
        .nonce
        .ok_or_else(|| CoreError::Internal("missing challenge nonce".into()))?;

    // 2. Sign challenge with Ed25519 device identity
    let sig = identity.sign_relay_challenge(device_id, &nonce);
    let auth_frame = RelayFrame {
        frame_type: "auth".into(),
        device_id: Some(device_id.to_string()),
        name: Some(device_name.to_string()),
        platform: Some(platform.to_string()),
        role: Some("peer".into()),
        pubkey: Some(identity.pubkey_hex.clone()),
        signature: Some(sig),
        pair_token: if pair_token.trim().is_empty() {
            None
        } else {
            Some(pair_token.trim().to_string())
        },
        ..Default::default()
    };
    write_frame(&mut stream, &auth_frame).await?;

    // 3. Read auth_ok or auth_err
    let reply = read_frame(&mut stream).await?;
    if reply.frame_type != "auth_ok" {
        let msg = reply
            .error
            .unwrap_or_else(|| "relay authentication rejected".into());
        return Err(CoreError::Denied(msg));
    }

    let up_status = TransportStatus {
        kind: "relay".into(),
        state: "up".into(),
        endpoint: Some(format!("http://{host}:{port}")),
        message: Some(format!("fp:{}", identity.fingerprint)),
    };
    *status.write().unwrap() = up_status.clone();
    let _ = events.send(RelayEvent::StateChanged(up_status));
    let _ = events.send(RelayEvent::Log {
        kind: "relay".into(),
        text: format!(
            "已通过 Ed25519 认证连接至云端中继 {host}:{port}（指纹 {}）",
            identity.fingerprint
        ),
    });

    let (mut reader, mut writer) = stream.into_split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<RelayFrame>();
    let pending_ping: Arc<Mutex<HashMap<String, oneshot::Sender<i64>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let pending_peers: Arc<Mutex<HashMap<String, oneshot::Sender<Vec<RelayPeer>>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    *active.write().unwrap() = Some(ActiveSender {
        tx: out_tx.clone(),
        pending_ping: pending_ping.clone(),
        pending_peers: pending_peers.clone(),
    });

    // Request initial peer list
    let _ = out_tx.send(RelayFrame {
        frame_type: "list_devices".into(),
        id: Some("init".into()),
        ..Default::default()
    });

    let write_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            if write_frame(&mut writer, &frame).await.is_err() {
                break;
            }
        }
    });

    let hb_tx = out_tx.clone();
    let hb_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(20));
        interval.tick().await;
        loop {
            interval.tick().await;
            if hb_tx
                .send(RelayFrame {
                    frame_type: "ping".into(),
                    id: Some("hb".into()),
                    ..Default::default()
                })
                .is_err()
            {
                break;
            }
        }
    });

    let read_res = loop {
        match read_frame(&mut reader).await {
            Ok(frame) => match frame.frame_type.as_str() {
                "pong" => {
                    if let Some(id) = frame.id {
                        if let Some(tx) = pending_ping.lock().unwrap().remove(&id) {
                            let _ = tx.send(frame.at.unwrap_or(0));
                        }
                    }
                }
                "devices" => {
                    *peers.write().unwrap() = frame.devices.clone();
                    let _ = events.send(RelayEvent::PeersUpdated(frame.devices.clone()));
                    if let Some(id) = frame.id {
                        if let Some(tx) = pending_peers.lock().unwrap().remove(&id) {
                            let _ = tx.send(frame.devices);
                        }
                    }
                }
                "http_req" => {
                    let client = http_client.clone();
                    let tx = out_tx.clone();
                    tokio::spawn(async move {
                        handle_incoming_http_req(worker_port, client, frame, tx).await;
                    });
                }
                _ => {}
            },
            Err(e) => break Err(e),
        }
    };

    hb_task.abort();
    write_task.abort();
    read_res
}

async fn handle_incoming_http_req(
    worker_port: u16,
    client: reqwest::Client,
    req_frame: RelayFrame,
    out_tx: mpsc::UnboundedSender<RelayFrame>,
) {
    let req_id = req_frame.req_id.unwrap_or_default();
    let method_str = req_frame.method.unwrap_or_else(|| "GET".into());
    let path = req_frame.path.unwrap_or_else(|| "/hello".into());
    let url = format!("http://127.0.0.1:{worker_port}{path}");

    let method = match reqwest::Method::from_bytes(method_str.as_bytes()) {
        Ok(m) => m,
        Err(e) => {
            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_head".into(),
                req_id: Some(req_id.clone()),
                status: Some(400),
                ..Default::default()
            });
            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_end".into(),
                req_id: Some(req_id),
                error: Some(e.to_string()),
                ..Default::default()
            });
            return;
        }
    };

    let mut builder = client.request(method, &url);
    for (k, v) in &req_frame.headers {
        let lk = k.to_ascii_lowercase();
        if lk == "host" || lk == "content-length" || lk == "connection" {
            continue;
        }
        builder = builder.header(k.as_str(), v.as_str());
    }
    if let Some(b64) = req_frame.body_b64 {
        if !b64.is_empty() {
            if let Ok(body) = base64::engine::general_purpose::STANDARD.decode(&b64) {
                builder = builder.body(body);
            }
        }
    }

    match builder.send().await {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            let mut hdrs = HashMap::new();
            for (k, v) in resp.headers() {
                if let Ok(s) = v.to_str() {
                    hdrs.insert(k.as_str().to_string(), s.to_string());
                }
            }
            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_head".into(),
                req_id: Some(req_id.clone()),
                status: Some(status),
                headers: hdrs,
                ..Default::default()
            });

            while let Ok(Some(chunk)) = resp.chunk().await {
                if !chunk.is_empty() {
                    let _ = out_tx.send(RelayFrame {
                        frame_type: "http_resp_chunk".into(),
                        req_id: Some(req_id.clone()),
                        data_b64: Some(base64::engine::general_purpose::STANDARD.encode(&chunk)),
                        ..Default::default()
                    });
                }
            }

            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_end".into(),
                req_id: Some(req_id),
                ..Default::default()
            });
        }
        Err(e) => {
            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_head".into(),
                req_id: Some(req_id.clone()),
                status: Some(502),
                ..Default::default()
            });
            let _ = out_tx.send(RelayFrame {
                frame_type: "http_resp_end".into(),
                req_id: Some(req_id),
                error: Some(e.to_string()),
                ..Default::default()
            });
        }
    }
}
