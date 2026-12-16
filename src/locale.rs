//! Interface language preference.
//!
//! Two English locales are fully authored: British English (the original
//! interface) and American English, which changes every user-visible variant
//! spelling (`Colour`/`Color`, `Analyse`/`Analyze`, `Favourites`/`Favorites`,
//! `labelled`/`labeled`, ...). The choice is persisted per profile under
//! `ui.language` as a BCP 47 tag, so a future non-English catalogue can reuse
//! the same setting without a schema change.

use crate::data::Db;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    #[default]
    EnGb,
    EnUs,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::EnGb, Locale::EnUs];

    /// The persisted `ui.language` value.
    pub fn key(self) -> &'static str {
        match self {
            Locale::EnGb => "en-GB",
            Locale::EnUs => "en-US",
        }
    }

    /// The label shown in Settings › Language.
    pub fn label(self) -> &'static str {
        match self {
            Locale::EnGb => "English (UK)",
            Locale::EnUs => "English (US)",
        }
    }

    /// Read a persisted value. The legacy `"en"` key maps to the original
    /// British locale so existing profiles keep the interface they had.
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "en-GB" | "en_GB" | "en" => Some(Locale::EnGb),
            "en-US" | "en_US" => Some(Locale::EnUs),
            _ => None,
        }
    }

    /// Pick the British or American form of a user-visible string.
    pub fn pick(self, uk: &'static str, us: &'static str) -> &'static str {
        match self {
            Locale::EnGb => uk,
            Locale::EnUs => us,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&l| l == self).unwrap_or(0)
    }
}

/// Read the active profile's language preference, defaulting to British
/// English when nothing valid is stored.
pub fn load(db: &Db, profile: i64) -> Locale {
    db.get_setting(profile, "ui.language")
        .ok()
        .flatten()
        .and_then(|value| Locale::from_key(&value))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_keys_round_trip_and_legacy_en_is_british() {
        for locale in Locale::ALL {
            assert_eq!(Locale::from_key(locale.key()), Some(locale));
        }
        assert_eq!(Locale::from_key("en"), Some(Locale::EnGb));
        assert_eq!(Locale::from_key("fr"), None);
    }

    #[test]
    fn locale_picks_distinct_spellings() {
        assert_eq!(Locale::EnGb.pick("Colour", "Color"), "Colour");
        assert_eq!(Locale::EnUs.pick("Colour", "Color"), "Color");
        assert_ne!(Locale::EnGb.label(), Locale::EnUs.label());
    }
}
