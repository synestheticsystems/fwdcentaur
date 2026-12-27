//! Keeping the view's document well under 100,000 characters, as the pane that reads it line by
//! line expects: past a budget, rows are left out from the least important end, each list that lost
//! rows saying so, with the page's own list of them where there is one; should the groups alone
//! still pass it, the last groups are left out, the document saying how many; and should the
//! session's own sections pass it alone, their rows go last of all. Every other string is capped
//! where it is made (`text`), so the budget holds whatever the records hold.

use super::text::{plain, LINE_LIMIT};
use super::{Document, ListKind};

/// The most bytes a document takes, as it is printed. Bytes are never fewer than characters, so it
/// bounds those too.
pub(super) const BUDGET: usize = 60_000;

/// Leaves rows out of `document` until it takes [`BUDGET`] bytes or fewer: from the end of the
/// least important list with any left, the tasks on hold before the backlog, then what waits on
/// others, then the active tasks, and last what waits on the person, the last group's before the
/// first's. Each list that lost rows says how many it shows of how many,
/// and gives `more(group, list)`, the page's own list of them, where there is one. Should the
/// document still pass the budget with no rows, groups are left out from the end, and a line says
/// how many; and should it pass it with no group, the rows of the session's own sections go, the
/// last section's first, from its end.
pub(super) fn within_budget(document: &mut Document, more: impl Fn(usize, ListKind) -> Option<String>) {
    let mut total = json_len(document);
    if total <= BUDGET {
        return;
    }
    let least_important_first =
        [ListKind::OnHold, ListKind::Backlog, ListKind::WaitsOnOthers, ListKind::ActiveTasks, ListKind::WaitsOnYou];
    let order: Vec<(usize, usize)> = least_important_first
        .into_iter()
        .flat_map(|kind| {
            document
                .principals
                .iter()
                .enumerate()
                .rev()
                .filter_map(move |(g, group)| group.sections.iter().position(|s| s.section == kind).map(|s| (g, s)))
                .collect::<Vec<_>>()
        })
        .collect();
    for (g, s) in order {
        let list = &mut document.principals[g].sections[s];
        let more = more(g, list.section);
        while total > BUDGET {
            let Some(row) = list.records.pop() else { break };
            // The row and the comma before it.
            total -= json_len(&row) + usize::from(!list.records.is_empty());
            // A list's first cut makes it say so, which takes no more than its line with every
            // record shown, and the comma before it, and its `more` in place of null.
            if list.records.len() + 1 == list.of {
                total += json_len(&cut_line(list.of, list.of, &more)) + 1;
                total += more.as_ref().map_or(0, |more| json_len(more) - json_len(&()));
            }
        }
        list.shown = list.records.len();
        if list.shown < list.of {
            list.lines.push(cut_line(list.shown, list.of, &more));
            list.more = more;
        }
    }
    let groups = document.principals.len();
    let mut said = false;
    while json_len(document) > BUDGET && !document.principals.is_empty() {
        document.principals.pop();
        let left_out = groups - document.principals.len();
        let line = plain(
            &format!("{left_out} more principals of this session are left out to keep this view short."),
            LINE_LIMIT,
        );
        if said {
            document.lines.pop();
        }
        document.lines.push(line);
        said = true;
    }
    for s in (0..document.sections.len()).rev() {
        let kept = document.sections[s].lines.len();
        while json_len(document) > BUDGET && !document.sections[s].records.is_empty() {
            let list = &mut document.sections[s];
            list.records.pop();
            list.shown = list.records.len();
            list.lines.truncate(kept);
            list.lines.push(cut_line(list.shown, list.of, &None));
        }
    }
}

/// What a list that shows `shown` of its `of` rows says, given the page's list of them, `more`.
fn cut_line(shown: usize, of: usize, more: &Option<String>) -> String {
    let rest = match more {
        Some(_) => "the page lists them all",
        None => "the rest are left out to keep this view short",
    };
    format!("{shown} of {of} shown; {rest}.")
}

