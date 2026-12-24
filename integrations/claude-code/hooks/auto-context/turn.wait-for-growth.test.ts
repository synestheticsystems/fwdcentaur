import { expect, test } from 'claude-code/testing'

import { HAND_OVER, OPTIONS, session } from './testing/session'
import type { EngineBehavior } from './testing/session'

// After a review or a handoff that was left to the person, and after what else it steps back from,
// the mod waits for the context to grow by 100,000 tokens. What it steps back from is in the tests
// of each; how long the wait stands is here.

test('the wait that begins below the threshold stands above it: after a /handoff at 490,000 tokens no turn is told to end and no review is asked for until 590,000', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 490_000 }
  const { seen, end, batch, typeHandoff } = await session($, on, engine)
  await typeHandoff()
  await end(HAND_OVER)
  engine.tokens = 495_000
  await end('ok')
  expect(await batch(501_000)).toEqual({})
  await end('ok')
  expect(await batch(589_000)).toEqual({})
  await end('ok')
  expect(seen.reviews).toEqual([])
  engine.tokens = 590_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a wait that would be over below the threshold asks for nothing there', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 300_000 }
  const { seen, end, batch, typeReview } = await session($, on, engine)
  await typeReview()
  await end(HAND_OVER)
  expect(await batch(499_999)).toEqual({})
  await end('ok')
  expect(seen.reviews).toEqual([])
  expect((await batch(500_000)).additionalContext?.length).toBe(1)
})

for (const [readAt, reads] of [
  ['as a turn ends', 'end'],
  ['in a batch of tool calls', 'batch'],
] as const) {
  test(`the wait is over once a size read ${readAt} is below the one at which the mod stepped back: the review is due at the threshold again`, OPTIONS, async ($, on) => {
    const engine: EngineBehavior = { tokens: 560_000 }
    const { seen, end, batch, typeReview, stored } = await session($, on, engine)
    await typeReview()
    await end(HAND_OVER)
    expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 560_000 })
    engine.tokens = 380_000
    if (reads === 'batch') {
      expect(await batch(380_000)).toEqual({})
    } else {
      await end('ok')
    }
    expect(stored()).toEqual({ phase: 'watching' })
    expect((await batch(505_000)).additionalContext?.length).toBe(1)
    await end('ok')
    expect(seen.reviews.length).toBe(1)
  })
}

for (const review of ['a /handoff', 'a review that was cut off'] as const) {
  test(`where a small rewind ends the wait after ${review} far past the threshold, the running turn is told to end at the next look, and is ended only 50,000 tokens past the size that ended the wait`, OPTIONS, async ($, on) => {
    const { end, batch, typeHandoff, beginReview, stored } = await session($, on, { tokens: 560_000 })
    if (review === 'a /handoff') {
      await typeHandoff()
      await end(HAND_OVER)
    } else {
      await end('ok')
      await beginReview()
      await end('', 'aborted')
    }
    expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 560_000 })
    expect(await batch(555_000)).toEqual({})
    const told = await batch(556_000)
    expect(told.preventContinuation).toBeUndefined()
    expect(told.additionalContext).toEqual([expect.stringContaining('At 605k tokens the turn is ended where it stands.')])
    expect(await batch(604_999)).toEqual({})
    expect((await batch(605_000)).preventContinuation).toBe(true)
  })
}

test('where the size that ends the wait far past the threshold is read as a turn is cut off, the next running turn is told to end and not ended', OPTIONS, async ($, on) => {
  const { end, batch } = await session($, on, { tokens: 555_000, stored: { phase: 'watching', steppedBackAt: 560_000 } })
  await end('', 'aborted')
  const told = await batch(556_000)
  expect(told.preventContinuation).toBeUndefined()
  expect(told.additionalContext?.length).toBe(1)
})

test('a review of the agent’s own that ends with no hand-over while the mod waits leaves the wait as it was', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 520_000 }
  const { seen, end, typeReview, agentBeginsReview, stored } = await session($, on, engine)
  await typeReview()
  await end(HAND_OVER)
  await agentBeginsReview(540_000)
  await end('Where the work stands.')
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 520_000 })
  expect(seen.reviews).toEqual([])
})

test('with no size to read as a turn ends, the wait stands and no review is asked for', OPTIONS, async ($, on) => {
  const { seen, end, stored } = await session($, on, { tokens: undefined, stored: { phase: 'watching', steppedBackAt: 520_000 } })
  await end('ok')
  expect(stored()).toEqual({ phase: 'watching', steppedBackAt: 520_000 })
  expect(seen.reviews).toEqual([])
})

/** The reset turned on at a threshold lower than every other test's: what a person who has just lowered it runs with. */
const LOWERED = { options: { autoContext: true, autoContextThreshold: 300_000 } }

test('a session that was reset under a higher threshold takes a lowered one up: it is asked for its review at the first turn’s end past the new one', LOWERED, async ($, on) => {
  const { seen, end } = await session($, on, { tokens: 400_000, stored: { phase: 'watching' } })
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('a wait for growth is counted from where the mod stepped back, whatever the threshold is by then', LOWERED, async ($, on) => {
  const engine: EngineBehavior = { tokens: 330_000, stored: { phase: 'watching', steppedBackAt: 320_000 } }
  const { seen, end } = await session($, on, engine)
  await end('ok')
  engine.tokens = 419_999
  await end('ok')
  expect(seen.reviews).toEqual([])
  engine.tokens = 420_000
  await end('ok')
  expect(seen.reviews.length).toBe(1)
})

test('where the threshold was raised past the size at which a reset was dropped, a running turn has its room from the new threshold', { options: { autoContext: true, autoContextThreshold: 700_000 } }, async ($, on) => {
  const { batch } = await session($, on, { tokens: 690_000, stored: { phase: 'watching', roomFrom: 512_000 } })
  expect((await batch(700_000)).additionalContext?.length).toBe(1)
  expect(await batch(749_999)).toEqual({})
  expect((await batch(750_000)).preventContinuation).toBe(true)
})
