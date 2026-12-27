//! What `fwd admin migrate` answers.

use serde_json::{Map, Value as Json};

/// The steps of the command that give what they changed as a list.
const LISTS: [&str; 11] = [
    "assigned",
    "intentions_moved",
    "members",
    "placed_in_recorded_scope",
    "readdressed",
    "readers",
    "renamed",
    "repositories_moved",
    "roles_cleared",
    "scopes_cleared",
    "visitors",
];
/// The one that gives the principal it gave the role to, or null.
const TRIAGE: &str = "triage";

/// Why an answer does not say that nothing was changed.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unlike {
    #[error("it is no JSON object")]
    NoObject,
    #[error("it is without {}, by which this conversion knows the command", .0.join(", "))]
    Without(Vec<&'static str>),
    #[error("it has {}, which this conversion does not know", .0.join(", "))]
    With(Vec<String>),
    #[error("it names changes, under {}", .0.join(", "))]
    Changed(Vec<&'static str>),
}

/// Requires of `answer` that it is whole and says that nothing was changed.
pub fn require_nothing_changed(answer: &[u8]) -> Result<(), Unlike> {
    let mut answer: Map<String, Json> = serde_json::from_slice(answer).map_err(|_| Unlike::NoObject)?;
    let (mut without, mut changed) = (Vec::new(), Vec::new());
    for (key, nothing) in LISTS.map(|list| (list, Json::Array(Vec::new()))).into_iter().chain([(TRIAGE, Json::Null)]) {
        match answer.remove(key) {
            None => without.push(key),
            Some(said) if said != nothing => changed.push(key),
            Some(_) => {}
        }
    }
    if !without.is_empty() {
        return Err(Unlike::Without(without));
    }
    if !answer.is_empty() {
        return Err(Unlike::With(answer.into_iter().map(|(key, _)| key).collect()));
    }
    match changed.is_empty() {
        true => Ok(()),
        false => Err(Unlike::Changed(changed)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What `require_nothing_changed` says of the answer that nothing was changed once `alter` has altered it.
    fn said_of(alter: impl FnOnce(&mut Map<String, Json>)) -> Result<(), Unlike> {
        let mut answer: Map<String, Json> = LISTS.map(|list| (list.to_owned(), json!([]))).into_iter().collect();
        answer.insert(TRIAGE.to_owned(), Json::Null);
        alter(&mut answer);
        require_nothing_changed(&serde_json::to_vec(&answer).unwrap())
    }

    #[test]
    fn eleven_empty_lists_and_no_triage_are_nothing_changed() {
        assert_eq!(said_of(|_| {}), Ok(()));
    }

    #[test]
    fn an_answer_that_names_something_under_any_key_is_a_change() {
        for key in LISTS {
            assert_eq!(said_of(|answer| answer[key] = json!(["one"])), Err(Unlike::Changed(vec![key])));
        }
        let triage = json!({"id": "one", "handle": "teal"});
        assert_eq!(said_of(|answer| answer[TRIAGE] = triage), Err(Unlike::Changed(vec![TRIAGE])));
        // Nor is something of another kind an empty list.
        assert_eq!(said_of(|answer| answer["members"] = Json::Null), Err(Unlike::Changed(vec!["members"])));
    }

    #[test]
    fn an_answer_with_a_key_less_or_a_key_more_or_that_is_none_is_not_taken_for_one() {
        for key in LISTS.into_iter().chain([TRIAGE]) {
            assert_eq!(said_of(|answer| _ = answer.remove(key)), Err(Unlike::Without(vec![key])));
        }
        let more = said_of(|answer| _ = answer.insert("edges_moved".to_owned(), json!([])));
        assert_eq!(more, Err(Unlike::With(vec!["edges_moved".to_owned()])));
        for none in ["", "nothing to carry over", "[]", "{\"assigned\": []"] {
            assert_eq!(require_nothing_changed(none.as_bytes()), Err(Unlike::NoObject));
        }
    }
}
