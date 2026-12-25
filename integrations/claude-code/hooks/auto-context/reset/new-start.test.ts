import { expect, test } from 'claude-code/testing'

import { compact, say } from '../testing/raised-compaction'
import { A_MOMENT, A_WAITING_SESSION_ENDS_ITS_TURN, HAND_OVER, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'
import type { PersonsOrigin } from '../testing/session'

test('the words that start a session again tell one whose work all waits on the person to say so and end its turn', OPTIONS, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER)
  expect(seen.prompts[0]).toEndWith(A_WAITING_SESSION_ENDS_ITS_TURN)
})

/** Each way a prompt of the person's own enters: the terminal, Remote Control, the desktop app and a ping from Slack. */
const ENTERS_BY: readonly PersonsOrigin[] = ['composer', 'bridge', 'sdk', 'slack-ping']

for (const kind of ENTERS_BY) {
  test(`what the person typed while the compaction ran enters once it is over, and is followed by no new start: entered by ${kind}`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 512_000, compactWaits: 1_000 }
    const { seen, end, turnEnds, type, clock } = await session($, on, engine)
    await end('ok')
    await turnEnds(HAND_OVER)
    await clock.advance(1_000)
    expect(seen.compactions.length).toBe(1)
    await type('And what was the login code?', kind)
    await clock.advance(2 * A_MOMENT)
    expect(seen.prompts).toEqual([])
    engine.tokens = 30_000
    await end('The login code is 4411.')
    expect(seen.prompts).toEqual([])
  })
}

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
  const engine: EngineBehavior = { tokens: 512_000, compactWaits: 1_000 }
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
  const engine: EngineBehavior = { tokens: 512_000, compactionAnsweredElsewhere: true }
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

test("another session's message that enters once the compaction is over does not hold the new start back", OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await $.prompt.submit({ text: 'Another session reports.', wait: false, origin: { kind: 'peer' } })
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts.length).toBe(1)
})

test("another session's message queued while the compaction ran begins the turn after it, and the new start comes once that turn has ended with an answer", OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, compactWaits: 1_000 }
  const { seen, end, turnStarts, turnEnds, clock } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  // The message enters as soon as the compaction is over, and its turn begins before the mod has
  // heard that its /compact made the reset: the write that settles it is answered 500 ms later.
  engine.nextWriteAnsweredAfter = 500
  await clock.advance(1_000)
  expect(seen.compactions.length).toBe(1)
  const entered = await $.prompt.submit({ text: 'Another session reports.', wait: false, origin: { kind: 'peer' } })
  expect(entered.text).toBe('Another session reports.')
  await turnStarts()
  await clock.advance(500 + 2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
  engine.tokens = 30_000
  await end('Noted what the other session reports.')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
})

test("a subagent's own compaction, after the person has written, does not bring back the start their message took the place of", OPTIONS, async ($, on) => {
  const { seen, end, turnEnds, type, clock } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await type('And what was the login code?')
  await compact($, [say('user', 'its task')], { agentId: 'a1', instructions: seen.compactions[0] })
  await clock.advance(2 * A_MOMENT)
  expect(seen.prompts).toEqual([])
})

test('a new start still owed when the person writes into the turn that runs is left out', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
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

test('a turn cut off while a new start is still owed is followed by no start', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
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

test('a new start still owed comes after a turn that died on an error', OPTIONS, async ($, on) => {
  const { seen, end, turnStarts, turnEnds, notify } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  await end('', 'error')
  expect(seen.prompts.length).toBe(1)
})

test("a turn that is cut off is followed by no start even where what its end leads to could not be decided", OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { seen, end, turnStarts, turnEnds, notify } = await session($, on, engine)
  await end('ok')
  await turnEnds(HAND_OVER)
  await notify()
  await turnStarts()
  engine.sizeFails = true
  await end('', 'aborted')
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [] })
})

test('a start is not owed where a turn was cut off before the mod had heard that its /compact made the reset', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000, compactWaits: 1_000 }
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

test('the review the mod asks for next overtakes a new start still owed from the reset before', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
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
  const engine: EngineBehavior = { tokens: 512_000 }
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
  const engine: EngineBehavior = { tokens: 512_000 }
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
  const engine: EngineBehavior = { tokens: 512_000, compactFails: true }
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
