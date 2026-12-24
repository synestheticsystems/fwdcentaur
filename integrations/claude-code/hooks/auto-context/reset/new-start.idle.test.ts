import { expect, test } from 'claude-code/testing'

import { A_MOMENT, HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/session'

test('a start owed just after a look comes two moments on, at the second look that finds the session idle, when no prompt of the person’s own has entered by then', OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  await clock.advance(2 * A_MOMENT - 1)
  expect(seen.prompts).toEqual([])
  await clock.advance(1)
  expect(seen.prompts.length).toBe(1)
})

test('a start owed just before a look comes a whole moment on, at the look after it, and not at the first', OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await clock.advance(A_MOMENT - 1)
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  // The look that comes 1 ms after the compaction is the first to find the session idle.
  await clock.advance(A_MOMENT)
  expect(seen.prompts).toEqual([])
  await clock.advance(1)
  expect(seen.prompts.length).toBe(1)
})

test('a new start is not sent in behind a turn that runs: it comes once that turn has ended and the session has stood idle from one look to the next', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
  engine.tokens = 30_000
  await turnEnds('The background check passed.')
  await clock.advance(2 * A_MOMENT - 1)
  expect(seen.prompts).toEqual([])
  await clock.advance(1)
  expect(seen.prompts.length).toBe(1)
})

test('a turn that starts and ends between two looks begins the moment anew: the look after it brings no start, though the look before found the session idle', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  // This look finds the session idle with the start that is owed.
  await clock.advance(A_MOMENT)
  await clock.advance(100)
  await notify()
  await turnStarts()
  await clock.advance(1_300)
  engine.tokens = 30_000
  await turnEnds('The background check passed.')
  // The next look comes 100 ms after that turn's end.
  await clock.advance(100)
  expect(seen.prompts).toEqual([])
  await clock.advance(A_MOMENT - 1)
  expect(seen.prompts).toEqual([])
  await clock.advance(1)
  expect(seen.prompts.length).toBe(1)
})

test('a start that comes to be owed while the session already stands idle waits a moment of its own: a look from before it was owed does not count', OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, clock } = await session($, on, { tokens: 512_000, compactWaits: 2_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  // One look falls while the /compact runs, with the session idle and no start owed yet.
  await clock.advance(2_000)
  expect(seen.compactions.length).toBe(1)
  // The first look with the start owed comes 1,000 ms after the compaction.
  await clock.advance(1_000)
  expect(seen.prompts).toEqual([])
  await clock.advance(A_MOMENT - 1)
  expect(seen.prompts).toEqual([])
  await clock.advance(1)
  expect(seen.prompts.length).toBe(1)
})

test("a look that falls while a turn's end is still being decided brings no start, though the look before found the session idle: the /compact that end queues comes first, and the start it owes after it", OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  // This look finds the session idle with the start that is owed.
  await clock.advance(A_MOMENT)
  await notify()
  await turnStarts()
  // The turn ends 100 ms before the next look, and the size its end reads, which shows the
  // context as large as before, takes longer to come than two looks are apart.
  await clock.advance(A_MOMENT - 100)
  engine.tokens = 512_000
  engine.sizeWaits = 3 * A_MOMENT
  const ending = turnEnds('The background check passed.')
  await clock.settle()
  engine.sizeWaits = undefined
  await clock.advance(3 * A_MOMENT)
  await ending
  expect(seen.prompts).toEqual([])
  expect(seen.compactions.length).toBe(2)
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test('a new start still owed comes after a turn whose end could not be decided, once the session has stood idle', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  engine.sizeFails = true
  await end('The background check passed.')
  expect(seen.prompts.length).toBe(1)
})

test("a subagent's turn that runs when the new start comes due does not hold it back", OPTIONS, async ($, on) => {
  const { seen, end, turnStarts, turnEnds, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnStarts('a1')
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test('the clock begins with the session, and not only once the hooks beneath the mod have answered its start', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, sessionStartWaits: 60 * A_MOMENT }
  const { seen, end, turnEnds, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})
