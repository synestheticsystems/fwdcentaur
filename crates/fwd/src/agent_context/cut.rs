//! What of `fwd context`'s answer fits in a budget of characters: which records and which words are
//! left out ([`Contents::fit`], [`Contents::fit_words`]), and the last line, which says what was and
//! names the commands that print it ([`Contents::last_line`]).

use super::{noun, Contents};
use crate::runs_in;
use fwd_core::model::MessagePriority;
use fwd_core::working_set::{Holding, Section, SectionKind};
use uuid::Uuid;

/// How many of each section's records are shown: for each holding, for each of its sections.
pub(super) type Shown = Vec<Vec<usize>>;

/// The order in which a budget leaves records out, each list from its end and the last holding's
/// before the first's. First what the agent does not hold: the ready tasks, which nobody has taken,
/// and the notifications, which are mail. Then the questions from their tail, the least urgent and of
/// those the oldest, the ones the agent marked as blocking its work after every other. The active
/// tasks last of all, so that however many questions it has open, an agent whose context starts over
/// reads what it is working on (D332).
const LEFT_OUT: [(SectionKind, DownTo); 6] = [
    (SectionKind::Ready, DownTo::Nothing),
    (SectionKind::Unread, DownTo::Nothing),
    (SectionKind::YouAsked, DownTo::Blockers),
    (SectionKind::AskedOfYou, DownTo::Nothing),
    (SectionKind::YouAsked, DownTo::Nothing),
    (SectionKind::Assigned, DownTo::Nothing),
];

/// How much of a list a step of [`LEFT_OUT`] leaves in.
enum DownTo {
    Nothing,
    /// The questions marked `now`, that they block their asker's work, as one that asks no
    /// person is unless its asker says otherwise. They stand at the head of a list of questions.
    Blockers,
}

impl DownTo {
    fn kept_of(&self, section: &Section) -> usize {
        match self {
            DownTo::Nothing => 0,
            DownTo::Blockers => section.records.iter().take_while(|r| r.priority == Some(MessagePriority::Now)).count(),
        }
    }
}

/// One section's records left out.
struct Cut {
    what: String,
    shown: usize,
    of: usize,
    command: String,
}

impl Contents {
    /// How many of each section's records fit in `budget` characters as `measure` counts what they
    /// print: one record at a time is left out, in the order of [`LEFT_OUT`], until the rest fits or
    /// nothing is left to leave out. The active intentions are in no section, and none is left out.
    pub(super) fn fit(&self, budget: Option<usize>, measure: impl Fn(&Shown) -> usize) -> Shown {
        let mut shown: Shown =
            self.holdings.iter().map(|h| h.sections.iter().map(|s| s.records.len()).collect()).collect();
        let Some(budget) = budget else { return shown };
        // By kind, since holdings need not have the same sections: the ready tasks are read in one.
        let order: Vec<(usize, usize, usize)> = LEFT_OUT
            .iter()
            .flat_map(|(kind, down_to)| {
                self.holdings.iter().enumerate().rev().filter_map(move |(h, holding)| {
                    let s = holding.sections.iter().position(|s| s.kind == *kind)?;
                    Some((h, s, down_to.kept_of(&holding.sections[s])))
                })
            })
            .collect();
        while measure(&shown) > budget {
            let Some(&(h, s, _)) = order.iter().find(|(h, s, kept)| shown[*h][*s] > *kept) else { break };
            shown[h][s] -= 1;
        }
        shown
    }

    /// How many of the intentions keep their words, of the first `most` in the order they keep them
    /// ([`Contents::keeping`]), in `budget` characters as `measure` counts what prints with that
    /// many: all `most`, unless that is longer than the budget, when the last lose theirs first and
    /// every title stays.
    pub(super) fn fit_words(&self, budget: Option<usize>, most: usize, measure: impl Fn(usize) -> usize) -> usize {
        let mut words = most;
        if let Some(budget) = budget {
            while words > 0 && measure(words) > budget {
                words -= 1;
            }
        }
        words
    }

