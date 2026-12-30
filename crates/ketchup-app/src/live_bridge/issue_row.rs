//! One issue, or one change of it, as a bounded row of an answer.
use serde_json::{Value, json};

const MAX_ISSUE_BYTES: usize = 1024;

/// One issue reduced to its scalar fields and what was measured when it is too
/// large for a frame.
pub(super) fn compact_issue(issue: &Value) -> Value {
    if serde_json::to_vec(issue).map_or(0, |bytes| bytes.len()) <= MAX_ISSUE_BYTES {
        return issue.clone();
    }
    let mut compact = serde_json::Map::new();
    let mut size = 0;
    // What was measured goes before the sentences, which may fill the row.
    let is_measured = |key: &str| key.starts_with("measured");
    let (measured, others): (Vec<_>, Vec<_>) =
        (issue.as_object().into_iter().flatten()).partition(|(key, _)| is_measured(key));
    for (key, value) in measured.into_iter().chain(others) {
        let kept = value.is_string() || value.is_number() || value.is_boolean() || is_measured(key);
        let length = serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len());
        if kept && size + key.len() + length < MAX_ISSUE_BYTES {
            size += key.len() + length;
            compact.insert(key.clone(), value.clone());
        }
    }
    compact.insert("truncated".to_owned(), json!(true));
    Value::Object(compact)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review run 2012: a row too large for a frame lost all but its sentences.
    #[test]
    fn a_row_cut_short_keeps_what_was_measured() {
        let measured = json!({"value": 0.5, "unit": "mm",
            "required": {"comparison": ">=", "value": 4.0}});
        let row = json!({"hint": "h".repeat(900), "message": "m".repeat(900),
            "kind": "wall_too_thin", "parts": ["plate"],
            "measured": measured, "measured_before": measured});
        let compact = compact_issue(&row);
        assert_eq!(compact["truncated"], true);
        assert_eq!(compact["measured"], measured);
        assert_eq!(compact["measured_before"], measured);
        assert_eq!(compact["kind"], "wall_too_thin");
    }
}
