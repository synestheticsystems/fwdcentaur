//! The path at which a client joins the daemon's node, in one place for the daemon that serves it
//! (crates/fwd/src/serve.rs) and every client that joins it: the CLI ([`crate::daemon`]) and the
//! page (crates/fwd-web). The wallboard's launcher, in Python, names it once itself
//! (deploy/wallboard/wallboard.py).
//!
//! The path names what the socket reaches, the daemon's one store and its [`GENERATION`], so that
//! no client built for another store gets there. The daemons before the one store kept a store
//! per project and served each project's socket at `/p/<project>/ws`. A client built for them spoke
//! the same Ankurah wire as the first daemons of the one store, but none of its reads names a
//! project: joined to the one store, its `fwd watch` would have printed every project's
//! notifications, its page would have shown every project's records, and its writes would have made
//! records that name no project. The daemon answers the path of every other generation it knows of
//! with a refusal (`ClientOfAnotherGeneration` in crates/fwd/src/serve/other_generation.rs), so such
//! a client fails to join instead, and is told why. The path of a later generation is not found.

/// The generation of the daemon's one store that a client of this build is made for, which the
/// path of its socket names. A change after which a client of an earlier build would read or write
/// the store wrongly bumps it, and the daemon refuses the paths of the other generations it knows of;
/// a build that changes nothing a client relies on keeps it, so clients of other builds still join.
///
/// Generation 2: the store holds the Commons' kept mint (D255), and a definition the node minted
/// for itself can share its label with one of the mint's. A client of an earlier build binds the
/// Commons' models by their labels, so there it reaches the mint's definition, reads by it what an
/// older record holds in the node's own, and registers its own declaration over the mint's.
///
/// Generation 3: a repository is the Commons' `git.Repository`, placed in its project (D261). A
/// client of an earlier build reads repositories by fwd's own model, which a moved repository keeps
/// beside the new one but this build no longer writes, so it misses every repository registered
/// since and registers each again in the old shape, which this build does not read.
///
/// Generation 4 is the `cloud` line's, whose store is another store. This line never serves it.
///
/// Generation 5: the store is in the format that began with Ankurah 0.10, in which every record has
/// a new id, and a task, a scope, a decision, an intention and a message carry the Commons' general
/// components. A client of an earlier build knows neither. Nor can it read the greeting that this
/// Ankurah's node sends first, over which it would end the join itself without learning why; the
/// refusal at its path is what says why.
pub const GENERATION: u32 = 5;

/// The base path a client hands Ankurah's WebSocket connector for `project`'s socket into the
/// daemon's one store; the connector appends `/ws` to it.
pub fn base_path(project: impl std::fmt::Display) -> String {
    format!("/p/{project}/one-store/{GENERATION}")
}
