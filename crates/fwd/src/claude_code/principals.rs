//! What a Claude Code agent alone can do about the principals bound to it, or to none, for the
//! sentences that refuse a command over them: retire one itself where two are bound to it, and take
//! one over itself (docs/design/agents-and-inbox.md, "An agent's identity").

use super::agent_ids::ISSUER;
use fwd_core::subject::SeveralNotRetired;

/// How a Claude Code agent that two principals which are not retired are bound to retires the one it
/// is not itself, though each command that carries its subject is refused: in a command the plugin
/// does not stamp, with `--as` naming the one it is, since a typed `--as` writes in a session whose
/// agents are bound (docs/DECISIONS.md, D120). The command it is given starts with `env`, which the
/// hook leaves alone ([`super::stampable`]): the same command without it is stamped, carries the
/// subject, and is refused in its turn.
const RETIRES_ONE_BY_ITSELF: &str = ", or the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is (`env fwd --as <its id> principal retire <the other's id>`)";

/// How a Claude Code agent comes to act as a principal bound to no agent: by its own command, not by
/// the person's bind (`fwd admin bind`), which refuses its subject with this.
pub const TAKES_ONE_OVER_BY_ITSELF: &str = "a Claude Code agent takes over a principal from before the plugin itself, with `fwd --as <name> principal bind <name>`";

/// `error`, which ends a command, with what a Claude Code agent alone can do about it added: where
/// it refuses an agent of Claude Code's that several principals are bound to, how the agent retires
/// one itself.
pub fn with_its_own_way_out(mut error: anyhow::Error) -> anyhow::Error {
    if let Some(several) = error.downcast_mut::<SeveralNotRetired>() {
        if ISSUER.issued(&several.subject) {
            several.by_itself = Some(RETIRES_ONE_BY_ITSELF);
        }
    }
    error
}
