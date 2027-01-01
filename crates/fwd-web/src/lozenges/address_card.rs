//! The card of an address on the web, which the lozenges' preview shows beside the link a person clicked
//! (`lozenges/preview.rs`): the whole address, which a link's words need not say, a button that copies it,
//! and, for one outside fwd, the one link of a companion view that opens a tab, on a second press and
//! saying so.

use crate::fmt;
use leptos::prelude::*;

/// An address a link leads to, as its card has it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WebAddress {
    pub address: String,
    /// Whether the card can open it: not one of a page of fwd's own that shows no one thing, which the
    /// person can take elsewhere by copying it.
    pub opens_in_a_tab: bool,
}

/// The card of `shown`. Its link to the tab is the pointer's alone: the keyboard passes it by, so that no
/// second Enter leaves the page. `followed` is run as the link is followed.
pub fn address_card(shown: WebAddress, followed: fn()) -> AnyView {
    let WebAddress { address, opens_in_a_tab } = shown;
    let (copy, outcome) = fmt::copying(address.clone());
    let open = opens_in_a_tab.then(|| {
        let follow = move |ev: leptos::ev::MouseEvent| {
            // A session's page holds every other link that leads away (`companion/guard.rs`).
            ev.stop_propagation();
            followed();
        };
        view! {
            <a class="btn tiny" href=address.clone() target="_blank" rel="noopener noreferrer" tabindex="-1" on:click=follow>
                "open in a new tab ↗"
            </a>
        }
    });
    view! {
        <p class="web-address mono">{address}</p>
        <div class="web-address-actions">
            <button type="button" class="btn tiny" on:click=copy>"copy address" {outcome}</button>
            {open}
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The card says the whole address and offers to copy it. Only an address outside fwd has the link
    /// that opens a tab, which says so and which the keyboard passes by.
    #[test]
    fn a_card_says_its_address_and_opens_a_tab_only_for_one_outside_fwd() {
        let address = "https://example.com/a?b=1#c";
        let drawn = |opens_in_a_tab| {
            Owner::new().with(|| {
                let card = address_card(WebAddress { address: address.into(), opens_in_a_tab }, || ());
                view! { <div>{card}</div> }.to_html()
            })
        };
        let outside = drawn(true);
        assert!(outside.contains(&format!(">{address}</p>")) && outside.contains("copy address"), "{outside}");
        for part in ["target=\"_blank\"", "rel=\"noopener noreferrer\"", "tabindex=\"-1\"", "open in a new tab"] {
            assert!(outside.contains(part), "{part} is not in {outside}");
        }
        let fwds = drawn(false);
        assert!(fwds.contains(&format!(">{address}</p>")) && fwds.contains("copy address"), "{fwds}");
        assert!(!fwds.contains("<a "), "{fwds}");
    }
}
