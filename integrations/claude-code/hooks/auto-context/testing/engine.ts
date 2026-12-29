import { mock } from 'claude-code/testing'
import type { Engine, MockClock } from 'claude-code/testing'
import type { On, SessionMessage } from 'claude-code'

import type { AutoContextState } from '../../../types'
import { holdConversation } from './held-conversation'
import type { HeldConversation } from './held-conversation'

/** The command that runs the reset's review, and the full name of its skill. */
export const REVIEW_COMMAND = 'fwd:auto-context'

/** The command that passes the work on, and the full name of its skill. */
export const HANDOFF_COMMAND = 'fwd:handoff'

/** How the stand-in engine behaves, as a test sets it, and changes it while the session goes on. */
export type EngineBehavior = {
  /** The context's size as the last response gave it; none after a /compact that worked, until the test says what the next response gave. */
  tokens: number | undefined
  /** The size is answered only once the clock has moved this far: a look can fall while a turn's end still waits for it. */
  sizeWaits?: number
  /** The hooks beneath the mod answer the session's start only once the clock has moved this far. */
  sessionStartWaits?: number
  /** The size cannot be read: what a turn's end leads to is then not decided. */
  sizeFails?: boolean
  /** The next write of the session's state lands at once and is answered only once the clock has moved this far: what it settled can be overtaken before the mod hears of it. */
  nextWriteAnsweredAfter?: number
  /** What happens in the session once the state has been read for the mod, before its next read is answered. */
  beforeNextReadIsAnswered?: () => Promise<unknown>
  window?: number
  /** The review's command is unknown here. */
  refuseReview?: boolean
  /** The mod's own run of the review's command is answered only once the clock has moved this far: other turns can start and end before it. */
  reviewWaits?: number
  /** /compact runs and compacts nothing: the context's size stands as it was. */
  compactLeavesContext?: boolean
  /** /compact rejects. */
  compactFails?: boolean
  /** /compact runs only once the clock has moved this far: a turn can start and end before it. */
  compactWaits?: number
  /** Another mod answers the compaction that a /compact raises, and the mod under test never hears of it. */
  compactionAnsweredElsewhere?: boolean
  /** Words that another mod, which hears each compaction before this one, adds to what it was started with. */
  compactionWordsAdded?: string
  /** A settings hook beneath the mod leaves every compaction out, for this reason. */
  compactionBlocked?: string
  /** The engine refuses the prompt that would start the session again, for this reason. */
  startRefused?: string
  /** The prompt that would start the session again rejects. */
  startFails?: boolean
  /** What the settings hooks beneath the mod hand the model after a batch of tool calls. */
  afterBatch?: string
  /** How the read of the conversation's newest row ends, when not with the row. */
  newestRow?: 'refused' | 'throws' | 'empty'
  /** What the session has written since the row that stood before a review. */
  since?: SessionMessage[]
  /** How the read of those rows ends, when not with the rows. */
  rowsSince?: 'refused' | 'throws'
  /** What the session's state holds as the test begins: what the mod stored before a reload. */
  stored?: AutoContextState
}

/** What the engine carried out of what the mod asked for: the words of each run of a review's command that it answered, whether or not the review then began, and of each /compact that it answered as done, and each prompt that started the session again. */
type CarriedOut = { reviews: string[]; compactions: string[]; prompts: string[] }

/**
 * Stands for the engine beneath the mod: answers its calls as `behavior` says, and records what it
 * carried out of them. A /compact raises the compaction as the engine's does, and one that works
 * leaves no size to read until the next response.
 */
export function engineBeneath($: Engine, on: On, behavior: EngineBehavior) {
  const seen: CarriedOut = { reviews: [], compactions: [], prompts: [] }
  const clock = mock.clock(on)
  answerPassedOnEvents(on, behavior, clock)
  answerSize(on, behavior, clock)
  const conversation = holdConversation($, on, behavior)
  runCommands(on, behavior, clock, seen, conversation)
  takePrompts(on, behavior, seen)
  return { seen, clock, conversation, toasts: showToasts(on), rowReads: answerRowReads(on, behavior), stored: keepState(on, behavior, clock) }
}

/** Answers the events that the mod hears and passes on: where a session or a turn starts or ends, a batch of tool calls is in, or a skill's text is expanded. */
function answerPassedOnEvents(on: On, behavior: EngineBehavior, clock: MockClock): void {
  on('session.start', async (_, e) => {
    if (behavior.sessionStartWaits !== undefined) {
      await clock.sleep(behavior.sessionStartWaits)
    }
    return { cwd: e.cwd }
  })
  on('turn.start', (_, e) => ({ turnId: e.turnId }))
  on('turn.complete', (_, e) => ({ text: e.answer }))
  on('classic.PostToolBatch', () => (behavior.afterBatch === undefined ? {} : { additionalContext: [behavior.afterBatch] }))
  on('skill.prompt', (_, e) => ({ text: e.text }))
}

/** Shows each toast, and answers the list of those shown. */
function showToasts(on: On): string[] {
  const toasts: string[] = []
  on('ui.toast', (_, e) => {
    toasts.push(JSON.stringify(e))
    return { value: undefined }
  })
  return toasts
}

