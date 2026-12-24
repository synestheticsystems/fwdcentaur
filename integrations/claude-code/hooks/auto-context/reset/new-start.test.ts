import { expect, test } from 'claude-code/testing'

import { A_MOMENT, A_WAITING_SESSION_ENDS_ITS_TURN, HAND_OVER, OPTIONS, session } from '../testing/session'
import type { Engine } from '../testing/session'

test('the words that start a session again tell one whose work all waits on the person to say so and end its turn', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(seen.prompts[0]).toEndWith(A_WAITING_SESSION_ENDS_ITS_TURN)
})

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

test('what the person typed while the compaction ran enters once it is over, and is followed by no new start', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnEnds, type, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  await type('And what was the login code?')
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
  engine.tokens = 30_000
  await end('The login code is 4411.')
  expect(seen.prompts).toEqual([])
})

test('a message the person wrote after the /compact was queued, and that was answered before the compaction began, does not hold the new start back', OPTIONS, async ($, on) => {
  const { seen, end, turnStarts, turnEnds, type, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await type('And what was the login code?')
  await turnStarts()
  await turnEnds('The login code is 4411.')
  expect(seen.compactions).toEqual([])
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test('a message typed while the compaction ran that enters before the mod has heard that its /compact made the reset is followed by no new start', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnEnds, type, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  // The write that settles the /compact lands, and its answer takes 500 ms to come back.
  engine.nextWriteAnsweredAfter = 500
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  await type('And what was the login code?')
  await clock.advance(500 + 2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('where two messages came, one answered before the compaction and one typed while it ran, no new start follows', OPTIONS, async ($, on) => {
  const { seen, end, turnStarts, turnEnds, type, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await type('And what was the login code?')
  await turnStarts()
  await turnEnds('The login code is 4411.')
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  await type('Does it still work?')
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('a compaction that another mod answers, so that this one never hears it begin, is followed by the new start, and by none where the person has written since', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactionAnsweredElsewhere: true }
  const { seen, end, turnEnds, type, clock } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  engine.tokens = 512_000
  await turnEnds('went on from the hand-over')
  expect(seen.compactions.length).toBe(2)
  await type('And what was the login code?')
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test("a background task's notice that enters before the compaction has run does not hold the new start back", OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, notify, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await clock.advance(1_000 + 2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test("a background task's notice that enters once the compaction is over does not hold the new start back", OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, notify, clock } = await session($, on, { tokens: 512_000, compactWaits: 1_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await clock.advance(1_000)
  await notify()
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test('a new start is not sent in behind a turn that runs: it comes once that turn has ended and the session has stood idle from one look to the next', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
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
  const engine: Engine = { tokens: 512_000 }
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
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  // This look finds the session idle with the start that is owed.
  await clock.advance(A_MOMENT)
  await notify()
  await turnStarts()
  // The turn ends 100 ms before the next look, and the size its end reads, which shows the
  // context as large as before, takes 200 ms to come.
  await clock.advance(A_MOMENT - 100)
  engine.tokens = 512_000
  engine.sizeWaits = 200
  const ending = turnEnds('The background check passed.')
  await clock.settle()
  await clock.advance(200)
  await ending
  engine.sizeWaits = undefined
  expect(seen.prompts).toEqual([])
  expect(seen.compactions.length).toBe(2)
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test('a new start still owed when the person writes into the turn that runs is left out', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, type, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await clock.advance(2 * A_MOMENT)
  await type('Hold on: is the login code still 4411?')
  engine.tokens = 30_000
  await end('It is.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
})

test('a turn the person stops while a new start is still owed is followed by no start', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await clock.advance(2 * A_MOMENT)
  engine.tokens = 30_000
  await end('', 'aborted')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
})

test("a turn the person stops is followed by no start even where what its end leads to could not be decided", OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  engine.sizeFails = true
  await end('', 'aborted')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
})

test('a start is not owed where the person stopped a turn before the mod had heard that its /compact made the reset', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnStarts, turnEnds, notify, stored, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  // The write that settles the /compact lands, and its answer takes 500 ms to come back.
  engine.nextWriteAnsweredAfter = 500
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  expect(stored()).toEqual({ phase: 'measuring', reviewed: true, attempt: 1 })
  await notify()
  await turnStarts()
  await turnEnds('', 'aborted')
  await clock.advance(500)
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('a new start still owed comes after a turn whose end could not be decided, once the session has stood idle', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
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

test('the review the mod asks for next overtakes a new start still owed from the reset before', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await clock.advance(2 * A_MOMENT)
  engine.tokens = 30_000
  await turnEnds('The first background check passed.')
  await notify()
  await turnStarts()
  engine.tokens = 520_000
  await end('The second check printed a very long log.')
  expect(seen.reviews.length).toBe(2)
  expect(seen.prompts).toEqual([])
})

test('a new start that a reset still owes does not come after a review the person typed, and does after one the agent ran', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, typeReview, agentBeginsReview, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnStarts()
  await typeReview()
  engine.tokens = 45_000
  await turnEnds(HAND_OVER)
  await clock.advance(2 * A_MOMENT)
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts).toEqual([])
  engine.tokens = 512_000
  await end('ok')
  await turnEnds(HAND_OVER)
  await turnStarts()
  await agentBeginsReview(45_000)
  await turnEnds(HAND_OVER)
  await clock.advance(2 * A_MOMENT)
  expect(seen.compactions.length).toBe(2)
  expect(seen.prompts.length).toBe(1)
})

test('a new start still owed when a second /compact is tried is overtaken by it: where that one leaves the context as it was, no start follows', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000 }
  const { seen, toasts, end, turnStarts, turnEnds, notify, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await clock.advance(2 * A_MOMENT)
  engine.tokens = 512_000
  engine.compactLeavesContext = true
  await end('The background check passed.')
  expect(seen.compactions.length).toBe(2)
  expect(toasts.some(t => t.includes('did not compact after 2 attempts'))).toBe(true)
  expect(seen.prompts).toEqual([])
})

test('a prompt the person submitted before the /compact was queued does not hold the new start back', OPTIONS, async ($, on) => {
  const { seen, end, beginReview, type } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await beginReview()
  await type('One more thing for the hand-over.')
  await end(HAND_OVER)
  expect(seen.prompts.length).toBe(1)
})

test('a prompt the person submitted before a second /compact was queued, and that the turn before it answered, does not hold the new start back', OPTIONS, async ($, on) => {
  const engine: Engine = { tokens: 512_000, compactFails: true }
  const { seen, end, type } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER)
  await type('And what was the login code?')
  engine.compactFails = false
  await end('The login code is 4411.')
  expect(seen.compactions.length).toBe(1)
  expect(seen.prompts.length).toBe(1)
})

test('a new start the engine refuses is said', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await session($, on, { tokens: 512_000, startRefused: 'a Stop stands' })
  await end('ok')
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(toasts.some(t => t.includes('the session was not started again (a Stop stands)'))).toBe(true)
})

test('a new start that fails is said', OPTIONS, async ($, on) => {
  const { seen, toasts, end } = await session($, on, { tokens: 512_000, startFails: true })
  await end('ok')
  await end(HAND_OVER)
  expect(seen.compactions.length).toBe(1)
  expect(toasts.some(t => t.includes('the session was not started again ('))).toBe(true)
})
