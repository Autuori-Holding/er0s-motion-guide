//! Provenance and licence contracts for external references and assets.
//! Pure data and offline parsing: no network client lives in the core engine.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Normalised commercial-use decision. `Unknown` and the negative states block
/// commercial exports until a human resolves the licence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommercialUse {
    Allowed,
    AllowedWithAttribution,
    NonCommercialOnly,
    #[default]
    Unknown,
    Blocked,
}

impl CommercialUse {
    pub fn as_str(self) -> &'static str {
        match self {
            CommercialUse::Allowed => "allowed",
            CommercialUse::AllowedWithAttribution => "allowed_with_attribution",
            CommercialUse::NonCommercialOnly => "non_commercial_only",
            CommercialUse::Unknown => "unknown",
            CommercialUse::Blocked => "blocked",
        }
    }

    pub fn parse(text: &str) -> Option<CommercialUse> {
        match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "allowed" | "allow" | "commercial" | "yes" => Some(CommercialUse::Allowed),
            "allowed_with_attribution" | "attribution" => {
                Some(CommercialUse::AllowedWithAttribution)
            }
            "non_commercial_only" | "noncommercial" | "non_commercial" | "nc" => {
                Some(CommercialUse::NonCommercialOnly)
            }
            "unknown" | "" => Some(CommercialUse::Unknown),
            "blocked" | "denied" | "no" | "forbidden" => Some(CommercialUse::Blocked),
            _ => None,
        }
    }

    /// True only when the licence permits commercial use (attribution and
    /// share-alike obligations still apply when `requires_attribution` is true).
    pub fn commercial_ok(self) -> bool {
        matches!(
            self,
            CommercialUse::Allowed | CommercialUse::AllowedWithAttribution
        )
    }

    pub fn requires_attribution(self) -> bool {
        matches!(self, CommercialUse::AllowedWithAttribution)
    }

    /// Map an SPDX-style or Openverse licence token to a conservative decision.
    /// Unknown licences stay `Unknown`; no heuristic upgrades them to allowed.
    pub fn from_license(license: &str) -> CommercialUse {
        let l = license.trim().to_ascii_lowercase();
        if l.is_empty() {
            return CommercialUse::Unknown;
        }
        if l == "cc0"
            || l.starts_with("cc0-")
            || l == "pdm"
            || l.starts_with("pdm-")
            || l.contains("public domain")
            || matches!(
                l.as_str(),
                "mit"
                    | "apache-2.0"
                    | "bsd-2-clause"
                    | "bsd-3-clause"
                    | "isc"
                    | "zlib"
                    | "unlicense"
            )
        {
            return CommercialUse::Allowed;
        }
        if l == "by-nc"
            || l == "by-nc-sa"
            || l == "by-nc-nd"
            || l.contains("-nc")
            || l.starts_with("cc-by-nc")
        {
            return CommercialUse::NonCommercialOnly;
        }
        if l == "by-nd" || l.contains("-nd") {
            return CommercialUse::Blocked;
        }
        if l == "by"
            || l == "by-sa"
            || l.starts_with("cc-by")
            || l.starts_with("cc-by-sa")
            || l.contains("attribution")
        {
            return CommercialUse::AllowedWithAttribution;
        }
        if l.contains("all rights reserved")
            || l.contains("proprietary")
            || l.starts_with("gpl")
            || l.starts_with("agpl")
        {
            return CommercialUse::Blocked;
        }
        CommercialUse::Unknown
    }
}

/// Provider-neutral reference record. References are inspiration-only until a
/// user explicitly approves an asset into a production registry.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReferenceItem {
    pub provider: String,
    pub provider_id: String,
    pub title: String,
    pub creator: String,
    /// Canonical landing page at the provider/source.
    pub source: String,
    pub license: String,
    #[serde(default)]
    pub license_url: String,
    pub commercial_use: CommercialUse,
    #[serde(default)]
    pub attribution: String,
    pub media_type: String,
    pub url: String,
    #[serde(default)]
    pub intent: String,
}

impl ReferenceItem {
    pub fn validate(&self) -> Result<(), String> {
        if self.provider.trim().is_empty() || self.provider_id.trim().is_empty() {
            return Err("reference needs provider and provider_id".into());
        }
        if self.license.trim().is_empty() {
            return Err(format!("reference '{}' needs a licence", self.provider_id));
        }
        if self.url.trim().is_empty() && self.source.trim().is_empty() {
            return Err(format!(
                "reference '{}' needs url or source",
                self.provider_id
            ));
        }
        if self.intent.trim().is_empty() {
            return Err(format!("reference '{}' needs an intent", self.provider_id));
        }
        Ok(())
    }
}

/// Licences Openverse may be queried with when the result is meant for
/// commercial use: public-domain and attribution/share-alike CC licences.
pub const COMMERCIAL_OPENVERSE_LICENSES: [&str; 4] = ["cc0", "pdm", "by", "by-sa"];

