use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Protocol version spoken between device daemon and server/CLI.
pub const PROTOCOL_VERSION: u32 = 2;
pub const PROTOCOL_HEADER: &str = "x-daumhost";
pub const DEFAULT_WORKER_PORT: u16 = 7700;
pub const DEFAULT_UI_PORT: u16 = 7799;
pub const TUNNEL_PORTS: std::ops::RangeInclusive<u16> = 7700..=7709;
pub const FEATURES: &[&str] = &["pending", "browse", "create", "clip", "power"];

pub const MAX_UPLOAD_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_COLLECT_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_JOB_BODY_COMPRESSED: usize = 64 * 1024 * 1024;
pub const MAX_JOB_BODY_DECOMPRESSED: usize = 256 * 1024 * 1024;
pub const MAX_CLIP_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_CLIP_BODY_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_QUEUE_LEN: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloResponse {
    pub service: String,
    pub protocol: u32,
    pub features: Vec<String>,
    pub platform: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub accepting: bool,
    pub limit: usize,
    pub running: Vec<RunningJobSummary>,
    pub queued: usize,
    pub shell: String,
    pub manage: String,
    pub clipboard: bool,
    pub workspaces: Vec<WorkspaceOffer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningJobSummary {
    pub id: u64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceOffer {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub missing: Vec<String>,
    pub parallel: usize,
    pub presets: BTreeMap<String, PresetOffer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetOffer {
    pub description: String,
    pub args: Vec<String>,
    pub upload: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum JobRequest {
    Preset {
        workspace: String,
        preset: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        files: BTreeMap<String, String>,
    },
    Shell {
        command: String,
        #[serde(default)]
        workspace: Option<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default)]
        timeout: Option<u64>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum StreamEvent<T> {
    Queued { ahead: usize },
    Pending,
    Started,
    Done { reply: T },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobReply {
    pub ok: bool,
    pub code: Option<i32>,
    pub log: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceChangeRequest {
    pub action: String,
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub create: Option<bool>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub unset: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceChangeSummary {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub missing: Vec<String>,
    pub presets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceChangeReply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceChangeSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imported: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseRequest {
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderEntry {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: Option<u64>,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseReply {
    pub ok: bool,
    pub path: Option<String>,
    #[serde(default)]
    pub entries: Vec<FolderEntry>,
    #[serde(default)]
    pub more: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ClipSetRequest {
    Text { text: String },
    Image { data: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipSetReply {
    pub ok: bool,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerRequest {
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerReply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle: Option<u64>,
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub in_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
