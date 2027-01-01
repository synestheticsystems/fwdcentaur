//! What a message's text names, drawn as the lozenges of what it names (docs/DECISIONS.md,
//! "Inline references are shadowed by `mention` edges", 2026-09-28: each reference draws as "the
//! lozenge render component for the (first) member model of that entity"). The posting path
//! stores every reference as the entity's whole id in double brackets (`[[<id>]]`), whatever the
//! writer typed (`@handle`, an id's first characters, `D12`), and writes a `mention` edge beside
//! it, which lets the thing named list the message under "mentioned in" (`lozenges.rs`). The text
//! keeps an id its entity had before it was renumbered, so the page asks which record each id names
//! now (`store::current`), looks that record up among those it holds, the project's own first, and
//! draws the lozenge of the first model it finds; one it does not hold draws as a lozenge with its
//! short id. Text written before references were stored as ids kept `@handle` as typed: a bare
//! `@handle` draws as the person's lozenge when a principal has that handle, and stays text
//! otherwise; so does anything in double brackets that is not an id.
//! The texts of a task and of a ruling, which are stored as typed, are drawn by the same rules on
//! their panels (`tasks.rs`, `decisions.rs`).
//!
//! A file a message names at a version (`fwd_core::file_mention`) is stored as its whole-file
//! highlight's id with the version after an at-sign (`[[<id>@<version>]]`), and draws as a lozenge
//! naming the highlight's path and the version the text names, since the highlight serves every
//! version that holds the same bytes.
//!
//! What counts as a reference is `fwd_core::references::find`'s answer, the one the posting path
//! reads by, so code (a code span, a fenced block) stays text here too. What each reference draws
//! as is worked out as data first ([`resolve`]) and tested natively.

use crate::lozenges::{FileVersion, Target};
use crate::referents::Mode;
use crate::thread::Model;
use crate::{anchor_row, fmt, lozenges, modes, person, store, thread};
use ankurah::EntityId;
use fwd_core::file_mention::Version;
use fwd_core::references::{find, Written};
use leptos::prelude::*;

/// What a stretch of a message's text draws as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drawn<I> {
    Text(String),
    /// The lozenge of the entity with this id.
    Entity(I),
    /// A whole file a mention names: the whole-file highlight with this id, at the version the
    /// text names.
    File(I, Version),
}

/// Adds `text` to what is drawn, joined to the text before it.
fn push_text<I>(drawn: &mut Vec<Drawn<I>>, text: &str) {
    if text.is_empty() {
        return;
    }
    match drawn.last_mut() {
        Some(Drawn::Text(before)) => before.push_str(text),
        _ => drawn.push(Drawn::Text(text.to_string())),
    }
}

/// What `text` draws as: each reference in it whose entity `id` (for what stands in double
/// brackets) or `handle` (for an `@handle`) finds, as that entity's lozenge, and a file mention
/// (an id, an at-sign and a version a stored mention writes, `fwd_core::references::Named`) as the
/// file at its version; every other stretch, a reference nothing was found for among them, as the
/// text it was, joined to the text around it.
pub fn resolve<I>(text: &str, id: impl Fn(&str) -> Option<I>, handle: impl Fn(&str) -> Option<I>) -> Vec<Drawn<I>> {
    let mut drawn = Vec::new();
    let mut from = 0;
    for found in find(text) {
        push_text(&mut drawn, &text[from..found.range.start]);
        let entity = match &found.written {
            Written::Bracketed(inner) => match inner.split_once('@') {
                Some((at, version)) => id(at).zip(Version::parse(version)).map(|(file, v)| Drawn::File(file, v)),
                None => id(inner).map(Drawn::Entity),
            },
            Written::Handle(name) => handle(name).map(Drawn::Entity),
        };
        match entity {
            Some(entity) => drawn.push(entity),
            None => push_text(&mut drawn, &text[found.range.clone()]),
        }
        from = found.range.end;
    }
    push_text(&mut drawn, &text[from..]);
    drawn
}

/// What `text` draws as, from the page's standing queries: any id that reads as one is its
/// entity's, held or not, and a handle is the principal's who has it, while no other principal of
/// the project has it too (`fwd_core::naming::by_name`). An id is given as the text holds it: it
/// may be one an entity had before it was renumbered, and whatever draws it asks which record it
/// names now (`store::current`), an answer the page may have to wait for.
fn resolved(text: &str) -> Vec<Drawn<EntityId>> {
    let handle = |name: &str| match fwd_core::naming::by_name(&store::principals(), name, None).as_slice() {
        [one] => Some(one.id()),
        _ => None,
    };
    resolve(text, |inner| inner.parse::<EntityId>().ok(), handle)
}

