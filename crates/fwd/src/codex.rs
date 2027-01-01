//! What fwd knows of Codex, whichever door one of its threads comes through: the issuer of the threads'
//! subjects, and how a person is told what one is. The daemon's MCP endpoint reads the thread that
//! calls a tool from the call's metadata (`mcp::caller`).

use fwd_core::subject::Issuer;

/// The issuer of the subjects of Codex's threads (`fwd_core::subject`).
pub static ISSUER: Issuer = Issuer::new("codex");

/// What the subject of a Codex thread is and where it is read, as the person's bind (`fwd admin
/// bind`) says it to refuse any other.
pub const A_THREADS_SUBJECT: &str = "a Codex thread's subject, `codex:<session id>/<thread id>`, which `whoami` over the daemon's MCP endpoint gives the thread that calls it";
