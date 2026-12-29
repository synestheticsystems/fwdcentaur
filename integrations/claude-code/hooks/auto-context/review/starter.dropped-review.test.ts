import { expect, test } from 'claude-code/testing'

import type { AutoContextState } from '../../../types'
import { HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'
import { REVIEW_DROPPED, reviewArgs } from '../words'

// The command of a review the mod asked for stays in the queue when its reset is dropped. As the
// review then begins, a line stands in place of its text.

test('a review the mod asked for whose reset was dropped by the person’s /handoff ahead of it is answered with one line in place of its text, which has the session do nothing for it and end the turn, and nothing follows it', OPTIONS, async ($, on) => {
  const { seen, end, typeHandoff, beginReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeHandoff()
  await end(HAND_OVER)
  const before = stored()
  const begun = await beginReview()
  expect(begun).toEqual({ text: REVIEW_DROPPED })
  expect(begun.text).toEqual(expect.stringContaining('Do nothing for it'))
  expect(begun.text).toEqual(expect.stringContaining('end this turn'))
  expect(stored()).toEqual(before)
  await end('The review is no longer due.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
})

test('a dropped review that begins while a review the person has raised is still to begin does not take that one’s mark', OPTIONS, async ($, on) => {
  const { end, typeHandoff, beginReview, reviewCommand, loadSkill, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await typeHandoff()
  await end(HAND_OVER)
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

for (const ahead of ['a turn that was cut off', 'no turn'] as const) {
  test(`a review the mod asked for, with ${ahead} ahead of it, that begins while one the person has raised is still to begin is answered with that line, and theirs keeps its mark and drops the reset`, OPTIONS, async ($, on) => {
    const { seen, end, beginReview, reviewCommand, loadSkill, stored } = await session($, on, { tokens: 512_000 })
    await end('ok')
    if (ahead === 'a turn that was cut off') {
      await end('', 'aborted')
    }
    await reviewCommand({ kind: 'sdk' })
    expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
    expect(stored()).toEqual(expect.objectContaining({ review: 'raised' }))
    expect(await loadSkill()).toEqual({ text: "the skill's text" })
    await end(HAND_OVER)
    expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [], prompts: [] })
  })
}

test('once a review the mod asked for has begun and was cut off, a second command with the same words is answered with that line', OPTIONS, async ($, on) => {
  const { end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  expect((await beginReview()).text).toEqual(expect.stringContaining("the skill's text"))
  await end('', 'aborted')
  expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
})

test('a review the mod asked for that begins after the agent’s own was cut off with the hand-over for its last answer is answered with that line, and the reset follows that hand-over', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, agentBeginsReview, beginReview } = await session($, on, engine)
  await end('ok')
  await agentBeginsReview(520_000)
  await end(HAND_OVER, 'aborted')
  engine.since = [{ role: 'assistant', text: HAND_OVER, toolUses: [] }]
  expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
  await end('The review is no longer due.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

for (const [handOver, answer] of [
  ['no hand-over', 'The review is no longer due.'],
  ['the hand-over', HAND_OVER],
] as const) {
  test(`a second review asked for by an earlier build of the mod, which gave its requests no id, is answered with that line, and the turn’s end that brings ${handOver} is followed by ${answer === HAND_OVER ? 'the reset' : 'the second review again, and by no compaction'}`, OPTIONS, async ($, on) => {
    const { seen, end, loadSkill, stored } = await session($, on, { tokens: 613_000, stored: { phase: 'reviewing', askedAt: 512_000, attempt: 2, askedAfter: 'the-newest-row' } })
    expect(await loadSkill(reviewArgs(512_000, 500_000, true))).toEqual({ text: REVIEW_DROPPED })
    await end(answer)
    expect(seen.compactions.length).toBe(answer === HAND_OVER ? 1 : 0)
    if (answer !== HAND_OVER) {
      expect(stored()).toEqual(expect.objectContaining({ phase: 'reviewing', attempt: 2, request: expect.any(String) }))
    }
  })
}

test('a dropped review of the mod’s that begins, at the size in its words, while the mod waits for the agent’s own review that was cut off is answered with that line', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { end, batch, typeHandoff, agentBeginsReview, beginReview, stored } = await session($, on, engine)
  await end('ok')
  await typeHandoff()
  await end(HAND_OVER)
  engine.tokens = 40_000
  await end('ok')
  await batch(503_000)
  await agentBeginsReview(512_000)
  await end('', 'aborted')
  const before = stored()
  expect(before).toEqual(expect.objectContaining({ phase: 'reviewing', askedAt: 512_000 }))
  expect(await beginReview()).toEqual({ text: REVIEW_DROPPED })
  expect(stored()).toEqual(before)
})

/** What the state holds while the mod waits for the review it asked for. */
const WAITS_FOR_ITS_REVIEW: AutoContextState = { phase: 'reviewing', askedAt: 512_000, attempt: 1, request: 'the-request' }

test('a review the mod asked for is known by the size it was asked at though the threshold has been changed since', { options: { autoContext: true, autoContextThreshold: 300_000 } }, async ($, on) => {
  const { loadSkill, stored } = await session($, on, { tokens: 512_000, stored: WAITS_FOR_ITS_REVIEW })
  expect((await loadSkill(reviewArgs(512_000, 500_000, false))).text).toEqual(expect.stringContaining("the skill's text"))
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 512_000, attempt: 1, review: 'mod' })
})
