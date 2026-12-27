//! Writes edits for the tests of the texts.

use yrs::{ReadTxn, Transact};

use crate::store::Id;

/// The key of the text that `edits` writes.
pub const KEY: Id = Id([5; 32]);

/// What one edit does to the text.
pub type Make<'a> = &'a dyn Fn(&yrs::TextRef, &mut yrs::TransactionMut<'_>);

/// The edits that `makes` makes in a document of the writer, one after another.
pub fn edits(writer: u64, makes: &[Make<'_>]) -> Vec<Vec<u8>> {
    let document = yrs::Doc::with_client_id(writer);
    let text = document.get_or_insert_text(KEY.to_string().as_str());
    let mut edits = Vec::new();
    for make in makes {
        let before = document.transact().state_vector();
        make(&text, &mut document.transact_mut());
        edits.push(document.transact().encode_diff_v2(&before));
    }
    edits
}
