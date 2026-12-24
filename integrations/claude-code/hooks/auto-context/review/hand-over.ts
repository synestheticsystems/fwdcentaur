import type { EngineInterface, SessionMessage } from 'claude-code'

/** The last line of the hand-over a review prints; the skill fixes its form. */
const RECORD_REVIEWED = /^Record reviewed at \d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?Z\s*$/m

/** What a look for a review's hand-over came to: one found, none in what was looked through, or why the mod could not look. */
export type HandOverSearch = 'found' | 'none' | { unread: string }

/** Whether a text is a hand-over that a review finished: it holds the review's last line. */
export function isReviewedHandOver(text: string): boolean {
  return RECORD_REVIEWED.test(text)
}

/** Whether a message is a hand-over that a review finished, in the session's own words. */
export function carriesHandOver(message: SessionMessage): boolean {
  return message.role === 'assistant' && isReviewedHandOver(message.text)
}

/**
 * The id of the conversation's newest row, which a later read reads on from, or why it could not
 * be read. The session can answer more rows than asked for, so as not to part a tool's call from
 * its result: the last is the newest.
 */
export async function newestRow($: EngineInterface): Promise<{ row: string } | { unread: string }> {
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
 * Looks for a reviewed hand-over in what the session has written since the row a review was asked
 * after. A hand-over is not always its turn's last answer: input queued while the review ran is
 * taken up as the hand-over's response ends, and the turn goes on with it. Without that row, or
 * when the read is refused or fails, the mod could not look, which is not the same as none written:
 * the answer says which, with the reason.
 */
export async function handOverSince($: EngineInterface, row: string | undefined): Promise<HandOverSearch> {
  if (row === undefined) {
    return { unread: 'no row to read on from was kept when the review was asked for' }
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
