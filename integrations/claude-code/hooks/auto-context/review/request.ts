import type { EngineInterface } from 'claude-code'

import { dropNewStart } from '../reset/new-start'
import { changeStored, moveTo, waitingForGrowth } from '../state'
import { notice, reviewArgs, thousands } from '../words'
import { rowBeforeReview } from './hand-over'
import type { HandOverSearch } from './hand-over'
import { isLeftToThePerson } from './starter'

/**
 * Runs the review's command once this hook has returned: `$.command.run` refuses a call made inside
 * a hook the turn waits on, and the command waits for the session to go idle in any case. `before`
 * is what the look for the hand-over of the review before this one came to: of one the mod asked
 * for, or of one the agent ran, which is named only where the mod could not look. The notice and the
 * request say that a review ended without a hand-over only where the mod could.
 */
export async function askForReview($: EngineInterface, tokens: number, threshold: number, attempt: number, before?: Exclude<HandOverSearch, 'found'>): Promise<void> {
  // The start an earlier reset still owes is overtaken by this one.
  dropNewStart()
  const askedAfter = await rowBeforeReview($)
  const request = crypto.randomUUID()
  await moveTo($, { phase: 'reviewing', askedAt: tokens, attempt, request, ...(askedAfter === undefined ? {} : { askedAfter }) })
  await notice(
    $,
    before === undefined
      ? `the context is at ${thousands(tokens)} tokens; running /fwd:auto-context to review the record, then /compact`
      : before === 'none'
        ? 'no hand-over came of the review asked for; running /fwd:auto-context once more, then /compact'
        : `no hand-over is in the turn's last answer, and what the session wrote before that answer could not be read (${before.unread}); running /fwd:auto-context once more, then /compact`,
  )
  $.clock.after(0, () => {
    $.command.run({ command: 'fwd:auto-context', args: reviewArgs(tokens, threshold, before === 'none') }).catch(async (error: unknown) => {
      await notice($, `/fwd:auto-context did not run (${String(error)})`)
      // Only while the state still waits for this review to begin: it may have been asked for once
      // more since. Where a turn has been cut off, the next one's end asks for it again as it is. One
      // of the person's, or a handoff, that runs meanwhile decides at its turn's end.
      await changeStored($, held =>
        held?.phase === 'reviewing' && held.request === request && held.cutOffAt === undefined && !isLeftToThePerson(held) ? waitingForGrowth(tokens) : held,
      )
    })
  })
}
