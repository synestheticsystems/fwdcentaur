//! A Markdown block of the session view's document as the HTML the companion view puts in place.
//! The document already shows as text what could act or mislead (`fwd_core::session_view`'s
//! markdown module), and the page holds its own line all the same, since anyone who writes a record
//! writes these words: raw HTML shows as the text it is, an image as its description, and a link
//! stays a link only to an address on the web, as written or once its escapes are read. One that names
//! a thing of fwd's, as each reference in a text does, is a lozenge that opens it over the page; any
//! other shows its address in a card (`guard.rs`), and has an arrow after its words where it leads out of
//! fwd. Every other character is escaped as HTML escapes text, and a line break the writer typed stays a
//! line break, as the page's paragraphs keep their lines.

use super::this_page::{is_on_the_web, ThisPage};
use crate::route::Route;
use pulldown_cmark::{html, Event, Options, Parser, Tag, TagEnd};

/// What ends a link that leads out of fwd: an arrow that stays with the last of its words.
const OUT_OF_FWD: &str = "<span aria-hidden=\"true\">\u{a0}↗</span></a>";

/// `block` as HTML, on `page`.
pub fn html(block: &str, page: &ThisPage) -> String {
    // What ends each link opened so far, and not yet closed; none for one that is only its words.
    let mut links: Vec<Option<Event>> = Vec::new();
    let events = Parser::new_ext(block, Options::empty()).filter_map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Some(Event::Text(raw)),
        // The image's description, which the events between these two give as text, stays.
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            if !is_on_the_web(&dest_url) {
                links.push(None);
                return None;
            }
            let route = page.route_at(&dest_url);
            if let Some(lozenge) = route.as_ref().and_then(|route| lozenge(route, page)) {
                links.push(Some(Event::InlineHtml("</span></a>".into())));
                return Some(Event::InlineHtml(lozenge.into()));
            }
            links.push(Some(match route {
                Some(_) => Event::End(TagEnd::Link),
                None => Event::InlineHtml(OUT_OF_FWD.into()),
            }));
            Some(Event::Start(Tag::Link { link_type, dest_url, title, id }))
        }
        Event::End(TagEnd::Link) => links.pop().flatten(),
        other => Some(other),
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

/// What begins the lozenge that opens the thing `route` names over `page`, in the look of its kind, as
/// far as its route tells that; none for a route that names no thing. The words of the link are its
/// name.
fn lozenge(route: &Route, page: &ThisPage) -> Option<String> {
    let thing = route.thing()?;
    let tone = match route {
        Route::Tasks { task: None, .. } => "scope",
        Route::Anchor(_) => "code",
        _ => "link",
    };
    // An id of a session and one of a record hold no character that HTML gives a meaning.
    Some(format!("<a class=\"loz alone {tone}\" href=\"{}\"><span class=\"loz-name\">", page.link_to(thing)))
}

#[cfg(test)]
mod tests {
    use crate::companion::this_page::tests::{id, page};
    use crate::route::Route;

    fn html(block: &str) -> String {
        super::html(block, &page())
    }

    /// The writer's paragraphs and line breaks stay, and code shows as code, escaped.
    #[test]
    fn paragraphs_keep_their_lines_and_code_is_escaped() {
        assert_eq!(
            html("Water the ferns:\nthe tall ones first\n\nthen `a<b`"),
            "<p>Water the ferns:\nthe tall ones first</p>\n<p>then <code>a&lt;b</code></p>\n"
        );
    }

    /// A link to a page of fwd's that shows one thing is a lozenge that opens it over this page, with the
    /// link's words as its name and the look of its kind: a task's, a ruling's and a question's is a
    /// link's, a scope's, whose page is a list, and a highlight's are their own.
    #[test]
    fn a_link_to_a_thing_of_fwds_is_a_lozenge_that_opens_it_over_the_page() {
        for (route, tone) in [
            (Route::task(id(2)), "link"),
            (Route::decision(id(2)), "link"),
            (Route::question(id(2)), "link"),
            (Route::scope_tasks(id(2)), "scope"),
            (Route::Anchor(id(2)), "code"),
        ] {
            assert_eq!(
                html(&format!("See [the *old* one](http://127.0.0.1:4242/?p=1{}).", route.hash())),
                format!(
                    "<p>See <a class=\"loz alone {tone}\" href=\"#/sessions/s1?open={}\"><span class=\"loz-name\">the <em>old</em> one</span></a>.</p>\n",
                    id(2).to_base64()
                )
            );
        }
    }

    /// A link out of fwd has an arrow after its words, and one to a page of fwd's that shows no one thing
    /// has none; neither opens a tab. A link anywhere but to the web, spelled out or behind escapes, and an
    /// image, show as their words; raw HTML shows as the text it is.
    #[test]
    fn only_a_link_to_the_web_is_a_link_and_nothing_else_acts() {
        assert_eq!(
            html("See [the chart](http://example.com/a?b=1#c)."),
            "<p>See <a href=\"http://example.com/a?b=1#c\">the chart<span aria-hidden=\"true\">\u{a0}↗</span></a>.</p>\n"
        );
        assert_eq!(
            html("See [the list](http://127.0.0.1:4242/#/tasks)."),
            "<p>See <a href=\"http://127.0.0.1:4242/#/tasks\">the list</a>.</p>\n"
        );
        assert_eq!(html("[HTTPS](HTTPS://example.com/)").matches("<a ").count(), 1, "in any letter case");
        for elsewhere in ["[run](javascript:alert(1))", "[run](&#106;avascript:alert(1))", "[read](file:///etc/passwd)"]
        {
            assert_eq!(
                html(elsewhere),
                format!("<p>{}</p>\n", &elsewhere[1..elsewhere.find(']').unwrap()]),
                "{elsewhere}"
            );
        }
        assert_eq!(html("![a cat](http://example.com/cat.png)"), "<p>a cat</p>\n");
        assert_eq!(html("<b onclick=\"x()\">bold</b>"), "<p>&lt;b onclick=\"x()\"&gt;bold&lt;/b&gt;</p>\n");
        assert_eq!(html("<div>\nblock\n</div>"), "&lt;div&gt;\nblock\n&lt;/div&gt;");
    }
}
