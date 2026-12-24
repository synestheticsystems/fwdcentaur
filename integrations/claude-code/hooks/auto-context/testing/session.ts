import type { Engine, MockClock } from 'claude-code/testing'
import type { On, PromptOrigin } from 'claude-code'

import { engineBeneath, HANDOFF_COMMAND, REVIEW_COMMAND } from './engine'
import type { EngineBehavior } from './engine'
import type { HeldConversation } from './held-conversation'

/** The reset turned on, which it is not by default, at the threshold every test sets unless it is about another. */
export const OPTIONS = { options: { autoContext: true, autoContextThreshold: 500_000 } }

/** A reviewed hand-over with no working-knowledge section: its compaction is left to the summarizer. */
export const HAND_OVER =
  'Corrected: D7 (the ruling on parity), task Ab12Cd34 commented. In flight: nothing.\n\n' +
  'Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z'

/** A reviewed hand-over written to be all the session knows: the mod answers its compaction itself. */
export const HAND_OVER_WITH_WORKING_KNOWLEDGE =
  '1. **Intentions.** Land parity first.\n\n6. **Working knowledge**, the scheduler lives in core.\n\nRecord reviewed at 2026-11-13T08:00Z'

/** The sentence, in the words that start a session again, that keeps one whose work all waits on the person from reading on. */
export const A_WAITING_SESSION_ENDS_ITS_TURN = 'If nothing is left to do, or all of it waits on the user, say so in a line or two, with what it waits for, and end your turn.'

/** How often the mod's clock looks, as reset/new-start.ts has it: a new start comes at the second look in a row that finds the session idle. */
export const A_MOMENT = 1_500

/** The names a review for a reset is raised by when the person types its command: the full one, and the bare one. */
type ReviewName = typeof REVIEW_COMMAND | 'auto-context'

/** The names a handoff is raised by when the person types its command, and that a model loads its skill by. */
export type HandoffName = typeof HANDOFF_COMMAND | 'handoff'

/** The ways a prompt of the person's own enters a session, in the engine's words. */
export type PersonsOrigin = 'composer' | 'bridge' | 'sdk' | 'slack-ping'

/** One call of a batch of tool calls: the tool's name and what it was called with. */
type Call = { tool_name: string; tool_input: unknown }

export const BASH: Call = { tool_name: 'Bash', tool_input: { command: 'ls' } }

/** The Skill tool's call for the review's skill, as a model writes it. */
export const SKILL_TOOL_FOR_REVIEW: Call = { tool_name: 'Skill', tool_input: { skill: REVIEW_COMMAND } }

/** The Skill tool's call for the skill that passes the work on, by the name a model writes. */
export const skillToolForHandoff = (skill: HandoffName = HANDOFF_COMMAND): Call => ({ tool_name: 'Skill', tool_input: { skill } })

/**
 * A session with the mod in it, above the stand-in engine that behaves as `engine` says: what a test
 * has happen in it, and what the mod and the engine then did. `seen.compactions` holds the words of
 * each /compact that compacted.
 */
export async function session($: Engine, on: On, engine: EngineBehavior) {
  const { seen, clock, conversation, toasts, stored } = engineBeneath($, on, engine)
  const { rowReads, summarized, compactAs, now: conversationNow } = conversation
  const turns = turnsOf($, engine, clock, conversation)

  // The mod's clock begins with the session, as the engine raises its start for each load of the module.
  const started = $.session.start({ cwd: '/work', surface: null, isInteractive: false })
  await (engine.sessionStartWaits === undefined ? started : clock.settle())

  return {
    seen,
    toasts,
    rowReads,
    summarized,
    stored,
    conversationNow,
    clock,
    ...turns,
    ...reviewsOf($, seen.reviews, turns.batch),
    ...inputOf($),
    compactAs,
    /** The person types /compact, with these words after it, and it has its turn. */
    typeCompact: (words?: string) => compactAs('manual', words),
  }
}

