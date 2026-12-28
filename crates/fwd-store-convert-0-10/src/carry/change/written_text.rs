//! A collaborative text that the conversion writes itself.

use ankurah::proto::BackendOperation;
use ankurah::PropertyId;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact};

/// The number under which every text the conversion writes is written. Ankurah's own backend draws one at
/// random for each document it opens, and the number is in the bytes of a change and so in the ids that
/// are hashes of them: a second run would give other ids. This one is the greatest of 32 bits, which
/// `yrs` never draws, so no later writer of the text can have the same. A greater one it would write and
/// not read back: it reads the writers of deletions as numbers of 32 bits.
pub const NEW_TEXT_WRITER: u64 = u32::MAX as u64;

/// The texts of one record, as the changes given for them so far make them.
#[derive(Debug)]
pub struct WrittenText {
    doc: Doc,
}

impl Default for WrittenText {
    fn default() -> Self {
        Self { doc: Doc::with_client_id(NEW_TEXT_WRITER) }
    }
}

impl WrittenText {
    /// The change that makes `string` the text of `property`, as an application replaces a text: the whole
    /// of it deleted and the new one inserted, also where the two are equal. None where there is no text
    /// and none is to be.
    pub fn replace(&mut self, property: &PropertyId, string: &str) -> Option<BackendOperation> {
        // As Ankurah's own backend keys a text.
        let text = self.doc.get_or_insert_text(property.to_string());
        let before: StateVector = self.doc.transact().state_vector();
        let len = text.len(&self.doc.transact());
        if len == 0 && string.is_empty() {
            return None;
        }
        text.remove_range(&mut self.doc.transact_mut(), 0, len);
        text.insert(&mut self.doc.transact_mut(), 0, string);
        Some(BackendOperation { diff: self.doc.transact().encode_diff_v2(&before) })
    }

    pub fn text(&self, property: &PropertyId) -> String {
        let read = self.doc.transact();
        read.get_text(property.to_string().as_str()).map_or(String::new(), |text| text.get_string(&read))
    }
}

#[cfg(test)]
mod tests {
    use ankurah::core::property::backend::{PropertyBackend, YrsBackend};
    use ankurah::EntityId;
    use yrs::updates::decoder::Decode;
    use yrs::Update;

    use super::*;

    fn property() -> PropertyId {
        PropertyId::EntityId(EntityId::from_bytes([7; 32]))
    }

    /// An equal one, an empty one after a text and after none, and characters of several bytes.
    const STRINGS: [&str; 6] = ["Der Kai trägt.", "Der Kai trägt.", "", "", "Über \u{1F980} und\n\tdrüber ", "x"];

    #[test]
    fn each_change_makes_the_text_the_string_it_was_given_as_ankurah_reads_it() {
        let mut written = WrittenText::default();
        let read = Doc::new();
        for string in STRINGS {
            if let Some(change) = written.replace(&property(), string) {
                read.transact_mut().apply_update(Update::decode_v2(&change.diff).unwrap()).unwrap();
            }
            let state = read.transact().encode_state_as_update_v2(&StateVector::default());
            let backend = YrsBackend::from_state_buffer(&state).unwrap();
            assert_eq!(backend.get_string(&property()).as_deref(), Some(string));
            assert_eq!(written.text(&property()), string);
        }
    }

    #[test]
    fn a_text_is_written_only_where_something_changes() {
        let mut written = WrittenText::default();
        let changes = STRINGS.map(|string| written.replace(&property(), string).is_some());
        assert_eq!(changes, [true, true, true, false, true, true]);
        assert_eq!(WrittenText::default().replace(&property(), ""), None);
    }

    #[test]
    fn the_same_strings_give_the_same_bytes_every_time() {
        let run = || {
            let mut written = WrittenText::default();
            STRINGS.map(|string| written.replace(&property(), string).map(|change| change.diff))
        };
        assert_eq!(run(), run());
    }
}
