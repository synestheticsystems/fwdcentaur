//! What of `fwd context`'s answer fits in a budget of characters: whether the standing directions are
//! shortened to one line ([`Contents::short_directions`]), which words and which records are left out,
//! chosen together ([`Contents::fit_with_words`]), and the last line, which says so of those and names
//! the commands that print it all ([`Contents::last_line`]). The budget is a guard and not what keeps
//! the text short: that is the session's own lists, kept to what is still open (D332, "Old questions are
//! not collapsed behind a count: a page that spills over is in debt, and past a threshold the asker
//! re-evaluates its questions or stops for answers").

use super::{noun, Contents};
use crate::runs_in;
use fwd_core::model::MessagePriority;
use fwd_core::working_set::{Holding, Section, SectionKind};
use std::fmt;
use uuid::Uuid;

/// What a budget leaves in: how many of the records of each list are shown, the first of each, and
/// whether the standing directions may stand whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    /// For each holding, for each of its sections.
    pub(super) sections: Vec<Vec<usize>>,
    pub(super) memories: usize,
    /// Whether the budget lets the standing directions stand whole. What the text then gives is for
    /// [`Contents::gives_directions_whole`] to say, which goes by the intentions' words too.
    pub(super) directions_whole: bool,
}

/// A list of records an answer gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    /// The sections of a kind, one for each holding that has it.
    Of(SectionKind),
    /// The agent's memories, one list whatever it holds.
    Memories,
}

impl List {
    /// Whether its records are what the session holds: not the ready tasks, which nobody has taken, nor
    /// the notifications, which are mail.
    fn is_the_sessions(self) -> bool {
        !matches!(self, List::Of(SectionKind::Ready | SectionKind::Unread))
    }
}

/// The order in which a budget leaves records out once the standing directions are short, each list from
/// its end and the last holding's before the first's. First what the agent does not hold: the ready
/// tasks, which nobody has taken, and the notifications, which are mail. Then its memories, the one that
/// came to it longest ago first. Then the questions from their tail, the least urgent and of those the
/// oldest, those the agent asked whose priority is `now` after every other: the ones it marked as
/// blocking its work, and the ones to an agent or to no one that it gave no priority. The active tasks
/// last of all, so that however many questions it has open, an agent whose context starts over reads what
/// it is working on.
const LEFT_OUT: [(List, DownTo); 7] = [
    (List::Of(SectionKind::Ready), DownTo::Nothing),
    (List::Of(SectionKind::Unread), DownTo::Nothing),
    (List::Memories, DownTo::Nothing),
    (List::Of(SectionKind::YouAsked), DownTo::Now),
    (List::Of(SectionKind::AskedOfYou), DownTo::Nothing),
    (List::Of(SectionKind::YouAsked), DownTo::Nothing),
    (List::Of(SectionKind::Assigned), DownTo::Nothing),
];

/// How much of a list a step of [`LEFT_OUT`] leaves in.
enum DownTo {
    Nothing,
    /// The questions whose priority is `now`: those their asker marked as blocking its work, and those to
    /// an agent, or to no one, that were given none. They stand at the head of a list of questions.
    Now,
}

impl DownTo {
    fn kept_of(&self, section: &Section) -> usize {
        match self {
            DownTo::Nothing => 0,
            DownTo::Now => section.records.iter().take_while(|r| r.priority == Some(MessagePriority::Now)).count(),
        }
    }
}

/// The UTF-16 code units a start's text may take. Claude Code counts a SessionStart hook's output in
/// these, so that a character beyond the basic plane takes two, and keeps only the beginning of a longer
/// text, which would lose its end, where the line saying what was left out stands. It calls them
/// characters, and so does the last line ([`Contents::last_line`]).
const START_UNITS: usize = 10_000;

/// The most an answer may take, its last newline with it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Budget {
    /// What Claude Code takes of a hook's text, in UTF-16 code units ([`START_UNITS`]).
    Start,
    /// What `--max-chars` gives, in characters.
    MaxChars(usize),
}

impl Budget {
    /// How long an answer may be, as [`Budget::size`] counts.
    pub(super) fn room(self) -> usize {
        match self {
            Budget::Start => START_UNITS,
            Budget::MaxChars(chars) => chars,
        }
    }

    /// How long `out` is as printed, its last newline with it, as the budget counts.
    pub(super) fn size(self, out: &str) -> usize {
        let length = match self {
            Budget::Start => out.encode_utf16().count(),
            Budget::MaxChars(_) => out.chars().count(),
        };
        length + 1
    }
}

impl fmt::Display for Budget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Budget::Start => write!(f, "a start"),
            Budget::MaxChars(chars) => write!(f, "the {chars} characters of this text"),
        }
    }
}

/// A list the answer does not give whole.
struct Cut<'a> {
    list: List,
    /// Its project's name, where the agent holds work in several.
    project: Option<&'a str>,
    shown: usize,
    of: usize,
    /// The command that prints it whole ([`Contents::rest`]).
    command: String,
}

impl Cut<'_> {
    /// How many of how many of its records are shown.
    fn shown_of(&self) -> String {
        let records = match self.list {
            List::Of(kind) => noun(kind),
            List::Memories => "memories",
        };
        format!("{} of {} {records}{}", self.shown, self.of, self.in_project())
    }

    /// One of the records its command prints. The questions, the active tasks and the memories are
    /// printed whole wherever they are, and so name no project.
    fn each(&self) -> String {
        match self.list {
            List::Of(SectionKind::AskedOfYou | SectionKind::YouAsked) => "question".into(),
            List::Of(SectionKind::Assigned) => "active task".into(),
            List::Of(SectionKind::Unread) => format!("unread notification{}", self.in_project()),
            List::Of(SectionKind::Ready) => format!("ready task{}", self.in_project()),
            List::Memories => "memory".into(),
        }
    }

    fn in_project(&self) -> String {
        self.project.map(|name| format!(" in {name}")).unwrap_or_default()
    }
}

