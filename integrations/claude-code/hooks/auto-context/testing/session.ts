import { mock } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import type { On, PromptOrigin, SessionCompactTrigger, SessionMessage } from 'claude-code'

import type { AutoContextState } from '../../../types'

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

/** The command that runs the reset's review, and the full name of its skill. */
const REVIEW_COMMAND = 'fwd:auto-context'

/** The command that passes the work on, and the full name of its skill. */
const HANDOFF_COMMAND = 'fwd:handoff'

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

/**
 * Stands for the engine beneath the mod: answers its calls as `engine` says, records what it asked
 * for, and ends turns the way the main loop does, letting the mod's deferred calls run. A /compact
 * raises the compaction as the engine's does, and one that works leaves no size to read until the
 * next response. `seen.compactions` holds the words of each /compact that compacted.
 */
export async function session($: Engine, on: On, engine: EngineBehavior) {
  const seen = { reviews: [] as string[], compactions: [] as string[], prompts: [] as string[] }
  const toasts: string[] = []
  const rowReads: string[] = []
  const summarized: string[] = []
  let conversation: readonly SessionMessage[] = [{ role: 'user', text: 'earlier talk', toolUses: [] }]
  let held = engine.stored ?? null
  const clock = mock.clock(on)
  on('session.start', async (_, e) => {
    if (engine.sessionStartWaits !== undefined) {
      await clock.sleep(engine.sessionStartWaits)
    }
    return { cwd: e.cwd }
  })
  on('turn.start', (_, e) => ({ turnId: e.turnId }))
  on('turn.complete', (_, e) => ({ text: e.answer }))
  on('ui.toast', (_, e) => {
    toasts.push(JSON.stringify(e))
    return { value: undefined }
  })
  on('session.usage', async () => {
    if (engine.sizeFails) {
      throw new Error('no usage to read')
    }
    if (engine.sizeWaits !== undefined) {
      await clock.sleep(engine.sizeWaits)
    }
    return {
      value: { startedAt: 0, context: { ...(engine.tokens === undefined ? {} : { tokens: engine.tokens }), window: engine.window ?? 1_000_000 }, rateLimits: [] },
    }
  })
  // The kit keeps the session's state. Until the mod has written one, a read answers what the test
  // says was stored before it began.
  on('state.get', async (_, e, next) => {
    const read = await next(e)
    return engine.stored !== undefined && read.value?.version === 0 ? { value: { value: engine.stored, version: 0 } } : read
  })
  on('state.set', async (_, e, next) => {
    held = e.value
    const answer = await next(e)
    const waits = engine.nextWriteAnsweredAfter
    if (waits !== undefined) {
      engine.nextWriteAnsweredAfter = undefined
      await clock.sleep(waits)
    }
    return answer
  })
  // A read of the newest row answers two, as the engine does when one would part a call from its
  // result; a read of the rows after one answers what the test says was written since.
  on('session.messages', (_, e) => {
    rowReads.push(JSON.stringify({ last: e.last, after: e.after }))
    if (e.after !== undefined) {
      if (engine.rowsSince === 'throws') {
        return { deny: 'the transcript is locked' }
      }
      return { value: engine.rowsSince === 'refused' ? { deny: `no row ${e.after}` } : (engine.since ?? []) }
    }
    // A refusal answered in the rows' place resolves the mod's call; a hook's own refusal rejects it.
    if (engine.newestRow === 'refused') {
      return { value: { deny: 'the conversation is being swapped' } }
    }
    if (engine.newestRow === 'throws') {
      return { deny: 'the transcript is locked' }
    }
    if (engine.newestRow === 'empty') {
      return { value: [] }
    }
    return {
      value: [
        { role: 'user', text: 'a tool result', toolUses: [], uuid: 'the-row-before' },
        { role: 'assistant', text: 'ok', toolUses: [], uuid: 'the-newest-row' },
      ],
    }
  })
  on('command.run', async (_, e) => {
    if (e.command === REVIEW_COMMAND) {
      // Only the mod's own run counts among the reviews it asked for.
      if (e.origin.kind === 'plugin' && e.origin.name === 'fwd') {
        if (engine.reviewWaits !== undefined) {
          await clock.sleep(engine.reviewWaits)
        }
        if (engine.refuseReview) {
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
      if (engine.compactFails) {
        throw new Error('a turn is running')
      }
      if (engine.compactWaits !== undefined) {
        await clock.sleep(engine.compactWaits)
      }
      const skipped = engine.compactionAnsweredElsewhere ? compacted(conversation) : await compactAs('manual', e.args)
      if (skipped !== undefined) {
        return { text: skipped }
      }
      seen.compactions.push(e.args)
      return { text: 'Compacted' }
    }
    throw new Error(`unexpected command ${e.command}`)
  })
  // The summarizer beneath the mod: what each compaction that reached it was told.
  on('session.compact', (_, e) => {
    if (engine.compactionBlocked !== undefined) {
      return { skip: engine.compactionBlocked }
    }
    summarized.push(e.instructions ?? '')
    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })
  // Only the mod's own prompt is counted: the one that starts the session again.
  on('prompt.submit', (_, e) => {
    if (e.origin.kind !== 'plugin') {
      return { text: e.text }
    }
    if (engine.startRefused !== undefined) {
      return { drop: engine.startRefused }
    }
    if (engine.startFails) {
      throw new Error('no session to start')
    }
    seen.prompts.push(e.text)
    return { text: e.text }
  })

  on('classic.PostToolBatch', () => (engine.afterBatch === undefined ? {} : { additionalContext: [engine.afterBatch] }))
  on('skill.prompt', (_, e) => ({ text: e.text }))

  /** The conversation is compacted to these messages: no size to read is left, unless the test says that the context stands as it was. */
  function compacted(messages: readonly SessionMessage[]) {
    conversation = messages
    if (!engine.compactLeavesContext) {
      engine.tokens = undefined
    }
  }

  /** The conversation, as the session has written it, is compacted as the engine does it; a compaction that a hook leaves out answers why. One computed ahead of time installs nothing. */
  async function compactAs(trigger: SessionCompactTrigger, instructions?: string) {
    const words = [instructions, engine.compactionWordsAdded].filter(Boolean).join('\n\n')
    const { skip, messages } = await $.session.compact({ trigger, messages: conversation, ...(words === '' ? {} : { instructions: words }) })
    if (messages !== undefined && trigger !== 'precompute') {
      compacted(messages)
    }
    return skip
  }

  /** A turn of the main conversation begins, or a subagent's. */
  const turnStarts = (agentId?: string) => $.turn.start({ text: '', turnId: 't', agentId })

  /** A turn ends, and what the mod put off to its end runs as far as it can with the clock standing still. */
  async function turnEnds(answer: string, reason: 'answer' | 'aborted' | 'error' = 'answer', agentId?: string) {
    if (agentId === undefined && answer !== '') {
      conversation = [...conversation, { role: 'assistant', text: answer, toolUses: [] }]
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

  /** A skill, a review's unless the test names another, is expanded for the model, the words given with it last, as the engine puts them. It names no file, so nothing is gathered for it. */
  const loadSkill = (words?: string, skill: string = REVIEW_COMMAND) => $.skill.prompt({ skill, text: words ? `the skill's text\n\nARGUMENTS: ${words}` : "the skill's text" })

  /** The review the mod asked for begins: the text of the skill that answers the command carries the words the mod ran it with. */
  const beginReview = (skill?: string) => loadSkill(seen.reviews.at(-1)?.slice(`${REVIEW_COMMAND} `.length), skill)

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

  /** A prompt of the person's own enters the session, as the desktop app hands it in unless the test names another way. One typed while a compaction runs enters only once the compaction is over: the engine holds it until then. */
  const type = (text: string, kind: PersonsOrigin = 'sdk') => $.prompt.submit({ text, wait: false, origin: { kind } })

  /** A background task's notice is taken from the queue. */
  const notify = () => $.prompt.submit({ text: '<task-notification><task-id>b1</task-id><status>completed</status></task-notification>', wait: false, isMeta: true, origin: { kind: 'task-notification' } })

  /** What the session's state holds now. */
  const stored = () => held

  /** The person types /compact, with these words after it, and it has its turn. */
  const typeCompact = (words?: string) => compactAs('manual', words)

  /** The conversation as it stands: what the session has written since the last compaction, after what that one left. */
  const conversationNow = () => conversation

  // The mod's clock begins with the session, as the engine raises its start for each load of the module.
  const started = $.session.start({ cwd: '/work', surface: null, isInteractive: false })
  await (engine.sessionStartWaits === undefined ? started : clock.settle())

  return { seen, toasts, rowReads, summarized, end, turnStarts, turnEnds, batch, loadSkill, beginReview, reviewCommand, typeReview, typeHandoff, agentBeginsReview, agentHandsOff, type, notify, typeCompact, compactAs, stored, conversationNow, clock }
}