    /// The last line: the active intentions whose words were left out, and each section with
    /// records left out, of each holding, in the text's order, the project named when the agent
    /// holds work in several, and the commands that print the rest, each named once; then, given
    /// `over` (a length and the budget), that the text is longer than its budget although every
    /// record that can be left out is. None when neither is so.
    pub(super) fn last_line(&self, shown: &Shown, words: usize, over: Option<(usize, usize)>) -> Option<String> {
        let several = self.holdings.len() > 1;
        let mut cuts = Vec::new();
        if words < self.active() {
            let what = "active intentions with their words".to_string();
            cuts.push(Cut { what, shown: words, of: self.active(), command: self.whole_command.clone() });
        }
        for (h, counts) in self.holdings.iter().zip(shown) {
            for (s, &n) in h.sections.iter().zip(counts).filter(|(s, n)| **n < s.total) {
                let what =
                    if several { format!("{} in {}", noun(s.kind), h.project.name) } else { noun(s.kind).into() };
                let command = self.rest(h, s.kind, s.total + s.listed_elsewhere);
                cuts.push(Cut { what, shown: n, of: s.total, command });
            }
        }
        let over = over.map(|(length, budget)| {
            format!("at {length} characters this is longer than the budget of {budget}, which leaves out records alone")
        });
        match (cut_line(&cuts), over) {
            (Some(cut), Some(over)) => Some(format!("{cut}; {over}")),
            (Some(cut), None) => Some(cut),
            (None, Some(over)) => Some(format!("fwd: {over}")),
            (None, None) => None,
        }
    }

    /// The command that prints the records of the section `kind` of `h`, of which a whole list
    /// holds `whole`, for the agent the text is for, whose own commands are stamped: the questions
    /// and the assigned tasks by this command without the budget that left them out, wherever they
    /// are; the notifications and the ready tasks by the command that lists them in their project,
    /// with `--project` when that is not the one the directory finds, the task list given a limit of
    /// every task it lists, since its own default would cut a long one again.
    pub(super) fn rest(&self, h: &Holding, kind: SectionKind, whole: usize) -> String {
        let project = if self.directory == Some(h.project.uuid) {
            String::new()
        } else {
            format!(" {}", runs_in::project_flag(&h.project.name))
        };
        match kind {
            SectionKind::AskedOfYou | SectionKind::YouAsked | SectionKind::Assigned => self.whole_command.clone(),
            SectionKind::Unread => format!("fwd{project} inbox --unread"),
            SectionKind::Ready => format!("fwd{project} task list --ready --limit {whole}"),
        }
    }
}

/// The command that prints the questions and the assigned tasks whole: this one, without a budget,
/// reading the same working set, with `--project` whenever the project it runs in (`project`) is
/// not the one the directory finds, the `--as` its caller typed, and the session it named.
pub(super) fn whole_command(
    project: Option<(Uuid, &str)>,
    directory: Option<Uuid>,
    typed_as: Option<&str>,
    session: Option<&str>,
) -> String {
    let mut words = vec!["fwd".to_string()];
    if let Some((_, name)) = project.filter(|(id, _)| directory != Some(*id)) {
        words.push(runs_in::project_flag(name));
    }
    if let Some(name) = typed_as {
        words.push(format!("--as '{}'", name.replace('\'', r"'\''")));
    }
    words.push("context".to_string());
    if let Some(session) = session {
        words.push(format!("--session {session}"));
    }
    words.push("--format text".to_string());
    words.join(" ")
}

