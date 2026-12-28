//! What the command search finds: names, and the words other programs use for a command,
//! such as extrude for Push/Pull.

use crate::*;

/// The text with the other words for `command`, separated by commas.
const fn words_key(command: AppCommand) -> Option<&'static str> {
    match command {
        AppCommand::PushPull => Some("search-words-push-pull"),
        AppCommand::Delete => Some("search-words-delete"),
        AppCommand::DeleteGuides | AppCommand::View(ViewFlag::Guides) => {
            Some("search-words-guides")
        }
        AppCommand::Measure => Some("search-words-measure"),
        AppCommand::Ungroup => Some("search-words-ungroup"),
        AppCommand::Section => Some("search-words-section"),
        _ => None,
    }
}

const MAX_COMMAND_SEARCH_RESULTS: usize = 8;

/// Lower case without diacritics, so "posun" finds "Posunúť".
pub(super) fn fold_for_search(text: &str) -> String {
    text.to_lowercase()
        .chars()
        // An accent written as a character of its own.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'ä' | 'ă' | 'â' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' | 'î' => 'i',
            'ĺ' | 'ľ' => 'l',
            'ň' => 'n',
            'ó' | 'ô' | 'ö' | 'ő' => 'o',
            'ŕ' | 'ř' => 'r',
            'š' | 'ș' => 's',
            'ť' | 'ț' => 't',
            'ú' | 'ů' | 'ü' | 'ű' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            other => other,
        })
        .collect()
}

/// How well `name` matches `query`, both folded: 0 when it starts with it, 1 when a word of
/// it does, 2 when it is anywhere inside.
fn rank(name: &str, query: &str) -> Option<usize> {
    if name.starts_with(query) {
        Some(0)
    } else if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        Some(1)
    } else {
        name.contains(query).then_some(2)
    }
}

impl KetchupApp {
    /// Commands whose name or other words in the shown language or in English match
    /// `query`, ignoring case and diacritics; names that start with it first, the other
    /// words last.
    pub fn command_search_matches(&self, query: &str) -> Vec<(AppCommand, String, bool)> {
        static ENGLISH: std::sync::LazyLock<LocaleCatalog> =
            std::sync::LazyLock::new(LocaleCatalog::english);
        let query = fold_for_search(query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let best = |key: &str| {
            [self.catalog.text(key), ENGLISH.text(key)]
                .iter()
                .filter_map(|text| rank(&fold_for_search(text), &query))
                .min()
        };
        let mut ranked = CommandRegistry::COMMANDS
            .iter()
            .filter(|spec| spec.implemented && spec.id != AppCommand::CommandSearch)
            .filter_map(|spec| {
                let words = || words_key(spec.id).and_then(best).map(|_| 3);
                let rank = best(spec.label_key).or_else(words)?;
                Some((rank, spec.id, self.catalog.text(spec.label_key)))
            })
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(rank, ..)| *rank);
        ranked
            .into_iter()
            .take(MAX_COMMAND_SEARCH_RESULTS)
            .map(|(_, id, label)| (id, label, self.command_enabled(id)))
            .collect()
    }
}