const OPENVERSE_LICENSES: [&str; 8] = [
    "cc0", "pdm", "by", "by-sa", "by-nc", "by-nc-sa", "by-nc-nd", "by-nd",
];

fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Build an Openverse search URL. This is a pure string builder: the core
/// never performs the HTTP call; `scripts/openverse.py` does it explicitly.
pub fn openverse_url(
    query: &str,
    media: &str,
    licenses: &[&str],
    page: u32,
    page_size: u32,
) -> Result<String, String> {
    if query.trim().is_empty() {
        return Err("Openverse query must not be empty".into());
    }
    if !matches!(media, "image" | "audio") {
        return Err("Openverse media must be 'image' or 'audio'".into());
    }
    if licenses.is_empty() {
        return Err("Openverse needs at least one licence filter".into());
    }
    for l in licenses {
        if !OPENVERSE_LICENSES.contains(l) {
            return Err(format!("unknown Openverse licence '{l}'"));
        }
    }
    if page == 0 {
        return Err("Openverse page is 1-based".into());
    }
    let size = page_size.clamp(1, 20);
    let license_list = licenses.join(",");
    Ok(format!(
        "https://api.openverse.org/v1/{media}/?q={}&license={}&page={}&page_size={}",
        url_encode(query),
        license_list,
        page,
        size
    ))
}

