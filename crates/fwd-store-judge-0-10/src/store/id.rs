//! The id of a record or of an event: 32 bytes, written as 43 characters.

use std::fmt;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};

/// The id of a record or of an event, the same bytes in both stored formats. A creation event's id is
/// its record's id.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Id(pub [u8; 32]);

impl Id {
    /// How many characters an id is written with.
    const TEXT_LENGTH: usize = 43;

    pub fn from_text(text: &str) -> Option<Id> {
        if !Id::shapes(text) {
            return None;
        }
        URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok().map(Id)
    }

    /// Whether `text` could be an id by its length and its characters alone.
    pub fn shapes(text: &str) -> bool {
        text.len() == Id::TEXT_LENGTH && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&URL_SAFE_NO_PAD.encode(self.0))
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::Id;

    #[test]
    fn an_id_is_read_from_its_43_characters_and_from_no_other_text() {
        let id = Id([7; 32]);
        let text = id.to_string();
        assert_eq!(text.len(), 43);
        assert_eq!(Id::from_text(&text), Some(id));
        for other in [&text[..42], &format!("{text}A"), &text.replace('B', "+"), ""] {
            assert_eq!(Id::from_text(other), None, "{other:?}");
            assert!(!Id::shapes(other), "{other:?}");
        }
    }
}
