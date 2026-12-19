use daumhost_core::error::{CoreError, CoreResult};
use std::net::IpAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const DOH_ENDPOINTS: &[&str] = &[
    "https://223.5.5.5/resolve",
    "https://1.1.1.1/dns-query",
];

/// Resolves a hostname using DNS-over-HTTPS (bypassing broken system resolvers or Clash fake-IPs).
pub async fn resolve_over_https(host: &str) -> CoreResult<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| CoreError::Internal(e.to_string()))?;

    for base in DOH_ENDPOINTS {
        let url = format!("{base}?name={host}&type=A");
        if let Ok(resp) = client
            .get(&url)
            .header("accept", "application/dns-json")
            .send()
            .await
        {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(answers) = json.get("Answer").and_then(|v| v.as_array()) {
                    for ans in answers {
                        if ans.get("type").and_then(|t| t.as_u64()) == Some(1) {
                            if let Some(ip) = ans.get("data").and_then(|d| d.as_str()) {
                                return Ok(ip.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    Err(CoreError::Internal("no answer over HTTPS DNS".into()))
}

pub async fn resolve_host(host: &str) -> CoreResult<String> {
    if host.parse::<IpAddr>().is_ok() {
        return Ok(host.to_string());
    }
    let sys = tokio::net::lookup_host((host, 443));
    let doh = resolve_over_https(host);
    tokio::pin!(sys);
    tokio::pin!(doh);

    let first = tokio::select! {
        Ok(mut addrs) = &mut sys => {
            addrs.find(|a| a.is_ipv4()).map(|a| a.ip().to_string())
        }
        Ok(ip) = &mut doh => Some(ip),
    };

    if let Some(ip) = first {
        // Avoid Clash/proxy fake-IP 198.18.0.0/15 if DoH answers within 1s
        if ip.starts_with("198.18.") || ip.starts_with("198.19.") {
            if let Ok(Ok(real)) = tokio::time::timeout(Duration::from_secs(1), resolve_over_https(host)).await {
                return Ok(real);
            }
        }
        return Ok(ip);
    }
    resolve_over_https(host).await
}

/// Runs as ssh ProxyCommand (`daumhostd via http(s)://<host>/<token>`), upgrading to `daumhost-ssh`
/// and bridging stdin/stdout to the upgraded TCP stream.
pub async fn run_via_proxy(raw_url: &str) -> CoreResult<()> {
    let parsed = reqwest::Url::parse(raw_url)
        .map_err(|_| CoreError::InvalidInput("usage: daumhostd via http://<host>/<token>".into()))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::InvalidInput("missing host in via URL".into()))?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    let path = parsed.path();
    let addr = resolve_host(host).await?;

    let mut stream = tokio::time::timeout(
        Duration::from_secs(20),
        TcpStream::connect((addr.as_str(), port)),
    )
    .await
    .map_err(|_| CoreError::Internal(format!("no answer from {host}")))?
    .map_err(|e| CoreError::Internal(e.to_string()))?;
    let _ = stream.set_nodelay(true);

    let host_header = match parsed.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    };
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: Upgrade\r\nUpgrade: daumhost-ssh\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;

    // Read HTTP response headers up to \r\n\r\n
    let mut header_buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while !header_buf.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Err(CoreError::Internal("bridge closed connection before 101".into()));
        }
        header_buf.push(byte[0]);
        if header_buf.len() > 8192 {
            return Err(CoreError::Internal("bridge response header too large".into()));
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    if !header_str.starts_with("HTTP/1.1 101") {
        let first_line = header_str.lines().next().unwrap_or("unknown");
        return Err(CoreError::Denied(format!("{host_header} answered {first_line}")));
    }

    let (mut sr, mut sw) = stream.into_split();
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();

    let up = tokio::io::copy(&mut stdin, &mut sw);
    let down = tokio::io::copy(&mut sr, &mut stdout);
    tokio::select! {
        _ = up => {}
        _ = down => {}
    }
    Ok(())
}
