//! Generated credits manifest loaded from `assets/credits/manifest.json`.
//!
//! The manifest is produced by `scripts/make_credits.py` from `Cargo.lock`,
//! `src/assets/lichess.rs` and the bundled asset notices. It drives the
//! Settings > Credits screen and the repository's `docs/CREDITS.md`.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;

/// The embedded manifest, generated from Cargo metadata and the Lichess
/// artwork manifest.
pub const MANIFEST_JSON: &str = include_str!("../../assets/credits/manifest.json");

/// Display order for component categories.
pub const CATEGORY_ORDER: &[&str] = &[
    "Application",
    "Engine",
    "Fonts",
    "Icons",
    "Sounds",
    "Artwork",
    "Lichess piece sets",
    "Lichess board themes",
    "Datasets",
    "Rust crates",
];

#[derive(Clone, Debug, Deserialize)]
pub struct CreditManifest {
    #[serde(default)]
    pub format: u32,
    #[serde(default)]
    pub generated_by: String,
    #[serde(default)]
    pub source_url_placeholder: String,
    #[serde(default)]
    pub licenses: BTreeMap<String, String>,
    #[serde(default)]
    pub counts: BTreeMap<String, usize>,
    #[serde(default)]
    pub components: Vec<CreditComponent>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CreditComponent {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub kind: String,
    pub author: String,
    pub license: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub license_link: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub nc: bool,
    #[serde(default)]
    pub sa: bool,
    #[serde(default)]
    pub restricted: bool,
    #[serde(default)]
    pub note: String,
}

impl CreditComponent {
    /// Short licence flag label, empty when there is nothing to flag.
    pub fn flags(&self) -> String {
        match (self.nc, self.sa) {
            (true, true) => "NC · SA".into(),
            (true, false) => "NC".into(),
            (false, true) => "SA".into(),
            (false, false) if self.restricted => "restricted".into(),
            (false, false) => String::new(),
        }
    }

    pub fn has_restriction(&self) -> bool {
        self.nc || self.sa || self.restricted
    }

    pub fn license_source(&self) -> &str {
        if self.license_link.trim().is_empty() {
            self.link.as_str()
        } else {
            self.license_link.as_str()
        }
    }
}

impl CreditManifest {
    pub fn category_counts(&self) -> Vec<(&str, usize)> {
        let mut out = Vec::new();
        for category in CATEGORY_ORDER {
            let count = self.counts.get(*category).copied().unwrap_or_else(|| {
                self.components
                    .iter()
                    .filter(|c| c.category == *category)
                    .count()
            });
            if count > 0 {
                out.push((*category, count));
            }
        }
        for (category, count) in &self.counts {
            if !CATEGORY_ORDER.contains(&category.as_str()) && *count > 0 {
                out.push((category.as_str(), *count));
            }
        }
        out
    }

    pub fn total(&self) -> usize {
        self.components.len()
    }

    /// Components carrying non-commercial, share-alike or other restricted
    /// terms, in manifest order.
    pub fn restricted(&self) -> Vec<&CreditComponent> {
        self.components
            .iter()
            .filter(|c| c.has_restriction())
            .collect()
    }

    pub fn categories(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for (category, _) in self.category_counts() {
            out.push(category);
        }
        out
    }

    /// Filter components by category (`None` for all), restricted-only flag
    /// and a case-insensitive search over name, author, licence and id.
    pub fn filter<'a>(
        &'a self,
        category: Option<&str>,
        restricted_only: bool,
        search: &str,
    ) -> Vec<&'a CreditComponent> {
        let needle = search.trim().to_lowercase();
        self.components
            .iter()
            .filter(|c| category.is_none_or(|cat| c.category == cat))
            .filter(|c| !restricted_only || c.has_restriction())
            .filter(|c| {
                needle.is_empty()
                    || c.name.to_lowercase().contains(&needle)
                    || c.author.to_lowercase().contains(&needle)
                    || c.license.to_lowercase().contains(&needle)
                    || c.id.to_lowercase().contains(&needle)
            })
            .collect()
    }
}

static MANIFEST: OnceLock<Result<Arc<CreditManifest>, String>> = OnceLock::new();

/// Parse the embedded manifest once. Intended to be called outside UI frames
/// (startup or tests), never lazily from the interface thread.
pub fn manifest() -> Result<Arc<CreditManifest>, String> {
    let stored = MANIFEST.get_or_init(|| {
        let _suspend = crate::ui_thread::suspend_ui_thread();
        let manifest = serde_json::from_str::<CreditManifest>(MANIFEST_JSON)
            .map_err(|e| format!("Could not parse the bundled credits manifest: {e}"))?;
        if manifest.format != 1 {
            return Err(format!(
                "Unsupported bundled credits manifest format {}",
                manifest.format
            ));
        }
        Ok(Arc::new(manifest))
    });
    stored.clone()
}

