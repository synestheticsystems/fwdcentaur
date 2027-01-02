//! Small renderers shared by the pages.

use crate::store::Group;
use ankurah::EntityId;
use fwd_core::decision_log::date_at;
use fwd_core::model::{MessagePriority, TaskStatus};
use leptos::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};

/// A label in a record's head and what belongs to it (whom a task is assigned to, what a ruling
/// governs), as one group. Where the groups of a line do not fit it, they wrap whole, and the values of
/// one that is wider than the line wrap beside its label, so that no line ends with a label. A group
/// that is `left_out` has no value, and nothing that would give it one.
#[component]
pub fn FieldGroup(
    #[prop(into)] label: Signal<&'static str>,
    #[prop(into, default = Signal::stored(false))] left_out: Signal<bool>,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="field-group" hidden=left_out>
            <span class="field-label">{label}</span>
            <div class="field-values">{children()}</div>
        </div>
    }
}

/// A picker's principals as `<optgroup>`s under their headings, each option the text
/// [`crate::store::principal_groups`] gives it (the bare handle, or beside a handle two or more
/// principals share the scopes each one's work is in) with the principal's id as its value, the
/// reference a choice stores; `selected` is the one shown as chosen.
pub fn principal_options(groups: Vec<Group>, selected: Option<EntityId>) -> Vec<AnyView> {
    groups
        .into_iter()
        .map(|group| {
            let options = group
                .members
                .into_iter()
                .map(|(id, text)| {
                    view! { <option value=id.to_base64() selected=Some(id) == selected>{text}</option> }
                })
                .collect::<Vec<_>>();
            view! { <optgroup label=group.label>{options}</optgroup> }.into_any()
        })
        .collect()
}

/// How long ago, as the CLI says it: "just now", "5m ago".
pub fn ago(ms: i64) -> String {
    fwd_core::reason::ago(ms)
}

/// When something changed, for a mark saying it changed after it was sent (a message's "edited,
/// 16:40"): the time of day in the reader's time zone, with the day before it when that day is
/// not today ("2026-09-27 16:40").
pub fn clock(ms: i64) -> String {
    clock_at(ms, js_sys::Date::now() as i64, offset_ms(ms))
}

/// [`clock`] read at `now_ms`, in a time zone `offset_ms` east of UTC.
pub fn clock_at(ms: i64, now_ms: i64, offset_ms: i64) -> String {
    if date_at(ms, offset_ms) == date_at(now_ms, offset_ms) {
        time_of_day(ms, offset_ms)
    } else {
        day_and_time_at(ms, offset_ms)
    }
}

/// When something happened, in the reader's time zone and always with its day ("2026-09-27 16:40"),
/// one of today too: for words that stay as they are on a page left open into another day.
pub fn day_and_time(ms: i64) -> String {
    day_and_time_at(ms, offset_ms(ms))
}

/// [`day_and_time`] in a time zone `offset_ms` east of UTC.
fn day_and_time_at(ms: i64, offset_ms: i64) -> String {
    format!("{} {}", date_at(ms, offset_ms), time_of_day(ms, offset_ms))
}

fn time_of_day(ms: i64, offset_ms: i64) -> String {
    let minutes = (ms + offset_ms).div_euclid(60_000).rem_euclid(24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// How far east of UTC the reader's time zone is at `ms`.
fn offset_ms(ms: i64) -> i64 {
    -(js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms as f64)).get_timezone_offset() as i64) * 60_000
}

pub fn short(id: EntityId) -> String {
    id.to_base64().chars().take(8).collect()
}

/// An entity's short id, which copies the whole id when clicked and says for a moment whether it
/// did ("copied", or "copy failed"), so a person can name the entity to the CLI or to someone else
/// (`fwd` takes the whole id, or its first six characters or more).
#[component]
pub fn CopyId(id: EntityId) -> impl IntoView {
    let full = id.to_base64();
    let (on_click, said) = copying(full.clone());
    view! {
        // In a form, as a question's Answer has it, a click copies the id and sends nothing.
        <button type="button" class="copy-id mono" title=format!("{full}: click to copy") on:click=on_click>
            {short(id)}
            {said}
        </button>
    }
}

/// What a button that copies `text` does on a click, and what it says for a moment after: "copied", or
/// "copy failed".
pub fn copying(text: String) -> (impl Fn(leptos::ev::MouseEvent), impl Fn() -> Option<AnyView> + Clone + Send) {
    // What the last click did, for a moment: copied (true) or not (false).
    let outcome = RwSignal::new(None::<bool>);
    let on_click = move |ev: leptos::ev::MouseEvent| {
        // The row around it keeps its own click (focus, selection) out of this.
        ev.stop_propagation();
        let text = text.clone();
        spawn_local(async move {
            let copied = copy_text(&text).await;
            let _ = outcome.try_set(Some(copied));
            let clear = move || {
                let _ = outcome.try_set(None);
            };
            set_timeout(clear, std::time::Duration::from_millis(1200));
        });
    };
    let said = move || {
        outcome.get().map(|copied| match copied {
            true => view! { <span class="copied">"copied"</span> }.into_any(),
            false => view! { <span class="copy-failed">"copy failed"</span> }.into_any(),
        })
    };
    (on_click, said)
}

