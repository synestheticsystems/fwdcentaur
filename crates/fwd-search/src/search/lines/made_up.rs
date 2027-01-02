//! A made-up quay whose records are searched and printed: the two indexes, and a reader of the records.

use super::{PrintedRecord, PrintedScope, ReadError, ReadScope, RecordRead, RecordReader, Said};
use crate::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
use crate::keeping::search_index::handed_in::sweep::DRIFT_ALLOWED;
use crate::keeping::search_index::made_up::{self, Scratch, Tested, PROJECT};
use crate::made_up_modules::{counted, likeness_by, ComparesAll, CountsWords};
use crate::search::answer::Answer;
use crate::search::made_up::search_by;
use crate::search::searcher::Searcher;
use crate::search::SearchOptions;
use crate::SearchedKind;
use std::collections::{BTreeMap, BTreeSet};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

pub(super) struct Quay {
    pub(super) index: Scratch,
    pub(super) vectors: ComparesAll,
    embedder: CountsWords,
    records: BTreeMap<String, PrintedRecord>,
    /// The record a message is on, by the message's id.
    on: BTreeMap<String, String>,
    projects: BTreeMap<String, String>,
    /// The records whose values do not read.
    pub(super) does_not_read: BTreeSet<String>,
    /// The record whose read fails.
    pub(super) unreadable: Option<String>,
}

impl Quay {
    /// A quay with the project Harbour, filled whole, and twenty tasks that no test asks for.
    pub(super) fn new() -> Outcome<Quay> {
        let mut index = made_up::search_index()?;
        for n in 0..20 {
            index.hand_in(&made_up::task(&format!("another-{n}"), "Wind the clock"))?;
        }
        let mut sweep = index.sweep(DRIFT_ALLOWED)?;
        for n in 0..20 {
            sweep.hand_in(&made_up::task(&format!("another-{n}"), "Wind the clock"))?;
        }
        sweep.end()?;
        let projects = [(PROJECT, "Harbour"), ("project-b", "Shipyard")];
        Ok(Quay {
            index,
            vectors: ComparesAll::new("counts"),
            embedder: CountsWords::new("counts"),
            records: BTreeMap::new(),
            on: BTreeMap::new(),
            projects: projects.map(|(id, title)| (id.to_owned(), title.to_owned())).into(),
            does_not_read: BTreeSet::new(),
            unreadable: None,
        })
    }

    /// Holds `record`, which its reader shows in `state`.
    pub(super) fn add(&mut self, record: VersionedRecord<'_>, state: &str) -> Tested {
        self.index.hand_in(&record)?;
        let (title, number, said, scope) = match record.fields {
            RecordFields::Task { title, .. }
            | RecordFields::Intention { title, .. }
            | RecordFields::Scope { title, .. } => (title, None, None, None),
            RecordFields::Decision { title, number, scope, .. } => (title, Some(number), None, scope),
            RecordFields::Message { text, scope, .. } => {
                ("", None, Some(Said { day: "2026-12-01".to_owned(), text: text.to_owned() }), scope)
            }
        };
        let (id, project) = (record.id.to_owned(), record.project.to_owned());
        let on = self.index.indexed_record(&id)?.and_then(|indexed| indexed.on_record);
        self.on.extend(on.map(|on| (id.clone(), on)));
        let kind = record.fields.kind();
        let printed = PrintedRecord {
            kind,
            project,
            number,
            title: title.to_owned(),
            state: state.to_owned(),
            scopes: Some(scope.map(|scope| self.printed_scope(scope)).into_iter().collect()),
            said,
        };
        self.records.insert(id, printed);
        Ok(())
    }

    pub(super) fn task(&mut self, id: &str, title: &str) -> Tested {
        self.add(made_up::task(id, title), "open")
    }

    pub(super) fn decision(&mut self, id: &str, number: i64, title: &str) -> Tested {
        self.add(made_up::decision(id, number, title), "accepted")
    }

    pub(super) fn scope(&mut self, id: &str, title: &str) -> Tested {
        self.add(made_up::scope(id, title), "active")
    }

