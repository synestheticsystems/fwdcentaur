use yrs::Text;

use super::Texts;
use crate::store::text::writing::{edits, KEY};
use crate::store::text::{Edit, TextError};

#[test]
fn edits_made_again_in_their_order_give_the_text_and_its_log() {
    let edits =
        edits(3, &[&|t, x| t.push(x, "The board"), &|t, x| t.insert(x, 4, "wet "), &|t, x| t.remove_range(x, 0, 4)]);
    let texts = Texts::new();
    for edit in &edits {
        texts.apply(edit).unwrap();
    }
    assert_eq!(texts.read().unwrap(), [(KEY, "wet board".to_owned())].into());
    let again = Texts::of_state(&texts.state()).unwrap();
    assert_eq!(Edit::read(&again.state()).unwrap(), Edit::read(&texts.state()).unwrap());
}

#[test]
fn an_edit_that_builds_on_one_that_is_not_there_is_refused() {
    let edits = edits(3, &[&|t, x| t.push(x, "The board"), &|t, x| t.push(x, " is wet")]);
    assert!(matches!(Texts::new().apply(&edits[1]), Err(TextError::Pending)));
}
