use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// Stable identifier for a Daumhost device or peer node.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn generate() -> Self {
        Self(Uuid::new_v4().to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceRole {
    /// Executes remote jobs / exposes local capabilities.
    Worker,
    /// Submits jobs / manages remote devices.
    Controller,
    /// Capable of both executing and controlling (for future bidirectional control / Daumsg).
    Peer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceDescriptor {
    pub id: DeviceId,
    pub name: String,
    pub platform: String,
    pub role: DeviceRole,
    pub protocol: u32,
    pub features: Vec<String>,
    pub transport_kind: String,
    pub online: bool,
    pub last_seen_ms: i64,
}

/// Thread-safe registry of known devices. Today a local daemon registers itself as a single device;
/// future multi-device controllers or Daumsg integrations register remote peers here.
#[derive(Debug, Default, Clone)]
pub struct DeviceRegistry {
    inner: Arc<RwLock<HashMap<DeviceId, DeviceDescriptor>>>,
}

impl DeviceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&self, device: DeviceDescriptor) {
        if let Ok(mut map) = self.inner.write() {
            map.insert(device.id.clone(), device);
        }
    }

    pub fn get(&self, id: &DeviceId) -> Option<DeviceDescriptor> {
        self.inner.read().ok()?.get(id).cloned()
    }

    pub fn list(&self) -> Vec<DeviceDescriptor> {
        self.inner
            .read()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn mark_offline(&self, id: &DeviceId) {
        if let Ok(mut map) = self.inner.write() {
            if let Some(d) = map.get_mut(id) {
                d.online = false;
            }
        }
    }
}
