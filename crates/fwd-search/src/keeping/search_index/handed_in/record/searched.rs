//! What of a record is searched and what of it is embedded, both made from the title and the body that
//! its fields give, by one rule for every caller.

use super::{RecordFields, VersionedRecord};
use fwd_core::search_contract::modules::embedded_text::EmbeddedText;
use sha2::{Digest, Sha256};

/// The title and the body of a record as its fields give them.
fn title_and_body<'a>(fields: &RecordFields<'a>) -> (&'a str, String) {
    match *fields {
        RecordFields::Task { title, what, why, done_when, labels } => {
            // A label is a word someone would look for the task by, as any word of its text is.
            let parts = [what, why, done_when].into_iter().chain(labels.iter().map(String::as_str));
            (title, parts.collect::<Vec<_>>().join("\n"))
        }
        RecordFields::Decision { title, decision, context, consequences, .. } => {
            (title, [decision, context, consequences].join("\n"))
        }
        RecordFields::Message { text, .. } => ("", text.to_owned()),
        RecordFields::Intention { title, description } => (title, description.to_owned()),
        RecordFields::Scope { title, purpose } => (title, purpose.to_owned()),
    }
}

impl VersionedRecord<'_> {
    /// What an embedding model is given of the record. A decision's number is not in it: it means
    /// nothing to a model.
    pub(crate) fn embedded_text(&self) -> EmbeddedText {
        let (title, body) = title_and_body(&self.fields);
        EmbeddedText::of(title, &body)
    }
}

/// The title and the body a record is searched by: a word of the title counts for more than one
/// of the body.
pub(in crate::keeping::search_index) struct Searched {
    pub(in crate::keeping::search_index) title: String,
    pub(in crate::keeping::search_index) body: String,
}

impl Searched {
    pub(in crate::keeping::search_index) fn of(fields: &RecordFields<'_>) -> Searched {
        let (title, body) = title_and_body(fields);
        // A decision is cited by its number, so the number is the first word of its title.
        let title = match fields.number() {
            Some(number) => format!("D{number} {title}"),
            None => title.to_owned(),
        };
        Searched { title, body }
    }

    /// A hash that differs whenever the title or the body does, which is all the file keeps of
    /// them. The title's length goes in first, so that no text moved from the one to the other
    /// hashes alike.
    pub(super) fn hash(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update((self.title.len() as u64).to_le_bytes());
        hasher.update(&self.title);
        hasher.update(&self.body);
        hasher.finalize().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::VersionedRecord;
    use crate::keeping::search_index::made_up::{self, Tested};

    #[test]
    fn text_moved_between_a_title_and_a_body_changes_the_hash() {
        let hash = |title: &str, body: &str| Searched { title: title.into(), body: body.into() }.hash();
        assert_ne!(hash("Count the", " lanterns"), hash("Count", " the lanterns"));
        assert_eq!(hash("Count", " the lanterns"), hash("Count", " the lanterns"));
    }

    #[test]
    fn a_tasks_labels_and_a_decisions_number_are_among_their_words() -> Tested {
        let mut scratch = made_up::search_index()?;
        let labels = ["harbour".to_string(), "night watch".to_string()];
        let task = VersionedRecord {
            fields: RecordFields::Task {
                title: "Count the lanterns",
                what: "",
                why: "",
                done_when: "",
                labels: &labels,
            },
            ..made_up::task("task-a", "")
        };
        scratch.hand_in(&task)?;
        scratch.hand_in(&made_up::decision("decision-a", 9001, "Lanterns are counted at dusk"))?;

        assert_eq!(made_up::holding(&scratch, "harbour")?, ["task-a"]);
        assert_eq!(made_up::holding(&scratch, "watch")?, ["task-a"], "each word of a label is a word");
        assert_eq!(made_up::holding(&scratch, "D9001")?, ["decision-a"]);
        Ok(())
    }

    #[test]
    fn a_decisions_number_is_not_embedded() {
        let fields = RecordFields::Decision {
            number: 9001,
            title: "Lanterns are counted at dusk",
            decision: "Count them",
            context: "",
            consequences: "",
            scope: None,
        };
        let decision = VersionedRecord { fields, ..made_up::task("decision-a", "") };
        assert_eq!(decision.embedded_text().as_str(), "Lanterns are counted at dusk\nCount them");
    }

    #[test]
    fn each_kind_is_searched_by_the_fields_named_for_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = RecordFields::Task {
            title: "tasktitle",
            what: "taskwhat",
            why: "taskwhy",
            done_when: "taskdone",
            labels: &[],
        };
        let decision = RecordFields::Decision {
            number: 7,
            title: "decisiontitle",
            decision: "decisionruling",
            context: "decisioncontext",
            consequences: "decisionconsequences",
            scope: None,
        };
        let records = [
            ("task-a", task),
            ("decision-a", decision),
            ("question-a", made_up::message(true, "questiontext")),
            ("comment-a", made_up::message(false, "commenttext")),
            ("intention-a", RecordFields::Intention { title: "intentiontitle", description: "intentiondescription" }),
            ("scope-a", RecordFields::Scope { title: "scopetitle", purpose: "scopepurpose" }),
        ];
        for (id, fields) in records {
            scratch.hand_in(&VersionedRecord { id, fields, ..made_up::task(id, "") })?;
        }

        for (word, id) in [
            ("tasktitle", "task-a"),
            ("taskwhat", "task-a"),
            ("taskwhy", "task-a"),
            ("taskdone", "task-a"),
            ("decisiontitle", "decision-a"),
            ("decisionruling", "decision-a"),
            ("decisioncontext", "decision-a"),
            ("decisionconsequences", "decision-a"),
            ("questiontext", "question-a"),
            ("commenttext", "comment-a"),
            ("intentiontitle", "intention-a"),
            ("intentiondescription", "intention-a"),
            ("scopetitle", "scope-a"),
            ("scopepurpose", "scope-a"),
        ] {
            assert_eq!(made_up::holding(&scratch, word)?, [id], "{word}");
        }
        let kinds: Vec<(String, String)> = scratch
            .conn
            .prepare("SELECT id, kind FROM record ORDER BY id")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let kinds: Vec<(&str, &str)> = kinds.iter().map(|(id, kind)| (id.as_str(), kind.as_str())).collect();
        assert_eq!(
            kinds,
            [
                ("comment-a", "comment"),
                ("decision-a", "decision"),
                ("intention-a", "intention"),
                ("question-a", "question"),
                ("scope-a", "scope"),
                ("task-a", "task")
            ]
        );
        Ok(())
    }
}