/// How many bytes `value` takes as the document writes it.
fn json_len(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).expect("the view's document always serializes: its keys are strings").len()
}

#[cfg(test)]
mod tests {
    use super::super::{Group, List, Prominence, Row, RowKind, TITLE};
    use super::*;
    use ankurah::EntityId;

    fn row(n: usize, words: usize) -> Row {
        Row {
            id: EntityId::from_bytes([u8::try_from(n).expect("a row of the tests"); 32]),
            kind: RowKind::Task,
            title: format!("Task {n}"),
            title_is_cut: false,
            priority: None,
            about: None,
            hold_reason: None,
            tags: Vec::new(),
            lines: vec!["word ".repeat(words)],
            attribution: None,
            holders: None,
            path: None,
            actions: Vec::new(),
        }
    }

    fn group(lists: &[(ListKind, usize)]) -> Group {
        Group {
            id: EntityId::from_bytes([255; 32]),
            title: "impl-sam".into(),
            own_thread: false,
            tags: Vec::new(),
            lines: Vec::new(),
            sections: lists
                .iter()
                .map(|&(kind, rows)| List {
                    section: kind,
                    prominence: Prominence::Secondary,
                    title: String::new(),
                    lines: Vec::new(),
                    shown: rows,
                    of: rows,
                    blockers: None,
                    more: None,
                    records: (0..rows).map(|n| row(n, 250)).collect(),
                })
                .collect(),
        }
    }

    fn document(principals: Vec<Group>) -> Document {
        let page = Some("http://127.0.0.1:1/".into());
        Document { title: TITLE.into(), page, companion: None, lines: Vec::new(), sections: Vec::new(), principals }
    }

    /// Past the budget the least important rows go first, the last group's before the first's, and
    /// only as many as the budget needs; each list that lost rows says so, with the page's list of
    /// them where there is one, and one that lost none says nothing. The whole printed document,
    /// its root with it, stays within the budget.
    #[test]
    fn past_the_budget_the_least_important_rows_go_first_and_each_cut_list_says_so() {
        // Sixteen rows a list: what waits on the person, of both groups, takes about three quarters
        // of the budget, so that the rest holds some of one more list, not all of it.
        let lists = [(ListKind::WaitsOnYou, 16), (ListKind::ActiveTasks, 16), (ListKind::WaitsOnOthers, 16)];
        let mut doc = document(vec![group(&lists), group(&lists)]);
        let more = |g: usize, kind: ListKind| (kind == ListKind::WaitsOnYou).then(|| format!("#/questions?g={g}"));
        within_budget(&mut doc, more);
        assert!(serde_json::to_string(&doc).unwrap().len() <= BUDGET);
        let shown = |g: usize| doc.principals[g].sections.iter().map(|s| s.shown).collect::<Vec<_>>();
        // Every row of waiting on others and of the second group's active tasks goes before any of
        // the first group's active tasks, and nothing waiting on the person goes while anything
        // else is left.
        assert_eq!(shown(1)[2], 0);
        assert_eq!(shown(0)[2], 0);
        assert_eq!(shown(1)[1], 0);
        assert!(shown(0)[1] > 0 && shown(0)[1] < 16, "{:?}", shown(0));
        assert_eq!((shown(0)[0], shown(1)[0]), (16, 16));
        let active = &doc.principals[0].sections[1];
        assert_eq!(
            active.lines,
            [format!("{} of 16 shown; the rest are left out to keep this view short.", active.shown)]
        );
        assert_eq!(active.more, None);
        assert!(doc.principals[0].sections[0].lines.is_empty() && doc.principals[0].sections[0].more.is_none());

        // Waiting On You, cut, gives the page's list of it.
        let mut many = document(vec![group(&[(ListKind::WaitsOnYou, 80)])]);
        within_budget(&mut many, more);
        let waits = &many.principals[0].sections[0];
        assert!(waits.shown < 80);
        assert_eq!(waits.more.as_deref(), Some("#/questions?g=0"));
        assert_eq!(waits.lines, [format!("{} of 80 shown; the page lists them all.", waits.shown)]);
    }

