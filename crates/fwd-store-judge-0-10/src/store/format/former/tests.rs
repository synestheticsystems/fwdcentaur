//! The bytes that Ankurah c8df01cc's own tests state for its encodings.

use sha2::{Digest, Sha256};

use super::{
    Former, StoredAuthor, StoredBody, StoredBuiltInComponent, StoredBuiltInProperty, StoredComponent, StoredMembership,
    StoredOperation, StoredProperty, StoredValue,
};
use crate::store::file::EventRow;
use crate::store::format::{decode, encode, DecodeError, Format};
use crate::store::{Id, Origin, Value};

const ID: Id = Id([7; 32]);

fn number(number: u32) -> Vec<u8> {
    number.to_le_bytes().to_vec()
}

#[test]
fn an_author_is_stored_by_its_place_among_named_root_and_unknown() {
    assert_eq!(encode(&StoredAuthor::Named(ID)).unwrap(), [number(0), ID.0.to_vec()].concat());
    assert_eq!(encode(&StoredAuthor::Root).unwrap(), number(1));
    assert_eq!(encode(&StoredAuthor::Unknown).unwrap(), number(2));
}

#[test]
fn a_component_is_stored_as_an_id_or_as_one_of_four() {
    assert_eq!(encode(&StoredComponent::Defined(ID)).unwrap(), [number(0), ID.0.to_vec()].concat());
    use StoredBuiltInComponent::{Component, Declaration, Property, System};
    for (place, built_in) in [System, Component, Property, Declaration].into_iter().enumerate() {
        let bytes = [number(1), number(place as u32)].concat();
        assert_eq!(decode::<StoredComponent>(&bytes).unwrap(), StoredComponent::BuiltIn(built_in));
    }
    assert!(decode::<StoredComponent>(&[number(1), number(4)].concat()).is_err());
}

#[test]
fn a_property_is_stored_as_the_record_s_id_a_definition_s_or_one_of_ten() {
    assert_eq!(encode(&StoredProperty::RecordId).unwrap(), number(0));
    assert_eq!(encode(&StoredProperty::Defined(ID)).unwrap(), [number(1), ID.0.to_vec()].concat());
    use StoredBuiltInProperty::*;
    let all = [Item, Label, Name, MintedFor, Backend, ValueType, TargetModel, Model, Property, Optional];
    for (place, built_in) in all.into_iter().enumerate() {
        let bytes = [number(2), number(place as u32)].concat();
        assert_eq!(decode::<StoredProperty>(&bytes).unwrap(), StoredProperty::BuiltIn(built_in));
    }
}

#[test]
fn a_batch_a_membership_and_a_reference_are_stored_by_their_places() {
    let batch = StoredOperation::Batch { backend: "lww".to_owned(), changes: vec![vec![7]] };
    assert_eq!(encode(&batch).unwrap()[..4], number(0));
    let added = StoredMembership::Add(StoredComponent::BuiltIn(StoredBuiltInComponent::Component));
    assert_eq!(encode(&StoredOperation::Membership(added)).unwrap()[..8], [number(1), number(0)].concat());
    assert_eq!(encode(&StoredValue::Reference(ID)).unwrap(), [number(6), ID.0.to_vec()].concat());
    assert_eq!(encode(&StoredValue::Json(vec![b'1'])).unwrap()[..4], number(9));
}

/// The bytes of an event that adds a record to a component and names an author, after its nonce.
fn rest(author: &[u8]) -> Vec<u8> {
    let operations = [&1u64.to_le_bytes()[..], &number(1), &number(0), &number(1), &number(1)].concat();
    [&1_720_000_000_123u64.to_le_bytes()[..], author, &operations].concat()
}

fn row(id: Id, record: Id, body: Vec<u8>, parents: String) -> EventRow {
    EventRow { id: id.to_string(), record: record.to_string(), body, parents, attestations: vec![0; 8] }
}

#[test]
fn the_id_of_a_creation_event_is_the_hash_of_its_root_and_all_else_it_says() {
    for (root, stored) in [(None, vec![0]), (Some(ID), [&[1][..], &ID.0].concat())] {
        let said = [&stored[..], &[3; 32], &rest(&number(2))].concat();
        let hash = Id(Sha256::digest([b"org.ankurah.genesis.v0", &said[..]].concat()).into());
        let event = Former::event(&row(hash, hash, [number(0), said].concat(), "[]".to_owned())).unwrap();
        assert_eq!((event.hash, event.origin), (hash, Origin::Creation { root }));
        assert_eq!((event.nonce, event.timestamp, event.names_author), ([3; 32], 1_720_000_000_123, false));
    }
}

#[test]
fn the_id_of_an_update_is_the_hash_of_its_record_what_it_says_and_its_parents() {
    let (record, parent) = (Id([8; 32]), Id([5; 32]));
    // The hash has the author first, and the body the nonce.
    let author = [number(0), ID.0.to_vec()].concat();
    let (body, after_author) = ([&[3; 32], &rest(&author)[..]].concat(), rest(&[]));
    let clock = [&1u64.to_le_bytes()[..], &number(4), &parent.0].concat();
    let hashed = [b"org.ankurah.event.v0", &record.0[..], &author, &[3; 32], &after_author, &clock].concat();
    let hash = Id(Sha256::digest(hashed).into());
    let parents = format!("[[4,\"{parent}\"]]");
    let event = Former::event(&row(hash, record, [number(1), body].concat(), parents)).unwrap();
    assert_eq!((event.hash, event.origin, event.generation()), (hash, Origin::Update, 5));
    assert!(event.names_author);
}

#[test]
fn a_clock_out_of_order_or_at_generation_0_is_not_as_it_was_written() {
    let (low, high) = (Id([1; 32]), Id([2; 32]));
    assert_eq!(Former::clock(&format!("[[2,\"{low}\"],[1,\"{high}\"]]")).unwrap(), [(2, low), (1, high)]);
    for text in [format!("[[1,\"{high}\"],[2,\"{low}\"]]"), format!("[[0,\"{low}\"]]"), "[ ]".to_owned()] {
        assert!(matches!(Former::clock(&text), Err(DecodeError::NotAsWritten)), "{text}");
    }
}

#[test]
fn a_json_value_that_gives_a_key_twice_is_not_as_it_was_written() {
    let once = StoredValue::Json(br#"{"a":1}"#.to_vec());
    assert_eq!(Value::try_from(once).unwrap(), Value::Json(serde_json::json!({ "a": 1 })));
    let twice = StoredValue::Json(br#"{"a":1,"a":2}"#.to_vec());
    assert!(matches!(Value::try_from(twice), Err(DecodeError::NotAsWritten)));
}

#[test]
fn a_value_under_the_record_s_own_id_is_refused() {
    assert!(matches!(StoredProperty::RecordId.set(), Err(DecodeError::IdSet)));
}

#[test]
fn a_body_of_a_third_kind_is_refused() {
    assert!(decode::<StoredBody>(&[number(2), rest(&number(2))].concat()).is_err());
}
