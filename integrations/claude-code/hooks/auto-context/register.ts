import type { Register } from 'claude-code'

import { answerCompaction, conversationCompacted, summarizerInstructions, takeKeptRow } from './reset/compaction'
import { IDLE_MOMENT, mainTurnStarted, promptEntered, startIfIdle } from './reset/new-start'
import { withReviewInputs } from './review/inputs'
import { isTheModsOwn, reviewRaisedByHand, skillExpanded } from './review/starter'
import { mainTurnCompleted, sizeControlled } from './turn'
import { REVIEW_DROPPED } from './words'

/**
 * The commands of the plugin's two skills that run a record review: the reset's own, and the one
 * for work that passes to another agent or a fresh session. Each stands here by its bare name too,
 * since an engine may raise a command by the name it was typed by. The list stands in this file,
 * where `claude plugin validate` can read what the hook matches.
 */
const REVIEW_COMMANDS = ['fwd:auto-context', 'auto-context', 'fwd:handoff', 'handoff'] as const

// Auto-context, the one reset a session's context gets: when the context has passed a set size, the
// session reviews its record, writes a hand-over, is compacted to it and goes on by itself.
// docs/design/auto-context.md gives the whole of the design with its reasons. This file registers
// the hooks; each event is decided in the file that its import names. An event may be hooked once
// here without a matcher: the engine does not load a module that does it twice.
export const register: Register = (on, options) => {
  // Off unless the person has turned it on: a plugin does not take over a session's context unasked.
  if (options.autoContext !== true) {
    return
  }
  const threshold = Number(options.autoContextThreshold)

  on('classic.PostToolBatch', async ($, e, next) => {
    const result = await next(e)
    return e.agent_id === undefined ? sizeControlled($, e.tool_calls, result, threshold) : result
  })

  // The one clock of this copy of the module, and the only thing that brings a new start. It is
  // begun here, with nothing awaited before it: the engine raises this event for each load of the
  // module and stops this clock when it replaces the copy, so a copy that has been replaced
  // brings nothing, whatever its hooks still under way then record. A timer begun later can
  // outlast the reload, and would decide on what only the copy before had heard.
  on('session.start', ($, e, next) => {
    $.clock.every(IDLE_MOMENT, () => startIfIdle($))
    return next(e)
  })

  on('turn.start', (_, e, next) => {
    if (e.agentId === undefined) {
      mainTurnStarted()
    }
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    const result = await next(e)
    if (e.agentId === undefined) {
      await mainTurnCompleted($, e, threshold)
    }
    return result
  })

  // A run of a review's command by anyone but this mod is the person's: typed by them, or run for
  // them by another plugin. The Skill tool raises no command. The mod's own run names the mod as
  // its origin: the engine hands it to this hook when it is made inside another hook, by its types,
  // and does not when it is made from a timer, as it is here.
  on('command.run', { command: REVIEW_COMMANDS }, async ($, e, next) => {
    if (!isTheModsOwn(e.origin)) {
      await reviewRaisedByHand($, threshold)
    }
    return next(e)
  })

  on('prompt.submit', (_, e, next) => {
    promptEntered(e.origin)
    return next(e)
  })

  // A review begins as the engine expands its skill's text for the model, however the skill was
  // started: its command typed, this mod's own run, or the Skill tool, by either of its names. Every
  // skill is heard, since another mod can answer the command this one runs with a skill of its own.
  // A review the mod asked for and no longer waits for is answered with a line in its text's place.
  on('skill.prompt', async ($, e, next) => {
    const prompt = await next(e)
    return (await skillExpanded($, e.skill, prompt.text)) ? withReviewInputs($, prompt, e) : { text: REVIEW_DROPPED }
  })

  // A compaction the mod does not answer itself, the person's and the engine's as much as its own,
  // is told what its summary opens with and passed on to the summarizer. One that went through and is
  // not the mod's own ends the reset the mod had under way.
  on('session.compact', async ($, e, next) => {
    const result = (await answerCompaction($, e)) ?? (await next({ ...e, instructions: summarizerInstructions(e) }))
    await conversationCompacted($, e, result, threshold)
    return result
  })

  // `after-compaction.sh`, the SessionStart hook that follows a compaction, prints the hand-over
  // for the session to read. It cannot see that this one was kept: the engine writes the kept
  // copy to the transcript only once that script has run. So what the hooks of that SessionStart
  // read on standard input says which row was kept, and the script leaves that row unprinted. A
  // row it is not told of, or cannot match, it prints: a hand-over said twice, never one lost.
  on('classic.SessionStart', { source: 'compact' }, (_, e, next) => {
    const kept = takeKeptRow()
    if (kept === undefined) {
      return next(e)
    }
    const told = { ...e, auto_context_kept_row: kept }
    return next(told)
  })
}
