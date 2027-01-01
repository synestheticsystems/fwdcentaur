//! The guard at the root of a companion view: it hears every plain click, and Enter, on a link of the
//! page, of the list, of the panel over it or of a text someone wrote, and holds the ones that would lead
//! away. A thing of fwd's opens over the page instead, and any other address on the web shows in a card
//! beside its link (`lozenges/address_card.rs`), so that the page stays where the person left it.

use super::this_page::{is_on_the_web, ThisPage};
use crate::lozenges::{show_address, WebAddress};
use crate::route::{self, Route};
use fwd_core::route::SessionPage;
use wasm_bindgen::JsCast;

/// Where a link leads once the guard has read its address.
#[derive(Debug, PartialEq, Eq)]
enum Leads {
    /// To this session's page by its route, as the page writes its own links: the browser follows it.
    AsWritten,
    /// To this session's page with these things open.
    To(SessionPage),
    /// To the card that shows this address.
    Card(WebAddress),
    /// Nowhere: to a page of the app that shows no one thing, by its route, or to an address that is on
    /// no web page. The page writes no such link.
    Nowhere,
}

/// Where a link to `address` leads from `page`: a route as it is written, which begins with `#`, and any
/// other address in full. What it names opens over what `over` has open.
fn leads(address: &str, page: &ThisPage, over: &SessionPage) -> Leads {
    let is_route = address.starts_with('#');
    let route = if is_route { Some(Route::parse(address)) } else { page.route_at(address) };
    match route {
        Some(Route::Session(to)) if to.session() == over.session() => match is_route {
            true => Leads::AsWritten,
            false => Leads::To(to),
        },
        Some(route) => match route.thing() {
            Some(thing) => Leads::To(over.opening(thing)),
            None if is_route => Leads::Nowhere,
            None => Leads::Card(WebAddress { address: address.into(), opens_in_a_tab: false }),
        },
        None if is_on_the_web(address) => Leads::Card(WebAddress { address: address.into(), opens_in_a_tab: true }),
        None => Leads::Nowhere,
    }
}

/// Holds the click `ev` on `page` where it is on a link that would lead away. A click that something
/// else on the page has used is left alone, and so is one the person makes with a modifier key or
/// another button, by which they ask the browser itself for something.
pub fn hold(ev: &web_sys::MouseEvent, page: &ThisPage) {
    let asks_the_browser = ev.button() != 0 || ev.ctrl_key() || ev.meta_key() || ev.shift_key() || ev.alt_key();
    if ev.default_prevented() || asks_the_browser {
        return;
    }
    let clicked = ev.target().and_then(|target| target.dyn_into::<web_sys::Element>().ok());
    let Some(link) = clicked.and_then(|clicked| clicked.closest("a[href]").ok().flatten()) else { return };
    let Ok(link) = link.dyn_into::<web_sys::HtmlAnchorElement>() else { return };
    let written = link.get_attribute("href").unwrap_or_default();
    let address = if written.starts_with('#') { written } else { link.href() };
    // A link in the panel opens over what is there; one on the list, alone.
    let in_the_panel = link.closest(".overlay").is_ok_and(|panel| panel.is_some());
    let over = route::session_page().filter(|_| in_the_panel).unwrap_or_else(|| page.unopened().clone());
    match leads(&address, page, &over) {
        Leads::AsWritten => return,
        Leads::To(to) => route::go(Route::Session(to)),
        Leads::Card(address) => show_address(&link, address, ev.detail() == 0),
        Leads::Nowhere => tracing::warn!("a link of a session's page leads to {address}, which it cannot show"),
    }
    ev.prevent_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::this_page::tests::{id, page, page_of};

    /// What each kind of address becomes, from a link on the list and from one in the panel, where thing
    /// 1 is open. The page is session `s1`'s at `http://127.0.0.1:4242/`.
    #[test]
    fn a_link_opens_its_thing_over_the_page_or_shows_its_address_and_none_leads_away() {
        let (list, panel) = (SessionPage::new("s1"), SessionPage::new("s1").opening(id(1)));
        let task = Route::task(id(2)).hash();
        let this_page = Route::Session(list.opening(id(3))).hash();
        let own = "http://127.0.0.1:4242/";
        let opens = |address: &str| {
            assert_eq!(leads(address, &page(), &list), Leads::To(list.opening(id(2))), "{address} on the list");
            assert_eq!(leads(address, &page(), &panel), Leads::To(panel.opening(id(2))), "{address} in the panel");
        };
        let same = |address: &str, expected: &dyn Fn() -> Leads| {
            for over in [&list, &panel] {
                assert_eq!(leads(address, &page(), over), expected(), "{address}");
            }
        };
        // A thing of fwd's: by its route alone, in full, of another project, on a port the daemon had, and a
        // scope by the list of its tasks.
        opens(&task);
        opens(&format!("{own}{task}"));
        opens(&format!("{own}?p=1{task}"));
        opens(&format!("http://localhost:9/{task}"));
        opens(&Route::scope_tasks(id(2)).hash());
        opens(&format!("{own}{}", Route::scope_tasks(id(2)).hash()));
        // This session's page: the browser follows its route; in full, what it names open is opened.
        same(&this_page, &|| Leads::AsWritten);
        same(&format!("{own}?p=1{this_page}"), &|| Leads::To(list.opening(id(3))));
        // A page of fwd's that shows no one thing: its address in a card that opens nothing, and nothing at
        // all by its route.
        let lists = ["#/tasks", "#/inbox", "#/tasks/new", "#/scopes/new", "#/sessions/s2", "#/questions?scope=all"];
        for nothing in lists {
            let address = format!("{own}{nothing}");
            same(&address, &|| Leads::Card(WebAddress { address: address.clone(), opens_in_a_tab: false }));
            same(nothing, &|| Leads::Nowhere);
        }
        // Anywhere else on the web, another program of this machine among it: a card that can open a tab.
        for elsewhere in ["https://example.com/a?b=1#c", "http://localhost:3000/", "HTTP://127.0.0.1:9/#/tasks"] {
            same(elsewhere, &|| Leads::Card(WebAddress { address: elsewhere.into(), opens_in_a_tab: true }));
        }
        for no_page in ["mailto:nora@example.com", "javascript:alert(1)", "file:///etc/hosts"] {
            same(no_page, &|| Leads::Nowhere);
        }
    }

    /// Over the page of a session named in full a link does the same: a thing of fwd's opens over that
    /// page, and the page's own address, as a route or written out, is this page. The session of the same
    /// key under another issuer is another session.
    #[test]
    fn a_link_on_the_page_of_a_session_named_in_full_opens_its_thing_over_that_page() {
        let (page, list) = (page_of("zed9:s1"), SessionPage::new("zed9:s1"));
        let own = "http://127.0.0.1:4242/";
        let task = Route::task(id(2)).hash();
        for address in [task.clone(), format!("{own}{task}")] {
            assert_eq!(leads(&address, &page, &list), Leads::To(list.opening(id(2))), "{address}");
        }
        let this_page = Route::Session(list.opening(id(3))).hash();
        assert_eq!(leads(&this_page, &page, &list), Leads::AsWritten);
        assert_eq!(leads(&format!("{own}?p=1{this_page}"), &page, &list), Leads::To(list.opening(id(3))));
        let another = format!("{own}#/sessions/yak3:s1");
        let card = Leads::Card(WebAddress { address: another.clone(), opens_in_a_tab: false });
        assert_eq!(leads(&another, &page, &list), card);
    }
}
