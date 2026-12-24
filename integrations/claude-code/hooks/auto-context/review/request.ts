import type { EngineInterface } from 'claude-code'

import { dropNewStart } from '../reset/new-start'
import { changeStored, moveTo, waitingForGrowth } from '../state'
import { notice, reviewArgs, thousands } from '../words'
import { newestRow } from './hand-over'
import type { HandOverSearch } from './hand-over'
import { isLeftToThePerson } from './starter'

/**
 * Runs the review's command once this hook has returned: `$.command.run` refuses a call made inside
 * a hook the turn waits on, and the command waits for the session to go idle in any case. `before`
 * is what the look for the hand-over of the review asked for before this one came to, when there was
 * one: the notice and the request say that it ended without a hand-over only where the mod could
 * look.
 */
export async function askForReview($: EngineInterface, tokens: number, threshold: number, attempt: number, before?: Exclude<HandOverSearch, 'found'>): Promise<void> {
  // The start an earlier reset still owes is overtaken by this one.
  dropNewStart()
  const newest = await newestRow($)
  await moveTo($, { phase: 'reviewing', askedAt: tokens, attempt, ...('row' in newest ? { askedAfter: newest.row } : {}) })
  await notice(
    $,
    before === undefined
      ? `the context is at ${thousands(tokens)} tokens; running /fwd:auto-context to review the record, then /compact`
      : before === 'none'
        ? 'no hand-over came of the review asked for; running /fwd:auto-context once more, then /compact'
        : `no hand-over is in the turn's last answer, and what the session wrote before that answer could not be read (${before.unread}); running /fwd:auto-context once more, then /compact`,
  )
  if ('unread' in newest) {
    await notice($, `the conversation's newest row could not be read (${newest.unread}): a hand-over that this review writes before its turn goes on with other input will not be found`)
  }
  $.clock.after(0, () => {
    $.command.run({ command: 'fwd:auto-context', args: reviewArgs(tokens, threshold, before === 'none') }).catch(async (error: unknown) => {
      await notice($, `/fwd:auto-context did not run (${String(error)})`)
      // Only while the state still waits for this review: a turn may have been cut off since, or the
      // review asked for once more. One of the person's, or a handoff, that runs meanwhile decides
      // at its turn's end.
      await changeStored($, held =>
        held?.phase === 'reviewing' && held.askedAt === tokens && !isLeftToThePerson(held) ? waitingForGrowth(tokens, threshold) : held,
      )
    })
  })
}
