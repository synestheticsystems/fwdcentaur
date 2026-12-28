//! A stored change of collaborative text under other keys.
//!
//! Ankurah keeps every collaborative text of a record in one `yrs` document and keys each by its
//! property's id, spelled as text (`core/src/property/backend/yrs.rs`, the same in both formats). The
//! ids change, so each key does. Everything else of a change is carried as it is: who wrote each piece,
//! its place among the others, the text and the deletions.
//!
//! The keys are replaced by an encoder that passes every call through to `yrs`'s own but for the string
//! that follows a "parent is a root" mark, as Ankurah's own tool does it.

use std::collections::BTreeMap;

use yrs::encoding::read::Error as DecodeError;
use yrs::encoding::write::Write;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::{Encode, Encoder, EncoderV2};
use yrs::{Any, Update, ID};

#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("a change of text does not decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("a change of text is another change once its keys are put back")]
    NotTheSame,
}

/// The keys of the texts a change names: none where it only deletes, or adds beside what is there.
pub fn text_keys(change: &[u8]) -> Result<Vec<String>, TextError> {
    let mut keys = Vec::new();
    with_keys(change, &mut |key| {
        if !keys.iter().any(|met| met == key) {
            keys.push(key.to_owned());
        }
        key.to_owned()
    })?;
    Ok(keys)
}

/// The same change with each key given a new one by `keys`, which has every key that the change names
/// and no new key twice.
pub fn rekeyed(change: &[u8], keys: &BTreeMap<String, String>) -> Result<Vec<u8>, TextError> {
    let renamed = with_keys(change, &mut |key| keys[key].clone())?;
    let old_of = |new: &str| keys.iter().find(|(_, given)| *given == new).map_or(String::new(), |(old, _)| old.clone());
    let back = with_keys(&renamed, &mut |key| old_of(key))?;
    // Held as changes and not as bytes: yrs writes the writers of what is deleted in an order of its own,
    // the same at every run, and not in the one it read them in.
    if Update::decode_v2(&back)? != Update::decode_v2(change)? {
        return Err(TextError::NotTheSame);
    }
    Ok(renamed)
}

fn with_keys(change: &[u8], key: &mut dyn FnMut(&str) -> String) -> Result<Vec<u8>, TextError> {
    let mut encoder = KeyEncoder { inner: EncoderV2::new(), at_key: false, key };
    Update::decode_v2(change)?.encode(&mut encoder);
    Ok(encoder.to_vec())
}

struct KeyEncoder<'a> {
    inner: EncoderV2,
    /// Whether the string written next is a text's key.
    at_key: bool,
    key: &'a mut dyn FnMut(&str) -> String,
}

impl Write for KeyEncoder<'_> {
    fn write_u8(&mut self, byte: u8) {
        self.inner.write_u8(byte)
    }
    fn write_all(&mut self, bytes: &[u8]) {
        self.inner.write_all(bytes)
    }
    fn write_string(&mut self, string: &str) {
        if std::mem::take(&mut self.at_key) {
            self.inner.write_string(&(self.key)(string))
        } else {
            self.inner.write_string(string)
        }
    }
}

impl Encoder for KeyEncoder<'_> {
    fn write_parent_info(&mut self, is_root: bool) {
        self.at_key = is_root;
        self.inner.write_parent_info(is_root)
    }
    fn to_vec(self) -> Vec<u8> {
        self.inner.to_vec()
    }
    fn reset_ds_cur_val(&mut self) {
        self.inner.reset_ds_cur_val()
    }
    fn write_ds_clock(&mut self, clock: u32) {
        self.inner.write_ds_clock(clock)
    }
    fn write_ds_len(&mut self, len: u32) {
        self.inner.write_ds_len(len)
    }
    fn write_left_id(&mut self, id: &ID) {
        self.inner.write_left_id(id)
    }
    fn write_right_id(&mut self, id: &ID) {
        self.inner.write_right_id(id)
    }
    fn write_client(&mut self, client: u64) {
        self.inner.write_client(client)
    }
    fn write_info(&mut self, info: u8) {
        self.inner.write_info(info)
    }
    fn write_type_ref(&mut self, type_ref: u8) {
        self.inner.write_type_ref(type_ref)
    }
    fn write_len(&mut self, len: u32) {
        self.inner.write_len(len)
    }
    fn write_any(&mut self, any: &Any) {
        self.inner.write_any(any)
    }
    fn write_json(&mut self, any: &Any) {
        self.inner.write_json(any)
    }
    fn write_key(&mut self, key: &str) {
        self.inner.write_key(key)
    }
}

