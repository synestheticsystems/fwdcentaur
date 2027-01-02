//! What passes and what does not: an ask and a reply as JSON, looked at value by value.

use super::*;
use crate::search_contract::bounds::SearchedKind;
use ankurah::EntityId;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

type Reply = Result<NearestRecords, LikenessOff>;

/// An id, another for each `n`.
pub(super) fn id(n: u8) -> String {
    EntityId::from_bytes([n; EntityId::BYTE_LEN]).to_base64()
}

/// An ask with every field filled. No field is left to a default, so that a new one is looked at here.
pub(super) fn an_ask() -> LikenessAsk {
    LikenessAsk {
        query: "who trims the lanterns?".to_owned(),
        project: id(1),
        every_project: true,
        kinds: SearchedKind::ALL.to_vec(),
        at_most: 50,
        left_out: vec![id(2)],
        lean: 1.0 / 3.0,
        lean_toward: vec![id(3), id(4)],
        left_out_of_the_leaning: vec![id(3), id(5)],
    }
}

/// A reply to [`an_ask`] with every field filled.
pub(super) fn a_reply() -> NearestRecords {
    let near = |record, nearest_to| LeaningRecord { record: id(record), nearest_to };
    NearestRecords {
        plain: vec![id(6), id(7)],
        leaning: vec![near(7, Some(id(4))), near(8, None)],
        leaned_toward: vec![id(4), id(3)],
        waiting: Some(212),
        plain_short_by: 1,
        leaning_short_by: 2,
    }
}

const WORDS: [LikenessOff; 15] = [
    LikenessOff::NoEmbedder,
    LikenessOff::NoVectorIndex,
    LikenessOff::NoModelFiles,
    LikenessOff::EmbedderNotReady,
    LikenessOff::VectorIndexNotReady,
    LikenessOff::AnotherModelsVectors,
    LikenessOff::NoVectorForTheQuery,
    LikenessOff::EmbedderBusy,
    LikenessOff::EmbedderFailed,
    LikenessOff::VectorIndexFailed,
    LikenessOff::DaemonGone,
    LikenessOff::NoSuchRoute,
    LikenessOff::NoAnswerInTime,
    LikenessOff::Refused,
    LikenessOff::NotUnderstood,
];

/// The word by which `off` is sent, and none for one that never is. A new one has its line here before this
/// compiles, and its place in [`WORDS`].
fn sent_as(off: LikenessOff) -> Option<&'static str> {
    match off {
        LikenessOff::NoEmbedder => Some("no_embedder"),
        LikenessOff::NoVectorIndex => Some("no_vector_index"),
        LikenessOff::NoModelFiles => Some("no_model_files"),
        LikenessOff::EmbedderNotReady => Some("embedder_not_ready"),
        LikenessOff::VectorIndexNotReady => Some("vector_index_not_ready"),
        LikenessOff::AnotherModelsVectors => Some("another_models_vectors"),
        LikenessOff::NoVectorForTheQuery => Some("no_vector_for_the_query"),
        LikenessOff::EmbedderBusy => Some("embedder_busy"),
        LikenessOff::EmbedderFailed => Some("embedder_failed"),
        LikenessOff::VectorIndexFailed => Some("vector_index_failed"),
        LikenessOff::DaemonGone
        | LikenessOff::NoSuchRoute
        | LikenessOff::NoAnswerInTime
        | LikenessOff::Refused
        | LikenessOff::NotUnderstood => None,
    }
}

/// Every value in `value` that is no list and no object, with the keys that lead to it.
fn leaves(value: &Value) -> Vec<(String, Value)> {
    let within = |key: &str, value: &Value| -> Vec<(String, Value)> {
        leaves(value).into_iter().map(|(keys, leaf)| (format!("{key}{keys}"), leaf)).collect()
    };
    match value {
        Value::Object(fields) => fields.iter().flat_map(|(key, value)| within(&format!(".{key}"), value)).collect(),
        Value::Array(values) => values.iter().flat_map(|value| within("[]", value)).collect(),
        leaf => vec![(String::new(), leaf.clone())],
    }
}

/// The keys of `leaves`, each once, in the order of the alphabet.
fn keys(leaves: &[(String, Value)]) -> Vec<&str> {
    let mut keys: Vec<&str> = leaves.iter().map(|(key, _)| key.as_str()).collect();
    keys.sort();
    keys.dedup();
    keys
}

fn is_id(value: &Value) -> bool {
    value.as_str().is_some_and(|text| text.parse::<EntityId>().is_ok())
}

