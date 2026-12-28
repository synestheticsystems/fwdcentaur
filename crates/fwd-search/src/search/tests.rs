//! A whole search: what is brought forward for a searcher, by words and by likeness.

mod leaning;
mod likeness_off;
mod said_of_a_search;
mod words;

use super::*;
use crate::made_up_modules::{counted, ComparesAll, CountsWords};
use crate::search::candidates::likeness::LikenessModules;
use crate::search::made_up::{by_number, holds, records, thing, unbound, with_active};
use crate::search_index::made_up::{self, About, Scratch, Tested};

/// The two indexes, with records handed to both, and a model that counts the words it knows.
struct Indexes {
    index: Scratch,
    vectors: ComparesAll,
    embedder: CountsWords,
}

impl Indexes {
    /// Holds a task for each of `tasks`, an id and a title, with its vector.
    fn with(tasks: &[(&str, &str)]) -> Result<Indexes, Box<dyn std::error::Error>> {
        let mut indexes = Indexes {
            index: made_up::search_index()?,
            vectors: ComparesAll::new("counts"),
            embedder: CountsWords::new("counts"),
        };
        for (id, title) in tasks {
            indexes.index.hand_in(&made_up::task(id, title))?;
            indexes.vectors.hold(id, SearchedKind::Task, counted(title))?;
        }
        Ok(indexes)
    }

    fn relate(&mut self, kind: &str, from: &str, to: &str) -> Tested {
        self.index.relate(kind, from, to)
    }

    fn search(
        &mut self,
        query: &str,
        searcher: &Searcher<'_>,
        options: &SearchOptions<'_>,
    ) -> Result<Answer, SearchError> {
        let modules = LikenessModules { embedder: &mut self.embedder, vector_index: &self.vectors };
        self.index.search(query, searcher, options, Ok(modules), Some(0))
    }
}

/// Likeness as it orders by itself: nothing is moved by what a record is tied to.
fn no_dial() -> SearchOptions<'static> {
    SearchOptions { dial: 0.0, limit: 100, ..SearchOptions::default() }
}

/// Two points alike at first: the query is of lanterns, and records are of lanterns and of one other
/// thing. Which of the others the session works on decides which records are near its work.
const LANTERNS_AND: [(&str, &str); 6] = [
    ("lantern", "lantern"),
    ("lantern-sail", "lantern sail sail"),
    ("lantern-rope", "lantern rope rope"),
    ("work-sail", "sail sail sail lantern"),
    ("work-rope", "rope rope rope lantern"),
    ("oil", "oil"),
];

#[test]
fn the_search_of_a_query_is_its_lookup_and_its_four_steps_in_a_row() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::decision("decision-7", 7, "Lanterns"))?;
    indexes.vectors.hold("decision-7", SearchedKind::Decision, counted("lantern"))?;
    indexes.relate("depends_on", "lantern-rope", "work-rope")?;
    let active = [holds("work-rope")];
    let (searcher, options) = (with_active(&active), SearchOptions { limit: 4, ..SearchOptions::default() });
    let query = "D7 lantern sail";
    let answer = indexes.search(query, &searcher, &options)?;

    let index = &indexes.index;
    let bounds = CandidateBounds::of(searcher.reach(false));
    let FoundByWords { looked_up, candidates, .. } = index.candidates_by_words(query, bounds)?;
    assert_eq!(looked_up, by_number(&["decision-7"]));
    let mut modules = LikenessModules { embedder: &mut indexes.embedder, vector_index: &indexes.vectors };
    let vector = modules.vector_of_query(query).map_err(|off| format!("{off:?}"))?;
    let held = index.held_and_on_it(&searcher)?;
    let likeness =
        index.candidates_from_two_points(&indexes.vectors, &vector, &searcher, &held, &options, &looked_up)?;
    let likeness = likeness.map_err(|off| format!("{off:?}"))?;
    assert!(!likeness.leaning.is_empty());
    let joined = joining::join(&candidates, &likeness.plain, &likeness.leaning);
    let ordered = index.order(&BroughtForward { looked_up, joined }, &searcher, &held, &options)?;
    assert_eq!(records(&answer.lines), records(&ordered.lines));
    assert_eq!(answer.beyond, ordered.beyond);
    let placings = |lines: &[AnswerLine]| lines.iter().map(|line| line.placing.clone()).collect::<Vec<_>>();
    assert_eq!(placings(&answer.lines), placings(&ordered.lines));
    Ok(())
}

#[test]
fn a_search_brings_forward_only_records_of_the_kinds_that_are_asked_for() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::decision("decision-7", 7, "Lantern"))?;
    indexes.vectors.hold("decision-7", SearchedKind::Decision, counted("lantern"))?;
    let decisions = SearchOptions { kinds: &[SearchedKind::Decision], ..no_dial() };
    let both = indexes.search("lantern", &unbound(&[]), &decisions)?;
    assert_eq!(records(&both.lines), ["decision-7"]);
    let by_words = Err(LikenessOff::NoEmbedder);
    let by_words = indexes.index.search("lantern", &unbound(&[]), &decisions, by_words, Some(0))?;
    assert_eq!(records(&by_words.lines), ["decision-7"]);
    Ok(())
}