/** Answers the context's size, as late as the test says, or not at all. */
function answerSize(on: On, behavior: EngineBehavior, clock: MockClock): void {
  on('session.usage', async () => {
    if (behavior.sizeFails) {
      throw new Error('no usage to read')
    }
    if (behavior.sizeWaits !== undefined) {
      await clock.sleep(behavior.sizeWaits)
    }
    return {
      value: { startedAt: 0, context: { ...(behavior.tokens === undefined ? {} : { tokens: behavior.tokens }), window: behavior.window ?? 1_000_000 }, rateLimits: [] },
    }
  })
}

/**
 * Answers the mod's reads of the conversation's rows with what the test says, and not from the
 * conversation that is held, and answers the list of the reads.
 */
function answerRowReads(on: On, behavior: EngineBehavior): string[] {
  const rowReads: string[] = []
  // A read of the newest row answers two, as the engine does when one would part a call from its
  // result; a read of the rows after one answers what the test says was written since.
  on('session.messages', (_, e) => {
    rowReads.push(JSON.stringify({ last: e.last, after: e.after }))
    if (e.after !== undefined) {
      if (behavior.rowsSince === 'throws') {
        return { deny: 'the transcript is locked' }
      }
      return { value: behavior.rowsSince === 'refused' ? { deny: `no row ${e.after}` } : (behavior.since ?? []) }
    }
    // A refusal answered in the rows' place resolves the mod's call; a hook's own refusal rejects it.
    if (behavior.newestRow === 'refused') {
      return { value: { deny: 'the conversation is being swapped' } }
    }
    if (behavior.newestRow === 'throws') {
      return { deny: 'the transcript is locked' }
    }
    if (behavior.newestRow === 'empty') {
      return { value: [] }
    }
    return {
      value: [
        { role: 'user', text: 'a tool result', toolUses: [], uuid: 'the-row-before' },
        { role: 'assistant', text: 'ok', toolUses: [], uuid: 'the-newest-row' },
      ],
    }
  })
  return rowReads
}

/** Keeps the session's state, and answers what reads it as it stands now. */
function keepState(on: On, behavior: EngineBehavior, clock: MockClock): () => AutoContextState | null {
  let held = behavior.stored ?? null
  // The kit keeps the session's state. Until the mod has written one, a read answers what the test
  // says was stored before it began.
  on('state.get', async (_, e, next) => {
    const read = await next(e)
    const meanwhile = behavior.beforeNextReadIsAnswered
    behavior.beforeNextReadIsAnswered = undefined
    await meanwhile?.()
    return behavior.stored !== undefined && read.value?.version === 0 ? { value: { value: behavior.stored, version: 0 } } : read
  })
  on('state.set', async (_, e, next) => {
    held = e.value
    const answer = await next(e)
    const waits = behavior.nextWriteAnsweredAfter
    if (waits !== undefined) {
      behavior.nextWriteAnsweredAfter = undefined
      await clock.sleep(waits)
    }
    return answer
  })
  return () => held
}

/** Runs the commands that the mod and the person run: the reviews' and /compact. */
function runCommands(on: On, behavior: EngineBehavior, clock: MockClock, seen: CarriedOut, conversation: HeldConversation): void {
  on('command.run', async (_, e) => {
    if (e.command === REVIEW_COMMAND) {
      // Only the mod's own run counts among the reviews it asked for.
      if (e.origin.kind === 'plugin' && e.origin.name === 'fwd') {
        if (behavior.reviewWaits !== undefined) {
          await clock.sleep(behavior.reviewWaits)
        }
        if (behavior.refuseReview) {
          throw new Error('unknown command')
        }
        seen.reviews.push(`${e.command} ${e.args}`)
      }
      return { text: '' }
    }
    if (e.command === 'auto-context' || e.command === HANDOFF_COMMAND || e.command === 'handoff') {
      return { text: '' }
    }
    if (e.command === 'compact') {
      if (behavior.compactFails) {
        throw new Error('a turn is running')
      }
      if (behavior.compactWaits !== undefined) {
        await clock.sleep(behavior.compactWaits)
      }
      const skipped = behavior.compactionAnsweredElsewhere ? conversation.compactedElsewhere() : await conversation.compactAs('manual', e.args)
      if (skipped !== undefined) {
        return { text: skipped }
      }
      seen.compactions.push(e.args)
      return { text: 'Compacted' }
    }
    throw new Error(`unexpected command ${e.command}`)
  })
}

/** Takes the prompts that enter the session, and refuses the mod's own where the test says so. */
function takePrompts(on: On, behavior: EngineBehavior, seen: CarriedOut): void {
  // Only the mod's own prompt is counted: the one that starts the session again.
  on('prompt.submit', (_, e) => {
    if (e.origin.kind !== 'plugin') {
      return { text: e.text }
    }
    if (behavior.startRefused !== undefined) {
      return { drop: behavior.startRefused }
    }
    if (behavior.startFails) {
      throw new Error('no session to start')
    }
    seen.prompts.push(e.text)
    return { text: e.text }
  })
}