#[test]
fn an_ask_carries_ids_the_query_and_the_bounds_and_nothing_else() -> serde_json::Result<()> {
    let leaves = leaves(&serde_json::to_value(an_ask())?);
    assert_eq!(
        keys(&leaves),
        [
            ".at_most",
            ".every_project",
            ".kinds[]",
            ".lean",
            ".lean_toward[]",
            ".left_out[]",
            ".left_out_of_the_leaning[]",
            ".project",
            ".query",
        ]
    );
    for (key, leaf) in &leaves {
        let is_as_expected = match key.as_str() {
            ".query" => leaf == "who trims the lanterns?",
            ".kinds[]" => leaf.as_str().and_then(SearchedKind::of_word).is_some(),
            ".at_most" | ".lean" => leaf.is_number(),
            ".every_project" => leaf.is_boolean(),
            _ => is_id(leaf),
        };
        assert!(is_as_expected, "{key}: {leaf}");
    }
    let kinds: Vec<&Value> = leaves.iter().filter(|(key, _)| key == ".kinds[]").map(|(_, kind)| kind).collect();
    assert_eq!(kinds, ["task", "decision", "question", "comment", "intention", "scope"], "by fwd's words for them");
    Ok(())
}

#[test]
fn a_reply_carries_ids_and_three_counts_and_nothing_else() -> serde_json::Result<()> {
    let leaves = leaves(&serde_json::to_value(Reply::Ok(a_reply()))?);
    assert_eq!(
        keys(&leaves),
        [
            ".Ok.leaned_toward[]",
            ".Ok.leaning[].nearest_to",
            ".Ok.leaning[].record",
            ".Ok.leaning_short_by",
            ".Ok.plain[]",
            ".Ok.plain_short_by",
            ".Ok.waiting",
        ]
    );
    for (key, leaf) in &leaves {
        let is_as_expected = match key.as_str() {
            ".Ok.waiting" | ".Ok.plain_short_by" | ".Ok.leaning_short_by" => leaf.is_u64(),
            ".Ok.leaning[].nearest_to" => leaf.is_null() || is_id(leaf),
            _ => is_id(leaf),
        };
        assert!(is_as_expected, "{key}: {leaf}");
    }
    Ok(())
}

#[test]
fn why_likeness_is_off_is_sent_as_one_word_and_what_the_search_finds_by_itself_is_never_sent() -> serde_json::Result<()>
{
    let read = |word: &str| serde_json::from_value::<Reply>(json!({ "Err": word }));
    let mut sent = 0;
    for off in WORDS {
        let written = serde_json::to_value(Reply::Err(off));
        if let Some(word) = sent_as(off) {
            assert_eq!(written?, json!({ "Err": word }));
            assert_eq!(read(word)?, Err(off));
            sent += 1;
        } else {
            assert!(written.is_err(), "{off:?}: {written:?}");
            assert!(read(&format!("{off:?}")).is_err(), "{off:?}");
        }
    }
    assert_eq!(sent, 10);
    for never_sent in ["daemon_gone", "no_such_route", "no_answer_in_time", "refused", "not_understood"] {
        assert!(read(never_sent).is_err(), "{never_sent}");
    }
    Ok(())
}

#[test]
fn an_ask_and_a_reply_that_are_written_and_read_again_are_the_same() -> serde_json::Result<()> {
    assert_eq!(serde_json::from_str::<LikenessAsk>(&serde_json::to_string(&an_ask())?)?, an_ask());
    let not_known = NearestRecords { waiting: None, ..a_reply() };
    for reply in [Ok(a_reply()), Ok(not_known), Err(LikenessOff::EmbedderBusy)] {
        assert_eq!(serde_json::from_str::<Reply>(&serde_json::to_string(&reply)?)?, reply);
    }
    Ok(())
}

/// A title that was put where an id belongs.
const TITLE: &str = "Count the lanterns";

/// What reading `value` as a `T` fails with.
fn refused<T: DeserializeOwned + std::fmt::Debug>(value: &Value) -> String {
    serde_json::from_str::<T>(&value.to_string()).unwrap_err().to_string()
}

