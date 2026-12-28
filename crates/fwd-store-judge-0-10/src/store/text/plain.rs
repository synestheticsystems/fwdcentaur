//! `yrs` hands out no items of an update, so they are read from its plain encoding (its version 1), which `yrs`
//! itself writes from the stored one (its version 2).

use super::edit::{Content, ItemId, Parent, Run};
use super::TextError;
use crate::store::Id;

/// What is left to read of an update in the plain encoding.
pub(super) struct Plain<'a>(&'a [u8]);

impl<'a> Plain<'a> {
    pub fn of(update: &'a [u8]) -> Self {
        Self(update)
    }

    /// Whether nothing is left.
    pub fn is_read(&self) -> bool {
        self.0.is_empty()
    }

    fn byte(&mut self) -> Result<u8, TextError> {
        let (first, rest) = self.0.split_first().ok_or(TextError::Encoding)?;
        self.0 = rest;
        Ok(*first)
    }

    /// A number in groups of seven bits, the lowest first.
    pub fn number(&mut self) -> Result<u64, TextError> {
        let mut number = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(number);
            }
        }
        Err(TextError::Encoding)
    }

    pub fn clock(&mut self) -> Result<u32, TextError> {
        self.number()?.try_into().map_err(|_| TextError::Encoding)
    }

    fn item_id(&mut self) -> Result<ItemId, TextError> {
        Ok((self.number()?, self.clock()?))
    }

    fn text(&mut self) -> Result<String, TextError> {
        let length = self.number()?.try_into().map_err(|_| TextError::Encoding)?;
        let (text, rest) = self.0.split_at_checked(length).ok_or(TextError::Encoding)?;
        self.0 = rest;
        String::from_utf8(text.to_vec()).map_err(|_| TextError::Encoding)
    }

    pub fn run(&mut self, clock: u32) -> Result<Run, TextError> {
        // The low bits say the kind of content, the high ones which neighbours are named.
        const KIND: u8 = 0b0000_1111;
        const KEY_IN_A_MAP: u8 = 0b0010_0000;
        const RIGHT: u8 = 0b0100_0000;
        const LEFT: u8 = 0b1000_0000;
        let info = self.byte()?;
        let bare = |length, content| Run { clock, length, left: None, right: None, parent: None, content };
        match info {
            0 => return Ok(bare(self.clock()?, Content::Collected)),
            10 => return Ok(bare(self.clock()?, Content::Missing)),
            _ if info & KEY_IN_A_MAP != 0 => return Err(TextError::Content),
            _ => {}
        }
        let left = if info & LEFT != 0 { Some(self.item_id()?) } else { None };
        let right = if info & RIGHT != 0 { Some(self.item_id()?) } else { None };
        let parent = match (left, right) {
            (None, None) if self.byte()? == 1 => {
                Some(Parent::Text(Id::from_text(&self.text()?).ok_or(TextError::Key)?))
            }
            (None, None) => Some(Parent::Item(self.item_id()?)),
            _ => None,
        };
        let (length, content) = match info & KIND {
            1 => (self.clock()?, Content::Deleted),
            4 => {
                let text = self.text()?;
                // `yrs` counts a text in the units of UTF-16.
                let units = text.encode_utf16().count().try_into().map_err(|_| TextError::Encoding)?;
                (units, Content::Characters(text))
            }
            _ => return Err(TextError::Content),
        };
        Ok(Run { clock, length, left, right, parent, content })
    }
}

#[cfg(test)]
mod tests;
