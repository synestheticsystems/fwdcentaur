//! A message as a store holds it (`fwd_core::messages`).

use ankurah::types::BaseComponent;
use fwd_core::model::MessageRouting;

/// A store knows fwd's own component on a message by its label, by which every message it holds carries
/// it, and no read by another label finds one of them.
#[test]
fn fwds_component_on_a_message_is_known_to_a_store_as_message() {
    assert_eq!(MessageRouting::descriptor().label, "message");
}
