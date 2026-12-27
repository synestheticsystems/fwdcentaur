//! The collaborative texts in a record's state. Ankurah keeps all of a record's texts in one `yrs` document,
//! each keyed by its property (`core/src/property/backend/yrs.rs`).

use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, Transact, Update};

use super::Record;
use crate::carry::c8df01cc::shapes::PropertyId;

#[derive(Debug, thiserror::Error)]
pub enum StateTextError {
    #[error("the texts of its state do not decode: {0}")]
    Decode(#[from] yrs::encoding::read::Error),
    #[error("the texts of its state are no whole document: {0}")]
    Apply(#[from] yrs::error::UpdateError),
}

impl Record {
    /// The text of `property` now: none where nothing was ever written into it, and empty where all of it
    /// was deleted.
    pub fn text(&self, property: &PropertyId) -> Result<Option<String>, StateTextError> {
        let Some((_, buffer)) = self.state.buffers.iter().find(|(backend, _)| backend == "yrs") else {
            return Ok(None);
        };
        let texts = Doc::new();
        texts.transact_mut().apply_update(Update::decode_v2(buffer)?)?;
        let read = texts.transact();
        Ok(read.get_text(property.to_string().as_str()).map(|text| text.get_string(&read)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::c8df01cc::survey::ComponentName;
    use crate::testing::fixture;

    #[test]
    fn a_text_of_a_record_is_read_and_one_that_was_never_written_is_none() {
        let mut survey = fixture::survey("migrated");
        let project = ComponentName::NodeMade("project".into());
        let [uuid, name] = ["uuid", "name"].map(|name| survey.catalog.properties_named(&project, name).next().unwrap());
        let nth = survey.records.iter().position(|record| record.value(&name).is_some()).unwrap();
        let record = &mut survey.records[nth];
        assert_eq!(record.text(&uuid).unwrap().map(|uuid| uuid.len()), Some(36));
        assert_eq!(record.text(&name).unwrap(), None, "a last-writer-wins value is no text");

        record.state.buffers.iter_mut().find(|(backend, _)| backend == "yrs").unwrap().1 = vec![9];
        assert!(matches!(record.text(&uuid), Err(StateTextError::Decode(_))));
    }
}
