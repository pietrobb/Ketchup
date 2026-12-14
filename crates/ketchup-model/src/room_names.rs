//! The words a room table names rooms and their floor finishes with, as data.
//!
//! The standard list is library data (`library/room-names.json`, after STN 73 4301 and
//! ČSN 73 4301): each room and each floor finish named in English and labelled in Slovak
//! and Czech. A room named by any of them, in any letter case, is written in the sheet
//! language, so a project named in Slovak goes to a Czech office in Czech; a word the list
//! has not got is written as given.

use std::collections::BTreeMap;

use serde::Deserialize;

pub const ROOM_NAMES_SCHEMA_V1: &str = "ketchup.room-names.v1";

const LIBRARY: &str = include_str!("../library/room-names.json");

/// The languages each word is labelled in besides English.
const LANGUAGES: [&str; 2] = ["sk", "cs"];

/// English word → its label by language code.
type Words = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListSource {
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sources: Vec<String>,
    names: Words,
    floor_finishes: Words,
}

/// The room names and floor finishes a room table knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomNames {
    pub name: String,
    pub sources: Vec<String>,
    names: Words,
    floor_finishes: Words,
}

impl RoomNames {
    /// The list shipped with Ketchup.
    ///
    /// # Errors
    /// A [`RoomNamesError`] when the library file is not a whole list.
    pub fn standard() -> Result<Self, RoomNamesError> {
        let source: ListSource =
            serde_json::from_str(LIBRARY).map_err(|error| RoomNamesError::Json {
                line: error.line(),
                column: error.column(),
                category: error.classify(),
            })?;
        if source.schema != ROOM_NAMES_SCHEMA_V1 {
            return Err(RoomNamesError::Schema {
                found: source.schema,
            });
        }
        for words in [&source.names, &source.floor_finishes] {
            checked(words)?;
        }
        Ok(Self {
            name: source.name,
            sources: source.sources,
            names: source.names,
            floor_finishes: source.floor_finishes,
        })
    }

    /// The room names in English, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    /// The floor finishes in English, in order.
    pub fn floor_finishes(&self) -> impl Iterator<Item = &str> {
        self.floor_finishes.keys().map(String::as_str)
    }

    /// `name` in `language` (a code such as "sk") when the list has it in any language,
    /// else as given.
    #[must_use]
    pub fn name<'a>(&'a self, name: &'a str, language: &str) -> &'a str {
        word_in(&self.names, name, language)
    }

    /// `finish` in `language` when the list has it in any language, else as given.
    #[must_use]
    pub fn floor_finish<'a>(&'a self, finish: &'a str, language: &str) -> &'a str {
        word_in(&self.floor_finishes, finish, language)
    }
}

/// Every word labelled in each language, no label empty and none naming two words.
fn checked(words: &Words) -> Result<(), RoomNamesError> {
    let mut owners = BTreeMap::new();
    for (word, labels) in words {
        for language in LANGUAGES {
            if labels
                .get(language)
                .is_none_or(|label| label.trim().is_empty())
            {
                return Err(RoomNamesError::Unlabelled {
                    word: word.clone(),
                    language,
                });
            }
        }
        for spelling in std::iter::once(word).chain(labels.values()) {
            let owner = owners.entry(spelling.trim().to_lowercase()).or_insert(word);
            if *owner != word {
                return Err(RoomNamesError::Ambiguous {
                    label: spelling.clone(),
                    words: [(*owner).clone(), word.clone()],
                });
            }
        }
    }
    Ok(())
}

fn word_in<'a>(words: &'a Words, text: &'a str, language: &str) -> &'a str {
    let wanted = text.trim().to_lowercase();
    let same = |spelling: &String| spelling.to_lowercase() == wanted;
    words
        .iter()
        .find(|(word, labels)| same(word) || labels.values().any(same))
        .map_or(text, |(word, labels)| {
            labels.get(language).map_or(word.as_str(), String::as_str)
        })
}

/// Why the room name list was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomNamesError {
    /// The JSON does not have the list's shape.
    Json {
        line: usize,
        column: usize,
        category: serde_json::error::Category,
    },
    Schema {
        found: String,
    },
    /// A word without its label in a language of the sheets.
    Unlabelled {
        word: String,
        language: &'static str,
    },
    /// One spelling naming two words, which could not be told apart.
    Ambiguous {
        label: String,
        words: [String; 2],
    },
}

impl std::fmt::Display for RoomNamesError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                category,
            } => write!(
                formatter,
                "the room name list is not valid room name list JSON ({category:?} at line {line}, column {column}); it has schema, name, sources, names and floor_finishes"
            ),
            Self::Schema { found } => write!(
                formatter,
                "the room name list schema is {found:?}, not {ROOM_NAMES_SCHEMA_V1}"
            ),
            Self::Unlabelled { word, language } => write!(
                formatter,
                "the room name list gives {word:?} no label in {language:?}"
            ),
            Self::Ambiguous { label, words } => write!(
                formatter,
                "the room name list spells both {:?} and {:?} as {label:?}",
                words[0], words[1]
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_list_labels_every_room_and_finish_in_slovak_and_czech() {
        let list = RoomNames::standard().unwrap();
        assert!(
            list.names().count() >= 20,
            "{:?}",
            list.names().collect::<Vec<_>>()
        );
        assert!(list.floor_finishes().count() >= 10);
        assert_eq!(list.name("Living room", "sk"), "Obývacia izba");
        assert_eq!(list.floor_finish("Ceramic tiles", "cs"), "Keramická dlažba");
    }

    #[test]
    fn a_room_named_in_any_language_or_case_is_written_in_the_sheet_language() {
        let list = RoomNames::standard().unwrap();
        assert_eq!(list.name("obývacia izba", "cs"), "Obývací pokoj");
        assert_eq!(list.name(" LOŽNICE ", "sk"), "Spálňa");
        assert_eq!(list.name("Spálňa", "en"), "Bedroom");
        assert_eq!(
            list.floor_finish("drevená podlaha", "cs"),
            "Dřevěná podlaha"
        );
    }

    #[test]
    fn a_word_the_list_has_not_got_is_written_as_given() {
        let list = RoomNames::standard().unwrap();
        assert_eq!(list.name("Sauna u jazera", "cs"), "Sauna u jazera");
        assert_eq!(list.floor_finish("", "sk"), "");
    }

    #[test]
    fn a_list_with_a_missing_label_or_a_spelling_of_two_words_is_refused() {
        let word = |sk: &str, cs: &str| {
            BTreeMap::from([
                ("sk".to_owned(), sk.to_owned()),
                ("cs".to_owned(), cs.to_owned()),
            ])
        };
        let unlabelled = Words::from([("Hall".to_owned(), word("Chodba", " "))]);
        assert_eq!(
            checked(&unlabelled),
            Err(RoomNamesError::Unlabelled {
                word: "Hall".to_owned(),
                language: "cs"
            })
        );
        let ambiguous = Words::from([
            ("Hall".to_owned(), word("Chodba", "Chodba")),
            ("Corridor".to_owned(), word("chodba", "Koridor")),
        ]);
        assert!(matches!(
            checked(&ambiguous),
            Err(RoomNamesError::Ambiguous { label, words })
                if label == "Chodba" && words == ["Corridor".to_owned(), "Hall".to_owned()]
        ));
    }
}