#[test]
fn a_title_in_the_place_of_an_id_can_not_be_written_and_the_error_does_not_hold_it() {
    type Of<T> = fn(&mut T) -> &mut String;
    let in_an_ask: [Of<LikenessAsk>; 4] = [
        |ask| &mut ask.project,
        |ask| &mut ask.left_out[0],
        |ask| &mut ask.lean_toward[1],
        |ask| &mut ask.left_out_of_the_leaning[1],
    ];
    let in_a_reply: [Of<NearestRecords>; 4] = [
        |reply| &mut reply.plain[1],
        |reply| &mut reply.leaning[0].record,
        |reply| reply.leaning[0].nearest_to.get_or_insert_default(),
        |reply| &mut reply.leaned_toward[0],
    ];
    let asks = in_an_ask.map(|field| {
        let mut ask = an_ask();
        *field(&mut ask) = TITLE.to_owned();
        serde_json::to_string(&ask)
    });
    let replies = in_a_reply.map(|field| {
        let mut reply = a_reply();
        *field(&mut reply) = TITLE.to_owned();
        serde_json::to_string(&Reply::Ok(reply))
    });
    for (n, written) in asks.into_iter().chain(replies).enumerate() {
        let error = written.expect_err("a title was written").to_string();
        assert!(error.contains("for the id of a record") && !error.contains("lanterns"), "{n}: {error}");
    }
}

#[test]
fn a_title_in_the_place_of_an_id_or_of_a_list_of_them_can_not_be_read_and_the_error_does_not_hold_it(
) -> serde_json::Result<()> {
    let (ask, reply) = (serde_json::to_value(an_ask())?, serde_json::to_value(a_reply())?);
    let with_a_title = |value: &Value, at: &str| {
        let mut value = value.clone();
        *value.pointer_mut(at).unwrap_or_else(|| panic!("nothing at {at}")) = json!(TITLE);
        value
    };
    let in_an_ask = [
        "/project",
        "/left_out",
        "/left_out/0",
        "/lean_toward",
        "/lean_toward/1",
        "/left_out_of_the_leaning",
        "/left_out_of_the_leaning/1",
    ];
    let in_a_reply =
        ["/plain", "/plain/1", "/leaning/0/record", "/leaning/0/nearest_to", "/leaned_toward", "/leaned_toward/0"];
    let asks = in_an_ask.map(|at| (at, refused::<LikenessAsk>(&with_a_title(&ask, at))));
    let replies = in_a_reply.map(|at| (at, refused::<NearestRecords>(&with_a_title(&reply, at))));
    for (at, error) in asks.into_iter().chain(replies) {
        assert!(error.contains("for the id of a record") && !error.contains("lanterns"), "{at}: {error}");
    }
    Ok(())
}

#[test]
fn a_field_that_is_missing_is_refused_and_one_that_may_be_null_is_read_as_none() -> serde_json::Result<()> {
    fn refused_without_any_one<T: DeserializeOwned + std::fmt::Debug>(whole: &Value, fields: usize) {
        let keys: Vec<&String> = whole.as_object().into_iter().flat_map(|fields| fields.keys()).collect();
        assert_eq!(keys.len(), fields);
        for key in keys {
            let mut without = whole.clone();
            without.as_object_mut().and_then(|fields| fields.remove(key));
            assert!(refused::<T>(&without).contains(&format!("missing field `{key}`")), "{key}");
        }
    }
    let mut reply = serde_json::to_value(a_reply())?;
    refused_without_any_one::<LikenessAsk>(&serde_json::to_value(an_ask())?, 9);
    refused_without_any_one::<NearestRecords>(&reply, 6);
    refused_without_any_one::<LeaningRecord>(&reply["leaning"][0], 2);

    reply["waiting"] = Value::Null;
    reply["leaning"][0]["nearest_to"] = Value::Null;
    let read: NearestRecords = serde_json::from_value(reply)?;
    assert_eq!((read.waiting, &read.leaning[0].nearest_to), (None, &None));
    Ok(())
}

#[test]
fn a_field_that_is_not_known_is_refused_in_an_ask_in_a_reply_and_in_a_record_of_it() -> serde_json::Result<()> {
    let with_a_title = |value: &Value| {
        let mut value = value.clone();
        value["title"] = json!(id(9));
        value
    };
    let (ask, reply) = (serde_json::to_value(an_ask())?, serde_json::to_value(a_reply())?);
    let unknown = [
        refused::<LikenessAsk>(&with_a_title(&ask)),
        refused::<NearestRecords>(&with_a_title(&reply)),
        refused::<LeaningRecord>(&with_a_title(&reply["leaning"][0])),
    ];
    for error in unknown {
        assert!(error.contains("unknown field `title`"), "{error}");
    }
    Ok(())
}
