//! fwd's records as the lines of an answer print them (`printed`). The crate searches and prints synchronously, so
//! both are done on a thread that may wait for the reads of the store (`reader`).

pub(crate) mod printed;
pub(crate) mod reader;