/// Parse an Openverse `/v1/{image,audio}/` JSON response into reference
/// records. Media files are never downloaded here.
pub fn parse_openverse_response(text: &str, media: &str) -> Result<Vec<ReferenceItem>, String> {
    if !matches!(media, "image" | "audio") {
        return Err("Openverse media must be 'image' or 'audio'".into());
    }
    let doc: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let results = doc
        .get("results")
        .and_then(|r| r.as_array())
        .ok_or("Openverse response has no results array")?;
    let mut out = Vec::with_capacity(results.len());
    for item in results {
        let id = match item.get("id") {
            Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let s = |key: &str| -> String {
            item.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let license = {
            let raw = s("license");
            if raw.is_empty() {
                "unknown".to_string()
            } else {
                raw
            }
        };
        let title = {
            let t = s("title");
            if t.is_empty() { id.clone() } else { t }
        };
        let creator = {
            let c = s("creator");
            if c.is_empty() {
                "unknown".to_string()
            } else {
                c
            }
        };
        let source = {
            let a = s("foreign_landing_url");
            if a.is_empty() { s("url") } else { a }
        };
        let license_url = s("license_url");
        let attribution = {
            let a = s("attribution");
            if a.is_empty() {
                format!("{title} by {creator} ({license})")
            } else {
                a
            }
        };
        let item = ReferenceItem {
            provider: "openverse".to_string(),
            provider_id: id,
            title,
            creator,
            source,
            license: license.clone(),
            license_url,
            commercial_use: CommercialUse::from_license(&license),
            attribution,
            media_type: media.to_string(),
            url: s("url"),
            intent: "inspiration_only".to_string(),
        };
        item.validate()?;
        out.push(item);
    }
    Ok(out)
}

/// Serialize a reference board and an attribution report; this never bundles
/// media files.
pub fn reference_board_json(items: &[ReferenceItem]) -> Result<String, String> {
    for item in items {
        item.validate()?;
    }
    let board = serde_json::json!({
        "schema": "er0s.reference-board.v1",
        "items": items,
        "attribution_required": items.iter().filter(|i| i.commercial_use.requires_attribution()).map(|i| i.attribution.clone()).collect::<Vec<_>>(),
        "blocked": items.iter().filter(|i| !i.commercial_use.commercial_ok()).map(|i| i.provider_id.clone()).collect::<Vec<_>>(),
    });
    serde_json::to_string_pretty(&board).map_err(|e| e.to_string())
}

/// Gate a commercial export against the registry and the assets referenced by
/// a project (`None` for a built-in film checks the whole registry).
pub fn check_commercial_export_with(
    reg: &crate::assets::AssetRegistry,
    doc: Option<&crate::project::ProjectDocument>,
    gltf: Option<&str>,
) -> Result<(), String> {
    let Some(doc) = doc else {
        return reg.commercial_gate_all();
    };
    let mut ids = doc.assets.clone();
    let mut check_ref = |raw: &str| -> Result<(), String> {
        if reg.get(raw).is_some() {
            ids.push(raw.to_string());
        } else if let Some(e) = reg.assets.iter().find(|a| a.path == raw) {
            ids.push(e.id.clone());
        } else {
            return Err(format!(
                "commercial export blocked: asset '{raw}' is not in the registry (unknown)"
            ));
        }
        Ok(())
    };
    for c in &doc.characters {
        if let Some(asset) = &c.asset {
            check_ref(asset)?;
        }
    }
    if let Some(path) = gltf {
        check_ref(path)?;
    }
    ids.sort();
    ids.dedup();
    reg.commercial_gate(&ids)
}

/// Read `assets/registry.json` from the current workspace and apply the gate.
pub fn check_commercial_export(
    doc: Option<&crate::project::ProjectDocument>,
    gltf: Option<&str>,
) -> Result<(), String> {
    let text = std::fs::read_to_string("assets/registry.json")
        .unwrap_or_else(|_| "{\"version\":1,\"assets\":[]}".to_string());
    let reg = crate::assets::AssetRegistry::from_json(&text)?;
    check_commercial_export_with(&reg, doc, gltf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commercial_decisions_are_conservative() {
        assert_eq!(
            CommercialUse::from_license("CC0-1.0"),
            CommercialUse::Allowed
        );
        assert_eq!(
            CommercialUse::from_license("CC-BY-4.0"),
            CommercialUse::AllowedWithAttribution
        );
        assert_eq!(
            CommercialUse::from_license("CC-BY-SA-4.0"),
            CommercialUse::AllowedWithAttribution
        );
        assert_eq!(
            CommercialUse::from_license("CC-BY-NC-4.0"),
            CommercialUse::NonCommercialOnly
        );
        assert_eq!(
            CommercialUse::from_license("CC-BY-ND-4.0"),
            CommercialUse::Blocked
        );
        assert_eq!(
            CommercialUse::from_license("all rights reserved"),
            CommercialUse::Blocked
        );
        assert_eq!(
            CommercialUse::from_license("custom-unknown"),
            CommercialUse::Unknown
        );
        assert!(CommercialUse::Allowed.commercial_ok());
        assert!(CommercialUse::AllowedWithAttribution.commercial_ok());
        assert!(!CommercialUse::Unknown.commercial_ok());
        assert!(!CommercialUse::NonCommercialOnly.commercial_ok());
        assert!(!CommercialUse::Blocked.commercial_ok());
        assert_eq!(CommercialUse::parse("denied"), Some(CommercialUse::Blocked));
        assert_eq!(
            CommercialUse::parse("allowed"),
            Some(CommercialUse::Allowed)
        );
    }

    #[test]
    fn commercial_export_gate_checks_project_assets_and_paths() {
        let mut doc = crate::project::ProjectDocument::cafe_sketch();
        doc.assets = vec!["test-triangle".to_string()];
        doc.characters[0].asset = Some("fixtures/triangle.gltf".to_string());
        let mut reg = crate::assets::AssetRegistry::default();
        reg.add(
            crate::assets::AssetEntry::new(
                "test-triangle",
                "fixtures/triangle.gltf",
                "gltf",
                "CC0-1.0",
                "test",
                b"x",
            )
            .with_provenance("er0s", "in-repo", CommercialUse::Allowed),
        )
        .unwrap();
        assert!(check_commercial_export_with(&reg, Some(&doc), None).is_ok());
        let mut blocked = reg.clone();
        blocked.assets[0].commercial_use = Some(CommercialUse::Unknown);
        assert!(check_commercial_export_with(&blocked, Some(&doc), None).is_err());
        let mut missing = doc.clone();
        missing.assets = vec!["not-registered".to_string()];
        assert!(check_commercial_export_with(&reg, Some(&missing), None).is_err());
        let mut extra_gltf = doc.clone();
        extra_gltf.characters[0].asset = None;
        assert!(check_commercial_export_with(&reg, Some(&extra_gltf), Some("x.gltf")).is_err());
    }

    #[test]
    fn openverse_url_filters_licences_and_encodes_query() {
        let url =
            openverse_url("cafe roma", "image", &COMMERCIAL_OPENVERSE_LICENSES, 2, 10).unwrap();
        assert!(url.starts_with("https://api.openverse.org/v1/image/?q=cafe%20roma"));
        assert!(url.contains("license=cc0,pdm,by,by-sa"));
        assert!(url.contains("page=2&page_size=10"));
        assert!(openverse_url("x", "video", &["cc0"], 1, 5).is_err());
        assert!(openverse_url("", "image", &["cc0"], 1, 5).is_err());
        assert!(openverse_url("x", "image", &["proprietary"], 1, 5).is_err());
        assert!(openverse_url("x", "image", &["cc0"], 0, 5).is_err());
    }

    #[test]
    fn openverse_fixture_parses_with_licence_decisions() {
        let text = include_str!("../fixtures/openverse-sample.json");
        let items = parse_openverse_response(text, "image").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].commercial_use, CommercialUse::Allowed);
        assert_eq!(items[0].intent, "inspiration_only");
        assert_eq!(
            items[1].commercial_use,
            CommercialUse::AllowedWithAttribution
        );
        assert!(items[1].attribution.contains("by"));
        assert_eq!(items[2].commercial_use, CommercialUse::NonCommercialOnly);
        let board = reference_board_json(&items).unwrap();
        let v: serde_json::Value = serde_json::from_str(&board).unwrap();
        assert_eq!(v["attribution_required"].as_array().unwrap().len(), 1);
        assert_eq!(v["blocked"].as_array().unwrap().len(), 1);
        assert!(
            parse_openverse_response("{}", "image")
                .unwrap_err()
                .contains("results")
        );
    }
}
