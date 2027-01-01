//! What a suite takes out of the environment of whoever runs the tests before it runs `fwd`, so that a
//! command says who runs it, and where, by what its test gives it alone. A file of its own, which a
//! suite that runs `fwd` takes with or without `mod.rs`.

/// The variables that choose the project, the principal, the scope, the daemon's build and the person
/// a command runs with, and those that name the agent or the session it runs in: the fwd plugin's
/// stamp, Claude Code's own and Codex's. A suite run from an agent's shell has them set.
pub const OF_THE_CALLER: &[&str] = &[
    "FWD_PROJECT",
    "FWD_AS",
    "FWD_SCOPE",
    "FWD_DAEMON_BIN",
    "FWD_HANDLE",
    "FWD_CLAUDE_SESSION",
    "FWD_CLAUDE_AGENT",
    "FWD_CLAUDE_APP_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CODEX_SESSION_ID",
    "CODEX_THREAD_ID",
];
