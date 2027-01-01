//! What the panel over a companion view shows of a thing: what its id names, asked of the daemon once
//! (`fwd_core::project_graph::ProjectGraph::follow_any`), then the app's own view of it in full. A thing
//! the app has no view of in full, an intention, a memory or a relation, is one line that names it. A
//! record of another project stands under a note that says so, and what stands beneath the note does not
//! name that project again.

use crate::followed::Answer;
use crate::referents::Models;
use crate::session::graph;
use crate::store::ProjectSaidAbove;
use crate::thread::Model;
use crate::{modes, scope_row};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use fwd_core::ops::{self, Kind};
use fwd_core::project_graph::{Followed, Referent, Whose};
use leptos::context::Provider;
use leptos::prelude::*;

/// What an id names, as the daemon answered.
#[derive(Clone, PartialEq, Debug)]
pub struct Thing {
    /// Its id now, another than the one asked for where that was one it had before it was renumbered.
    pub id: EntityId,
    kind: Kind,
    /// Its name as it was when it was read, from which the panel takes its own.
    name: String,
    project: Whose,
}

/// What `id` names, or what the page can say of an id that gave nothing.
pub async fn read(id: EntityId) -> Result<Thing, Answer> {
    let failed = |why: String| Answer::Failed(why);
    match graph().follow_any(id).await.map_err(|e| failed(e.to_string()))? {
        Followed::Held { record, project, found } => {
            let (kind, name) = named(&found).map_err(|e| failed(e.to_string()))?;
            Ok(Thing { id: record, kind, name, project })
        }
        Followed::NotHeld => Err(Answer::NotHeld),
    }
}

/// The kind of what an id names, and its name as the command line has it, but for a touch of a memory,
/// which that names by an id: a companion view shows none in a name.
fn named(found: &Referent) -> Result<(Kind, String), PropertyAccessError> {
    match found {
        Referent::Touch { .. } => Ok((Kind::Relation, "a touch of a memory".into())),
        found => ops::named(found),
    }
}

/// The model by which the app draws a thing of the kind `kind` in full; none for one it has no such view
/// of.
fn model(kind: Kind) -> Option<Model> {
    match kind {
        Kind::Task => Some(Model::Task),
        Kind::Message => Some(Model::Message),
        Kind::Decision => Some(Model::Decision),
        Kind::Scope => Some(Model::Scope),
        Kind::Anchor => Some(Model::Anchor),
        Kind::Principal => Some(Model::Principal),
        Kind::Relation | Kind::Intention | Kind::Memory | Kind::Notification => None,
    }
}

/// The line that stands for a thing of the kind `kind` that the app has no view of in full. A relation's
/// name says what it is.
fn line(kind: Kind, name: &str) -> String {
    match kind {
        Kind::Intention => format!("An intention: {name}"),
        Kind::Memory => format!("A memory: {name}"),
        _ => name.into(),
    }
}

/// What stands above a thing of the kind `kind` that is a record of the project `project`, another than
/// the page's: what the person can do with it here. The core refuses its other changes, and what has no
/// box to write in can only be read.
fn elsewhere(kind: Kind, project: &str) -> String {
    let here = format!("This is in the project {project}.");
    match model(kind) {
        Some(Model::Task | Model::Decision | Model::Message | Model::Anchor) => {
            format!("{here} You can read it, reply and comment here; ask for any other change in a comment.")
        }
        Some(Model::Scope | Model::Principal) | None => here,
    }
}

/// What `draw` draws of a record of `project`: where that is another than the page's, which the note above
/// it names, the views it draws are told so.
fn beneath_the_note(project: &Whose, draw: impl FnOnce() -> AnyView + Send + 'static) -> AnyView {
    match project {
        Whose::This => draw(),
        Whose::Other(project) => {
            view! { <Provider value=ProjectSaidAbove(project.record)>{draw()}</Provider> }.into_any()
        }
    }
}

