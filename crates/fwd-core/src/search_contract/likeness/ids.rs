//! Ids as they are written and read: each is one of Ankurah's, or the field is refused.
//!
//! The types hold an id as a text, which nothing here changes. It is parsed as it is written and as it is
//! read, for that alone, since a text that is no id may be a record's title, put there by mistake. The
//! error says only that a field holds no id, and never what it holds instead.

use ankurah::EntityId;
use serde::{de, ser, Deserialize, Deserializer, Serialize, Serializer};

const NO_ID: &str = "a field for the id of a record holds something else";

/// What a field for ids holds: one id, a list of them, or one that may be missing.
pub(super) trait Ids {
    fn are_ids(&self) -> bool;
}

impl Ids for String {
    fn are_ids(&self) -> bool {
        EntityId::from_base64(self).is_ok()
    }
}

impl Ids for Vec<String> {
    fn are_ids(&self) -> bool {
        self.iter().all(String::are_ids)
    }
}

impl Ids for Option<String> {
    fn are_ids(&self) -> bool {
        self.iter().all(String::are_ids)
    }
}

pub(super) fn serialize<T: Ids + Serialize, S: Serializer>(ids: &T, serializer: S) -> Result<S::Ok, S::Error> {
    if !ids.are_ids() {
        return Err(ser::Error::custom(NO_ID));
    }
    ids.serialize(serializer)
}

pub(super) fn deserialize<'de, T: Ids + Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    // serde's own error for a value of another shape quotes the value, so it does not go on.
    match T::deserialize(deserializer) {
        Ok(ids) if ids.are_ids() => Ok(ids),
        Ok(_) | Err(_) => Err(de::Error::custom(NO_ID)),
    }
}