impl Contents {
    /// Every record, with the standing directions let stand whole.
    fn everything(&self) -> Shown {
        Shown {
            sections: self.holdings.iter().map(|h| h.sections.iter().map(|s| s.records.len()).collect()).collect(),
            memories: self.memories_read().map_or(0, |m| m.listed.len()),
            directions_whole: true,
        }
    }

    /// What fits in `budget` characters beside a given count of the intentions' words, as `measure` counts
    /// what prints with that count: the inner step of [`Contents::fit_with_words`]. The standing directions are
    /// shortened first, so that they never take the place of a record; then one record at a time is left
    /// out, in the order of [`LEFT_OUT`], until the rest fits or nothing is left to leave out. The active
    /// intentions are in no section, and none is left out.
    pub(super) fn fit(&self, budget: Option<usize>, measure: impl Fn(&Shown) -> usize) -> Shown {
        let mut shown = self.everything();
        let Some(budget) = budget else { return shown };
        let fits = |shown: &Shown| measure(shown) <= budget;
        if fits(&shown) {
            return shown;
        }
        shown.directions_whole = false;
        for (list, down_to) in &LEFT_OUT {
            let List::Of(kind) = list else {
                while shown.memories > 0 {
                    if fits(&shown) {
                        return shown;
                    }
                    shown.memories -= 1;
                }
                continue;
            };
            for (h, holding) in self.holdings.iter().enumerate().rev() {
                // By kind, since holdings need not have the same sections: the ready tasks are read in one.
                let Some(s) = holding.sections.iter().position(|s| s.kind == *kind) else { continue };
                let kept = down_to.kept_of(&holding.sections[s]);
                while shown.sections[h][s] > kept {
                    if fits(&shown) {
                        return shown;
                    }
                    shown.sections[h][s] -= 1;
                }
            }
        }
        shown
    }

    /// What fits in `budget` characters as `measure` counts what it prints, and how many of the intentions
    /// keep their words in it, of the first `most` in the order they keep them ([`Contents::keeping`]):
    /// as many as fit beside any of the arrangements the records are left out in, and beside them as many
    /// records as fit. So no intention loses its words where leaving out records makes the room for them.
    /// Each count of words is tried along that whole order ([`Contents::fit`]), since a text does not
    /// shorten with every record it loses: the last line can say of a short section that it was left out
    /// in more characters than the section takes. Where nothing fits, no words are kept and no record.
    pub(super) fn fit_with_words(
        &self,
        budget: Option<usize>,
        most: usize,
        measure: impl Fn(&Shown, usize) -> usize,
    ) -> (Shown, usize) {
        let fitted = |words| (self.fit(budget, |shown| measure(shown, words)), words);
        let fits = |(shown, words): &(Shown, usize)| budget.is_none_or(|budget| measure(shown, *words) <= budget);
        (1..=most).rev().map(fitted).find(fits).unwrap_or_else(|| fitted(0))
    }

    /// Whether the text gives the standing directions whole ([`Contents::upkeep`], [`Contents::next`])
    /// and not in one line ([`Contents::short_directions`]), `shown` and `words` being what it gives.
    /// A `budget` has them in one line where they do not fit whole, and wherever an active intention lost
    /// its words, whatever room those left; but never where the one line is no shorter.
    pub(super) fn gives_directions_whole(&self, shown: &Shown, words: usize, budget: Option<Budget>) -> bool {
        let stand_whole = shown.directions_whole && words >= self.active();
        stand_whole || budget.is_none_or(|budget| !self.one_line_is_shorter(budget))
    }

    /// Whether the standing directions take less in one line than whole, as `budget` counts. They do not
    /// where few sections are included and the command the one line names is long, as it is with a long
    /// project's name and a long `--as`.
    fn one_line_is_shorter(&self, budget: Budget) -> bool {
        let whole = budget.size(&self.upkeep()) + self.next().map_or(0, |next| budget.size(&next));
        budget.size(&self.short_directions()) < whole
    }

    /// The standing directions in one line, with the command that prints them whole.
    pub(super) fn short_directions(&self) -> String {
        format!("Keep these lists true as you work, not at the end: `{}` says how.", self.whole_command)
    }