/// What the last line says when records were left out, as `fwd task list` says when its limit cut
/// it: how many of how many of each section it shows, and the commands that print the rest, each
/// named once; none when nothing was left out.
fn cut_line(cuts: &[Cut]) -> Option<String> {
    if cuts.is_empty() {
        return None;
    }
    let shown: Vec<String> = cuts.iter().map(|c| format!("{} of {} {}", c.shown, c.of, c.what)).collect();
    let mut commands: Vec<String> = Vec::new();
    for command in cuts.iter().map(|c| format!("`{}`", c.command)) {
        if !commands.contains(&command) {
            commands.push(command);
        }
    }
    let verb = if commands.len() == 1 { "lists" } else { "list" };
    Some(format!("fwd: {} shown; {} {verb} the rest", and_list(&shown), and_list(&commands)))
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => items.join(""),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{contents, holding};
    use super::super::{pretty, Answer, Contents, Format, Printed, PrintedIntention, ReadFor, HOOK_CHARS};
    use super::Shown;
    use ankurah::EntityId;
    use fwd_core::model::MessagePriority;
    use fwd_core::rules::short_id;
    use fwd_core::session_key::Origin;
    use fwd_core::working_set::SectionKind::*;
    use serde_json::{json, Value};

    /// A measure that counts the records shown, so that a budget of n keeps n of them.
    fn records(shown: &Shown) -> usize {
        shown.iter().flatten().sum()
    }

    /// Over its budget, `fwd context` leaves out one record at a time: the ready tasks first, then
    /// every holding's unread notifications, the last holding's before the first's, then the questions
    /// the agent asked, then those asked of it, and its active tasks last, though the holdings do not
    /// have the same sections; and its last line names each section it cut, of how many, and the
    /// commands that print the rest, with `--project` for a project the directory does not find.
    #[test]
    fn a_budget_leaves_out_ready_tasks_then_notifications_then_questions_and_the_active_tasks_last() {
        let p = contents(vec![
            holding(0, &[(AskedOfYou, 1, 1), (YouAsked, 1, 1), (Assigned, 1, 1), (Unread, 1, 1), (Ready, 2, 2)]),
            holding(1, &[(AskedOfYou, 0, 0), (YouAsked, 1, 1), (Assigned, 1, 1), (Unread, 2, 2)]),
        ]);
        let kept: [(Vec<usize>, Vec<usize>); 11] = [
            (vec![1, 1, 1, 1, 2], vec![0, 1, 1, 2]),
            (vec![1, 1, 1, 1, 1], vec![0, 1, 1, 2]),
            (vec![1, 1, 1, 1, 0], vec![0, 1, 1, 2]),
            (vec![1, 1, 1, 1, 0], vec![0, 1, 1, 1]),
            (vec![1, 1, 1, 1, 0], vec![0, 1, 1, 0]),
            (vec![1, 1, 1, 0, 0], vec![0, 1, 1, 0]),
            (vec![1, 1, 1, 0, 0], vec![0, 0, 1, 0]),
            (vec![1, 0, 1, 0, 0], vec![0, 0, 1, 0]),
            (vec![0, 0, 1, 0, 0], vec![0, 0, 1, 0]),
            (vec![0, 0, 1, 0, 0], vec![0, 0, 0, 0]),
            (vec![0, 0, 0, 0, 0], vec![0, 0, 0, 0]),
        ];
        for (budget, (a, b)) in (0..=10).rev().zip(kept.clone()) {
            assert_eq!(p.fit(Some(budget), records), [a, b], "a budget of {budget} records");
        }
        let text = p.text(&vec![kept[3].0.clone(), kept[3].1.clone()], 0, &[], None);
        assert_eq!(
            text.lines().last(),
            Some(
                "fwd: 0 of 2 ready tasks in alpha and 1 of 2 unread notifications in beta shown; `fwd task list --ready --limit 2` and `fwd --project 'beta' inbox --unread` list the rest"
            ),
            "{text}"
        );
    }

    /// The questions the agent marked as blocking its work, which head the list of those it asked, are
    /// the last questions to go: after its other questions and after those asked of it, whatever these
    /// are marked, and before its active tasks.
    #[test]
    fn a_question_marked_as_a_blocker_is_the_last_question_left_out() {
        let mut p = contents(vec![holding(0, &[(AskedOfYou, 2, 2), (YouAsked, 3, 3), (Assigned, 1, 1)])]);
        let [asked_of_you, you_asked, _] = p.holdings[0].sections.as_mut_slice() else { panic!("three sections") };
        asked_of_you.records[0].priority = Some(MessagePriority::Now);
        you_asked.records[0].priority = Some(MessagePriority::Now);
        you_asked.records[1].priority = Some(MessagePriority::Now);
        let kept = [[2, 3, 1], [2, 2, 1], [1, 2, 1], [0, 2, 1], [0, 1, 1], [0, 0, 1], [0, 0, 0]];
        for (budget, kept) in (0..=6).rev().zip(kept) {
            assert_eq!(p.fit(Some(budget), records), [kept], "a budget of {budget} records");
        }
    }

    /// An agent that has asked 131 questions still open, more than a start can give, reads both tasks
    /// it is working on as its context starts over: the hook's text leaves out questions, and no task.
    #[test]
    fn with_131_open_questions_a_start_shows_the_agents_two_active_tasks() {
        let held = holding(0, &[(AskedOfYou, 0, 0), (YouAsked, 131, 131), (Assigned, 2, 2)]);
        let mut p = Contents { format: Format::Hook, ..contents(vec![held]) };
        for question in &mut p.holdings[0].sections[1].records {
            question.title = format!("{}: should the retry wait for the next release?", question.title);
        }
        let Answer::Text(text) = p.answer(None, &[]) else { panic!("text") };
        assert!(text.chars().count() < HOOK_CHARS, "{} characters", text.chars().count());
        assert!(text.contains("Active tasks (2):\n"), "{text}");
        for task in ["assigned 0 [in_progress]", "assigned 1 [in_progress]"] {
            assert_eq!(text.lines().filter(|line| line.ends_with(task)).count(), 1, "{task}: {text}");
        }
        let questions = text.lines().filter(|line| line.contains(" to @ines: you_asked ")).count();
        assert!((90..131).contains(&questions), "{questions} questions: {text}");
        assert!(text.contains("Questions you asked (131):\n"), "{text}");
        assert_eq!(
            text.lines().last(),
            Some(
                format!(
                    "fwd: {questions} of 131 questions you asked shown; `fwd context --format text` lists the rest"
                )
                .as_str()
            )
        );
    }

    /// The last line names each section cut and each command that prints the rest once, the task
    /// list given a limit of every task it lists, the agent's own ready tasks, which the ready
    /// tasks leave out, among them; a text that left nothing out ends with how to go on, and with
    /// neither the ready tasks nor the notifications included, with what the agent is told of
    /// keeping its lists true.
    #[test]
    fn the_last_line_names_each_section_cut_and_each_command_once() {
        let p = contents(vec![holding(0, &[(Unread, 20, 20), (Ready, 10, 10)])]);
        let text = p.text(&p.fit(None, |_| 0), 0, &[], None);
        assert_eq!(
            text.lines().last(),
            Some("Use `fwd task next --claim` to take work, `fwd inbox pop` to read notifications.")
        );
        let mut held = contents(vec![holding(0, &[(AskedOfYou, 1, 1), (Assigned, 1, 1)])]);
        let text = held.text(&held.fit(None, |_| 0), 0, &[], None);
        assert!(text.lines().last().is_some_and(|line| line.starts_with("Keep these lists true")), "{text}");

        held.holdings = vec![holding(0, &[(AskedOfYou, 1, 1), (YouAsked, 1, 1), (Unread, 20, 31), (Ready, 10, 60)])];
        held.holdings[0].sections[3].listed_elsewhere = 2;
        let text = held.text(&vec![vec![0, 0, 20, 10]], 0, &[], None);
        assert_eq!(
            text.lines().last(),
            Some("fwd: 0 of 1 questions asked of you, 0 of 1 questions you asked, 20 of 31 unread notifications and 10 of 60 ready tasks shown; `fwd context --format text`, `fwd inbox --unread` and `fwd task list --ready --limit 62` list the rest")
        );
    }

    /// At the hook's budget the text, counted in characters as Claude Code keeps them, fits in
    /// 10,000, its last line saying what was left out; where leaving out every record is not
    /// enough, the last line says by how much, the length it states being the text's own.
    #[test]
    fn the_hook_fits_its_budget_and_says_when_leaving_out_records_is_not_enough() {
        let mut p = Contents { format: Format::Hook, ..contents(vec![holding(0, &[(Assigned, 400, 400)])]) };
        for r in &mut p.holdings[0].sections[0].records {
            r.title = format!("{} {}", r.title, "é".repeat(40));
        }
        let Answer::Text(text) = p.answer(None, &[]) else { panic!("text") };
        assert!(text.chars().count() < HOOK_CHARS, "{} characters", text.chars().count());
        assert!(text
            .lines()
            .last()
            .is_some_and(|line| line.starts_with("fwd: ") && line.contains("of 400 active tasks shown")));

        p.format = Format::Text;
        let Answer::Text(text) = p.answer(Some(30), &[]) else { panic!("text") };
        let length = text.chars().count() + 1;
        assert!(
            text.lines().last().is_some_and(|line| line.ends_with(&format!(
                "; at {length} characters this is longer than the budget of 30, which leaves out records alone"
            ))),
            "{text}"
        );

        // The one line for an agent no principal is bound to says so too.
        let agent = Some(ReadFor { subject: "claude-code:s1/main".into(), origin: Origin::Conversation });
        let unbound = Contents { holdings: Vec::new(), agent, ..contents(Vec::new()) };
        let Answer::Text(text) = unbound.answer(Some(30), &[]) else { panic!("text") };
        let length = text.chars().count() + 1;
        assert!(text.starts_with("fwd: nothing to show: no principal is bound to"), "{text}");
        assert_eq!(
            text.lines().last(),
            Some(
                format!(
                    "fwd: at {length} characters this is longer than the budget of 30, which leaves out records alone"
                )
                .as_str()
            )
        );
    }

    /// The `n`th intention assigned to the agent, with `words`, active or since fulfilled, as it
    /// prints in `format`: in the text, one since fulfilled is its one line.
    fn assigned(n: u8, words: &str, active: bool, format: Format) -> PrintedIntention {
        let id = EntityId::from_bytes([n; 32]);
        let printed = match (format, active) {
            (Format::Json, _) => Printed::Json(
                json!({"id": id.to_base64(), "kind": "intention", "title": format!("intention {n}"), "words": words}),
            ),
            (_, true) => Printed::Text {
                lines: format!("{} intention {n}\n  @ines, 2026-11-14", short_id(&id)),
                words: crate::intentions::words_after(words),
            },
            (_, false) => {
                Printed::Text { lines: format!("{} intention {n} [fulfilled]", short_id(&id)), words: String::new() }
            }
        };
        PrintedIntention { active, printed }
    }

    /// `p` read for `format`, holding `intentions`, each as it prints in `format`.
    fn with_intentions(p: Contents, format: Format, intentions: &[(u8, &str, bool)]) -> Contents {
        let intentions = intentions.iter().map(|&(n, words, active)| assigned(n, words, active, format)).collect();
        Contents { format, intentions, ..p }
    }

    /// Over its budget `fwd context` leaves out every other record before an intention's words,
    /// then the last intentions' words first, and never a title; the last line says how many kept
    /// theirs and names the command that prints them, and the JSON gives the others' words as null.
    #[test]
    fn a_budget_leaves_out_the_last_intentions_words_after_every_record_and_never_a_title() {
        let words: Vec<String> = (1..=3).map(|n| format!("{n}{}", " word".repeat(60))).collect();
        let three: Vec<(u8, &str, bool)> = (1..=3).map(|n| (n, words[usize::from(n) - 1].as_str(), true)).collect();
        let read_for = |format| with_intentions(contents(vec![holding(0, &[(Unread, 2, 2)])]), format, &three);
        let cut = "fwd: 2 of 3 active intentions with their words and 0 of 2 unread notifications shown; `fwd context --format text` and `fwd inbox --unread` list the rest";

        let p = read_for(Format::Text);
        let budget = p.text(&vec![vec![0]], 2, &[], None).chars().count() + 1;
        let Answer::Text(text) = p.answer(Some(budget), &[]) else { panic!("text") };
        for n in 1..=3 {
            assert!(text.contains(&format!("intention {n}\n")), "every title stays: {text}");
        }
        assert!(
            text.contains("\n    1 word") && text.contains("\n    2 word") && !text.contains("\n    3 word"),
            "{text}"
        );
        assert_eq!(text.lines().last(), Some(cut));

        let p = read_for(Format::Json);
        let budget = pretty(&p.json(&vec![vec![0]], 2)).chars().count() + 1;
        let Answer::Json(json, said) = p.answer(Some(budget), &[]) else { panic!("JSON") };
        let section = &json["sections"][0];
        assert_eq!(
            (&section["section"], &section["rest"]),
            (&json!("active_intentions"), &json!("fwd context --format text"))
        );
        let words: Vec<bool> = (0..3).map(|i| section["records"][i]["words"].is_null()).collect();
        assert_eq!(words, [false, false, true]);
        assert_eq!((&json["principals"][0]["sections"][0]["shown"], said.as_deref()), (&json!(0), Some(cut)));
    }

    /// Which intentions keep their words is chosen first, and the records fill the room the words
    /// left out leave: at a budget that holds the first intention's words and both notifications,
    /// but not the second's words, `fwd context` prints the first's words and both notifications,
    /// in the text and in the JSON.
    #[test]
    fn the_records_fill_the_room_the_words_left_out_leave() {
        let words: Vec<String> = (1..=2).map(|n| format!("{n}{}", " word".repeat(200))).collect();
        let two = [(1, words[0].as_str(), true), (2, words[1].as_str(), true)];
        let read_for = |format| {
            let mut p = with_intentions(contents(vec![holding(0, &[(Unread, 2, 2)])]), format, &two);
            for r in &mut p.holdings[0].sections[0].records {
                r.title = format!("{} {}", r.title, "on the retry ".repeat(4));
            }
            p
        };

        let p = read_for(Format::Text);
        let expected = p.text(&vec![vec![2]], 1, &[], None);
        let Answer::Text(text) = p.answer(Some(expected.chars().count() + 1), &[]) else { panic!("text") };
        assert_eq!(text, expected);

        let p = read_for(Format::Json);
        let expected = p.json(&vec![vec![2]], 1);
        let Answer::Json(json, _) = p.answer(Some(pretty(&expected).chars().count() + 1), &[]) else { panic!("JSON") };
        assert_eq!(json, expected);
    }

    /// The JSON holds the words of an intention since ended too, and a budget leaves those out
    /// before any active intention's: with a fulfilled intention whose words alone pass the budget,
    /// the active one keeps its words, the fulfilled one's are null, and the JSON fits; the text,
    /// which gives an ended intention one line, keeps the active one's words too.
    #[test]
    fn an_ended_intentions_words_are_left_out_before_an_active_ones() {
        let fulfilled = "fulfilled ".repeat(2_000);
        let both = [(1, fulfilled.as_str(), false), (2, "the list stays", true)];
        let read_for = |format| with_intentions(contents(vec![holding(0, &[])]), format, &both);

        let Answer::Json(json, said) = read_for(Format::Json).answer(Some(10_000), &[]) else { panic!("JSON") };
        let records = &json["sections"][0]["records"];
        assert_eq!((&records[0]["words"], &records[1]["words"]), (&Value::Null, &json!("the list stays")));
        assert!(pretty(&json).chars().count() < 10_000, "{} characters", pretty(&json).chars().count());
        assert_eq!(said, None, "no active intention's words are left out");

        let Answer::Text(text) = read_for(Format::Text).answer(Some(10_000), &[]) else { panic!("text") };
        assert!(text.contains("intention 2\n  @ines, 2026-11-14:\n    the list stays\n"), "{text}");
    }
}
