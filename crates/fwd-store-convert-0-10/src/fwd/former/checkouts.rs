//! What a project's `checkouts.json` becomes. fwd keeps it beside the store: the checkouts of the project on the
//! machine, each with the id of the scope that it is bound to. As anywhere in the store, a string that is the id
//! of a record and nothing else becomes the record's new one.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::translation::Translation;

#[derive(Debug, PartialEq, Eq)]
pub struct Checkouts {
    /// The file, which differs from the former one in the ids alone.
    pub text: String,
    pub ids_of_records: usize,
    /// Each stays as it is.
    pub ids_of_nothing: Vec<Id32>,
}

#[derive(Debug, thiserror::Error)]
pub enum CheckoutsError {
    #[error("it is no JSON: {0}")]
    NotJson(#[from] serde_json::Error),
    #[error("it names record {0}, which is not carried")]
    NotCarried(Id32),
    #[error("it has record {0} for a key, and no rule says what that becomes")]
    IdIsKey(Id32),
    #[error("it has an id written with escapes, which fwd does not write")]
    Escaped,
}

impl Checkouts {
    pub fn of(text: &str, survey: &Survey, translation: &Translation) -> Result<Self, CheckoutsError> {
        let json: Json = serde_json::from_str(text)?;
        let id_of = |string: &str| Id32::from_base64(string).ok();
        let mut new_ids = BTreeMap::new();
        let (mut ids_of_records, mut ids_of_nothing) = (0, Vec::new());
        let mut open = vec![&json];
        while let Some(value) = open.pop() {
            match value {
                Json::String(string) => match id_of(string) {
                    Some(id) if survey.index.contains_key(&id) => {
                        let new = translation.record_ids.get(&id).ok_or(CheckoutsError::NotCarried(id))?;
                        new_ids.insert(string, new.to_base64());
                        ids_of_records += 1;
                    }
                    Some(id) => ids_of_nothing.push(id),
                    None => {}
                },
                Json::Array(items) => open.extend(items),
                Json::Object(entries) => {
                    let mut keys = entries.keys().filter_map(|key| id_of(key));
                    if let Some(id) = keys.find(|id| survey.index.contains_key(id)) {
                        return Err(CheckoutsError::IdIsKey(id));
                    }
                    open.extend(entries.values());
                }
                Json::Null | Json::Bool(_) | Json::Number(_) => {}
            }
        }

        // Changed in the text and not written from the JSON, which has lost the order of the keys. An id between
        // two quotation marks is a whole string: inside another one a mark has a backslash before it.
        let (mut carried, mut changed) = (text.to_owned(), 0);
        for (old, new) in new_ids {
            let old = format!("\"{old}\"");
            changed += carried.matches(&old).count();
            carried = carried.replace(&old, &format!("\"{new}\""));
        }
        match changed == ids_of_records {
            true => Ok(Self { text: carried, ids_of_records, ids_of_nothing }),
            false => Err(CheckoutsError::Escaped),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::converted::FIXTURE;
    use crate::testing::fixture;

    fn carried(text: &str) -> Result<Checkouts, CheckoutsError> {
        Checkouts::of(text, &FIXTURE.old, &FIXTURE.conversion.translation)
    }

    /// A record that is carried, and one that is not.
    fn a_scope_and_the_root() -> (Id32, Id32) {
        let not_carried = |record: &Id32| !FIXTURE.conversion.translation.record_ids.contains_key(record);
        let root = FIXTURE.old.records.iter().map(|record| record.id).find(not_carried).unwrap();
        (fixture::scope_with_a_checkout(), root)
    }

    #[test]
    fn a_scope_is_named_by_its_new_id_and_nothing_else_of_the_file_changes() {
        let (scope, _) = a_scope_and_the_root();
        let nothing = Id32([7; 32]);
        let text =
            |scope: &str| format!("[\n  {{\"scope\":\"{scope}\", \"head\": \"\\\"{scope}\\\"\"}},\n[\"{nothing}\"]]\n");
        let given = text(&scope.to_base64());
        let new = FIXTURE.new_id(&scope).to_base64();
        let expected = given.replacen(&scope.to_base64(), &new, 1);
        let expected = Checkouts { text: expected, ids_of_records: 1, ids_of_nothing: vec![nothing] };
        assert_eq!(carried(&given).unwrap(), expected);
    }

    #[test]
    fn a_file_for_which_there_is_no_rule_is_refused() {
        let (scope, root) = a_scope_and_the_root();
        assert!(matches!(carried("[{]"), Err(CheckoutsError::NotJson(_))));
        assert!(matches!(carried(&format!("[\"{root}\"]")), Err(CheckoutsError::NotCarried(id)) if id == root));
        let key = carried(&format!("[{{\"{scope}\": 1}}]"));
        assert!(matches!(key, Err(CheckoutsError::IdIsKey(id)) if id == scope));
        let scope = scope.to_base64();
        let escaped = format!("[\"\\u{:04x}{}\"]", scope.as_bytes()[0], &scope[1..]);
        assert!(matches!(carried(&escaped), Err(CheckoutsError::Escaped)));
    }
}
