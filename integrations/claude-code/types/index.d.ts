/**
 * Where auto-context, the automatic reset of a session's context, stands in the main conversation:
 * watching the context grow; waiting for the review it asked for to print its last line; compacting
 * (tried again at a turn's end if the first attempt did not shrink the context); or measuring: a
 * /compact ran, and the context's size, which is absent until the next response, is still to be
 * read. `askedAt` is the size the review was asked for at, and `reviewed` whether a review came
 * before the reset's /compact. `attempt` is the number of a reset's /compact, or of its review, by
 * which the reviews that failed are counted: one asked for again because it was cut off keeps its
 * number.
 *
 * While the mod watches, the review is due at the threshold. `steppedBackAt` is there where the mod
 * waits for the context to grow before it asks, and is the size that the growth is counted from.
 * `told` is there once the running turn has been told to end, while the mod watches or after a
 * review that was cut off. `roomFrom` is there once a turn that was cut off has dropped a reset, or
 * once the context has shrunk below `steppedBackAt` and is still past the threshold, as a small
 * rewind leaves it. It is the size from which the room that a running turn has to come to an end is
 * then counted, in place of the size at which the review is due.
 * `askedAfter` is the conversation's newest row when the review was asked for: its hand-over is
 * looked for in what the session wrote after it. A review whose row could not be read has none.
 * `request` is there while a /fwd:auto-context of the mod's is still to begin this review: from when
 * the mod asks until a command of its own begins the review, this one is refused, or a turn is cut
 * off with the hand-over written. It is an id by which the refusal of an earlier command is told
 * from that of this one. The words of a command do not carry it, so of two at one size either can
 * begin the review. `cutOffAt` is there once a turn has been cut off while the mod waited for that
 * review, and is the context's size then, or the smallest that a running turn has shown since. The
 * review stays asked for: a hand-over at the end of a later turn is still its hand-over, and a turn
 * that ends with an answer and without one has the review asked for again. `handedOver` is there
 * where the turn that was cut off had the hand-over for its last answer. A review that the agent ran
 * in a turn that was told to end is waited for likewise once its turn is cut off: `askedAt` is then
 * the size at the cut-off, and `attempt` 0, since the mod has asked for none.
 * `dropped` is there once the reset was dropped while the size was still awaited, and says by what:
 * a turn that was cut off, or a review or a handoff that is left to the person. A context found as
 * large as before then leads to no further /compact.
 *
 * `review` is there while a review of the main conversation runs, from its start to the end of its
 * turn, and says who started it: this mod, by the words it asked with; the person, by a run of a review's
 * command that was not the mod's; or the session's own agent, by loading a review's skill with the
 * Skill tool: `agent` for the reset's own review, `agent-handoff` for the one by which the agent
 * passes the work on. A handoff that the person typed is theirs, and reads `person`. Before the
 * person's review runs it reads `raised`, from the moment their command is raised until its skill's
 * text is expanded, which is when the review begins. A review of the person's takes the mark from one
 * the mod or the agent started, and a handoff from one the mod or the agent started for a reset. It is
 * kept here, where it outlives a reload of the module.
 * `reviewAfter` goes with the mark `agent`, as `askedAfter` goes with a review the mod asked for: it
 * is the conversation's newest row when the agent started its review, where that could be read.
 */
export type AutoContextState = (
  | { phase: 'watching'; steppedBackAt?: number; roomFrom?: number; told?: true }
  | { phase: 'reviewing'; askedAt: number; attempt: number; request?: string; askedAfter?: string; cutOffAt?: number; handedOver?: true; told?: true }
  | { phase: 'compacting'; reviewed: boolean; attempt: number }
  | { phase: 'measuring'; reviewed: boolean; attempt: number; dropped?: 'cutOff' | 'byHand' }
) & { review?: 'raised' | 'person' | 'agent' | 'agent-handoff' | 'mod'; reviewAfter?: string }

declare module 'claude-code' {
  interface PluginState {
    fwd: { autoContext: AutoContextState | null }
  }
}
