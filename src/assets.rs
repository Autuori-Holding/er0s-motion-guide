//! Asset registry: every external file a project uses is identified by id,
//! format, license, version, provenance and SHA-256 of its bytes, so cache
//! and reproducibility checks never depend on paths alone.
#![allow(dead_code)]

use crate::provenance::CommercialUse;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 hex digest (std-only implementation; verified against the
/// published empty-string and `abc` test vectors below).
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (acc, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *acc = acc.wrapping_add(v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetEntry {
    pub id: String,
    pub path: String,
    /// `glb`, `gltf`, `obj`, `json`, `wav`, `mp3` or `png`.
    pub format: String,
    pub license: String,
    pub sha256: String,
    pub version: String,
    pub provenance: String,
    /// Provenance contract: author, canonical source and commercial-use decision.
    /// Defaults keep version 1 registries readable.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commercial_use: Option<CommercialUse>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license_url: String,
}

impl AssetEntry {
    pub fn new(
        id: &str,
        path: &str,
        format: &str,
        license: &str,
        provenance: &str,
        bytes: &[u8],
    ) -> AssetEntry {
        AssetEntry {
            id: id.to_string(),
            path: path.to_string(),
            format: format.to_string(),
            license: license.to_string(),
            sha256: sha256_hex(bytes),
            version: "1".to_string(),
            provenance: provenance.to_string(),
            author: String::new(),
            source: String::new(),
            commercial_use: Some(CommercialUse::from_license(license)),
            license_url: String::new(),
        }
    }

    pub fn with_provenance(
        mut self,
        author: &str,
        source: &str,
        commercial_use: CommercialUse,
    ) -> AssetEntry {
        self.author = author.to_string();
        self.source = source.to_string();
        self.commercial_use = Some(commercial_use);
        self
    }

    pub fn effective_commercial_use(&self) -> CommercialUse {
        self.commercial_use
            .unwrap_or_else(|| CommercialUse::from_license(&self.license))
    }

    /// Commercial export gate: unknown and negative decisions are blocked.
    pub fn commercial_check(&self) -> Result<(), String> {
        let decision = self.effective_commercial_use();
        if decision.commercial_ok() {
            Ok(())
        } else {
            Err(format!(
                "asset '{}' licence '{}' has commercial_use '{}'",
                self.id,
                self.license,
                decision.as_str()
            ))
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!("invalid asset id '{}'", self.id));
        }
        if self.path.is_empty() {
            return Err(format!("asset '{}' has no path", self.id));
        }
        if !matches!(
            self.format.as_str(),
            "glb" | "gltf" | "obj" | "json" | "wav" | "mp3" | "png"
        ) {
            return Err(format!(
                "asset '{}' has unsupported format '{}'",
                self.id, self.format
            ));
        }
        if self.license.trim().is_empty() || self.version.trim().is_empty() {
            return Err(format!("asset '{}' needs license and version", self.id));
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("asset '{}' sha256 must be 64 hex chars", self.id));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetRegistry {
    pub version: u32,
    pub assets: Vec<AssetEntry>,
}

impl Default for AssetRegistry {
    fn default() -> Self {
        AssetRegistry {
            version: 1,
            assets: Vec::new(),
        }
    }
}

impl AssetRegistry {
    pub fn add(&mut self, entry: AssetEntry) -> Result<(), String> {
        entry.validate()?;
        if self.assets.iter().any(|a| a.id == entry.id) {
            return Err(format!("duplicate asset id '{}'", entry.id));
        }
        self.assets.push(entry);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&AssetEntry> {
        self.assets.iter().find(|a| a.id == id)
    }

    pub fn by_id(&self) -> BTreeMap<&str, &AssetEntry> {
        self.assets.iter().map(|a| (a.id.as_str(), a)).collect()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!(
                "unsupported asset registry version {}",
                self.version
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for a in &self.assets {
            a.validate()?;
            if seen.contains(&a.id.as_str()) {
                return Err(format!("duplicate asset id '{}'", a.id));
            }
            seen.push(&a.id);
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn from_json(text: &str) -> Result<AssetRegistry, String> {
        let reg: AssetRegistry = serde_json::from_str(text).map_err(|e| e.to_string())?;
        reg.validate()?;
        Ok(reg)
    }

    /// Check the commercial-use contract for a list of requested asset ids.
    pub fn commercial_gate(&self, ids: &[String]) -> Result<(), String> {
        let mut failures = Vec::new();
        for id in ids {
            match self.get(id) {
                None => failures.push(format!("asset '{id}' is not in the registry (unknown)")),
                Some(entry) => {
                    if let Err(e) = entry.commercial_check() {
                        failures.push(e);
                    }
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "commercial export blocked: {}",
                failures.join("; ")
            ))
        }
    }

    /// Check every entry in the registry.
    pub fn commercial_gate_all(&self) -> Result<(), String> {
        let ids: Vec<String> = self.assets.iter().map(|a| a.id.clone()).collect();
        self.commercial_gate(&ids)
    }

    pub fn provenance_report(&self) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = self
            .assets
            .iter()
            .map(|a| {
                let decision = a.effective_commercial_use();
                serde_json::json!({
                    "id": a.id,
                    "license": a.license,
                    "author": a.author,
                    "source": a.source,
                    "commercial_use": decision.as_str(),
                    "commercial_ok": decision.commercial_ok(),
                    "requires_attribution": decision.requires_attribution(),
                })
            })
            .collect();
        let blocked: Vec<&str> = self
            .assets
            .iter()
            .filter(|a| !a.effective_commercial_use().commercial_ok())
            .map(|a| a.id.as_str())
            .collect();
        serde_json::json!({
            "schema": "er0s.provenance-report.v1",
            "commercial_ok": blocked.is_empty(),
            "blocked": blocked,
            "assets": rows,
        })
    }

    /// Check every entry's file bytes against its recorded hash.
    pub fn verify_files(&self, root: &Path) -> Result<(), String> {
        for a in &self.assets {
            let bytes = std::fs::read(root.join(&a.path))
                .map_err(|e| format!("asset '{}' unreadable: {e}", a.id))?;
            if sha256_hex(&bytes) != a.sha256 {
                return Err(format!("asset '{}' sha256 mismatch", a.id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_published_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn registry_add_roundtrip_and_duplicate() {
        let mut reg = AssetRegistry::default();
        reg.add(AssetEntry::new(
            "tri",
            "fixtures/triangle.gltf",
            "gltf",
            "CC0-1.0",
            "test",
            b"abc",
        ))
        .unwrap();
        assert_eq!(reg.get("tri").unwrap().sha256.len(), 64);
        assert!(
            reg.add(AssetEntry::new("tri", "x", "gltf", "CC0-1.0", "t", b"abc"))
                .is_err()
        );
        let back = AssetRegistry::from_json(&reg.to_json()).unwrap();
        assert!(back.get("tri").is_some());
    }

    #[test]
    fn bad_entry_is_rejected() {
        let mut e = AssetEntry::new("Bad Id!", "x.gltf", "gltf", "CC0-1.0", "t", b"abc");
        assert!(e.validate().is_err());
        e.id = "ok".to_string();
        e.format = "exe".to_string();
        assert!(e.validate().is_err());
    }

    #[test]
    fn commercial_gate_blocks_unknown_and_negative_licences() {
        let mut reg = AssetRegistry::default();
        reg.add(
            AssetEntry::new("cc0", "a.gltf", "gltf", "CC0-1.0", "test", b"a").with_provenance(
                "Author",
                "https://example.org/a",
                CommercialUse::Allowed,
            ),
        )
        .unwrap();
        reg.add(
            AssetEntry::new("by", "b.gltf", "gltf", "CC-BY-4.0", "test", b"b").with_provenance(
                "Author",
                "https://example.org/b",
                CommercialUse::AllowedWithAttribution,
            ),
        )
        .unwrap();
        reg.add(
            AssetEntry::new("nc", "c.gltf", "gltf", "CC-BY-NC-4.0", "test", b"c").with_provenance(
                "Author",
                "https://example.org/c",
                CommercialUse::NonCommercialOnly,
            ),
        )
        .unwrap();
        reg.add(
            AssetEntry::new("unk", "d.gltf", "gltf", "custom", "test", b"d").with_provenance(
                "Author",
                "https://example.org/d",
                CommercialUse::Unknown,
            ),
        )
        .unwrap();
        assert!(reg.commercial_gate(&["cc0".to_string()]).is_ok());
        assert!(reg.commercial_gate(&["by".to_string()]).is_ok());
        for blocked in ["nc", "unk", "missing"] {
            let err = reg.commercial_gate(&[blocked.to_string()]).unwrap_err();
            assert!(err.contains("commercial export blocked"), "{err}");
            assert!(err.contains("unknown") || err.contains(blocked), "{err}");
        }
        assert!(reg.commercial_gate_all().is_err());
        let report = reg.provenance_report();
        assert_eq!(report["assets"].as_array().unwrap().len(), 4);
        assert_eq!(report["assets"][1]["requires_attribution"], true);
        assert_eq!(report["assets"][2]["commercial_ok"], false);
    }

    #[test]
    fn legacy_registry_entry_derives_commercial_use_from_license() {
        let text = r#"{"version":1,"assets":[{"id":"legacy","path":"x.gltf","format":"gltf","license":"CC-BY-4.0","sha256":"0000000000000000000000000000000000000000000000000000000000000000","version":"1","provenance":"old"}]}"#;
        let reg = AssetRegistry::from_json(text).unwrap();
        let e = reg.get("legacy").unwrap();
        assert!(e.commercial_use.is_none());
        assert_eq!(
            e.effective_commercial_use(),
            CommercialUse::AllowedWithAttribution
        );
        assert!(reg.commercial_gate_all().is_ok());
    }

    #[test]
    fn bundled_registry_matches_the_fixture_bytes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(root.join("assets/registry.json")).unwrap();
        let reg = AssetRegistry::from_json(&text).unwrap();
        reg.verify_files(root).unwrap();
        assert!(reg.get("test-triangle").is_some());
    }
}
