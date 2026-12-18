use crate::error::{CoreError, CoreResult};
use crate::workspace::safe_rel;
use base64::Engine;
use ed25519_dalek::{pkcs8::DecodePublicKey, Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_UPDATE_SERVER: &str = "https://8.137.206.169/assets/daumhost/";
pub const RELEASE_FILE: &str = "release.json";
pub const RELEASE_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAZIbkSxZl+TY3+xmBjhvyG0+1uOZ8R/8ePeMRd/56ZgY=\n-----END PUBLIC KEY-----\n";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedReleaseEnvelope {
    pub manifest: String,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseFileEntry {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub published: Option<String>,
    pub files: BTreeMap<String, ReleaseFileEntry>,
}

pub fn open_release(text: &str, pem_key: &str) -> CoreResult<ReleaseManifest> {
    let outer: SignedReleaseEnvelope =
        serde_json::from_str(text).map_err(|_| CoreError::InvalidInput("release: not JSON".into()))?;
    let verifying_key = VerifyingKey::from_public_key_pem(pem_key)
        .map_err(|e| CoreError::Internal(format!("invalid release public key: {e}")))?;
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(outer.signature.trim())
        .map_err(|_| CoreError::InvalidInput("release: invalid signature base64".into()))?;
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|_| CoreError::InvalidInput("release: invalid signature length".into()))?;
    verifying_key
        .verify(outer.manifest.as_bytes(), &sig)
        .map_err(|_| CoreError::Denied("release: not signed with the release key".into()))?;

    let manifest: ReleaseManifest = serde_json::from_str(&outer.manifest)
        .map_err(|_| CoreError::InvalidInput("release: invalid manifest JSON".into()))?;
    if manifest.name != "daumhost" || parse_semver(&manifest.version).is_none() {
        return Err(CoreError::InvalidInput("release: not a daumhost release".into()));
    }
    for (path, f) in &manifest.files {
        if !safe_rel(path)
            || path == RELEASE_FILE
            || f.sha256.len() != 64
            || !f.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(CoreError::InvalidInput(format!(
                "release: a file listed wrongly: {path}"
            )));
        }
    }
    Ok(manifest)
}

fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let parts: Vec<&str> = v.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

pub fn is_newer(a: &str, b: &str) -> bool {
    match (parse_semver(a), parse_semver(b)) {
        (Some(x), Some(y)) => x > y,
        _ => false,
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

pub fn diff_release(
    root: &Path,
    now: Option<&ReleaseManifest>,
    next: &ReleaseManifest,
) -> (Vec<String>, Vec<String>) {
    let fetch = next
        .files
        .iter()
        .filter(|(path, f)| {
            let same_hash = now
                .and_then(|n| n.files.get(*path))
                .map(|cur| cur.sha256 == f.sha256)
                .unwrap_or(false);
            !same_hash || !root.join(path).exists()
        })
        .map(|(p, _)| p.clone())
        .collect();
    let drop = now
        .map(|n| {
            n.files
                .keys()
                .filter(|p| !next.files.contains_key(*p))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    (fetch, drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver() {
        assert!(is_newer("0.9.0", "0.8.14"));
        assert!(!is_newer("0.8.14", "0.8.14"));
        assert!(!is_newer("0.8.13", "0.8.14"));
    }
}
