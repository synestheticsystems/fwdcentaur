//! What is said of the words of the search index: how they stand, why they are not level with the store, and why an
//! answer with no line is not to be taken for there being nothing.

use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};

/// What there is to say of the words of the search index, and nothing when they are level with the store. Of
/// words that were never filled whole it is not said as well that they are being compared with the store: the
/// first filling is that comparison, and says more. Of words that are no longer kept it is not said that they are
/// being filled, since nothing fills them any more.
pub(super) fn how_the_words_stand(state: &WordsState, filled_whole: bool) -> String {
    let mut said = String::new();
    if !filled_whole && state.level != WordsLevel::Failed {
        said += "; the search index is still being filled for the first time, so records may be missing";
    }
    match state.level {
        WordsLevel::Current => {}
        WordsLevel::NotOpenYet | WordsLevel::CatchingUp if !filled_whole => {}
        WordsLevel::NotOpenYet | WordsLevel::CatchingUp => {
            said += "; the search index is being compared with the store since the daemon started, so the newest changes may be missing";
        }
        WordsLevel::Behind => {
            said += &format!("; the search index is behind the store{}", why_and_since_when("it", state));
        }
        WordsLevel::Failed => {
            said += &format!("; the search index is no longer kept{}", why_and_since_when("the store", state));
        }
    }
    if state.unreadable > 0 {
        said += &format!("; {}", could_not_be_read(state.unreadable));
    }
    said
}

/// That the words lack `count` records or relations of the store, which are counted together
/// ([`WordsState::unreadable`]).
fn could_not_be_read(count: usize) -> String {
    let each = if count == 1 { "record or tie" } else { "records or ties" };
    format!("{count} {each} of the store could not be read for search")
}

/// Why the words are not level, and when they were last level with the store, which the phrase calls `store`. The
/// reason that lasts until the daemon is started again says so itself and stands last, where no reader takes what it
/// says of the next start for something that happened at that time.
fn why_and_since_when(store: &str, state: &WordsState) -> String {
    let when = match state.last_level_utc() {
        Some(when) => format!("was last level with {store} at {when}"),
        None => format!("has not been level with {store} since the daemon started"),
    };
    match state.reason {
        None => format!(", and {when}"),
        Some(why @ WhyNotLevel::ViewInDoubt) => format!(", and {when}: {}", why_not_level(why)),
        Some(why) => format!(", since {}, and {when}", why_not_level(why)),
    }
}

/// Why the words of the search index are not level with the store, in words that go on a sentence after "since" or a
/// colon. An answer says it, and so may whoever has to say why there is no answer.
pub fn why_not_level(why: WhyNotLevel) -> &'static str {
    match why {
        WhyNotLevel::FolderHeld => "another process holds the folder it is kept in",
        WhyNotLevel::NoRoom => "there is too little room on the disk to write it",
        WhyNotLevel::LiveQueryNotOpen => "the daemon does not hear of every change yet",
        WhyNotLevel::ViewInDoubt => {
            "the daemon cannot be sure that it sees every record, and brings the index level when it is next started"
        }
        WhyNotLevel::Failed => "reading or writing it failed",
    }
}

/// The last line of an answer that has no line and none beyond the cut, where that does not say that there is nothing.
/// It says why, and to search again only where the words are not level or were never filled whole. What could not be
/// read, for the words or, of what was found, for the answer (`some_do_not_read`), may stay so for as long as its value
/// does. The words can lack a record also because its write was refused, which is tried again, but nobody can say
/// whether that helps. So where the words are level no later search is promised more. None where they hold all there
/// is.
///
/// Where some of what was found is gone from the store (`some_are_gone`), something was found, and the line before
/// this one says what became of it.
pub(in crate::search::lines) fn there_may_be_something(
    state: &WordsState,
    filled_whole: bool,
    some_do_not_read: bool,
    some_are_gone: bool,
) -> Option<String> {
    const NOT_LEVEL: &str = "the search index is not level with the store";
    let is_level = filled_whole && state.level == WordsLevel::Current;
    let why = match (some_do_not_read, is_level) {
        (true, true) => "none of what was found could be read".to_owned(),
        (true, false) => format!("none of what was found could be read, and {NOT_LEVEL}"),
        (false, true) if state.unreadable == 0 => return None,
        (false, _) => {
            let found = if some_are_gone { "" } else { "nothing was found, but " };
            let lacks = if is_level { could_not_be_read(state.unreadable) } else { NOT_LEVEL.to_owned() };
            format!("{found}{lacks}")
        }
    };
    let again = match is_level {
        true => "",
        false if lasts_until_the_next_start(state) => "; search again when the daemon has been started again",
        false => "; search again later",
    };
    Some(format!("fwd: {why}, so do not take it that there is nothing{again}"))
}

/// Whether waiting does not bring the words level, and a new start of the daemon does.
fn lasts_until_the_next_start(state: &WordsState) -> bool {
    state.level == WordsLevel::Failed || state.reason == Some(WhyNotLevel::ViewInDoubt)
}
