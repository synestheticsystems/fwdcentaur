//! How old a row is, as the page draws it: how many of the session's active hours have begun since the
//! session last used what the row shows (`Row::age`), in the colour of how fresh that makes the row, and
//! on hover the moment of that use. The age is the document's, and the page reads no clock for it: a row
//! ages when the session's agents open an hour, which the document tells of, and never by the time that
//! passes while they are idle.

use crate::fmt;
use fwd_core::session_view::{Freshness, RowAge};
use leptos::prelude::*;

/// A row's age, with the words for the moment it is counted from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShownAge {
    active_hours: usize,
    /// None where the browser cannot read the moment.
    last_use: Option<String>,
}

impl ShownAge {
    /// `age`, whose moment `on_hover` gives the words for.
    pub(super) fn of(age: &RowAge, on_hover: impl Fn(&str) -> Option<String>) -> ShownAge {
        ShownAge { active_hours: age.active_hours, last_use: on_hover(&age.last_use) }
    }
}

/// `age` in words, the moment it is counted from on hover, in the colour of how fresh it makes its row, the
/// step the view's one rule gives (`Freshness::of_age`).
#[component]
pub(super) fn Age(age: ShownAge) -> impl IntoView {
    let freshness = Freshness::of_age(age.active_hours).to_string();
    view! { <time class=freshness title=age.last_use>{in_words(age.active_hours)}</time> }
}

/// An age in words that nobody can take for how long ago something was. 0 is the age of what the session
/// used in its latest active hour or since, however long ago that is by the clock, and so its words say
/// nothing of the present.
fn in_words(active_hours: usize) -> String {
    match active_hours {
        1 => "1 active hour".into(),
        hours => format!("{hours} active hours"),
    }
}

/// The words for the moment `at`, which the document gives in UTC (`2026-11-13T21:52:49Z`), as the page
/// says when something happened (`fmt::clock`); none for one the browser cannot read.
pub(super) fn moment_on_hover(at: &str) -> Option<String> {
    let ms = js_sys::Date::parse(at);
    ms.is_finite().then(|| fmt::clock(ms as i64))
}

#[cfg(test)]
mod tests {
    use super::super::{row_in, shown_tags, Tags};
    use super::*;
    use crate::companion::follow::Follow;
    use crate::kept_query::tests::{until, Hosted};
    use ankurah_commons::property::Timestamp;
    use ankurah_commons::records::Created;
    use fwd_core::active_hours;
    use fwd_core::model::{AgentRole, MessagePriority, PlacementView};
    use fwd_core::ops::{self, MessageContext};
    use fwd_core::session_view::{Document, ListKind};
    use fwd_core::subject::Agent;
    use std::time::{Duration, Instant};

    /// The words for a moment in the browser's place: as the document writes it.
    fn as_written(at: &str) -> Option<String> {
        Some(at.to_string())
    }

    /// Every age names the session's active hours, as no time by the clock is named.
    #[test]
    fn an_age_is_said_in_the_sessions_active_hours() {
        let said = [0, 1, 2, 9, 60].map(in_words);
        assert_eq!(said, ["0 active hours", "1 active hour", "2 active hours", "9 active hours", "60 active hours"]);
    }

    /// The colour goes by the age, whenever its last use was, and that moment stands on hover.
    #[test]
    fn an_age_has_the_colour_of_its_step_and_its_last_use_on_hover() {
        for (active_hours, step) in [(8, "fresh"), (9, "recent"), (24, "recent"), (25, "old")] {
            let age = RowAge { active_hours, last_use: "2026-11-13T21:52:49Z".into() };
            let html = view! { <Age age=ShownAge::of(&age, as_written)/> }.to_html();
            assert!(html.contains(&format!("class=\"{step}\"")), "{html}");
            assert!(html.contains("title=\"2026-11-13T21:52:49Z\""), "{html}");
        }
    }

    /// Ten in the morning of 2026-11-13, in UTC, weeks or longer before any moment a test runs at.
    const TEN: i64 = 1_794_564_000_000;
    const HOUR: i64 = 3_600_000;

    /// A page open on a session whose agent asked the person something weeks ago, in its latest active hour,
    /// and has been idle since: the row is 0 active hours old, and says nothing of the present and nothing of
    /// the time that has passed, and stays as it is while the session stays idle. Each hour that the agent then opens reaches the page by itself, and makes the row an hour older.
    #[tokio::test]
    async fn a_drawn_row_ages_when_its_idle_session_opens_an_hour_and_not_with_the_clock() -> anyhow::Result<()> {
        let hosted = Hosted::open().await?;
        let (daemon, subject) = (&hosted.project, "claude-code:s1/main");
        let lead =
            ops::add_principal(daemon, "lead-sam", Some(AgentRole::Lead), None, None, None, Some(subject)).await?;
        let asking = MessageContext { to: Some(hosted.person.to_base64()), ..Default::default() };
        let question = ops::post_message(daemon, lead, "Is the retry capped?", MessagePriority::Next, asking).await?;
        let trx = daemon.begin();
        let placement: PlacementView = daemon.get(question).await?;
        trx.edit_part::<Created>(&placement).await?.created()?.set(&Timestamp::from_unix_millis(TEN))?;
        trx.commit().await?;
        let agent = Agent::read(subject).expect("an agent's subject");
        let works_at = async |at| active_hours::open(daemon, agent.session(), at).await;
        works_at(TEN).await?;

        let page = Owner::new();
        let follow = Follow::on(hosted.graph.clone(), "s1".into(), hosted.person.to_base64(), String::new());
        let doc = follow.shown();
        let tags = page.with(|| {
            let shown = move |doc: &Document| {
                let row = row_in(doc, ListKind::WaitsOnYou, question)?;
                Some(shown_tags(ListKind::WaitsOnYou, row, as_written))
            };
            Memo::new(move |_| doc.with(|doc| doc.as_ref().and_then(shown)).unwrap_or_default())
        });
        let row = || page.with(|| untrack(|| view! { <Tags tags=tags.into()/> }.to_html()));
        until("the page shows the row's age", || row().contains("<time")).await;
        let (idle, shown_at) = (row(), Instant::now());
        until("the clock runs on", || shown_at.elapsed() > Duration::from_secs(1)).await;
        let later = row();
        for (hour, age) in [(1, ">1 active hour<"), (2, ">2 active hours<")] {
            works_at(TEN + hour * HOUR).await?;
            until("the row is an hour older", || row().contains(age)).await;
        }
        follow.stop();
        assert!(idle.contains("title=\"2026-11-13T10:00:00Z\" class=\"fresh\">0 active hours</time>"), "{idle}");
        assert_eq!(later, idle);
        Ok(())
    }
}
