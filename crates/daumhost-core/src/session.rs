use crate::device::DeviceId;
use crate::error::CoreResult;
use crate::protocol::{
    BrowseReply, BrowseRequest, ClipSetReply, ClipSetRequest, HelloResponse, JobReply, JobRequest,
    PowerReply, PowerRequest, StreamEvent, WorkspaceChangeReply, WorkspaceChangeRequest,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl SessionId {
    pub fn new() -> Self {
        Self(Uuid::new_v4().to_string())
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionDirection {
    Inbound,
    Outbound,
    Bidirectional,
}

/// Metadata describing an active communication session, independent of underlying transport
/// (SSH reverse tunnel, HTTP loopback, Go relay, WebSocket, or future Daumsg channel).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub transport: String,
    pub peer_device: Option<DeviceId>,
    pub direction: SessionDirection,
    pub remote_addr: Option<String>,
    pub established_at_ms: i64,
}

/// Transport-agnostic business dispatch boundary.
/// Any transport (Local HTTP, Go Relay, future Daumsg or QUIC) translates wire frames into
/// calls on this trait without coupling business logic to SSH or HTTP.
#[async_trait]
pub trait ControlService: Send + Sync {
    async fn hello(&self, session: &SessionInfo) -> HelloResponse;

    async fn run_job(
        &self,
        session: &SessionInfo,
        req: JobRequest,
        events: mpsc::UnboundedSender<StreamEvent<JobReply>>,
        cancel: tokio::sync::watch::Receiver<bool>,
    ) -> CoreResult<JobReply>;

    async fn change_workspace(
        &self,
        session: &SessionInfo,
        req: WorkspaceChangeRequest,
        events: mpsc::UnboundedSender<StreamEvent<WorkspaceChangeReply>>,
        cancel: tokio::sync::watch::Receiver<bool>,
    ) -> CoreResult<WorkspaceChangeReply>;

    async fn browse_folder(
        &self,
        session: &SessionInfo,
        req: BrowseRequest,
        events: mpsc::UnboundedSender<StreamEvent<BrowseReply>>,
        cancel: tokio::sync::watch::Receiver<bool>,
    ) -> CoreResult<BrowseReply>;

    async fn set_clipboard(&self, session: &SessionInfo, req: ClipSetRequest) -> CoreResult<ClipSetReply>;

    async fn power_action(&self, session: &SessionInfo, req: PowerRequest) -> CoreResult<PowerReply>;
}

/// Tracks active sessions across all transports.
#[derive(Debug, Default, Clone)]
pub struct SessionManager {
    sessions: Arc<RwLock<HashMap<SessionId, SessionInfo>>>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&self, info: SessionInfo) -> SessionId {
        let id = info.id.clone();
        if let Ok(mut map) = self.sessions.write() {
            map.insert(id.clone(), info);
        }
        id
    }

    pub fn close(&self, id: &SessionId) {
        if let Ok(mut map) = self.sessions.write() {
            map.remove(id);
        }
    }

    pub fn active(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }
}