/** How the session's turns run: where one starts, what a batch of its tool calls gives, and how it ends. */
function turnsOf($: Engine, engine: EngineBehavior, clock: MockClock, conversation: HeldConversation) {
  /** A turn of the main conversation begins, or a subagent's. */
  const turnStarts = (agentId?: string) => $.turn.start({ text: '', turnId: 't', agentId })

  /** A turn ends, and what the mod put off to its end runs as far as it can with the clock standing still. */
  async function turnEnds(answer: string, reason: 'answer' | 'aborted' | 'error' = 'answer', agentId?: string) {
    if (agentId === undefined && answer !== '') {
      conversation.said(answer)
    }
    await $.turn.complete({ answer, reason, turnId: 't', durationMs: 1, isAborted: reason === 'aborted', agentId })
    await clock.settle()
  }

  /** A turn ends, and the session then stands idle through two looks of the mod's clock: what its end leads to has happened. */
  async function end(answer: string, reason: 'answer' | 'aborted' | 'error' = 'answer', agentId?: string) {
    await turnEnds(answer, reason, agentId)
    await clock.advance(2 * A_MOMENT)
  }

  /** The results of a batch of tool calls are in, the main loop's or a subagent's, with the context at this size, or with no size to read yet: what the mod answers. */
  function batch(tokens: number | undefined, agent_id?: string, ...calls: Call[]) {
    engine.tokens = tokens
    return $.classic.PostToolBatch({ tool_calls: (calls.length === 0 ? [BASH] : calls).map((call, at) => ({ ...call, tool_use_id: `tu${at}` })), agent_id })
  }

  return { turnStarts, turnEnds, end, batch }
}

/** How a review comes to run in the session, whoever starts it. `asked` holds the reviews the mod has asked for. */
function reviewsOf($: Engine, asked: readonly string[], batch: ReturnType<typeof turnsOf>['batch']) {
  /** A skill, a review's unless the test names another, is expanded for the model, the words given with it last, as the engine puts them. It names no file, so nothing is gathered for it. */
  const loadSkill = (words?: string, skill: string = REVIEW_COMMAND) => $.skill.prompt({ skill, text: words ? `the skill's text\n\nARGUMENTS: ${words}` : "the skill's text" })

  /** The review the mod asked for begins: the text of the skill that answers the command carries the words the mod ran it with. */
  const beginReview = (skill?: string) => loadSkill(asked.at(-1)?.slice(`${REVIEW_COMMAND} `.length), skill)

  /** The command of a review is about to run for whoever this origin names, as the engine raises the command. */
  const reviewCommand = (origin: PromptOrigin, command: ReviewName | HandoffName = REVIEW_COMMAND) => $.command.run({ command, args: '', origin, presentation: { isFullscreen: false, columns: 80 } })

  /** The person types /fwd:auto-context, as the desktop app hands it in, and its review begins, by the name that the engine raises the command by. */
  async function typeReview(raisedAs: ReviewName = REVIEW_COMMAND) {
    await reviewCommand({ kind: 'sdk' }, raisedAs)
    await loadSkill(undefined, raisedAs)
  }

  /** The person types /handoff, and its review begins, by the name that the engine raises the command by. */
  async function typeHandoff(raisedAs: HandoffName = HANDOFF_COMMAND) {
    await reviewCommand({ kind: 'sdk' }, raisedAs)
    await loadSkill(undefined, raisedAs)
  }

  /** The session's own agent loads the skill that passes the work on, with the context at this size: the batch that holds the call comes in. */
  async function agentHandsOff(tokens: number) {
    await loadSkill(undefined, HANDOFF_COMMAND)
    return batch(tokens, undefined, skillToolForHandoff())
  }

  /** The session's own agent loads the review's skill with the Skill tool, with the context at this size: the batch that holds the call comes in. */
  async function agentBeginsReview(tokens: number | undefined) {
    await loadSkill()
    return batch(tokens, undefined, SKILL_TOOL_FOR_REVIEW)
  }

  return { loadSkill, beginReview, reviewCommand, typeReview, typeHandoff, agentHandsOff, agentBeginsReview }
}

/** What enters the session beside its commands. */
function inputOf($: Engine) {
  /** A prompt of the person's own enters the session, as the desktop app hands it in unless the test names another way. One typed while a compaction runs enters only once the compaction is over: the engine holds it until then. */
  const type = (text: string, kind: PersonsOrigin = 'sdk') => $.prompt.submit({ text, wait: false, origin: { kind } })

  /** A background task's notice is taken from the queue. */
  const notify = () => $.prompt.submit({ text: '<task-notification><task-id>b1</task-id><status>completed</status></task-notification>', wait: false, isMeta: true, origin: { kind: 'task-notification' } })

  return { type, notify }
}
