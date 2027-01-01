//! A value given under a name the program has no parameter of.

/// Parameters named when the given name is like none of them.
const LISTED_PARAMS: usize = 12;

/// Says that the program has no parameter `unused`, naming the one of its parameters
/// `names` it shares its longest start with (three letters or more), or else all of them
/// (review 2026-11-08 PG-245).
#[must_use]
pub fn unused_override_message(unused: &str, names: &[&str]) -> String {
    // In any case: `Snow_SK` means snow_sk (review 2026-11-09 PG-245).
    let shared = |name: &&str| {
        unused
            .chars()
            .flat_map(char::to_lowercase)
            .zip(name.chars().flat_map(char::to_lowercase))
            .take_while(|(a, b)| a == b)
            .count()
    };
    let nearest = names
        .iter()
        .filter(|name| shared(name) >= 3)
        .max_by_key(|name| shared(name));
    let said = match (nearest, names.is_empty()) {
        (Some(name), _) => format!("did you mean {name}?"),
        (None, true) => "it has none".to_owned(),
        (None, false) => {
            let mut listed = names[..names.len().min(LISTED_PARAMS)].join(", ");
            if names.len() > LISTED_PARAMS {
                listed.push_str(", …");
            }
            format!("it has {listed}")
        }
    };
    format!("the program has no parameter {unused}; {said}")
}
