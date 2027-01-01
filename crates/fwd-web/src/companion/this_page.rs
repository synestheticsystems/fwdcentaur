//! This page as its links have it: a link of one of its rows leads to this same page with what it names
//! open over it, and an address written in a text is told apart, one of fwd's from any other on the web.
//! What holds a link that would lead away all the same is `guard.rs`'s.

use crate::route::Route;
use ankurah::EntityId;
use fwd_core::route::SessionPage;
use leptos::prelude::*;
use std::net::Ipv4Addr;

/// The page of the session it was opened for.
#[derive(Clone, PartialEq, Debug)]
pub struct ThisPage {
    /// With nothing open over it, by the id its address names the session by, which the document may
    /// not: another id would be another page.
    unopened: SessionPage,
    /// Where fwd's pages are, as the texts' own links to them begin (`session::page_address`).
    address: String,
}

impl ThisPage {
    /// The page of `session` in the fwd whose pages are at `address`.
    pub fn new(session: String, address: String) -> ThisPage {
        ThisPage { unopened: SessionPage::new(session), address }
    }

    /// The page with nothing open over it.
    pub fn unopened(&self) -> &SessionPage {
        &self.unopened
    }

    /// The link of a row, or of a word in one, that opens `thing`: over the page, and in place of
    /// whatever is open over it already.
    pub fn link_to(&self, thing: EntityId) -> String {
        Route::Session(self.unopened.opening(thing)).hash()
    }

    /// The route of fwd's that `address`, one written out in full, leads to; none for an address
    /// elsewhere on the web. Where this page came from, every address is fwd's. A loopback address may be
    /// any program's of this machine, and is taken for fwd's, on whatever port the daemon had when it was
    /// written, only where it names a thing.
    pub fn route_at(&self, address: &str) -> Option<Route> {
        let route = Route::parse(address.split_once('#').map_or("", |(_, hash)| hash));
        let origin = origin(address)?;
        let is_own = self::origin(&self.address).is_some_and(|own| own.eq_ignore_ascii_case(origin));
        (is_own || (is_loopback(origin) && route.thing().is_some())).then_some(route)
    }
}

/// Whether `address` is on the web: it starts with `http://` or `https://`, in any letter case.
pub fn is_on_the_web(address: &str) -> bool {
    let scheme = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    scheme.starts_with("http://") || scheme.starts_with("https://")
}

/// What stands before the path of `address`, one on the web: its scheme, its host and its port.
fn origin(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once("://")?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    Some(&address[..scheme.len() + "://".len() + end])
}

/// Whether `origin` is this machine's own.
fn is_loopback(origin: &str) -> bool {
    let host = origin.split_once("://").map_or(origin, |(_, host)| host);
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => host,
    };
    host.eq_ignore_ascii_case("localhost")
        || host == "[::1]"
        || host.parse::<Ipv4Addr>().is_ok_and(|host| host.is_loopback())
}

/// "open", which opens `thing`, a row's question or task, over the page.
#[component]
pub fn OpenLink(thing: EntityId) -> impl IntoView {
    let to = expect_context::<ThisPage>().link_to(thing);
    view! { <a class="open-link" href=to>"open"</a> }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn id(n: u8) -> EntityId {
        EntityId::from_bytes([n; 32])
    }

    /// The page of the session that `session` names, as a daemon on this machine serves it.
    pub fn page_of(session: &str) -> ThisPage {
        ThisPage::new(session.into(), "http://127.0.0.1:4242/".into())
    }

    /// The page of the session `s1`.
    pub fn page() -> ThisPage {
        page_of("s1")
    }

    /// "open" leads to this session's own page with its thing over it, by the name its address gives the
    /// session, a key or a full id, and opens no tab.
    #[test]
    fn open_leads_to_this_page_with_its_thing_over_it() {
        for session in ["s1", "zed9:s1"] {
            let html = Owner::new().with(|| {
                provide_context(page_of(session));
                view! { <OpenLink thing=id(2)/> }.to_html()
            });
            let to = format!("#/sessions/{session}?open={}", id(2).to_base64());
            assert!(html.contains(&format!("href=\"{to}\"")), "{html}");
            assert!(!html.contains("target") && !html.contains('↗'), "{html}");
        }
    }

    /// An address where the page came from is fwd's, whatever it names. One on another port of this
    /// machine is where it names a thing by a whole id, as a link written before the daemon changed its
    /// port does. Everything else is the web's, a host that only begins as this machine's among it.
    #[test]
    fn an_address_is_fwds_where_the_page_came_from_or_on_this_machine_where_it_names_a_thing() {
        let task = Route::task(id(2)).hash();
        let fwds = |address: String| page().route_at(&address);
        for own in ["http://127.0.0.1:4242/", "http://127.0.0.1:4242/?p=1", "HTTP://127.0.0.1:4242"] {
            assert_eq!(fwds(format!("{own}{task}")), Some(Route::task(id(2))), "{own}");
            assert_eq!(fwds(format!("{own}#/questions")).map(|r| r.thing()), Some(None), "{own}");
        }
        for this_machine in ["http://127.0.0.1:9", "http://localhost:4242", "http://[::1]:4242", "http://localhost"] {
            assert_eq!(fwds(format!("{this_machine}/?p=1{task}")), Some(Route::task(id(2))), "{this_machine}");
            for nothing in ["", "/", "/#/tasks", "/#/tasks/12", "/#/tasks/new"] {
                assert_eq!(fwds(format!("{this_machine}{nothing}")), None, "{this_machine}{nothing}");
            }
        }
        for elsewhere in ["https://example.com", "http://127.0.0.1.example.com", "http://127.0.0.1:4242@example.com"] {
            assert_eq!(fwds(format!("{elsewhere}/{task}")), None, "{elsewhere}");
        }
        let hosted = ThisPage::new("s1".into(), "https://fwd.example.com/".into());
        assert_eq!(hosted.route_at(&format!("https://fwd.example.com/{task}")), Some(Route::task(id(2))));
    }
}
