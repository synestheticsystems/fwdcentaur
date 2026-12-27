import type { EngineInterface, SessionMessage } from 'claude-code'

import { notice } from '../words'

/**
 * The last line of the hand-over a review prints; the skill fixes its form. It is the last line of the
 * message that is not blank: a line quoted in a sentence, or shown in an example with something after
 * it, makes no hand-over. The scripts read it by the same rule (`reviewed_at` in
 * skills/auto-context/scripts/transcript.jq), and hand-over.cases.ts holds both to it. The blanks are
 * written out, since `\s` is not the same set in the two languages.
 */
const RECORD_REVIEWED = /(?:^|\n)Record reviewed at \d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?Z[ \t\r\n]*$/

/** What a look for a review's hand-over came to: one found, none in what was looked through, or why the mod could not look. */
export type HandOverSearch = 'found' | 'none' | { unread: string }

/** Whether a text is a hand-over that a review finished: it ends with the review's last line. */
export function isReviewedHandOver(text: string): boolean {
  return RECORD_REVIEWED.test(text)
}

/** Whether a message is a hand-over that a review finished, in the session's own words. */
export function carriesHandOver(message: SessionMessage): boolean {
  return message.role === 'assistant' && isReviewedHandOver(message.text)
}

/**
 * The row after which a review writes its hand-over: the conversation's newest as the review is asked
 * for, or as the agent starts one. Says so where it cannot be read, and answers nothing.
 */
export async function rowBeforeReview($: EngineInterface): Promise<string | undefined> {
  const newest = await newestRow($)
  if ('row' in newest) {
    return newest.row
  }
  await notice($, `the conversation's newest row could not be read (${newest.unread}): a hand-over that this review writes before its turn goes on with other input will not be found`)
  return undefined
}

/**
 * The id of the conversation's newest row, which a later read reads on from, or why it could not
 * be read. The session can answer more rows than asked for, so as not to part a tool's call from
 * its result: the last is the newest.
 */
async function newestRow($: EngineInterface): Promise<{ row: string } | { unread: string }> {
  try {
    const rows = await $.session.messages({ last: 1 })
    if (!Array.isArray(rows)) {
      return { unread: rows.deny }
    }
    const row = rows.at(-1)?.uuid
    return row === undefined ? { unread: 'the session answered no row with an id' } : { row }
  } catch (error) {
    return { unread: String(error) }
  }
}

/**
 * Looks for a reviewed hand-over in what the session has written since the row that stood before a
 * review. A hand-over is not always its turn's last answer: input queued while the review ran is
 * taken up as the hand-over's response ends, and the turn goes on with it. Without that row, or
 * when the read is refused or fails, the mod could not look, which is not the same as none written:
 * the answer says which, with the reason.
 */
export async function handOverSince($: EngineInterface, row: string | undefined): Promise<HandOverSearch> {
  if (row === undefined) {
    return { unread: 'no row to read on from was kept for the review' }
  }
  try {
    const rows = await $.session.messages({ after: row })
    if (!Array.isArray(rows)) {
      return { unread: rows.deny }
    }
    return rows.some(carriesHandOver) ? 'found' : 'none'
  } catch (error) {
    return { unread: String(error) }
  }
}
