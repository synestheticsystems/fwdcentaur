import { expect, test } from 'claude-code/testing'
import type { SessionMessage } from 'claude-code'

import { HAND_OVER, HAND_OVER_WITH_WORKING_KNOWLEDGE, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/session'

test('a hand-over the review wrote before its turn went on with input queued meanwhile is followed by the reset, with no second review', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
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
  const engine: EngineBehavior = { tokens: 512_000 }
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
    const engine: EngineBehavior = { tokens: 512_000, newestRow }
    const { seen, toasts, end, beginReview } = await session($, on, engine)
    await end('ok')
    expect(toasts.some(t => t.includes("the conversation's newest row could not be read (") && t.includes(`${why})`))).toBe(true)
    // The review wrote its hand-over and went on: with no row to read on from, the mod cannot find it.
    engine.since = [{ role: 'assistant', text: HAND_OVER, toolUses: [] }]
    await beginReview()
    await end('The report is read and answered.')
    expect(seen.reviews.length).toBe(2)
    expect(seen.reviews[1]).toBe(seen.reviews[0])
    expect(toasts.some(t => t.includes('could not be read (no row to read on from was kept for the review); running /fwd:auto-context once more'))).toBe(true)
    expect(toasts.some(t => t.includes('no hand-over came of the review asked for'))).toBe(false)
  })
}

test('when what the session wrote since the review cannot be read, the mod says that it could not look, and asks again in words that claim nothing of the review', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000, rowsSince: 'refused' })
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
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000, rowsSince: 'refused' })
  await end('ok')
  await beginReview()
  await end('The report is read and answered.')
  await beginReview()
  await end('Another report is read and answered.')
  expect(seen.compactions.length).toBe(1)
  expect(toasts.some(t => t.includes('no hand-over was found after 2 reviews') && t.includes('could not be read (no row the-newest-row); compacting without one'))).toBe(true)
  expect(toasts.some(t => t.includes('reviews ended without a hand-over'))).toBe(false)
})

/** What an agent wrote that ran the review itself: the hand-over, and then the answer to a report that came meanwhile. */
const WENT_ON: SessionMessage[] = [
  { role: 'assistant', text: HAND_OVER, toolUses: [] },
  { role: 'user', text: "a subagent's report, queued while the review ran", toolUses: [] },
  { role: 'assistant', text: 'The report is read and answered.', toolUses: [] },
]

test('a hand-over the agent wrote in a turn that was told to end, before that turn went on with other input, is followed by the reset, with no second review', OPTIONS, async ($, on) => {
  const { seen, rowReads, end, batch, agentBeginsReview } = await session($, on, { tokens: 400_000, since: WENT_ON })
  await batch(503_000)
  await agentBeginsReview(520_000)
  await end('The report is read and answered.')
  expect(seen).toEqual({ reviews: [], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  expect(rowReads).toEqual([JSON.stringify({ last: 1 }), JSON.stringify({ after: 'the-newest-row' })])
})

test('such a hand-over in a turn that was not told to end is left alone, and the mod waits before it asks', OPTIONS, async ($, on) => {
  const { seen, end, agentBeginsReview, stored } = await session($, on, { tokens: 490_000, since: WENT_ON })
  await agentBeginsReview(505_000)
  await end('The report is read and answered.')
  expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 505_000 })
})

test('a review the agent ran that wrote no hand-over is followed by the one the mod asks for', OPTIONS, async ($, on) => {
  const { seen, toasts, end, batch, agentBeginsReview } = await session($, on, { tokens: 400_000, since: [{ role: 'assistant', text: 'Where the work stands.', toolUses: [] }] })
  await batch(503_000)
  await agentBeginsReview(520_000)
  await end('Where the work stands.')
  expect(seen.reviews.length).toBe(1)
  expect(toasts).toEqual([expect.stringContaining('the context is at 520k tokens; running /fwd:auto-context')])
})

test('when what the agent wrote since it began its review cannot be read, the mod says so with the reason as it asks for a review', OPTIONS, async ($, on) => {
  const { seen, toasts, end, batch, agentBeginsReview } = await session($, on, { tokens: 400_000, rowsSince: 'refused' })
  await batch(503_000)
  await agentBeginsReview(520_000)
  await end('The report is read and answered.')
  expect(seen.reviews.length).toBe(1)
  expect(toasts).toEqual([expect.stringContaining('could not be read (no row the-newest-row); running /fwd:auto-context once more')])
})

test('when the read of what the session wrote since the review throws, the mod says that it could not look, with the reason, and asks again', OPTIONS, async ($, on) => {
  const { seen, toasts, end, beginReview } = await session($, on, { tokens: 512_000, rowsSince: 'throws' })
  await end('ok')
  await beginReview()
  await end('The report is read and answered.')
  expect(toasts.at(-1)).toEqual(expect.stringMatching(/could not be read \(.*the transcript is locked.*\); running \/fwd:auto-context once more/))
  expect(seen.reviews.length).toBe(2)
})

test('a hand-over whose last line gives the time to the second is known', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER.replace('T21:40Z', 'T21:40:07Z'))
  expect(seen.compactions.length).toBe(1)
})

/** Answers that hold the last line of a hand-over and are none. */
const NO_HAND_OVERS = [
  ['a sentence that quotes the last line of a hand-over', 'The one before ends with: Record reviewed at 2026-11-03T21:40Z'],
  ['a hand-over shown as an example in a code block', `It looks so:\n\n\`\`\`\n${HAND_OVER}\n\`\`\`\n\nShall I write it so?`],
] as const

for (const [what, answer] of NO_HAND_OVERS) {
  test(`${what} makes none of the answer it stands in`, OPTIONS, async ($, on) => {
    const { seen, end } = await session($, on, { tokens: 512_000 })
    await end('ok')
    await end(answer)
    expect(seen.compactions).toEqual([])
  })
}

test('a hand-over with blank lines after its last line is known', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(`${HAND_OVER}\n\n`)
  expect(seen.compactions.length).toBe(1)
})
