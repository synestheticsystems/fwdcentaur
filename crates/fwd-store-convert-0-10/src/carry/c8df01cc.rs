//! A store in the format of Ankurah c8df01cc, the revision fwd was pinned to before Ankurah 0.10:
//! its shapes, a reader of its file, and what the file holds, read once and proved consistent.
//! Nothing here links a crate of Ankurah.

pub mod shapes;
pub mod store;
pub mod survey;

#[cfg(test)]
pub mod made;
