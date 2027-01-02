//! That no search compares with more than it may, whatever is being written.

use super::*;
use std::collections::HashMap;

/// The most vectors that a set may hold which is compared whole, what waits in it among them.
const MOST_COMPARED_WHOLE: usize = 255;
/// The most that a building leaves waiting: the database builds as long as more wait.
const MOST_LEFT_WAITING: usize = 255;
/// The most that may wait outside the graph while a search is answered: every search in reach of them compares with
/// all.
const MOST_WAITING: usize = 319;

const ALL_BOUNDS: [(Option<&str>, &[SearchedKind]); 6] = [
    (None, EVERY_KIND),
    (Some(HERE), EVERY_KIND),
    (Some(ELSEWHERE), EVERY_KIND),
    (None, &[Task]),
    (Some(HERE), &[Task]),
    (Some(ELSEWHERE), &[Task, Decision]),
];

/// An index that is checked after everything that is done to it.
struct Watched {
    opened: Opened,
    /// The project and the kind of all that should be held, by this test's own account.
    records: HashMap<String, (String, SearchedKind)>,
    /// How many vectors can wait, by the same account.
    can_wait: usize,
}

impl Watched {
    fn put(&mut self, rows: &[RecordVector]) -> Checked {
        self.opened.filled.put(rows)?;
        self.can_wait += rows.len();
        self.records.extend(rows.iter().map(|row| {
            let facts = &row.facts;
            (facts.record.clone(), (facts.project.clone(), facts.kind))
        }));
        self.check()?;
        self.ask()
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Checked {
        self.opened.filled.change_facts(record, project, kind)?;
        self.can_wait += 1;
        self.records.insert(record.to_owned(), (project.to_owned(), kind));
        self.check()
    }

    fn take_all_out(&mut self) -> Checked {
        let records: Vec<&str> = self.records.keys().map(String::as_str).collect();
        self.opened.filled.take_out(&records)?;
        self.records.clear();
        self.check()
    }

    /// Prepares the index, after which it always may be asked.
    fn prepare(&mut self) -> Checked {
        let is_due =
            |opened: &Opened| Ok::<_, VectorIndexError>(opened.asked.index.read()?.open()?.1.is_due_to_be_built());
        let was_due = is_due(&self.opened)?;
        self.opened.filled.prepare()?;
        assert!(!is_due(&self.opened)?, "fewer are left waiting than the database builds from");
        if was_due {
            let in_a_graph = self.opened.asked.index.read()?.open()?.0.in_a_graph()?;
            self.can_wait = if in_a_graph == self.records.len() { 0 } else { self.can_wait.min(MOST_LEFT_WAITING) };
        }
        assert_eq!(self.opened.asked.state()?.not_ready, None);
        self.check()?;
        self.ask()
    }

    fn is_too_many(&self) -> bool {
        self.records.len() > MOST_COMPARED_WHOLE
    }

    fn is_ready(&self) -> Result<bool, VectorIndexError> {
        Ok(self.opened.asked.state()?.not_ready.is_none())
    }

    /// How many records are in reach within the bounds, by this test's own account.
    fn in_reach(&self, within: &CandidateBounds<'_>) -> usize {
        self.records.values().filter(|(project, kind)| within.admit(*kind, project)).count()
    }

    /// Holds the way in which the index would be asked now against the two bounds.
    fn check(&self) -> Checked {
        let asked = &self.opened.asked;
        if self.is_ready()? && self.is_too_many() {
            assert!(self.can_wait <= MOST_WAITING, "it may be asked while {} can wait", self.can_wait);
            assert!(self.can_wait < self.records.len(), "it may be asked while all {} can wait", self.can_wait);
            assert!(asked.index.read()?.open()?.0.in_a_graph()? > 0, "it may be asked with no graph");
        }
        for (project, kinds) in ALL_BOUNDS {
            let within = bounds(project, kinds);
            let in_reach = self.in_reach(&within);
            let is_compared_whole = asked_how(asked, within)? == Some(How::ComparedWhole);
            assert_eq!(is_compared_whole, (1..=MOST_COMPARED_WHOLE).contains(&in_reach), "{in_reach} in {within:?}");
        }
        Ok(())
    }

    /// Asks it, which has to answer just where it says that it may be asked.
    fn ask(&self) -> Checked {
        let is_ready = self.is_ready()?;
        for (project, kinds) in ALL_BOUNDS {
            let within = bounds(project, kinds);
            match nearest(&self.opened.asked, within, &[]) {
                Ok(found) => assert!(is_ready && found.in_reach == self.in_reach(&within), "{within:?}: {found:?}"),
                Err(VectorIndexError::NotReady(_)) => assert!(!is_ready),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

/// The records by the numbers of `which`, of both projects and of three kinds.
fn mixed(which: std::ops::Range<usize>) -> Vec<RecordVector> {
    let row = |n: usize| {
        a_row_at(
            n % 1_000,
            &format!("record-{n}"),
            [HERE, HERE, ELSEWHERE][n % 3],
            [Task, Decision, Comment][n / 3 % 3],
        )
    };
    which.map(row).collect()
}

#[test]
fn no_search_compares_with_more_than_it_may_while_anything_is_written() -> Checked {
    let folder = MadeUpFolder::new()?;
    let mut index = Watched { opened: opened_in(folder.path())?, records: HashMap::new(), can_wait: 0 };
    // Single records, each prepared as whoever fills the index does.
    for n in 0..20 {
        index.put(&mixed(n..n + 1))?;
        index.prepare()?;
    }
    // Full rounds, past the size from which a graph is needed and past a second building.
    for round in 0..9 {
        index.put(&mixed(20 + round * 64..20 + (round + 1) * 64))?;
        index.prepare()?;
    }
    // A large batch, of which no search may compare with all.
    index.put(&mixed(1_000..1_400))?;
    assert!(!index.is_ready()?);
    index.prepare()?;
    assert_eq!(index.can_wait, 0, "a building took in all that waited");
    // Just as many as may wait, of which some were changed and not put, and one more.
    index.put(&mixed(2_000..2_300))?;
    for RecordVector { facts, .. } in mixed(1_000..1_019) {
        index.change_facts(&facts.record, "project-c", facts.kind)?;
    }
    assert!(index.is_ready()?);
    index.change_facts("record-1019", "project-c", Task)?;
    assert!(!index.is_ready()?);
    index.prepare()?;
    // Three hundred that moved, found by a sweep and written in rounds.
    let moved = mixed(1_100..1_400);
    for round in moved.chunks(64) {
        for RecordVector { facts, .. } in round {
            let project = if facts.project == HERE { ELSEWHERE } else { HERE };
            index.change_facts(&facts.record, project, facts.kind)?;
        }
        index.prepare()?;
    }
    // Everything anew in rounds, beside a graph of which nothing is held any more.
    index.take_all_out()?;
    index.prepare()?;
    for round in 0..8 {
        index.put(&mixed(3_000 + round * 64..3_064 + round * 64))?;
        index.prepare()?;
    }
    // And in long lists with no preparing between.
    index.take_all_out()?;
    for list in 0..3 {
        index.put(&mixed(list * 500..(list + 1) * 500))?;
    }
    assert!(!index.is_ready()?);
    index.prepare()
}
