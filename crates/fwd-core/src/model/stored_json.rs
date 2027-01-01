//! JSON as fwd hands it to the store: with the keys of every object sorted, at every depth. JSON text
//! gives the keys in the order the value's map does, and `serde_json`'s map keeps the order they were put
//! in once any dependency of a build turns on the feature `preserve_order`. Sorted here, the stored bytes
//! depend neither on the order a value was filled in nor on such a feature, so all JSON that fwd stores
//! from a `Value` is made here.

use ankurah::property::Json;
use serde_json::Value;

/// `value` for a `Json` field, which Ankurah writes as JSON text.
pub(crate) fn stored_json(value: Value) -> Json {
    Json::new(sorted(value))
}

/// `value` as the JSON text that a `String` field keeps.
pub(crate) fn stored_json_text(value: Value) -> String {
    sorted(value).to_string()
}

fn sorted(mut value: Value) -> Value {
    value.sort_all_objects();
    value
}

/// Without `serde_json/preserve_order` a map is sorted by itself, so only a run with that feature on can
/// see the sorting missing.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// One value, with an object in an object and one in a list, filled in two orders.
    fn filled_in_two_orders() -> [Value; 2] {
        [
            json!({"a": [{"e": 1, "f": 2}], "b": {"c": 3, "d": 4}}),
            json!({"b": {"d": 4, "c": 3}, "a": [{"f": 2, "e": 1}]}),
        ]
    }

    const SORTED: &str = r#"{"a":[{"e":1,"f":2}],"b":{"c":3,"d":4}}"#;

    #[test]
    fn a_json_field_is_stored_as_the_same_sorted_bytes_whatever_order_it_was_filled_in() {
        for value in filled_in_two_orders() {
            // As Ankurah writes the value of a `Json`.
            let bytes = serde_json::to_vec(&*stored_json(value)).unwrap();
            assert_eq!(String::from_utf8(bytes).unwrap(), SORTED);
        }
    }

    #[test]
    fn json_text_is_stored_as_the_same_sorted_text_whatever_order_it_was_filled_in() {
        for value in filled_in_two_orders() {
            assert_eq!(stored_json_text(value), SORTED);
        }
    }
}
