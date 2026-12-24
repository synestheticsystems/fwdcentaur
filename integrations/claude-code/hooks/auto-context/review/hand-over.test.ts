import { expect, test } from 'claude-code/testing'

import { HAND_OVER, HAND_OVER_WITH_WORKING_KNOWLEDGE, OPTIONS, session } from '../testing/session'
import type { Engine } from '../testing/session'

test('a hand-over the review wrote before its turn went on with input queued meanwhile is followed by the reset, with no second review', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, rowReads, end, beginReview } = await session($, on, engine)
  await end('ok')
  engine.since = [
    { role: 'assistant', text: HAND_OVER_WITH_WORKING_KNOWLEDGE, toolUses: [] },
    { role: 'user', text: "a subagent's report, queued while the review ran", toolUses: [] },
    { role: 'assistant', text: 'The report is read and answered.', toolUses: [] },
  ]
  await beginReview()
  await end('The report is read and answered.')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions.length).toBe(1)
  expect(seen.compactions[0]?.startsWith('Open the summary with what the work is for')).toBe(true)
  expect(seen.prompts.length).toBe(1)
  expect(rowReads).toEqual([JSON.stringify({ last: 1 }), JSON.stringify({ after: 'the-newest-row' })])
})

test('a turn that ran ahead of the review and wrote no hand-over is not taken for the review', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  engine.since = [{ role: 'assistant', text: 'A background agent reported.', toolUses: [] }]
  await end('A background agent reported.')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions).toEqual([])
})

/** The ways the read of the conversation's newest row comes to nothing as a review is asked for, each with the reason the mod then gives. */
const NEWEST_ROW_UNREAD = [
  ['refused', 'is refused', 'the conversation is being swapped'],
  ['throws', 'throws', 'the transcript is locked'],
  ['empty', 'answers no row', 'the session answered no row with an id'],
] as const

for (const [newestRow, comesToNothing, why] of NEWEST_ROW_UNREAD) {
  test(`when the read of the conversation's newest row ${comesToNothing} as the review is asked for, the mod says so with the reason, and a review whose turn ends in other words is asked for again in words that claim nothing of it`, OPTIONS, async ($, on) => {
    const engine: Engine = { tokens: 512_000, newestRow }
    const { seen, toasts, end, beginReview } = await session($, on, engine)
    await end('ok')
    expect(toasts.some(t => t.includes("the conversation's newest row could not be read (") && t.includes(`${why})`))).toBe(true)
    // The review wrote its hand-over and went on: with no row to read on from, the mod cannot find it.
    engine.since = [{ role: 'assistant', text: HAND_OVER, toolUses: [] }]
    await beginReview()
    await end('The report is read and answered.')
    expect(seen.reviews.length).toBe(2)
    expect(seen.reviews[1]).toBe(seen.reviews[0])
    expect(toasts.some(t => t.includes('could not be read (no row to read on from was kept when the review was asked for); running /fwd:auto-context once more'))).toBe(true)
    expect(toasts.some(t => t.includes('no hand-over came of the review asked for'))).toBe(false)
  })
}

test('when what the session wrote since the review cannot be read, the mod says that it could not look, and asks again in words that claim nothing of the review', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000, denyRows: true })
  await end('ok')
  await beginReview()
  await end('The report is read and answered.')
  expect(toasts.some(t => t.includes('could not be read (no row the-newest-row); running /fwd:auto-context once more'))).toBe(true)
  expect(toasts.some(t => t.includes('no hand-over came of the review asked for'))).toBe(false)
  expect(seen.reviews.length).toBe(2)
  expect(seen.reviews[1]).toBe(seen.reviews[0])
  await beginReview()
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(seen.compactions[0]?.startsWith('Open the summary with what the work is for')).toBe(true)
})

test('after two reviews whose turns could not be looked through, the mod compacts without a hand-over and says that it could not look', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000, denyRows: true })
  await end('ok')
  await beginReview()
  await end('The report is read and answered.')
  await beginReview()
  await end('Another report is read and answered.')
  expect(seen.compactions.length).toBe(1)
  expect(toasts.some(t => t.includes('no hand-over was found after 2 reviews') && t.includes('could not be read (no row the-newest-row); compacting without one'))).toBe(true)
  expect(toasts.some(t => t.includes('reviews ended without a hand-over'))).toBe(false)
})
