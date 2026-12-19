use crate::error::{CoreError, CoreResult};
use crate::update::UpdateChannel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SshConfig {
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub port: String,
    #[serde(default)]
    pub via: String,
}

/// Bidirectional relay transport configuration (reuses daumhost-bridge Upgrade: daumhost-relay).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct RelayConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub pair_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShellRule {
    pub command: String,
    pub cwd: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShellPolicyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub yolo: bool,
    #[serde(default)]
    pub rules: Vec<ShellRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceEntry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManageMode {
    Off,
    Ask,
    Allow,
}

impl Default for ManageMode {
    fn default() -> Self {
        Self::Ask
    }
}

impl ManageMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Ask => "ask",
            Self::Allow => "allow",
        }
    }

    pub fn parse(s: &str) -> CoreResult<Self> {
        match s {
            "off" => Ok(Self::Off),
            "ask" => Ok(Self::Ask),
            "allow" => Ok(Self::Allow),
            _ => Err(CoreError::InvalidInput("mode must be off, ask or allow".into())),
        }
    }
}

fn default_parallel() -> usize {
    2
}

fn default_true() -> bool {
    true
}

fn default_theme() -> String {
    "plum".to_string()
}

/// Persistent configuration stored in `.tools/remote/config.json`, backward-compatible with v0.8.x.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub ssh: SshConfig,
    #[serde(default)]
    pub relay: RelayConfig,
    #[serde(default)]
    pub workspaces: Vec<WorkspaceEntry>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub shell: ShellPolicyConfig,
    #[serde(default = "default_parallel")]
    pub parallel: usize,
    #[serde(default)]
    pub manage: ManageMode,
    #[serde(default)]
    pub clipboard: bool,
    #[serde(default)]
    pub rest: bool,
    #[serde(default = "default_true")]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub shortcut: bool,
    #[serde(default = "default_true", rename = "autoUpdate")]
    pub auto_update: bool,
    #[serde(default, rename = "updateChannel")]
    pub update_channel: UpdateChannel,
    #[serde(default, rename = "updateRepo")]
    pub update_repo: Option<String>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default, rename = "updateServer")]
    pub update_server: Option<String>,
    /// Legacy top-level env from pre-workspace versions, used as fallback when adopting.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            device_id: None,
            ssh: SshConfig::default(),
            relay: RelayConfig::default(),
            workspaces: Vec::new(),
            paused: false,
            shell: ShellPolicyConfig::default(),
            parallel: 2,
            manage: ManageMode::Ask,
            clipboard: false,
            rest: false,
            autostart: true,
            shortcut: true,
            auto_update: true,
            update_channel: UpdateChannel::Stable,
            update_repo: None,
            theme: "plum".to_string(),
            update_server: None,
            env: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        if cfg.parallel < 1 || cfg.parallel > 16 {
            cfg.parallel = 2;
        }
        if cfg.theme == "lime" {
            cfg.theme = "teal".to_string();
        } else if !matches!(cfg.theme.as_str(), "plum" | "cream" | "teal") {
            cfg.theme = "plum".to_string();
        }
        cfg
    }

    pub fn save(&self, path: &Path) -> CoreResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)?;
        fs::write(path, body)?;
        Ok(())
    }

    pub fn normalized_parallel(&self) -> usize {
        self.parallel.clamp(1, 16)
    }
}