/// A message's text with each reference drawn as the lozenge of what it names. Each lozenge asks
/// which record its id names now and looks that entity up in its own closure, so the text around
/// it does not redraw when the daemon answers for an id from before the renumbering, or when the
/// entity arrives or changes.
pub fn content(text: &str) -> AnyView {
    resolved(text)
        .into_iter()
        .map(|drawn| match drawn {
            Drawn::Text(text) => text.into_any(),
            Drawn::Entity(id) => (move || {
                let id = store::current(id);
                modes::draw(Mode::Embedded, Mode::Lozenge, id, &modes::models_of(id))
            })
            .into_any(),
            Drawn::File(id, version) => {
                let version = FileVersion::of(&version);
                (move || lozenges::single(Target::File(store::current(id), version))).into_any()
            }
        })
        .collect::<Vec<_>>()
        .into_any()
}

/// One text of a record on its panel: `label` over `text`, whose references are drawn as in a message's
/// text ([`content`]); nothing where the text is blank. A record keeps its texts as typed, unresolved, so the
/// start of an id stays text. The text finds what it names in a closure of its own, since a handle is looked
/// up among the principals, one of which changes at every write: the text is then drawn again, and not the
/// rest of the panel, where a note may be being written.
pub fn labelled(label: &'static str, text: String) -> Option<impl IntoView> {
    (!text.trim().is_empty())
        .then(|| view! { <section class="prose"><h4>{label}</h4><p>{move || content(&text)}</p></section> })
}

/// A message's stored text as its writer would type it again, for the box that edits it: each
/// reference as `as_typed` gives the record it names ([`as_typed`]), and by the start of its id in
/// double brackets where that gives nothing (`fwd_core::references::editable`). `current` says
/// which record an id names now (`store::current`), since the text may name it by an id it had
/// before it was renumbered; the start written is of the id the text holds, which the edit resolves
/// whether it is the record's present one or a former one. The text is worked out once, in the click
/// that opens the box, and not read again: what is looked up for it is named by a reader of its own,
/// gone when it is done, so that nothing of it stays named by whatever reader the caller runs in.
pub fn editable(
    text: &str,
    current: impl Fn(EntityId) -> EntityId,
    as_typed: impl Fn(EntityId) -> Option<Written>,
) -> String {
    let reader = Owner::new();
    let typed = reader.with(|| untrack(|| fwd_core::references::editable(text, |id| as_typed(current(id)))));
    reader.cleanup();
    typed
}

/// The record `id` as a person would type it, as the page's standing queries name it: a person by
/// `@handle` while no other principal of the project has the handle, since one that two share would
/// be refused when the edit is saved, and a decision of the project by `[[D12]]`, since its number
/// names the project's own. None for anything else, which goes by its id.
pub fn as_typed(id: EntityId) -> Option<Written> {
    match store::kind_of(id)? {
        Model::Principal => store::unique_handle(id).map(Written::Handle),
        Model::Decision => store::decision(id)
            .filter(|(d, _)| store::is_this_projects(d))
            .and_then(|(d, _)| d.number().ok())
            .map(|n| Written::Bracketed(format!("D{n}"))),
        _ => None,
    }
}

