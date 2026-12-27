import { expect, test } from 'claude-code/testing'

import { compactByHand, summarizer } from '../testing/raised-compaction'
import { HAND_OVER, OPTIONS, session } from '../testing/session'

// What a compaction that goes to the summarizer tells it. One that the mod answers by itself is in
// kept.test.ts, and what one by another hand ends is in answer.another-hand.test.ts.

test('a compaction the person starts is told what the summary opens with, after the words typed with it', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compactByHand($, 'stress the parser work')
  expect(told[0]?.slice(0, 66)).toBe('stress the parser work\n\nOpen the summary with what the work is for')
})

test('a compaction started with no words of its own is told what the summary opens with', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compactByHand($)
  expect(told[0]?.slice(0, 42)).toBe('Open the summary with what the work is for')
})

test("the mod's own compaction is not told twice", OPTIONS, async ($, on) => {
  const { seen, summarized, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(summarized).toEqual([seen.compactions[0]])
})

test("the mod's own compaction is known for it where another mod has added words to it: the reset goes on to its new start, and the summarizer is told those words too", OPTIONS, async ($, on) => {
  const { seen, summarized, end } = await session($, on, { tokens: 512_000, compactionWordsAdded: 'Name the branch.' })
  await end('ok')
  await end(HAND_OVER)
  expect(summarized).toEqual([`${seen.compactions[0]}\n\nName the branch.`])
  expect(seen.prompts.length).toBe(1)
})