/// Puts `text` on the clipboard and answers whether it is there: through the Clipboard API where
/// the page may use it (on loopback), once the browser says the write succeeded; else, or when the
/// browser refuses the write, through the older copy command, whose own answer is the answer. A
/// page served over plain HTTP on the LAN has no Clipboard API at all.
async fn copy_text(text: &str) -> bool {
    let Some(window) = web_sys::window() else { return false };
    let navigator = window.navigator();
    let has_api = js_sys::Reflect::get(&navigator, &"clipboard".into()).is_ok_and(|c| !c.is_undefined());
    if has_api && JsFuture::from(navigator.clipboard().write_text(text)).await.is_ok() {
        return true;
    }
    copy_command(&window, text)
}

/// The older copy command: a hidden text box holding `text` is selected and copied. True when
/// the browser says it copied.
fn copy_command(window: &web_sys::Window, text: &str) -> bool {
    use wasm_bindgen::JsCast;
    let Some(document) = window.document() else { return false };
    let Some(body) = document.body() else { return false };
    let Ok(field) = document.create_element("textarea") else { return false };
    let Ok(field) = field.dyn_into::<web_sys::HtmlTextAreaElement>() else { return false };
    field.set_value(text);
    // Hidden through its style object: the VS Code webview's Content Security Policy refuses a
    // style attribute the page writes (`lozenges::restyle`), which would leave the box unhidden in
    // the page's flow while it is selected.
    let style = web_sys::HtmlElement::style(&field);
    let _ = style.set_property("position", "fixed");
    let _ = style.set_property("opacity", "0");
    let _ = body.append_child(&field);
    field.select();
    let copied =
        document.dyn_into::<web_sys::HtmlDocument>().is_ok_and(|html| matches!(html.exec_command("copy"), Ok(true)));
    field.remove();
    copied
}

pub fn truncate(s: &str, n: usize) -> String {
    let mut out: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        out.push('…');
    }
    out
}

/// A task's status as a person reads it: `in progress`, not `in_progress`.
pub fn status_label(s: TaskStatus) -> String {
    s.to_string().replace('_', " ")
}

pub fn priority_label(p: Option<i64>) -> String {
    p.map(|p| format!("P{p}")).unwrap_or_default()
}

/// How soon a question wants its answer, as every view that says it does: the word for its priority.
pub fn question_priority_label(priority: MessagePriority) -> &'static str {
    match priority {
        MessagePriority::Now => "Blocker",
        MessagePriority::Next => "Soon",
        MessagePriority::Later => "Someday",
    }
}

/// The order tasks list in: live work first, then the backlog, then what is on hold, then what is
/// closed.
pub fn status_rank(s: TaskStatus) -> u8 {
    match s {
        TaskStatus::InProgress => 0,
        TaskStatus::InReview => 1,
        TaskStatus::Open => 2,
        TaskStatus::Proposed => 3,
        TaskStatus::OnHold => 4,
        TaskStatus::Done => 5,
        TaskStatus::Cancelled => 6,
        TaskStatus::Rejected => 7,
    }
}

pub fn is_closed(s: TaskStatus) -> bool {
    matches!(s, TaskStatus::Done | TaskStatus::Cancelled | TaskStatus::Rejected)
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task on hold lists after the live work and the backlog and before what is closed, is not
    /// closed, and reads as on hold.
    #[test]
    fn a_task_on_hold_lists_after_the_backlog_and_before_what_is_closed() {
        assert!(status_rank(TaskStatus::Proposed) < status_rank(TaskStatus::OnHold));
        assert!(status_rank(TaskStatus::OnHold) < status_rank(TaskStatus::Done));
        assert!(!is_closed(TaskStatus::OnHold));
        assert_eq!(status_label(TaskStatus::OnHold), "on hold");
    }

    #[test]
    fn a_question_wants_its_answer_as_a_blocker_soon_or_someday() {
        let words = [MessagePriority::Now, MessagePriority::Next, MessagePriority::Later].map(question_priority_label);
        assert_eq!(words, ["Blocker", "Soon", "Someday"]);
    }

    /// 2026-09-28 16:40 UTC.
    const EDITED: i64 = 1_790_613_600_000;
    const HOUR: i64 = 3_600_000;

    #[test]
    fn a_change_today_says_its_time_and_one_on_another_day_its_day_too() {
        assert_eq!(clock_at(EDITED, EDITED + HOUR, 0), "16:40");
        assert_eq!(clock_at(EDITED, EDITED + 9 * HOUR, 0), "2026-09-28 16:40", "read the next day");
        // In the reader's time zone: seven hours west of UTC it was 09:40 that morning.
        assert_eq!(clock_at(EDITED, EDITED + HOUR, -7 * HOUR), "09:40");
        // Nine hours east it was already the next day, which is today there.
        assert_eq!(clock_at(EDITED, EDITED + HOUR, 9 * HOUR), "01:40");
    }

    /// A moment of today is said with its day, as one of any other day is.
    #[test]
    fn a_moment_said_with_its_day_has_it_on_that_day_too() {
        let now = fwd_core::now_ms();
        assert!(day_and_time_at(now, 0).starts_with(&format!("{} ", date_at(now, 0))));
        assert_eq!(day_and_time_at(EDITED, 0), "2026-09-28 16:40");
        assert_eq!(day_and_time_at(EDITED, -7 * HOUR), "2026-09-28 09:40", "seven hours west of UTC");
        assert_eq!(day_and_time_at(EDITED, 9 * HOUR), "2026-09-29 01:40", "nine hours east, the next day there");
    }
}
