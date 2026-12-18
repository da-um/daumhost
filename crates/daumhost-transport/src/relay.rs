use async_trait::async_trait;
use daumhost_core::config::RelayConfig;
use daumhost_core::error::CoreResult;
use daumhost_core::session::ControlService;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportStatus {
    pub kind: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Extension point for alternative transports (Go Relay, future Daumsg messaging bus, QUIC, WebSocket).
/// Business logic only implements `ControlService`; any new transport implements `TransportAdapter`.
#[async_trait]
pub trait TransportAdapter: Send + Sync {
    fn kind(&self) -> &'static str;
    fn status(&self) -> TransportStatus;
    async fn start(&self, service: Arc<dyn ControlService>) -> CoreResult<()>;
    async fn stop(&self);
}

/// Minimal relay adapter placeholder ready to attach to Go relay / Daumsg without adding unused complexity.
pub struct RelayTransportAdapter {
    config: RelayConfig,
}

impl RelayTransportAdapter {
    pub fn new(config: RelayConfig) -> Self {
        Self { config }
    }
}

#[async_trait]
impl TransportAdapter for RelayTransportAdapter {
    fn kind(&self) -> &'static str {
        "relay"
    }

    fn status(&self) -> TransportStatus {
        TransportStatus {
            kind: "relay".into(),
            state: if self.config.enabled { "configured" } else { "off" }.into(),
            endpoint: if self.config.url.is_empty() {
                None
            } else {
                Some(self.config.url.clone())
            },
            message: None,
        }
    }

    async fn start(&self, _service: Arc<dyn ControlService>) -> CoreResult<()> {
        Ok(())
    }

    async fn stop(&self) {}
}