    /// The last line, `shown` and `words` being what the answer gives. Where `budget` left out records or
    /// an active intention's words, it says so, and that the session holds more than fits where any of them
    /// is what the session holds, and names the command that prints each list the answer does not give whole
    /// ([`left_out_line`]). Where the answer lacks only what is past the fixed number of ready tasks or
    /// notifications it lists, it says how many it shows of how many ([`limits_line`]). And given
    /// `too_long`, the length of an answer longer than its budget with everything left out that can be, it
    /// says that. None when none is so.
    pub(super) fn last_line(
        &self,
        shown: &Shown,
        words: usize,
        budget: Option<Budget>,
        too_long: Option<usize>,
    ) -> Option<String> {
        let several = self.holdings.len() > 1;
        let mut cuts = Vec::new();
        let words_left_out = words < self.active();
        // Whether the budget left out anything, and whether any of it is what the session holds.
        let (mut left_out, mut holds_more) = (words_left_out, words_left_out);
        for (h, counts) in self.holdings.iter().zip(&shown.sections) {
            for (s, &n) in h.sections.iter().zip(counts).filter(|(s, n)| **n < s.total) {
                let list = List::Of(s.kind);
                let of_it = n < s.records.len();
                left_out |= of_it;
                holds_more |= of_it && list.is_the_sessions();
                let command = self.rest(h, s.kind, s.total + s.listed_elsewhere);
                cuts.push(Cut {
                    list,
                    project: several.then_some(h.project.name.as_str()),
                    shown: n,
                    of: s.total,
                    command,
                });
            }
        }
        if let Some(m) = self.memories_read().filter(|m| shown.memories < m.listed.len()) {
            (left_out, holds_more) = (true, true);
            let cut = Cut {
                list: List::Memories,
                project: None,
                shown: shown.memories,
                of: m.listed.len(),
                command: self.whole_command.clone(),
            };
            // After the questions that lead the list, so that the line opens with the one command that
            // prints what the agent holds.
            let questions = cuts
                .iter()
                .take_while(|c| matches!(c.list, List::Of(SectionKind::AskedOfYou | SectionKind::YouAsked)))
                .count();
            cuts.insert(questions, cut);
        }
        let cut = match budget.filter(|_| left_out) {
            Some(budget) => {
                let words = words_left_out.then(|| (words, self.active()));
                Some(left_out_line(budget, words, holds_more, &self.whole_command, &cuts))
            }
            None => limits_line(&cuts),
        };
        let too_long = budget.zip(too_long).map(|(budget, length)| {
            let budget = budget.room();
            format!("at {length} characters this is longer than the budget of {budget}")
        });
        match (cut, too_long) {
            (Some(cut), Some(too_long)) => Some(format!("{cut}; {too_long}")),
            (Some(cut), None) => Some(cut),
            (None, Some(too_long)) => Some(format!("fwd: {too_long}")),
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

/// The command that prints the questions, the assigned tasks, the memories and the standing directions
/// whole: this one, without a budget, reading for the same agent, with `--project` whenever the project
/// it runs in (`project`) is not the one the directory finds, the `--as` its caller typed, and the
/// session it named.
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

/// What the last line says where a budget left something out: that the session holds more than fits,
/// where it `holds_more`, some of what was left out being the session's own, and otherwise, where only
/// ready tasks or notifications were, that not all of this fits; and for each list not given whole the
/// command that prints it, each command named once. How many records were left out is not said, since a
/// text that does not fit is no arrangement to go on with: what keeps a session's lists short is that
/// they are gone through (D332). `words`, how many of how many active intentions keep their words where
/// not all do, opens the line: auto-context's review reads it there (`review-inputs.sh`).
fn left_out_line(
    budget: Budget,
    words: Option<(usize, usize)>,
    holds_more: bool,
    whole_command: &str,
    cuts: &[Cut],
) -> String {
    let mut printed: Vec<(&str, Vec<String>)> = Vec::new();
    for cut in cuts {
        let each = cut.each();
        match printed.iter_mut().find(|(command, _)| *command == cut.command) {
            Some((_, lists)) if lists.contains(&each) => {}
            Some((_, lists)) => lists.push(each),
            None => printed.push((&cut.command, vec![each])),
        }
    }
    let every = |lists: &[String]| format!("every {}", and_list(lists));
    let mut ways: Vec<String> = Vec::new();
    if words.is_some() {
        let held = printed.iter().position(|(command, _)| *command == whole_command).map(|at| printed.remove(at).1);
        let held = held.map(|lists| format!(", and {}", every(&lists))).unwrap_or_default();
        ways.push(format!("`{whole_command}` prints every intention whole{held}"));
    }
    for (command, lists) in &printed {
        let prints = if ways.is_empty() { "prints " } else { "" };
        ways.push(format!("`{command}` {prints}{}", every(lists)));
    }
    let why = match holds_more {
        true => format!("this session holds more than {budget} can give"),
        false => format!("{budget} cannot give all of this"),
    };
    let ways = ways.join(", ");
    match words {
        Some((kept, active)) => {
            format!("fwd: {kept} of {active} active intentions with their words fit, since {why}: {ways}")
        }
        None => format!("fwd: {why}, so some of it is left out: {ways}"),
    }
}

/// What the last line says of lists held to a fixed number alone, as `fwd task list` says when its
/// limit cut it: how many of how many of each it shows, and the commands that print the rest, each
/// named once; none when no list was.
fn limits_line(cuts: &[Cut]) -> Option<String> {
    if cuts.is_empty() {
        return None;
    }
    let shown: Vec<String> = cuts.iter().map(Cut::shown_of).collect();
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
mod words_and_records;

#[cfg(test)]
mod tests {
    use super::super::memories::tests::{memories, of_a_session_with};
    use super::super::tests::{contents, holding, of_sections};
    use super::super::{pretty, Answer, ByHarness, Contents, Format, Printed, PrintedIntention, ReadFor};
    use super::{Budget, Section, Shown, START_UNITS};
    use ankurah::EntityId;
    use fwd_core::memories::ATTACHED_TO_SESSION_THRESHOLD;
    use fwd_core::model::MessagePriority;
    use fwd_core::rules::short_id;
    use fwd_core::session_key::Origin;
    use fwd_core::working_set::SectionKind::*;
    use serde_json::{json, Value};

    /// A measure that counts the records shown, so that a budget of n keeps n of them.
    pub(super) fn records(shown: &Shown) -> usize {
        shown.sections.iter().flatten().sum::<usize>() + shown.memories
    }

    /// The UTF-16 code units of `text`, of which a character beyond the basic plane takes two.
    fn units(text: &str) -> usize {
        text.encode_utf16().count()
    }

    /// Over its budget, `fwd context` shortens the standing directions, and then leaves out one record at
    /// a time: the ready tasks first, then every holding's unread notifications, the last holding's
    /// before the first's, then the questions the agent asked, then those asked of it, and its active
    /// tasks last, though the holdings do not have the same sections; and its last line names the command
    /// that prints each list it cut, with `--project` for a project the directory does not find.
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
            let kept = Shown { directions_whole: budget == 10, ..of_sections([a, b]) };
            assert_eq!(p.fit(Some(budget), records), kept, "a budget of {budget} records");
        }
        let text = p.text(&of_sections([kept[3].0.clone(), kept[3].1.clone()]), 0, &[], Some(Budget::Start), None);
        assert_eq!(
            text.lines().last(),
            Some(
                "fwd: a start cannot give all of this, so some of it is left out: `fwd task list --ready --limit 2` prints every ready task in alpha, `fwd --project 'beta' inbox --unread` every unread notification in beta"
            ),
            "{text}"
        );
    }

    /// The memories are left out after every notification and before any question, the one that came to
    /// the agent longest ago first; and the last line names the command that prints them with the others
    /// it prints, once.
    #[test]
    fn the_memories_are_left_out_after_the_notifications_and_before_the_questions() {
        let sections = [(YouAsked, 1, 1), (Assigned, 1, 1), (Unread, 1, 1)];
        let p = Contents { memories: Some(Ok(memories(2))), ..contents(vec![holding(0, &sections)]) };
        let kept = [([1, 1, 1], 2), ([1, 1, 0], 2), ([1, 1, 0], 1), ([1, 1, 0], 0), ([0, 1, 0], 0), ([0, 0, 0], 0)];
        let shown = |(sections, memories): ([usize; 3], usize)| Shown { memories, ..of_sections([sections.to_vec()]) };
        for (budget, kept) in (0..=5).rev().zip(kept) {
            let kept = Shown { directions_whole: budget == 5, ..shown(kept) };
            assert_eq!(p.fit(Some(budget), records), kept, "a budget of {budget} records");
        }
        let text = p.text(&shown(kept[2]), 0, &[], Some(Budget::Start), None);
        assert!(text.contains(" memory 0\n") && !text.contains(" memory 1\n"), "{text}");
        let opens = "fwd: this session holds more than a start can give, so some of it is left out: `fwd context --format text` prints every";
        for (kept, printed) in [(kept[2], "memory"), (kept[5], "question, memory and active task")] {
            assert_eq!(
                p.last_line(&shown(kept), 0, Some(Budget::Start), None),
                Some(format!("{opens} {printed}, `fwd inbox --unread` every unread notification"))
            );
        }
    }

    /// What the standing directions are under a budget that does not hold them whole.
    pub(super) const SHORT: &str =
        "Keep these lists true as you work, not at the end: `fwd context --format text` says how.";

    /// What an agent holds that has two records of every list, two of them its memories, read for the text.
    pub(super) fn two_of_each() -> Contents {
        let sections = [(AskedOfYou, 2, 2), (YouAsked, 2, 2), (Assigned, 2, 2), (Unread, 2, 2), (Ready, 2, 2)];
        Contents { memories: Some(Ok(memories(2))), ..contents(vec![holding(0, &sections)]) }
    }

    /// The text `p` prints within `chars` characters, or whole where none are given.
    pub(super) fn text_within(p: &Contents, chars: Option<usize>) -> String {
        let Answer::Text(text) = p.answer(chars, &[]) else { panic!("text") };
        text
    }

    /// `text` with its last two lines, which are its standing directions whole, in one line.
    fn with_short_directions(text: &str) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let [before @ .., upkeep, next] = lines.as_slice() else { panic!("{text}") };
        assert!(upkeep.starts_with("Keep these lists true") && next.starts_with("Use `fwd task next"), "{text}");
        [before, &[SHORT]].concat().join("\n")
    }

    /// How many records of each list of [`two_of_each`] `text` gives, in the order a budget leaves them out.
    fn left_in(text: &str) -> [usize; 6] {
        ["ready", "unread", "memory", "you_asked", "asked_of_you", "assigned"]
            .map(|title| (0..2).filter(|n| text.contains(&format!(" {title} {n}"))).count())
    }

    /// A text that fits is what it is with no budget. One that is over its budget by no more than the one line
    /// saves has its standing directions in that line, which names the command that prints them whole, and
    /// gives every record, with no last line, since nothing else is left out. One character more leaves out
    /// the records whose place the last line takes, and none of the lists after those.
    #[test]
    fn the_standing_directions_are_shortened_before_any_record_is_left_out() {
        let p = two_of_each();
        let whole = text_within(&p, None);
        let short = with_short_directions(&whole);
        let (fits_whole, fits_short) = (whole.chars().count() + 1, short.chars().count() + 1);
        assert_eq!(text_within(&p, Some(fits_whole)), whole);
        for budget in [fits_whole - 1, fits_short] {
            assert_eq!(text_within(&p, Some(budget)), short, "a budget of {budget}");
        }
        let text = text_within(&p, Some(fits_short - 1));
        assert!(text.chars().count() + 1 < fits_short, "{text}");
        assert_eq!(left_in(&text), [0, 0, 0, 0, 2, 2], "{text}");
        let lines: Vec<&str> = text.lines().collect();
        let [.., directions, last] = lines.as_slice() else { panic!("{lines:?}") };
        assert_eq!(*directions, SHORT, "{lines:?}");
        assert!(last.starts_with("fwd: this session holds more") && last.ends_with("every ready task"), "{lines:?}");
    }

    /// Under every budget that the whole text is over, the standing directions are the one line: no record and
    /// no intention's words are left out beside the whole ones, though the words of the last intention, longer
    /// than the directions, leave room for them. And a list loses records only once every list before it has
    /// none left.
    #[test]
    fn nothing_the_agent_holds_is_left_out_while_the_standing_directions_stand_whole() {
        let long = "word ".repeat(300);
        let p = with_intentions(two_of_each(), Format::Text, &[(1, "the list stays", true), (2, long.trim(), true)]);
        let whole = text_within(&p, None);
        let mut kept_words = [false; 3];
        let fits = whole.chars().count() + 1;
        assert_eq!(text_within(&p, Some(fits)), whole);
        for budget in (1..fits).rev() {
            let text = text_within(&p, Some(budget));
            assert_eq!(text.matches("Keep these lists true").count(), 1, "a budget of {budget}: {text}");
            assert!(text.contains(SHORT) && !text.contains("Use `fwd task next"), "a budget of {budget}: {text}");
            let left = left_in(&text);
            let first_kept = left.iter().position(|&n| n > 0).unwrap_or(left.len());
            assert!(left.iter().skip(first_kept + 1).all(|&n| n == 2), "a budget of {budget} left {left:?}: {text}");
            let words = usize::from(text.contains("    the list stays")) + usize::from(text.contains("    word word"));
            kept_words[words] = true;
        }
        assert_eq!(kept_words, [true; 3], "the budgets leave out no words, one intention's and both's");
    }

    /// A start that just fits gives the standing directions whole, with its notices before the line on how to
    /// go on. One that is over its budget by one keeps every memory the agent has, its notices after the one
    /// line the directions become.
    #[test]
    fn a_start_over_by_less_than_the_directions_keeps_every_memory() {
        let mut p = Contents { format: Format::Hook, ..two_of_each() };
        p.memories = Some(Ok(memories(9)));
        let notices = ["a notice".to_string()];
        let start = |p: &Contents| {
            let Answer::Text(text) = p.answer(None, &notices) else { panic!("text") };
            text
        };
        // Of which the last newline takes one.
        let room = START_UNITS - 1 - units(&start(&p));
        p.holdings[0].sections[2].records[0].title.push_str(&"x".repeat(room));
        let fits = start(&p);
        assert_eq!(units(&fits) + 1, START_UNITS);
        assert!(fits.contains("beside your chat as what is current.\na notice\nUse `fwd task next"), "{fits}");

        p.holdings[0].sections[2].records[0].title.push('x');
        let text = start(&p);
        assert!(units(&text) < START_UNITS, "{} units", units(&text));
        for n in 0..9 {
            assert!(text.contains(&format!(" memory {n}\n")), "memory {n}: {text}");
        }
        assert!(text.ends_with(&format!("\n{SHORT}\na notice")), "{text}");
    }

    /// An intention keeps its words where shortening the standing directions makes the room for them:
    /// with every record, though the text with its one record left out, and the last line that says so,
    /// would be longer; and with every record left out, where there are too many to keep.
    #[test]
    fn an_intention_keeps_its_words_where_the_short_directions_make_the_room() {
        let held = contents(vec![holding(0, &[(Unread, 0, 0), (Ready, 1, 1)])]);
        let p = with_intentions(held, Format::Text, &[(1, "the list stays", true)]);
        let short = with_short_directions(&text_within(&p, None));
        assert!(short.contains("    the list stays\n") && short.contains(" ready 0\n"), "{short}");
        assert_eq!(text_within(&p, Some(short.chars().count() + 1)), short);

        let words = "word ".repeat(200);
        let held = contents(vec![holding(0, &[(YouAsked, 30, 30)])]);
        let p = with_intentions(held, Format::Text, &[(1, words.trim(), true)]);
        let no_record = Shown { directions_whole: false, ..of_sections([vec![0]]) };
        let budget = just_holds(&p, &no_record, 1);
        let text = text_within(&p, Some(budget));
        assert!(text.contains(words.trim()) && text.contains(SHORT) && !text.contains(" you_asked 0"), "{text}");
        let says = format!("fwd: this session holds more than the {budget} characters of this text can give, so some of it is left out: `fwd context --format text` prints every question");
        assert_eq!((text.lines().last(), text.chars().count() + 1), (Some(says.as_str()), budget));
    }

    /// A budget that leaves out every record leaves in the sentence that asks the agent to go through what
    /// its session holds, as text and as JSON.
    #[test]
    fn the_guard_never_leaves_out_a_nudge() {
        let sections = [(YouAsked, 1, 1), (Assigned, 1, 1)];
        let held = ATTACHED_TO_SESSION_THRESHOLD + 1;
        let many = of_a_session_with(2, held);
        let asks = format!("\nThis session has {held} memories attached: ");
        let p = Contents { memories: Some(Ok(many)), format: Format::Hook, ..contents(vec![holding(0, &sections)]) };
        let Answer::Text(text) = p.answer(Some(1), &[]) else { panic!("a text") };
        assert!(!text.contains("Memories (") && text.contains(&asks), "{text}");
        let p = Contents { format: Format::Json, ..p };
        let Answer::Json(json, _) = p.answer(Some(1), &[]) else { panic!("a JSON") };
        assert_eq!((&json["sections"][1]["shown"], &json["nudges"][0]["about"]), (&json!(0), &json!("memories")));
    }

    /// The questions the agent marked as blocking its work, which head the list of those it asked, are
    /// the last questions to go: after its other questions and after those asked of it, whatever these
    /// are marked, and before its active tasks. In each project as many are kept as it has there: two in
    /// the first, one in the second.
    #[test]
    fn a_question_marked_as_a_blocker_is_the_last_question_left_out() {
        let sections = [(AskedOfYou, 2, 2), (YouAsked, 3, 3), (Assigned, 1, 1)];
        let mut p = contents(vec![holding(0, &sections), holding(1, &[(YouAsked, 3, 3)])]);
        let mark = |section: &mut Section, blockers: usize| {
            section.records[..blockers].iter_mut().for_each(|r| r.priority = Some(MessagePriority::Now));
        };
        mark(&mut p.holdings[0].sections[0], 1);
        mark(&mut p.holdings[0].sections[1], 2);
        mark(&mut p.holdings[1].sections[0], 1);
        let kept = [
            ([2, 3, 1], [3]),
            ([2, 3, 1], [2]),
            ([2, 3, 1], [1]),
            ([2, 2, 1], [1]),
            ([1, 2, 1], [1]),
            ([0, 2, 1], [1]),
            ([0, 2, 1], [0]),
            ([0, 1, 1], [0]),
            ([0, 0, 1], [0]),
            ([0, 0, 0], [0]),
        ];
        for (budget, (first, second)) in (0..=9).rev().zip(kept) {
            let kept = Shown { directions_whole: budget == 9, ..of_sections([first.to_vec(), second.to_vec()]) };
            assert_eq!(p.fit(Some(budget), records), kept, "a budget of {budget} records");
        }
    }

    /// An agent that has asked 131 questions still open, more than a start can give, reads both tasks
    /// it is working on as its context starts over: the hook's text leaves out questions, and no task.
    #[test]
    fn with_131_open_questions_a_start_shows_the_agents_two_active_tasks() {
        let held = holding(0, &[(AskedOfYou, 0, 0), (YouAsked, 131, 131), (Assigned, 2, 2)]);
        let mut p = Contents { format: Format::Hook, ..contents(vec![held]) };
        for question in &mut p.holdings[0].sections[1].records {
            question.title = format!("{}: should the retry wait for the next release? 🦀", question.title);
        }
        let Answer::Text(text) = p.answer(None, &[]) else { panic!("text") };
        assert!(units(&text) < START_UNITS, "{} units", units(&text));
        assert!(text.contains("Active tasks (2):\n"), "{text}");
        for task in ["assigned 0 [in_progress]", "assigned 1 [in_progress]"] {
            assert_eq!(text.lines().filter(|line| line.ends_with(task)).count(), 1, "{task}: {text}");
        }
        let questions = text.lines().filter(|line| line.contains(" to @ines: you_asked ")).count();
        assert!((90..131).contains(&questions), "{questions} questions: {text}");
        assert!(text.contains("Questions you asked (131):\n"), "{text}");
        assert_eq!(
            text.lines().last(),
            Some("fwd: this session holds more than a start can give, so some of it is left out: `fwd context --format text` prints every question")
        );
    }

    /// Where a budget left out records that the session holds, the last line says that it holds more than
    /// fits; where only ready tasks or notifications went, which it does not hold, that not all of this
    /// fits, and nothing of the session. Either way it names the command that prints each list the text does not give whole, once each: the questions
    /// and the active tasks by one command, and the task list given a limit of every task it lists,
    /// the agent's own ready tasks, which the ready tasks leave out, among them. A budget that is not
    /// a start's is given by its number.
    #[test]
    fn the_last_line_says_the_session_holds_more_only_where_what_it_holds_was_left_out_and_names_each_command_once() {
        let sections = [(AskedOfYou, 1, 1), (YouAsked, 2, 2), (Assigned, 2, 2), (Unread, 20, 31), (Ready, 10, 60)];
        let mut p = contents(vec![holding(0, &sections)]);
        p.holdings[0].sections[4].listed_elsewhere = 2;
        let last = |shown: [usize; 5], budget| p.last_line(&of_sections([shown.to_vec()]), 0, Some(budget), None);
        assert_eq!(
            last([0, 0, 1, 0, 0], Budget::Start).as_deref(),
            Some("fwd: this session holds more than a start can give, so some of it is left out: `fwd context --format text` prints every question and active task, `fwd inbox --unread` every unread notification, `fwd task list --ready --limit 62` every ready task")
        );
        for held in [[0, 2, 2, 0, 0], [1, 1, 2, 0, 0], [1, 2, 1, 0, 0]] {
            let line = last(held, Budget::Start).expect("a last line");
            assert!(line.starts_with("fwd: this session holds more than a start can give, "), "{held:?}: {line}");
        }
        // The notifications are held to their limit alone, and are not given whole either.
        assert_eq!(
            last([1, 2, 2, 20, 9], Budget::MaxChars(8000)).as_deref(),
            Some("fwd: the 8000 characters of this text cannot give all of this, so some of it is left out: `fwd inbox --unread` prints every unread notification, `fwd task list --ready --limit 62` every ready task")
        );
    }

    /// Within its budget, a text that lists the first ready tasks and the first notifications says how
    /// many of how many it shows, and not that the session holds more than a start can give: neither
    /// is what the session holds. One that gives every list whole ends with how to go on, and with
    /// neither of the two included, with what the agent is told of keeping its lists true.
    #[test]
    fn a_list_held_to_its_own_limit_alone_says_how_many_it_shows() {
        let last = |holdings| {
            let p = contents(holdings);
            let text = p.text(&p.fit(None, |_| 0), 0, &[], Some(Budget::Start), None);
            text.lines().last().unwrap_or_default().to_string()
        };
        let limited = || holding(0, &[(YouAsked, 1, 1), (Unread, 20, 31), (Ready, 10, 60)]);
        assert_eq!(
            last(vec![limited()]),
            "fwd: 20 of 31 unread notifications and 10 of 60 ready tasks shown; `fwd inbox --unread` and `fwd task list --ready --limit 60` list the rest"
        );
        assert_eq!(
            last(vec![holding(0, &[(Ready, 10, 10)]), holding(1, &[(Unread, 20, 21)])]),
            "fwd: 20 of 21 unread notifications in beta shown; `fwd --project 'beta' inbox --unread` lists the rest"
        );
        assert_eq!(
            last(vec![holding(0, &[(Unread, 20, 20), (Ready, 10, 10)])]),
            "Use `fwd task next --claim` to take work, `fwd inbox pop` to read notifications."
        );
        let upkeep = last(vec![holding(0, &[(AskedOfYou, 1, 1), (Assigned, 1, 1)])]);
        assert!(upkeep.starts_with("Keep these lists true"), "{upkeep}");
    }

    /// Where active intentions lost their words, the last line opens with how many of how many kept
    /// them, in the words auto-context's review looks for, and names the command that prints them
    /// whole once, with whatever else that command prints.
    #[test]
    fn the_last_line_opens_with_how_many_intentions_kept_their_words() {
        let held = contents(vec![holding(0, &[(YouAsked, 1, 1), (Assigned, 1, 1), (Unread, 1, 1)])]);
        let three: Vec<(u8, &str, bool)> = (1..=3).map(|n| (n, "the list stays", true)).collect();
        let p = with_intentions(held, Format::Hook, &three);
        let opens = "active intentions with their words fit, since this session holds more than a start can give: `fwd context --format text` prints every intention whole";
        for (shown, words, goes_on) in [
            ([1, 1, 1], 2, ""),
            ([1, 1, 0], 1, ", `fwd inbox --unread` every unread notification"),
            ([0, 0, 0], 0, ", and every question and active task, `fwd inbox --unread` every unread notification"),
        ] {
            let last = p.last_line(&of_sections([shown.to_vec()]), words, Some(Budget::Start), None);
            assert_eq!(last, Some(format!("fwd: {words} of 3 {opens}{goes_on}")));
        }
    }

    /// What a start holds with 100 active tasks, `tail` at the end of each one's title, and all of it
    /// as text.
    fn a_start_of_tasks_with(tail: &str) -> (Contents, String) {
        let mut p = Contents { format: Format::Hook, ..contents(vec![holding(0, &[(Assigned, 100, 100)])]) };
        for r in &mut p.holdings[0].sections[0].records {
            r.title = format!("{} {tail}", r.title);
        }
        let whole = p.text(&of_sections([vec![100]]), 0, &[], None, None);
        (p, whole)
    }

    /// Holds that the start `text`, which leaves out active tasks, has no room for one more as long as the last
    /// it gives.
    fn has_no_room_for_another_task(text: &str) {
        let task = text.lines().rfind(|line| line.ends_with("[in_progress]")).expect("an active task");
        let with_another = units(text) + 1 + units(task) + 1;
        assert!(with_another > START_UNITS, "{with_another} units with one task more: {text}");
    }

    /// A character beyond the basic plane counts two to a start's budget and one to `--max-chars`: of
    /// the same contents, longer than 10,000 UTF-16 code units at fewer characters, a start leaves out as many
    /// as it must, says so and fits; and a bound of just their characters, their last newline with them,
    /// leaves out nothing, and one less some of it, as text and as JSON.
    #[test]
    fn a_character_beyond_the_basic_plane_counts_two_to_a_start_and_one_to_max_chars() {
        let (mut p, whole) = a_start_of_tasks_with(&"🦀".repeat(40));
        let chars = whole.chars().count() + 1;
        assert!(chars < 10_000 && units(&whole) > 10_000, "{chars} characters, {} units", units(&whole));

        let Answer::Text(start) = p.answer(None, &[]) else { panic!("text") };
        assert!(units(&start) < 10_000, "{} units", units(&start));
        has_no_room_for_another_task(&start);
        assert_eq!(
            start.lines().last(),
            Some("fwd: this session holds more than a start can give, so some of it is left out: `fwd context --format text` prints every active task")
        );
        let Answer::Text(text) = p.answer(Some(chars), &[]) else { panic!("text") };
        assert_eq!(text, whole);
        assert_ne!(text_within(&p, Some(chars - 1)), whole);

        p.format = Format::Json;
        let whole = p.json(&of_sections([vec![100]]), 0);
        let chars = pretty(&whole).chars().count() + 1;
        let Answer::Json(json, said) = p.answer(Some(chars), &[]) else { panic!("JSON") };
        assert_eq!((&json, said), (&whole, None));
        let Answer::Json(json, _) = p.answer(Some(chars - 1), &[]) else { panic!("JSON") };
        assert_eq!(json["principals"][0]["sections"][0]["shown"], json!(99));
    }

    /// A start's budget does not count bytes: contents of three-byte characters of the basic plane,
    /// longer than 10,000 bytes and within 10,000 UTF-16 code units, are given whole.
    #[test]
    fn a_start_longer_than_its_budget_in_bytes_alone_is_given_whole() {
        let (p, whole) = a_start_of_tasks_with(&"…".repeat(30));
        assert!(whole.len() > 10_000 && units(&whole) < 10_000, "{} bytes, {} units", whole.len(), units(&whole));
        let Answer::Text(start) = p.answer(None, &[]) else { panic!("text") };
        assert_eq!(start, whole);
    }

    /// A start that is too long with every record left out, here for the title of an intention, gives none
    /// and states its own length as its budget counts it, in UTF-16 code units.
    #[test]
    fn a_start_too_long_without_its_records_states_its_length_as_its_budget_counts_it() {
        let title = Printed::Text { lines: "🦀".repeat(5_100), words: String::new() };
        let intentions = vec![PrintedIntention { active: true, printed: title }];
        let p = Contents { format: Format::Hook, intentions, ..contents(vec![holding(0, &[(Assigned, 1, 1)])]) };
        let Answer::Text(text) = p.answer(None, &[]) else { panic!("text") };
        assert!(!text.contains(" assigned 0"), "{text}");
        let length = units(&text) + 1;
        let last = text.lines().last().unwrap_or_default();
        assert!(last.ends_with(&format!("; at {length} characters this is longer than the budget of 10000")), "{last}");
    }

    /// A start's text fills its budget and fits in it, its last line saying that some of it was left out; where
    /// leaving out every record is not enough, the last line says by how much, the length it states
    /// being the text's own.
    #[test]
    fn the_hook_fits_its_budget_and_says_when_leaving_out_records_is_not_enough() {
        let mut p = Contents { format: Format::Hook, ..contents(vec![holding(0, &[(Assigned, 400, 400)])]) };
        for r in &mut p.holdings[0].sections[0].records {
            r.title = format!("{} {}", r.title, "🦀".repeat(40));
        }
        let Answer::Text(text) = p.answer(None, &[]) else { panic!("text") };
        assert!(units(&text) < START_UNITS, "{} units", units(&text));
        has_no_room_for_another_task(&text);
        assert_eq!(
            text.lines().last(),
            Some("fwd: this session holds more than a start can give, so some of it is left out: `fwd context --format text` prints every active task")
        );

        p.format = Format::Text;
        let Answer::Text(text) = p.answer(Some(30), &[]) else { panic!("text") };
        let length = text.chars().count() + 1;
        assert!(
            text.lines().last().is_some_and(
                |line| line.ends_with(&format!("; at {length} characters this is longer than the budget of 30"))
            ),
            "{text}"
        );

        // The one line for an agent no principal is bound to says so too.
        let agent = Some(ReadFor::Itself {
            subject: "claude-code:s1/main".into(),
            by_harness: ByHarness::ClaudeCode(Origin::Conversation),
        });
        let unbound = Contents { holdings: Vec::new(), agent, ..contents(Vec::new()) };
        let Answer::Text(text) = unbound.answer(Some(30), &[]) else { panic!("text") };
        let length = text.chars().count() + 1;
        assert!(text.starts_with("fwd: nothing to show: no principal is bound to"), "{text}");
        assert_eq!(
            text.lines().last(),
            Some(format!("fwd: at {length} characters this is longer than the budget of 30").as_str())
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
    pub(super) fn with_intentions(p: Contents, format: Format, intentions: &[(u8, &str, bool)]) -> Contents {
        let intentions = intentions.iter().map(|&(n, words, active)| assigned(n, words, active, format)).collect();
        Contents { format, intentions, ..p }
    }

    /// The budget that just holds the text `p` prints of `shown` and of `words` intentions' words.
    /// The text states it, so it is counted with one of as many digits in its place.
    fn just_holds(p: &Contents, shown: &Shown, words: usize) -> usize {
        let four_digits = Some(Budget::MaxChars(9_999));
        let length = p.text(shown, words, &[], four_digits, None).chars().count() + 1;
        assert!((1_000..10_000).contains(&length), "{length} characters");
        length
    }

    /// Over its budget `fwd context` leaves out every other record before an intention's words,
    /// then the last intentions' words first, and never a title; the last line says how many kept
    /// theirs and names the command that prints them, and the JSON gives the others' words as null.
    #[test]
    fn a_budget_leaves_out_the_last_intentions_words_after_every_record_and_never_a_title() {
        let words: Vec<String> = (1..=3).map(|n| format!("{n}{}", " word".repeat(60))).collect();
        let three: Vec<(u8, &str, bool)> = (1..=3).map(|n| (n, words[usize::from(n) - 1].as_str(), true)).collect();
        let read_for = |format| with_intentions(contents(vec![holding(0, &[(Unread, 2, 2)])]), format, &three);
        let cut = |budget: usize| {
            format!("fwd: 2 of 3 active intentions with their words fit, since this session holds more than the {budget} characters of this text can give: `fwd context --format text` prints every intention whole, `fwd inbox --unread` every unread notification")
        };

        let p = read_for(Format::Text);
        let budget = just_holds(&p, &of_sections([vec![0]]), 2);
        let Answer::Text(text) = p.answer(Some(budget), &[]) else { panic!("text") };
        for n in 1..=3 {
            assert!(text.contains(&format!("intention {n}\n")), "every title stays: {text}");
        }
        assert!(
            text.contains("\n    1 word") && text.contains("\n    2 word") && !text.contains("\n    3 word"),
            "{text}"
        );
        assert!(!text.contains("Unread notifications ("), "{text}");
        assert_eq!(text.lines().last(), Some(cut(budget).as_str()));

        let p = read_for(Format::Json);
        let budget = pretty(&p.json(&of_sections([vec![0]]), 2)).chars().count() + 1;
        let Answer::Json(json, said) = p.answer(Some(budget), &[]) else { panic!("JSON") };
        let section = &json["sections"][0];
        assert_eq!(
            (&section["section"], &section["rest"]),
            (&json!("active_intentions"), &json!("fwd context --format text"))
        );
        let records = section["records"].as_array().expect("the intentions");
        // A record without the field would read as null, and has none to compare.
        let given: Vec<Option<&Value>> = records.iter().map(|record| record.get("words")).collect();
        assert_eq!(given, [Some(&json!(words[0])), Some(&json!(words[1])), Some(&Value::Null)]);
        assert_eq!((&json["principals"][0]["sections"][0]["shown"], said), (&json!(0), Some(cut(budget))));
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
        let budget = just_holds(&p, &of_sections([vec![2]]), 1);
        let Answer::Text(text) = p.answer(Some(budget), &[]) else { panic!("text") };
        assert_eq!(text, p.text(&of_sections([vec![2]]), 1, &[], Some(Budget::MaxChars(budget)), None));
        assert!(text.contains(SHORT) && !text.contains("Use `fwd inbox pop`"), "{text}");

        let p = read_for(Format::Json);
        let expected = p.json(&of_sections([vec![2]]), 1);
        let Answer::Json(json, _) = p.answer(Some(pretty(&expected).chars().count() + 1), &[]) else { panic!("JSON") };
        assert_eq!(json, expected);
    }

    /// The JSON holds the words of an intention since ended too, and a budget leaves those out
    /// before any active intention's: with a fulfilled intention whose words alone pass the budget,
    /// the active one keeps its words, the fulfilled one's are null, and the JSON fits; the text,
    /// which gives an ended intention one line, keeps the active one's words too. With no budget the JSON
    /// gives the words of both.
    #[test]
    fn an_ended_intentions_words_are_left_out_before_an_active_ones() {
        let fulfilled = "fulfilled ".repeat(2_000);
        let both = [(1, fulfilled.as_str(), false), (2, "the list stays", true)];
        let read_for = |format| with_intentions(contents(vec![holding(0, &[])]), format, &both);

        let Answer::Json(json, _) = read_for(Format::Json).answer(None, &[]) else { panic!("JSON") };
        let records = &json["sections"][0]["records"];
        assert_eq!((&records[0]["words"], &records[1]["words"]), (&json!(fulfilled), &json!("the list stays")));

        let Answer::Json(json, said) = read_for(Format::Json).answer(Some(10_000), &[]) else { panic!("JSON") };
        let records = &json["sections"][0]["records"];
        assert_eq!((&records[0]["words"], &records[1]["words"]), (&Value::Null, &json!("the list stays")));
        assert!(pretty(&json).chars().count() < 10_000, "{} characters", pretty(&json).chars().count());
        assert_eq!(said, None, "no active intention's words are left out");

        let Answer::Text(text) = read_for(Format::Text).answer(Some(10_000), &[]) else { panic!("text") };
        assert!(text.contains("intention 2\n  @ines, 2026-11-14:\n    the list stays\n"), "{text}");
    }
}