    /// The lists lose their rows in one order: the tasks on hold, then the backlog, what waits on
    /// others, the active tasks, and last what waits on the person. Whatever the document's size,
    /// a list has lost a row only once every list less important than it is empty; and as the
    /// document grows each of the first four is cut in its turn, while what waits on the person
    /// stays whole.
    #[test]
    fn a_list_loses_rows_only_once_every_list_less_important_than_it_is_empty() {
        // As a group holds them, and then by how soon each is cut, by its place in the group.
        let in_the_group =
            [ListKind::WaitsOnYou, ListKind::ActiveTasks, ListKind::Backlog, ListKind::OnHold, ListKind::WaitsOnOthers];
        let cut_first = [3, 2, 4, 1, 0];
        let mut cut_into = [false; 5];
        for rows in (8..=36).step_by(2) {
            let mut doc = document(vec![group(&in_the_group.map(|kind| (kind, rows)))]);
            within_budget(&mut doc, |_, _| None);
            assert!(serde_json::to_string(&doc).unwrap().len() <= BUDGET, "{rows} rows a list");
            let shown: Vec<usize> = cut_first.iter().map(|&list| doc.principals[0].sections[list].shown).collect();
            for (later, &kept) in shown.iter().enumerate() {
                let emptied_before = shown[..later].iter().all(|&earlier| earlier == 0);
                assert!(kept == rows || emptied_before, "{rows} rows a list, shown in the order of the cut: {shown:?}");
                cut_into[later] |= kept < rows;
            }
        }
        assert_eq!(cut_into, [true, true, true, true, false], "which lists a cut reached, in its order");
    }

    /// Groups that pass the budget with no rows left are left out from the end, and the document
    /// says how many in one line.
    #[test]
    fn groups_past_the_budget_are_left_out_saying_how_many() {
        let mut wide = group(&[]);
        wide.lines = vec!["x".repeat(400)];
        let mut doc = document(vec![wide; 400]);
        within_budget(&mut doc, |_, _| None);
        assert!(serde_json::to_string(&doc).unwrap().len() <= BUDGET);
        let kept = doc.principals.len();
        assert!(kept > 0 && kept < 400);
        assert_eq!(
            doc.lines,
            [format!("{} more principals of this session are left out to keep this view short.", 400 - kept)]
        );
    }

    /// The session's own section goes last of all: with a group beside intentions that pass the
    /// budget alone, the group goes first, then the intentions' rows from the end, the section
    /// saying how many it shows, and the document stays within the budget.
    #[test]
    fn the_sessions_own_section_loses_rows_only_once_every_group_is_gone() {
        let mut doc = document(vec![group(&[(ListKind::ActiveTasks, 1)])]);
        let intentions = List {
            section: ListKind::ActiveIntentions,
            prominence: Prominence::Primary,
            title: String::new(),
            lines: Vec::new(),
            shown: 80,
            of: 80,
            blockers: None,
            more: None,
            records: (0..80).map(|n| row(n, 250)).collect(),
        };
        doc.sections = vec![intentions];
        within_budget(&mut doc, |_, _| None);
        assert!(serde_json::to_string(&doc).unwrap().len() <= BUDGET);
        assert!(doc.principals.is_empty(), "the group went first");
        let kept = &doc.sections[0];
        assert!(kept.shown > 0 && kept.shown < 80 && kept.records.len() == kept.shown, "{}", kept.shown);
        assert_eq!(kept.lines, [format!("{} of 80 shown; the rest are left out to keep this view short.", kept.shown)]);
    }

    /// Within the budget nothing is left out, and nothing is said.
    #[test]
    fn within_the_budget_nothing_is_left_out() {
        let mut doc = document(vec![group(&[(ListKind::ActiveTasks, 3)])]);
        let before = doc.clone();
        within_budget(&mut doc, |_, _| Some("#/x".into()));
        assert_eq!(doc, before);
    }
}
