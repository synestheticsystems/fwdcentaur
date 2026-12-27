use crate::fwd::Refusal;
use crate::testing::made_store::MadeStore;

/// The former definitions give a place for a message's project only where some build made that component.
#[test]
fn a_store_that_holds_messages_and_no_placement_is_refused() {
    let mut store = MadeStore::new();
    store.take_out_component("placement");
    let refused = store.refused();
    assert!(refused.iter().any(|refusal| matches!(refusal, Refusal::MessagesAndNoPlacement)), "{refused:?}");
}

#[test]
fn a_message_in_another_component_beside_fwds_own_is_refused() {
    let mut store = MadeStore::new();
    let message = store.message(&[]);
    store.update(message, &["records.edited"], &[]);
    let refused = store.refused();
    assert!(matches!(refused[0], Refusal::MessageInAnotherComponent { record } if record == message), "{refused:?}");
}
