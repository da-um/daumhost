use crate::error::{CoreError, CoreResult};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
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

/// Persistent Ed25519 cryptographic identity for authenticating a device to a relay or peer.
#[derive(Clone)]
pub struct DeviceIdentity {
    signing_key: SigningKey,
    pub pubkey_hex: String,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize)]
struct StoredDeviceKey {
    seed_hex: String,
    pubkey_hex: String,
}

impl DeviceIdentity {
    pub fn generate() -> Self {
        let mut seed = [0u8; 32];
        let a = Uuid::new_v4().into_bytes();
        let b = Uuid::new_v4().into_bytes();
        seed[..16].copy_from_slice(&a);
        seed[16..].copy_from_slice(&b);
        Self::from_seed(seed)
    }

    pub fn from_seed(seed: [u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(&seed);
        let pubkey_bytes = signing_key.verifying_key().to_bytes();
        let pubkey_hex = hex::encode(pubkey_bytes);
        let fp_digest = Sha256::digest(pubkey_bytes);
        let fingerprint = hex::encode(&fp_digest[..8]);
        Self {
            signing_key,
            pubkey_hex,
            fingerprint,
        }
    }

    pub fn load_or_generate(path: &Path) -> CoreResult<Self> {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(stored) = serde_json::from_str::<StoredDeviceKey>(&raw) {
                if let Ok(bytes) = hex::decode(stored.seed_hex.trim()) {
                    if bytes.len() == 32 {
                        let mut seed = [0u8; 32];
                        seed.copy_from_slice(&bytes);
                        return Ok(Self::from_seed(seed));
                    }
                }
            }
        }
        let id = Self::generate();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let stored = StoredDeviceKey {
            seed_hex: hex::encode(id.signing_key.to_bytes()),
            pubkey_hex: id.pubkey_hex.clone(),
        };
        fs::write(path, serde_json::to_string_pretty(&stored)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        Ok(id)
    }

    pub fn sign_relay_challenge(&self, device_id: &str, nonce: &str) -> String {
        let msg = format!("daumhost-relay-v1:{device_id}:{nonce}");
        let sig = self.signing_key.sign(msg.as_bytes());
        hex::encode(sig.to_bytes())
    }

    pub fn verify_relay_signature(
        pubkey_hex: &str,
        device_id: &str,
        nonce: &str,
        sig_hex: &str,
    ) -> CoreResult<()> {
        let pk_bytes = hex::decode(pubkey_hex.trim())
            .map_err(|_| CoreError::Denied("invalid device public key hex".into()))?;
        let pk_arr: [u8; 32] = pk_bytes
            .try_into()
            .map_err(|_| CoreError::Denied("invalid device public key length".into()))?;
        let verifying_key = VerifyingKey::from_bytes(&pk_arr)
            .map_err(|_| CoreError::Denied("invalid Ed25519 public key".into()))?;
        let sig_bytes = hex::decode(sig_hex.trim())
            .map_err(|_| CoreError::Denied("invalid signature hex".into()))?;
        let sig = Signature::from_slice(&sig_bytes)
            .map_err(|_| CoreError::Denied("invalid Ed25519 signature length".into()))?;
        let msg = format!("daumhost-relay-v1:{device_id}:{nonce}");
        verifying_key
            .verify(msg.as_bytes(), &sig)
            .map_err(|_| CoreError::Denied("device signature verification failed".into()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceRole {
    /// Executes remote jobs / exposes local capabilities.
    Worker,
    /// Submits jobs / manages remote devices.
    Controller,
    /// Capable of both executing and controlling (for bidirectional control / Daumsg).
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

/// Thread-safe registry of known devices.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_device_identity_sign_and_verify() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("device_key.json");
        let id1 = DeviceIdentity::load_or_generate(&key_path).unwrap();
        let id2 = DeviceIdentity::load_or_generate(&key_path).unwrap();
        assert_eq!(id1.pubkey_hex, id2.pubkey_hex);
        assert_eq!(id1.fingerprint, id2.fingerprint);

        let sig = id1.sign_relay_challenge("dev-123", "nonce-abc");
        DeviceIdentity::verify_relay_signature(&id1.pubkey_hex, "dev-123", "nonce-abc", &sig)
            .unwrap();
        assert!(
            DeviceIdentity::verify_relay_signature(&id1.pubkey_hex, "dev-123", "wrong", &sig)
                .is_err()
        );
    }
}
