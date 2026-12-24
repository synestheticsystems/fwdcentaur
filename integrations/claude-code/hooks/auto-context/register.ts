import type { Register } from 'claude-code'

import { answerCompaction, summarizerInstructions, takeKeptRow } from './reset/compaction'
import { IDLE_MOMENT, mainTurnStarted, promptEntered, startIfIdle } from './reset/new-start'
import { withReviewInputs } from './review/inputs'
import { isTheModsOwn, reviewBegins, reviewRaisedByHand } from './review/starter'
import { mainTurnCompleted, sizeControlled } from './turn'

/**
 * The plugin's two skills that run a record review, and their commands: the reset's own, and the
 * one for work that passes to another agent or a fresh session. The engine raises a command typed
 * by its bare name, /handoff, by its full one, and names the skill so as it expands its text. The
 * list stands in this file, where `claude plugin validate` can read what the hooks match.
 */
const REVIEWS = ['fwd:auto-context', 'fwd:handoff'] as const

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
  on('command.run', { command: REVIEWS }, async ($, e, next) => {
    if (!isTheModsOwn(e.origin)) {
      await reviewRaisedByHand($, threshold)
    }
    return next(e)
  })

  on('prompt.submit', (_, e, next) => {
    promptEntered(e.origin)
    return next(e)
  })

  // The review begins as the engine expands the skill's text for the model, however the skill was
  // started: its command typed, this mod's own run, or the Skill tool, by either of its names.
  on('skill.prompt', { skill: REVIEWS }, async ($, e, next) => {
    const prompt = await next(e)
    await reviewBegins($, prompt.text, threshold)
    return withReviewInputs($, prompt, e)
  })

  // A compaction the mod does not answer itself, the person's and the engine's as much as its own,
  // is told what its summary opens with and passed on to the summarizer.
  on('session.compact', async ($, e, next) => {
    return (await answerCompaction($, e)) ?? next({ ...e, instructions: summarizerInstructions(e.instructions) })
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
