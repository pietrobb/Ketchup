//! The language of the user interface: English, Slovak, Hungarian, Romanian or German.
//!
//! At start the language comes from `KETCHUP_LANGUAGE`, then from the choice
//! saved in Window > Language, then from the system display languages, else
//! English.

use ketchup_interaction::LocaleCatalog;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiLanguage {
    English,
    Slovak,
    Hungarian,
    Romanian,
    German,
}

impl UiLanguage {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::Slovak,
        Self::Hungarian,
        Self::Romanian,
        Self::German,
    ];

    /// A language tag such as `sk`, `sk-SK` or `en_US.UTF-8`; `None` for any
    /// language Kečup has no translation for.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag
            .trim()
            .split(['-', '_', '.'])
            .next()?
            .to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Self::English),
            "sk" => Some(Self::Slovak),
            "hu" => Some(Self::Hungarian),
            "ro" => Some(Self::Romanian),
            "de" => Some(Self::German),
            _ => None,
        }
    }

    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Slovak => "sk-SK",
            Self::Hungarian => "hu-HU",
            Self::Romanian => "ro-RO",
            Self::German => "de-DE",
        }
    }

    /// The language's own name, so it can be found whatever language is active.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Slovak => "Slovenčina",
            Self::Hungarian => "Magyar",
            Self::Romanian => "Română",
            Self::German => "Deutsch",
        }
    }

    #[must_use]
    pub fn catalog(self) -> LocaleCatalog {
        match self {
            Self::English => LocaleCatalog::english(),
            Self::Slovak => LocaleCatalog::slovak(),
            Self::Hungarian => LocaleCatalog::hungarian(),
            Self::Romanian => LocaleCatalog::romanian(),
            Self::German => LocaleCatalog::german(),
        }
    }

    /// The first known language of an explicit override, the saved choice and
    /// the system display languages in preference order; English when none is
    /// known.
    #[must_use]
    pub fn resolve<'a>(
        override_tag: Option<&'a str>,
        saved: Option<&'a str>,
        system: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        [override_tag, saved]
            .into_iter()
            .flatten()
            .chain(system)
            .find_map(Self::from_tag)
            .unwrap_or(Self::English)
    }

    /// The language to start the window in. The system languages are the
    /// user's display languages (as the Viewer reads them), not the regional
    /// format, which may well differ.
    #[must_use]
    pub fn at_startup() -> Self {
        let override_tag = std::env::var("KETCHUP_LANGUAGE").ok();
        let system: Vec<String> = sys_locale::get_locales().collect();
        Self::resolve(
            override_tag.as_deref(),
            saved_choice().as_deref(),
            system.iter().map(String::as_str),
        )
    }
}

/// The user settings of Kečup: this choice and File > Open Recent.
#[cfg(windows)]
pub(crate) const SETTINGS_KEY: &str = r"Software\Ketchup";
#[cfg(windows)]
const LANGUAGE_VALUE: &str = "Language";

#[cfg(windows)]
fn saved_choice() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(SETTINGS_KEY)
        .ok()?
        .get_value(LANGUAGE_VALUE)
        .ok()
}

#[cfg(not(windows))]
fn saved_choice() -> Option<String> {
    crate::recent_files::user_settings::SettingsFile::of_user()?.language()
}

/// Remember `language` for the next start.
#[cfg(windows)]
pub fn save_choice(language: UiLanguage) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(SETTINGS_KEY)?;
    key.set_value(LANGUAGE_VALUE, &language.tag())
}

#[cfg(not(windows))]
pub fn save_choice(language: UiLanguage) -> std::io::Result<()> {
    crate::recent_files::user_settings::SettingsFile::of_user()
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no folder for the user settings (HOME)",
            )
        })?
        .save_language(language.tag())
}

#[cfg(test)]
mod tests {
    use super::UiLanguage;

    #[test]
    fn tags_name_the_language_whatever_their_region_or_encoding() {
        for (tag, language) in [
            ("sk", Some(UiLanguage::Slovak)),
            ("sk-SK", Some(UiLanguage::Slovak)),
            ("SK_sk.UTF-8", Some(UiLanguage::Slovak)),
            ("hu", Some(UiLanguage::Hungarian)),
            ("hu-HU", Some(UiLanguage::Hungarian)),
            ("HU_hu.UTF-8", Some(UiLanguage::Hungarian)),
            ("ro", Some(UiLanguage::Romanian)),
            ("ro-RO", Some(UiLanguage::Romanian)),
            ("RO_ro.UTF-8", Some(UiLanguage::Romanian)),
            ("de", Some(UiLanguage::German)),
            ("de-AT", Some(UiLanguage::German)),
            ("DE_de.UTF-8", Some(UiLanguage::German)),
            ("en-GB", Some(UiLanguage::English)),
            ("cs-CZ", None),
            ("", None),
        ] {
            assert_eq!(UiLanguage::from_tag(tag), language, "{tag}");
        }
    }

    #[test]
    fn override_beats_saved_choice_beats_system_language() {
        assert_eq!(
            UiLanguage::resolve(None, None, ["sk-SK"]),
            UiLanguage::Slovak
        );
        assert_eq!(
            UiLanguage::resolve(None, None, ["hu-HU"]),
            UiLanguage::Hungarian
        );
        for language in [
            UiLanguage::Hungarian,
            UiLanguage::Romanian,
            UiLanguage::German,
        ] {
            assert_eq!(
                UiLanguage::resolve(None, Some(language.tag()), ["sk-SK"]),
                language
            );
        }
        assert_eq!(
            UiLanguage::resolve(None, Some("en-US"), ["sk-SK"]),
            UiLanguage::English
        );
        assert_eq!(
            UiLanguage::resolve(Some("sk"), Some("en-US"), []),
            UiLanguage::Slovak
        );
        assert_eq!(
            UiLanguage::resolve(Some("fr"), None, ["cs-CZ"]),
            UiLanguage::English
        );
    }

    #[test]
    fn the_first_translated_display_language_wins() {
        // A French display language with Slovak as the second preference.
        assert_eq!(
            UiLanguage::resolve(None, None, ["fr-FR", "sk-SK", "en-US"]),
            UiLanguage::Slovak
        );
        // Hungarian is selected when it is the first translated preference.
        assert_eq!(
            UiLanguage::resolve(None, None, ["fr-FR", "hu-HU", "sk-SK"]),
            UiLanguage::Hungarian
        );
        // Romanian and German are display languages of their own.
        assert_eq!(
            UiLanguage::resolve(None, None, ["fr-FR", "ro-RO", "sk-SK"]),
            UiLanguage::Romanian
        );
        assert_eq!(
            UiLanguage::resolve(None, None, ["de-DE", "sk-SK", "en-US"]),
            UiLanguage::German
        );
        // An English display language: English even for a Slovak user.
        assert_eq!(
            UiLanguage::resolve(None, None, ["en-GB", "sk-SK"]),
            UiLanguage::English
        );
        // English Windows with the Slovak regional format: the regional format
        // is not a display language, so only `en-US` reaches the resolver.
        assert_eq!(
            UiLanguage::resolve(None, None, ["en-US"]),
            UiLanguage::English
        );
    }
}
