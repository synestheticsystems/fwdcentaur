//! Reads the text of a JSON value that no format has proved to be as it was written. An object that gives a key
//! twice is refused: a parsed one keeps the last, where SQLite finds the first by its path, so the two would pass for
//! one value and answer differently.

use std::fmt;

use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

pub fn read(text: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(text).map(|EachKeyOnce(value)| value)
}

struct EachKeyOnce(Value);

impl<'de> Deserialize<'de> for EachKeyOnce {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ValueVisitor).map(Self)
    }
}

/// Makes of each value what `serde_json` makes of it.
struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value whose objects give each key once")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, truth: bool) -> Result<Value, E> {
        Ok(truth.into())
    }

    fn visit_u64<E>(self, number: u64) -> Result<Value, E> {
        Ok(number.into())
    }

    fn visit_i64<E>(self, number: i64) -> Result<Value, E> {
        Ok(number.into())
    }

    fn visit_f64<E>(self, number: f64) -> Result<Value, E> {
        Ok(number.into())
    }

    fn visit_str<E>(self, text: &str) -> Result<Value, E> {
        Ok(text.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut read = Vec::new();
        while let Some(EachKeyOnce(item)) = items.next_element()? {
            read.push(item);
        }
        Ok(read.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut members: A) -> Result<Value, A::Error> {
        let mut read = Map::new();
        while let Some((key, EachKeyOnce(member))) = members.next_entry::<String, _>()? {
            if read.insert(key, member).is_some() {
                return Err(A::Error::custom("an object gives a key twice"));
            }
        }
        Ok(read.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{read, Value};

    #[test]
    fn a_text_is_read_as_serde_json_reads_it() {
        let every_kind =
            r#" {"a": [null, true, 0, -3, 18446744073709551615, 1.5, 1e300, "\u00e4\n", {}, []], "": {"a": 1}} "#;
        for text in [every_kind, "[1] 2", "[", "", "1e999", r#"{"a":}"#] {
            assert_eq!(read(text.as_bytes()).ok(), serde_json::from_str::<Value>(text).ok(), "{text}");
        }
    }

    #[test]
    fn a_text_in_which_an_object_gives_a_key_twice_is_refused_however_deep_the_object_is() {
        for text in [r#"{"a":1,"a":1}"#, r#"[{"b":[{"a":1,"c":2,"a":3}]}]"#, r#"{"a":1,"\u0061":2}"#] {
            assert!(read(text.as_bytes()).is_err(), "{text}");
        }
        assert!(read(br#"{"a":{"a":1},"b":{"a":1}}"#).is_ok());
    }
}