impl Thing {
    /// The model by which the app's own view draws it, from the app's store; none for one that is a line.
    pub fn model(&self) -> Option<Model> {
        model(self.kind)
    }

    /// Its name, with its project's after it where that is another than the page's.
    pub fn name(&self) -> String {
        ops::in_project(self.name.clone(), &self.project)
    }

    pub fn is_message(&self) -> bool {
        self.kind == Kind::Message
    }

    /// Its name as a sentence has it, in quotation marks, which the name of a message has already.
    pub fn name_in_a_sentence(&self) -> String {
        let name = match self.kind {
            Kind::Message => self.name.clone(),
            _ => format!("“{}”", self.name),
        };
        ops::in_project(name, &self.project)
    }

    /// The note above a record of another project ([`elsewhere`]).
    pub fn note(&self) -> Option<AnyView> {
        let Whose::Other(project) = &self.project else { return None };
        Some(view! { <p class="reading-note">{elsewhere(self.kind, &project.name)}</p> }.into_any())
    }

    /// The thing itself. The app's store must be open for one that has a [`model`](Self::model).
    pub fn view(&self) -> AnyView {
        let id = self.id;
        match self.model() {
            None => view! { <p>{line(self.kind, &self.name)}</p> }.into_any(),
            Some(model) => beneath_the_note(&self.project, move || match model {
                // Its full mode is the form the Scopes page edits it in.
                Model::Scope => scope_row::heading(id),
                model => modes::full(id, &Models::one(model)),
            }),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use fwd_core::model::{DecisionStatus, MessageStatus, RelationKind, ScopeStatus, StoredRelationKind, TaskStatus};
    use fwd_core::project_graph::ProjectRecord;
    use uuid::Uuid;

    fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// A record of the page's own project.
    pub fn thing_named(kind: Kind, name: &str) -> Thing {
        Thing { id: id(1), kind, name: name.into(), project: Whose::This }
    }

    /// What the panel draws of a thing that is one line, as a reader sees it.
    fn drawn(kind: Kind, name: &str) -> String {
        thing_named(kind, name).view().to_html()
    }

    /// Every kind of record a text may cite: the six the app has a view of in full are drawn by it, and
    /// each of the others is one line that says what it is.
    #[test]
    fn each_kind_a_text_may_cite_has_the_apps_view_or_a_line() {
        let views: Vec<_> = ops::MENTIONABLE.iter().filter_map(|kind| model(*kind)).collect();
        let six = [Model::Task, Model::Message, Model::Decision, Model::Scope, Model::Anchor, Model::Principal];
        assert_eq!(views, six);
        for model in views {
            assert!(modes::kind(&Models::one(model)).is_some(), "{model:?}");
        }
        for (kind, name, says) in [
            (Kind::Intention, "Nothing clicked leaves the page", "An intention: Nothing clicked leaves the page"),
            (Kind::Memory, "Ask before a push", "A memory: Ask before a push"),
            (Kind::Relation, "a touch of a memory", "a touch of a memory"),
        ] {
            assert!(model(kind).is_none(), "{kind:?}");
            let drawn = drawn(kind, name);
            assert!(drawn.contains(&format!(">{says}<")), "{drawn}");
        }
    }

    /// What the daemon answers of each kind but an intention and a memory, whose titles only a store's
    /// record has: among them a relation of a kind a later build added, and a touch, which no id names.
    #[test]
    fn what_an_id_names_is_told_by_its_kind_and_its_name() {
        let relation = |kind| Referent::Relation { kind };
        for (found, kind, name) in [
            (Referent::Task { title: "Ship it".into(), status: TaskStatus::Done }, Kind::Task, "Ship it"),
            (
                Referent::Decision { number: 7, title: "One page".into(), status: DecisionStatus::Accepted },
                Kind::Decision,
                "D7 (One page)",
            ),
            (Referent::Scope { title: "web".into(), status: ScopeStatus::Active }, Kind::Scope, "web"),
            (
                Referent::Message { words: "Which door?".into(), status: MessageStatus::Active },
                Kind::Message,
                "“Which door?”",
            ),
            (Referent::Anchor { path: "a.rs".into(), lines: None }, Kind::Anchor, "a.rs"),
            (Referent::Principal { handle: "ann".into() }, Kind::Principal, "@ann"),
            (relation(StoredRelationKind::Known(RelationKind::DependsOn)), Kind::Relation, "a depends_on relation"),
            (
                relation(StoredRelationKind::Unknown("echoes".into())),
                Kind::Relation,
                "a relation of a kind this build does not know, `echoes`",
            ),
            (Referent::Touch { memory: id(4) }, Kind::Relation, "a touch of a memory"),
        ] {
            assert_eq!(named(&found).unwrap(), (kind, name.to_string()));
        }
    }

    /// A view of the app drawn in the panel, and one within it that is drawn again later: beneath the note of
    /// a record of beta both are told that beta has been named, and for a record of the page's own, which has
    /// no note, neither is told anything.
    #[test]
    fn the_views_beneath_the_note_are_told_which_project_it_names() {
        let told = || format!("{:?}", use_context::<ProjectSaidAbove>());
        let drawn = |project| {
            let view = beneath_the_note(&project, move || view! { <p>{told()}</p> <p>{move || told()}</p> }.into_any());
            view.to_html()
        };
        let beta = ProjectRecord { record: id(9), uuid: Uuid::nil(), name: "beta".into() };
        let named = format!("{:?}", Some(ProjectSaidAbove(beta.record)));
        // The owner that the page's own root gives the views.
        Owner::new().with(|| {
            assert_eq!(drawn(Whose::Other(beta)).matches(&named).count(), 2);
            assert_eq!(drawn(Whose::This).matches("None").count(), 2);
        });
    }

    /// A task and a scope of another project: each says which, the scope has no box to ask for a change
    /// in, and the panel's name for each has the project's after it. One of the page's own says nothing.
    #[test]
    fn a_record_of_another_project_says_so_and_what_can_be_done_with_it_here() {
        let beta = Whose::Other(ProjectRecord { record: id(9), uuid: Uuid::nil(), name: "beta".into() });
        let thing = |kind, project| Thing { id: id(1), kind, name: "Ship it".into(), project };
        let note = |thing: &Thing| thing.note().map(|note| note.to_html()).unwrap_or_default();
        let task = thing(Kind::Task, beta.clone());
        assert!(
            note(&task).contains("in the project beta. You can read it, reply and comment here"),
            "{}",
            note(&task)
        );
        assert_eq!(task.name(), "Ship it in beta");
        let scope = note(&thing(Kind::Scope, beta));
        assert!(scope.contains(">This is in the project beta.<"), "{scope}");
        let own = thing(Kind::Task, Whose::This);
        assert_eq!((note(&own), own.name()), (String::new(), "Ship it".to_string()));
    }

    /// A sentence has a thing's name in quotation marks, once: a message is named by its words, which stand
    /// in them already. The project of another's record stands outside them.
    #[test]
    fn a_sentence_has_a_things_name_in_quotation_marks_once() {
        let beta = Whose::Other(ProjectRecord { record: id(9), uuid: Uuid::nil(), name: "beta".into() });
        for (kind, name, project, says) in [
            (Kind::Task, "Ship it", Whose::This, "“Ship it”"),
            (Kind::Message, "“Which door?”", Whose::This, "“Which door?”"),
            (Kind::Task, "Ship it", beta.clone(), "“Ship it” in beta"),
            (Kind::Message, "“Which door?”", beta, "“Which door?” in beta"),
        ] {
            assert_eq!(Thing { id: id(1), kind, name: name.into(), project }.name_in_a_sentence(), says);
        }
    }
}
