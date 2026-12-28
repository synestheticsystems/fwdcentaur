use yrs::{ReadTxn, Text, Transact};

use crate::store::text::writing::KEY;
use crate::store::text::{Edit, TextError};

#[test]
fn what_is_no_text_under_an_id_is_refused() {
    let document = yrs::Doc::with_client_id(3);
    document.get_or_insert_text("title").push(&mut document.transact_mut(), "a");
    let named = document.transact().encode_diff_v2(&Default::default());
    assert!(matches!(Edit::read(&named), Err(TextError::Key)));
    let document = yrs::Doc::with_client_id(3);
    let text = document.get_or_insert_text(KEY.to_string().as_str());
    text.insert_embed(&mut document.transact_mut(), 0, yrs::Any::from(1));
    let embedded = document.transact().encode_diff_v2(&Default::default());
    assert!(matches!(Edit::read(&embedded), Err(TextError::Content)));
    assert!(matches!(Edit::read(b"no edit"), Err(TextError::Unreadable(_))));
}
