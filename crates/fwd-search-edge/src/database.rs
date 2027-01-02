//! The vector database: its store and the one way into it (`store`), what it is told of how it keeps vectors and links
//! them (`settings`), what stands in it beside each vector (`facts`), what it is asked for the nearest of a set
//! (`question`), and how its errors are told from its words (`reason`). In `staged` a test says what is to happen at a
//! call to it.

pub(crate) mod facts;
pub(crate) mod question;
mod reason;
pub(crate) mod settings;
#[cfg(debug_assertions)]
pub mod staged;
pub(crate) mod store;