#[test]
fn a_record_that_is_looked_up_takes_no_rank_by_likeness_from_another() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    indexes.index.hand_in(&made_up::decision("decision-7", 7, "Trim"))?;
    indexes.vectors.hold("decision-7", SearchedKind::Decision, counted("lantern"))?;
    let answer = indexes.search("D7 lantern", &unbound(&[]), &no_dial())?;
    let line =
        |record: &str| answer.lines.iter().find(|line| line.record == record).and_then(|line| line.placing.clone());
    assert_eq!(line("lantern").and_then(|by| by.plain), Some(1));
    assert_eq!(line("decision-7"), None);
    Ok(())
}

#[test]
fn a_search_is_answered_from_one_state_of_the_file_whatever_is_written_meanwhile() -> Tested {
    let mut indexes = Indexes::with(&[("task-a", "Count lanterns")])?;
    let another = made_up::another_connection(&indexes.index)?;
    // The first read of the ordering, once the words have brought the task forward.
    let all_records = "count(*) FROM record WHERE project";
    made_up::just_before(all_records, &mut indexes.index, move || another.execute_batch("DELETE FROM record"));
    let answer = indexes.search("lanterns", &unbound(&[]), &no_dial())?;
    made_up::it_happened()?;
    assert_eq!(records(&answer.lines), ["task-a"]);
    assert_eq!(records(&indexes.search("lanterns", &unbound(&[]), &no_dial())?.lines), [""; 0]);
    Ok(())
}

#[test]
fn a_search_ends_in_the_error_of_the_search_index_wherever_that_fails() -> Tested {
    for table in ["words", "tie", "first_filling"] {
        let mut indexes = Indexes::with(&LANTERNS_AND)?;
        made_up::another_connection(&indexes.index)?.execute_batch(&format!("DROP TABLE {table}"))?;
        let failed = indexes.search("lantern", &unbound(&[]), &no_dial());
        assert!(matches!(&failed, Err(SearchError::SearchIndex(_))), "without {table}: {failed:?}");
    }
    Ok(())
}

#[test]
fn two_decisions_of_one_number_are_both_printed_when_it_is_asked_for() -> Tested {
    let mut indexes = Indexes::with(&[("task-a", "Count lanterns")])?;
    for id in ["decision-z", "decision-a"] {
        indexes.index.hand_in(&made_up::decision(id, 7, "Lanterns"))?;
    }
    let answer = indexes.search("lanterns by D7", &unbound(&[]), &SearchOptions::default())?;
    assert_eq!(records(&answer.lines), ["decision-a", "decision-z", "task-a"], "in the order of their ids");
    Ok(())
}

#[test]
fn options_out_of_their_range_are_refused_by_name_and_no_module_is_asked() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let found = crate::search::made_up::by_words(&["lantern"]);
    let usual = SearchOptions::default;
    let leans = [-0.1, 1.1, f32::NAN, f32::INFINITY].map(|lean| (SearchOptions { lean, ..usual() }, "leans"));
    let dials = [-1.0, f64::NAN, f64::INFINITY].map(|dial| (SearchOptions { dial, ..usual() }, "dial"));
    let kinds = [(SearchOptions { kinds: &[], ..usual() }, "kind")];
    let candidates = [0, 51].map(|candidates| (SearchOptions { candidates, ..usual() }, "candidates"));
    for (options, named) in leans.into_iter().chain(dials).chain(kinds).chain(candidates) {
        let searched = indexes.search("lantern", &unbound(&[]), &options).map(|_| ());
        let ordered = indexes.index.order(&found, &unbound(&[]), &HashSet::new(), &options).map(|_| ());
        for refused in [searched, ordered] {
            let is_named = match &refused {
                Err(SearchError::LeanOutOfRange { .. }) => "leans",
                Err(SearchError::DialOutOfRange { .. }) => "dial",
                Err(SearchError::NoKinds) => "kind",
                Err(SearchError::CandidatesOutOfRange { .. }) => "candidates",
                _ => "nothing",
            };
            assert_eq!(is_named, named, "{options:?}: {refused:?}");
            assert!(refused.unwrap_err().to_string().contains(named));
        }
    }
    let no_kinds = SearchError::NoKinds.to_string();
    assert!(no_kinds.ends_with(": name one kind or more"), "it does not advise what it refuses: {no_kinds}");
    assert_eq!((indexes.embedder.queries_asked.len(), indexes.vectors.asked.borrow().len()), (0, 0));
    for (lean, dial, candidates) in [(0.0, 0.0, 1), (1.0, 100.0, 50)] {
        let options = SearchOptions { lean, dial, candidates, ..usual() };
        assert!(indexes.search("lantern", &unbound(&[]), &options).is_ok(), "{options:?}");
    }
    Ok(())
}
