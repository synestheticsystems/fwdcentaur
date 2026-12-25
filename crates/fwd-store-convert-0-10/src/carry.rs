//! Carrying a store of one format into another, event by event. Nothing here names a type of fwd's or
//! of the Commons': what must be known of one application's store is given to it as data, so that it
//! could carry another's.

pub mod added;
pub(crate) mod by_sort;
pub mod c8df01cc;
pub mod change;
pub mod new_store;
pub mod plan;
pub mod translation;