#[cfg(test)]
mod tests {
    use yrs::{Doc, GetString, Map, Out, ReadTxn, StateVector, Text, TextPrelim, Transact};

    use super::*;

    /// What `write` changes in `doc`, as Ankurah stores it.
    fn change(doc: &Doc, write: impl FnOnce(&Doc)) -> Vec<u8> {
        let before = doc.transact().state_vector();
        write(doc);
        doc.transact().encode_diff_v2(&before)
    }

    fn insert(doc: &Doc, key: &str, at: u32, words: &str) {
        let text = doc.get_or_insert_text(key);
        text.insert(&mut doc.transact_mut(), at, words);
    }

    fn keys() -> BTreeMap<String, String> {
        [("what".to_owned(), "a longer key".to_owned()), ("why".to_owned(), "w".to_owned())].into()
    }

    #[test]
    fn a_change_under_new_keys_makes_the_same_texts_under_them() {
        let doc = Doc::with_client_id(1);
        let first = change(&doc, |doc| {
            insert(doc, "what", 0, "what");
            insert(doc, "why", 0, "Since why is a word too.");
        });
        let second = change(&doc, |doc| {
            insert(doc, "what", 4, ", and more");
            doc.get_or_insert_text("why").remove_range(&mut doc.transact_mut(), 0, 6);
        });
        assert_eq!(text_keys(&first).unwrap(), ["what", "why"]);
        assert_eq!(text_keys(&second).unwrap(), [""; 0], "what only follows text that is there names no key");

        let new = Doc::with_client_id(2);
        for change in [first, second] {
            let renamed = rekeyed(&change, &keys()).unwrap();
            new.transact_mut().apply_update(Update::decode_v2(&renamed).unwrap()).unwrap();
        }
        let read = new.transact();
        let text = |key| read.get_text(key).map(|text| text.get_string(&read));
        assert_eq!(text("a longer key").as_deref(), Some("what, and more"));
        assert_eq!(text("w").as_deref(), Some("why is a word too."));
        assert_eq!((text("what"), text("why")), (None, None));
    }

    #[test]
    fn a_text_inside_another_value_is_no_text_of_its_own_and_its_words_are_no_key() {
        let doc = Doc::with_client_id(1);
        let first = change(&doc, |doc| insert(doc, "what", 0, "a"));
        let second = change(&doc, |doc| {
            let map = doc.get_or_insert_map("why");
            map.insert(&mut doc.transact_mut(), "within", TextPrelim::new("what"));
        });
        let third = change(&doc, |doc| {
            let Some(Out::YText(within)) = doc.get_or_insert_map("why").get(&doc.transact(), "within") else {
                panic!()
            };
            within.insert(&mut doc.transact_mut(), 0, "why");
        });
        assert_eq!(
            [first, second, third].map(|change| text_keys(&change).unwrap()),
            [vec!["what"], vec!["why"], vec![]]
        );
    }

    #[test]
    fn a_change_that_the_new_keys_make_another_is_refused() {
        let doc = Doc::with_client_id(1);
        let both = change(&doc, |doc| {
            insert(doc, "what", 0, "a");
            insert(doc, "why", 0, "b");
        });
        let one_for_two = keys().into_keys().map(|key| (key, "one".to_owned())).collect();
        assert!(matches!(rekeyed(&both, &one_for_two), Err(TextError::NotTheSame)));
    }

    #[test]
    fn bytes_that_are_no_change_are_refused() {
        assert!(matches!(text_keys(&[1, 2, 3]), Err(TextError::Decode(_))));
        let nothing = Doc::with_client_id(1).transact().encode_diff_v2(&StateVector::default());
        assert_eq!(text_keys(&nothing).unwrap(), [""; 0]);
    }
}
