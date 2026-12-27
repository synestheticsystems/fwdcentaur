//! The texts of a record, made again from its edits.

use std::collections::BTreeMap;

use yrs::updates::decoder::Decode;
use yrs::{GetString, ReadTxn, StateVector, Transact, Update};

use super::TextError;
use crate::store::Id;

/// The texts of one record, as the edits applied so far give them.
pub struct Texts(yrs::Doc);

impl Texts {
    pub fn new() -> Self {
        Self(yrs::Doc::new())
    }

    pub fn of_state(buffer: &[u8]) -> Result<Self, TextError> {
        let texts = Self::new();
        texts.apply(buffer)?;
        Ok(texts)
    }

    pub fn apply(&self, bytes: &[u8]) -> Result<(), TextError> {
        let update = Update::decode_v2(bytes)?;
        let mut transaction = self.0.transact_mut();
        transaction.apply_update(update)?;
        transaction.commit();
        drop(transaction);
        let transaction = self.0.transact();
        // An edit that builds on one that was not applied is kept aside by `yrs` without a word.
        if transaction.has_missing_updates() {
            return Err(TextError::Pending);
        }
        Ok(())
    }

    /// Every text by its key.
    pub fn read(&self) -> Result<BTreeMap<Id, String>, TextError> {
        let transaction = self.0.transact();
        let names: Vec<String> = transaction.root_refs().map(|(name, _)| name.to_owned()).collect();
        let mut texts = BTreeMap::new();
        for name in names {
            let key = Id::from_text(&name).ok_or(TextError::Key)?;
            let text = transaction.get_text(name.as_str()).ok_or(TextError::Key)?;
            texts.insert(key, text.get_string(&transaction));
        }
        Ok(texts)
    }

    /// All the edits applied, as the one that a state keeps.
    pub fn state(&self) -> Vec<u8> {
        self.0.transact().encode_state_as_update_v2(&StateVector::default())
    }
}

#[cfg(test)]
mod tests;