/// `text` with each reference named in words, where a lozenge cannot go (a lozenge's own name, a
/// preview, a list item, an inbox card's line), as the CLI's text output names them: a person by
/// `@handle`, anything else in brackets, a task by its title and the rest as it names itself where
/// it shows again ("[D12 Assignment is a field]").
pub fn plain(text: &str) -> String {
    resolved(text)
        .into_iter()
        .map(|drawn| match drawn {
            Drawn::Text(text) => text,
            Drawn::Entity(id) => {
                let id = store::current(id);
                let models = modes::models_of(id);
                match Target::by_models(id, &models) {
                    Target::Principal(id) => {
                        format!("@{}", person::name(id).unwrap_or_else(|| thread::name(id, &models)))
                    }
                    Target::Task(id) => format!(
                        "[{}]",
                        store::task(id)
                            .map(|(t, (title, ..))| store::named(title.title().unwrap_or_default(), &t))
                            .unwrap_or_else(|| thread::name(id, &models))
                    ),
                    _ => format!("[{}]", thread::name(id, &models)),
                }
            }
            Drawn::File(id, version) => {
                let id = store::current(id);
                format!("[{}]", anchor_row::file_name(id, &version).unwrap_or_else(|| fmt::short(id)))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The page's lookups, with one principal, alice, whose id is `id(50)`.
    fn draw(text: &str) -> Vec<Drawn<EntityId>> {
        resolve(text, |inner| inner.parse::<EntityId>().ok(), |name| (name == "alice").then(|| id(50)))
    }

    #[test]
    fn references_draw_as_what_they_name_and_the_rest_stays_text() {
        let (task, other) = (id(1), id(9));
        let text = format!("ask @alice about [[{}]] and [[{}]], not @nobody.", task.to_base64(), other.to_base64());
        assert_eq!(
            draw(&text),
            vec![
                Drawn::Text("ask ".into()),
                Drawn::Entity(id(50)),
                Drawn::Text(" about ".into()),
                Drawn::Entity(task),
                Drawn::Text(" and ".into()),
                Drawn::Entity(other),
                Drawn::Text(", not @nobody.".into()),
            ],
            "a handle nobody has stays as written, joined to the text around it"
        );
    }

    #[test]
    fn a_stored_reference_is_its_entitys_lozenge_whether_the_page_holds_it_or_not() {
        let unheld = id(7);
        assert_eq!(draw(&format!("[[{}]]", unheld.to_base64())), vec![Drawn::Entity(unheld)]);
    }

    #[test]
    fn what_is_not_an_id_or_a_handle_stays_text() {
        for text in ["[[D12]] and [[notanid]]", "mail t@example.com", "[[two words]]", "[[unclosed", "a lone @ here"] {
            assert_eq!(draw(text), vec![Drawn::Text(text.into())], "{text}");
        }
        assert_eq!(draw(""), vec![]);
    }

    #[test]
    fn a_file_mention_draws_as_the_file_at_the_version_its_text_names() {
        let file = id(3);
        let commit = "e13b8e216257b10dc4f3df4908ab34c26ed5497b";
        let text = format!("The primer is [[{f}@{commit}]], or [[{f}@worktree]] on disk", f = file.to_base64());
        assert_eq!(
            draw(&text),
            vec![
                Drawn::Text("The primer is ".into()),
                Drawn::File(file, Version::Commit(commit.into())),
                Drawn::Text(", or ".into()),
                Drawn::File(file, Version::Worktree),
                Drawn::Text(" on disk".into()),
            ]
        );
        // A version no stored mention writes, and a path the posting path never stores, stay text.
        for text in [format!("[[{}@HEAD]]", file.to_base64()), "[[docs/cli.md@index]]".into()] {
            assert_eq!(draw(&text), vec![Drawn::Text(text.clone())], "{text}");
        }
        // Its version, held by value for its lozenge, comes back whole.
        for version in [Version::Worktree, Version::Index, Version::Commit(commit.into())] {
            assert_eq!(FileVersion::of(&version).version(), version);
        }
    }

    #[test]
    fn code_stays_text_as_the_posting_path_reads_it() {
        let text = format!("run `@alice [[{}]]` then\n```\n@alice\n```\n", id(1).to_base64());
        assert_eq!(draw(&text), vec![Drawn::Text(text.clone())]);
    }

    #[test]
    fn an_edit_box_names_a_record_the_text_names_by_an_id_it_had_before() {
        // Person 1 had the id 11 before, decision 2 the id 12 and task 3 the id 13.
        let current = |named: EntityId| match named.to_bytes()[0] {
            n @ 11..=13 => id(n - 10),
            _ => named,
        };
        let as_typed = |record: EntityId| match record.to_bytes()[0] {
            1 => Some(Written::Handle("lead-sam".into())),
            2 => Some(Written::Bracketed("D12".into())),
            _ => None,
        };
        let stored = |person: u8, decision: u8, task: u8| {
            let [person, decision, task] = [person, decision, task].map(|n| id(n).to_base64());
            format!("should [[{person}]] read [[{decision}]] before [[{task}]]?")
        };
        let boxed = |task: u8| format!("should @lead-sam read [[D12]] before [[{}]]?", &id(task).to_base64()[..8]);
        assert_eq!(editable(&stored(1, 2, 3), current, as_typed), boxed(3), "by their present ids");
        assert_eq!(editable(&stored(11, 12, 13), current, as_typed), boxed(13), "by those they had before");
    }

    /// A task filed with no reason, and one whose reason is a blank line.
    #[test]
    fn a_text_that_is_blank_has_no_label_either() {
        for blank in ["", " \n"] {
            assert!(labelled("Why", blank.into()).is_none(), "{blank:?}");
        }
        assert!(labelled("Why", "the retry storms".into()).is_some());
    }
}
