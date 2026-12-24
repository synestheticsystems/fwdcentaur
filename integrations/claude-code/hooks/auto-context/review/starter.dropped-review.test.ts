import { expect, test } from 'claude-code/testing'

import type { AutoContextState } from '../../../types'
import { HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/session'
import { REVIEW_DROPPED, reviewArgs } from '../words'

// The command of a review the mod asked for stays in the queue when its reset is dropped. As the
// review then begins, a line stands in place of its text.

test('a review the mod asked for whose reset was dropped, since the turn ahead of it was cut off, is answered with one line in place of its text, which has the session do nothing for it and end the turn, and nothing follows it', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, beginReview, stored } = await session($, on, engine)
  await end('ok')
  await end('', 'aborted')
  const before = stored()
  const begun = await beginReview()
  expect(begun).toEqual({ text: REVIEW_DROPPED })
  expect(begun.text).toEqual(expect.stringContaining('Do nothing for it'))
  expect(begun.text).toEqual(expect.stringContaining('end this turn'))
  expect(stored()).toEqual(before)
  await end('The review is no longer due.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})

test('a review the mod asked for whose reset was dropped by the person’s /handoff ahead of it is answered with that line too', OPTIONS, async ($, on) => {
  const { end, typeHandoff, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeHandoff()
  await end(HAND_OVER)
  expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
})

test('a dropped review that begins while a review the person has raised is still to begin does not take that one’s mark', OPTIONS, async ($, on) => {
  const { end, beginReview, reviewCommand, loadSkill, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end('', 'aborted')
  await reviewCommand({ kind: 'sdk' })
  expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
  expect(stored()).toEqual(expect.objectContaining({ review: 'raised' }))
  expect(await loadSkill()).toEqual({ text: "the skill's text" })
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
})

test('where a review that never began was asked for once more, the first of the two is answered with that line as it begins, and the second runs', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, loadSkill, beginReview, stored } = await session($, on, engine)
  await end('ok')
  engine.tokens = 613_000
  await end('a turn that ran ahead of the review')
  expect(seen.reviews.length).toBe(2)
  expect(await loadSkill(seen.reviews[0])).toEqual({ text: REVIEW_DROPPED })
  expect((await beginReview()).text).toEqual(expect.stringContaining("the skill's text"))
  expect(stored()).toEqual(expect.objectContaining({ review: 'mod' }))
})

/** What the state holds while the mod waits for the review it asked for. */
const WAITS_FOR_ITS_REVIEW: AutoContextState = { phase: 'reviewing', askedAt: 512_000, attempt: 1 }

test('a review the mod asked for is known by the size it was asked at though the threshold has been changed since', { options: { autoContext: true, autoContextThreshold: 300_000 } }, async ($, on) => {
  const { loadSkill, stored } = await session($, on, { tokens: 512_000, stored: WAITS_FOR_ITS_REVIEW })
  expect((await loadSkill(reviewArgs(512_000, 500_000, false))).text).toEqual(expect.stringContaining("the skill's text"))
  expect(stored()).toEqual({ ...WAITS_FOR_ITS_REVIEW, review: 'mod' })
})
