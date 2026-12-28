import { expect, test } from 'claude-code/testing'

import { HAND_OVER, OPTIONS, session } from '../testing/session'
import { REVIEW_DROPPED } from '../words'

// Another mod can answer the command this mod runs with a skill of its own, which is then handed the
// words the mod asked with. The same cases with the plugin's own skill are in request.test.ts and
// starter.test.ts.

/** A skill of another mod's that runs a review. */
const ANOTHER_REVIEW = 'another-mod:short-review'

/** A skill of another plugin's that runs none. */
const NO_REVIEW = 'another-plugin:commit'

test('a review that another skill answers with the words the mod asked with, and that ends with no hand-over, is asked for once more at once', OPTIONS, async ($, on) => {
  const { seen, end, beginReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview(ANOTHER_REVIEW)
  expect(stored()).toEqual({ phase: 'reviewing', askedAt: 512_000, attempt: 1, askedAfter: 'the-newest-row', review: 'mod' })
  await end('Where the work stands: fourteen of twenty.')
  expect(seen.reviews.length).toBe(2)
  expect(seen.reviews[1]).toEqual(expect.stringContaining('ended without its hand-over: do the review now'))
  expect(seen.compactions).toEqual([])
})

test('such a review that ends with its hand-over is followed by the reset and the new start', OPTIONS, async ($, on) => {
  const { seen, end, beginReview, stored } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview(ANOTHER_REVIEW)
  expect(stored()).toEqual(expect.objectContaining({ review: 'mod' }))
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

// Another mod can answer the /fwd:auto-context itself with a line, and queue its own skill behind the
// turns that other input begins: at the command, where nothing is expanded, or at the expansion, where
// its line stands in place of the skill's text and carries none of the words.
for (const answersAt of ['the command', 'the expansion'] as const) {
  test(`where another mod answers the mod’s /fwd:auto-context at ${answersAt} with a line and its own skill has its turn only after two others, that skill runs the review the mod waits for, and its hand-over is followed by one reset`, OPTIONS, async ($, on) => {
    const { seen, end, loadSkill, beginReview } = await session($, on, { tokens: 512_000 })
    await end('ok')
    if (answersAt === 'the expansion') {
      await loadSkill()
    }
    await end('A background agent reported.')
    await end('An answer to the person.')
    expect((await beginReview(ANOTHER_REVIEW)).text).toEqual(expect.stringContaining("the skill's text"))
    await end(HAND_OVER)
    expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  })

  test(`where another mod answers the mod’s /fwd:auto-context at ${answersAt} with a line and a turn writes the hand-over before its own skill has its turn, one reset follows that hand-over, and the skill is answered with the line of a dropped review`, OPTIONS, async ($, on) => {
    const { seen, end, turnEnds, loadSkill, beginReview } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
    await end('ok')
    if (answersAt === 'the expansion') {
      await loadSkill()
    }
    await end('A background agent reported.')
    await turnEnds(HAND_OVER)
    expect(await beginReview(ANOTHER_REVIEW)).toEqual({ text: REVIEW_DROPPED })
    await end('The review is no longer due.')
    expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  })
}

test('where another skill answers both reviews the mod asked for and neither ends with a hand-over, the reset runs without one, and no third review is asked for', OPTIONS, async ($, on) => {
  const { seen, end, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview(ANOTHER_REVIEW)
  await end('Where the work stands: fourteen of twenty.')
  await beginReview(ANOTHER_REVIEW)
  await end('Still where it stood.')
  expect(seen).toEqual({ reviews: [expect.any(String), expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  expect(seen.compactions[0]?.startsWith('A record review was asked for twice and no hand-over from either was found')).toBe(true)
})

test('another skill that is loaded without those words is taken for no review', OPTIONS, async ($, on) => {
  const { seen, end, loadSkill, beginReview } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await loadSkill('the parser work', NO_REVIEW)
  await end('A turn that ran ahead of the review.')
  expect(seen.reviews.length).toBe(1)
  await beginReview(ANOTHER_REVIEW)
  await end('Where the work stands: fourteen of twenty.')
  expect(seen.reviews.length).toBe(2)
})

test("another skill that is loaded between the person's /fwd:auto-context and its review is not taken for that review", OPTIONS, async ($, on) => {
  const { batch, loadSkill, reviewCommand, stored } = await session($, on, { tokens: 490_000 })
  await reviewCommand({ kind: 'sdk' })
  await loadSkill(undefined, NO_REVIEW)
  expect(stored()).toEqual({ phase: 'watching', review: 'raised' })
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  await loadSkill()
  expect(stored()).toEqual(expect.objectContaining({ review: 'person' }))
  expect(await batch(560_000)).toEqual({})
})

test("a subagent's load of any skill is taken for no review", OPTIONS, async ($, on) => {
  const { seen, end, batch, loadSkill } = await session($, on, { tokens: 400_000 })
  const subagentLoadsEach = async () => {
    for (const skill of ['fwd:auto-context', 'fwd:handoff', ANOTHER_REVIEW, NO_REVIEW]) {
      await loadSkill(undefined, skill)
      expect(await batch(450_000, 'a1', { tool_name: 'Skill', tool_input: { skill } })).toEqual({})
    }
  }
  await subagentLoadsEach()
  // The main turn's size controls are on, as they are where no review runs.
  expect((await batch(503_000)).additionalContext?.length).toBe(1)
  await end('ok')
  expect(seen.reviews.length).toBe(1)
  // Nor is one the review that the mod has asked for and that is still to come.
  await subagentLoadsEach()
  await end('A turn that ran ahead of the review.')
  expect(seen.reviews.length).toBe(1)
  expect(seen.compactions).toEqual([])
})