/// Parse the manifest ahead of the first frame so opening Settings > Credits
/// never decodes JSON on the interface thread.
pub fn prewarm() {
    let _ = manifest();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses_and_has_every_required_component() {
        let manifest = manifest().expect("bundled manifest parses");
        assert_eq!(manifest.format, 1);
        assert_eq!(manifest.total(), manifest.components.len());
        for category in CATEGORY_ORDER {
            assert!(
                manifest.components.iter().any(|c| c.category == *category),
                "missing category {category}"
            );
        }
        let crates = manifest
            .components
            .iter()
            .filter(|c| c.category == "Rust crates")
            .count();
        assert!(
            crates > 100,
            "expected the Rust dependency list, got {crates}"
        );
        let pieces = manifest
            .components
            .iter()
            .filter(|c| c.category == "Lichess piece sets")
            .count();
        let boards = manifest
            .components
            .iter()
            .filter(|c| c.category == "Lichess board themes")
            .count();
        assert_eq!(pieces, crate::assets::lichess::PIECES.len());
        assert_eq!(boards, crate::assets::lichess::BOARDS.len());

        let stockfish = manifest
            .components
            .iter()
            .find(|c| c.category == "Engine")
            .expect("Stockfish entry");
        assert!(stockfish.name.contains("Stockfish"));
        let license = stockfish.license.to_lowercase();
        assert!(
            license.contains("gpl") || license.contains("general public license"),
            "Stockfish licence was {}",
            stockfish.license
        );
        assert!(!stockfish.link.is_empty());

        for component in &manifest.components {
            assert!(!component.name.trim().is_empty(), "empty name");
            assert!(
                !component.author.trim().is_empty(),
                "{} author",
                component.name
            );
            assert!(
                !component.license.trim().is_empty(),
                "{} licence",
                component.name
            );
            assert!(!component.link.trim().is_empty(), "{} link", component.name);
        }
    }

    #[test]
    fn manifest_matches_cargo_lock_and_lichess_tables() {
        use std::collections::BTreeSet;

        let manifest = manifest().expect("manifest");
        let rust_crates: BTreeSet<&str> = manifest
            .components
            .iter()
            .filter(|c| c.category == "Rust crates")
            .map(|c| c.id.as_str())
            .collect();

        let lock = include_str!("../../Cargo.lock");
        let mut expected = BTreeSet::new();
        let mut name: Option<String> = None;
        let mut version: Option<String> = None;
        let mut flush = |name: &mut Option<String>, version: &mut Option<String>| {
            if let (Some(n), Some(v)) = (name.take(), version.take()) {
                if !(n == "chess-trainer" && v == env!("CARGO_PKG_VERSION")) {
                    expected.insert(format!("crate:{n}:{v}"));
                }
            }
            *name = None;
            *version = None;
        };
        for line in lock.lines() {
            if line.trim() == "[[package]]" {
                flush(&mut name, &mut version);
                continue;
            }
            if line.starts_with('[') {
                flush(&mut name, &mut version);
                continue;
            }
            if let Some(rest) = line.strip_prefix("name = \"") {
                name = Some(rest.trim_end_matches('"').to_string());
            } else if let Some(rest) = line.strip_prefix("version = \"") {
                version = Some(rest.trim_end_matches('"').to_string());
            }
        }
        flush(&mut name, &mut version);

        let listed: BTreeSet<String> = rust_crates.iter().map(|s| s.to_string()).collect();
        let missing: Vec<&String> = expected.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "Cargo.lock crates missing from manifest: {missing:?}"
        );
        let extra: Vec<&String> = listed.difference(&expected).collect();
        assert!(
            extra.is_empty(),
            "manifest crates missing from Cargo.lock: {extra:?}"
        );

        for set in crate::assets::lichess::PIECES {
            let id = format!("piece:{}", set.id);
            assert!(
                manifest.components.iter().any(|c| c.id == id),
                "missing Lichess piece set {id}"
            );
        }
        for board in crate::assets::lichess::BOARDS {
            let id = format!("board:{}", board.id);
            assert!(
                manifest.components.iter().any(|c| c.id == id),
                "missing Lichess board theme {id}"
            );
        }
    }

    #[test]
    fn restricted_list_includes_non_commercial_and_share_alike_assets() {
        let manifest = manifest().expect("manifest");
        let restricted = manifest.restricted();
        assert!(!restricted.is_empty());
        assert!(restricted.iter().any(|c| c.nc));
        assert!(restricted.iter().any(|c| c.sa));
        assert!(
            restricted
                .iter()
                .any(|c| c.category == "Lichess piece sets")
        );
        assert!(
            restricted
                .iter()
                .any(|c| c.category == "Lichess board themes")
        );
        assert!(
            restricted
                .iter()
                .any(|c| c.name.contains("Tactics curriculum"))
        );
    }

    #[test]
    fn filters_work_by_category_flag_and_search() {
        let manifest = manifest().expect("manifest");
        let crates = manifest.filter(Some("Rust crates"), false, "");
        assert_eq!(crates.len(), manifest.counts["Rust crates"]);
        let alpha = manifest.filter(None, false, "stockfish");
        assert!(alpha.iter().any(|c| c.name.contains("Stockfish")));
        let restricted = manifest.filter(None, true, "");
        assert_eq!(restricted.len(), manifest.restricted().len());
    }

    #[test]
    fn manifest_licence_texts_are_bundled_and_exist() {
        let manifest = manifest().expect("manifest");
        for key in [
            "gpl3",
            "stockfish_license",
            "stockfish_authors",
            "ofl",
            "lichess_copying",
        ] {
            let path = manifest
                .licenses
                .get(key)
                .unwrap_or_else(|| panic!("missing licence key {key}"));
            assert!(!path.is_empty());
        }
    }
}