    /// Says that `task` is worked in `scope`, in the index and to the reader.
    pub(super) fn work_in(&mut self, task: &str, scope: &str) -> Tested {
        self.relate("worked_in", task, scope)?;
        let scope = self.printed_scope(scope);
        self.records.get_mut(task).and_then(|task| task.scopes.as_mut()).ok_or("no such task")?.push(scope);
        Ok(())
    }

    fn printed_scope(&self, scope: &str) -> PrintedScope {
        let PrintedRecord { project, title, .. } = self.records[scope].clone();
        PrintedScope { id: scope.to_owned(), read: Some(ReadScope { project, title }) }
    }

    pub(super) fn relate(&mut self, kind: &str, from: &str, to: &str) -> Tested {
        self.index.relate(kind, from, to)
    }

    /// Shows `record` in another state to its reader.
    pub(super) fn show_as(&mut self, record: &str, state: &str) {
        if let Some(record) = self.records.get_mut(record) {
            record.state = state.to_owned();
        }
    }

    /// Shows `record` to its reader as one of `kind` in `project`, which the search index has not heard of.
    pub(super) fn show_in(&mut self, record: &str, project: &str, kind: SearchedKind) {
        if let Some(record) = self.records.get_mut(record) {
            (record.project, record.kind) = (project.to_owned(), kind);
        }
    }

    /// Shows `record` to its reader as one that holds in `scopes` alone, which the search index has not heard of.
    pub(super) fn show_as_held_in(&mut self, record: &str, scopes: &[&str]) {
        let scopes = scopes.iter().map(|scope| self.printed_scope(scope)).collect();
        if let Some(record) = self.records.get_mut(record) {
            record.scopes = Some(scopes);
        }
    }

    /// Takes `record` from the reader and leaves it in the search index.
    pub(super) fn hide(&mut self, record: &str) {
        self.records.remove(record);
    }

    /// Gives `record` the vector of `text`.
    pub(super) fn put_vector(&self, record: &str, kind: SearchedKind, text: &str) -> Tested {
        self.vectors.hold(record, kind, counted(text))
    }

    /// The answer that words give where likeness is asked and no record has a vector yet.
    pub(super) fn answer(&self, query: &str, searcher: &Searcher<'_>, options: &SearchOptions<'_>) -> Outcome<Answer> {
        let vectors = ComparesAll::new("counts");
        vectors.is_prepared.set(true);
        let mut embedder = CountsWords::new("counts");
        // Whatever the query, a vector is made of it.
        embedder.gives_next = Some(Ok(vec![counted("lantern")]));
        Ok(search_by(&self.index, query, searcher, options, likeness_by(&mut embedder, &vectors, Some(0)))?)
    }

    pub(super) fn answer_by_likeness(
        &mut self,
        query: &str,
        searcher: &Searcher<'_>,
        options: &SearchOptions<'_>,
    ) -> Outcome<Answer> {
        let likeness = likeness_by(&mut self.embedder, &self.vectors, Some(0));
        Ok(search_by(&self.index, query, searcher, options, likeness)?)
    }

    /// `answer` as it is printed, line by line.
    pub(super) fn lines(&self, answer: &Answer) -> Outcome<Vec<String>> {
        Ok(super::printed(answer, self, false)?.lines().map(str::to_owned).collect())
    }
}

impl RecordReader for Quay {
    fn record(&self, record: &str) -> Result<RecordRead, ReadError> {
        if self.unreadable.as_deref() == Some(record) {
            return Err("the store is gone".into());
        }
        if self.does_not_read.contains(record) {
            return Ok(RecordRead::DoesNotRead);
        }
        let Some(mut printed) = self.records.get(record).cloned() else { return Ok(RecordRead::NotThere) };
        if let Some(on) = self.on.get(record) {
            if self.does_not_read.contains(on) {
                printed.scopes = None;
            } else if let (Some(own), Some(on)) = (&mut printed.scopes, self.records.get(on)) {
                own.splice(0..0, on.scopes.iter().flatten().cloned());
            }
        }
        for scope in printed.scopes.iter_mut().flatten() {
            if self.does_not_read.contains(&scope.id) {
                scope.read = None;
            }
        }
        Ok(RecordRead::There(printed))
    }

    fn project_title(&self, project: &str) -> Result<Option<String>, ReadError> {
        Ok(self.projects.get(project).cloned())
    }
}
