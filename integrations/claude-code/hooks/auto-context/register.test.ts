import { expect, test } from 'claude-code/testing'
import type { Engine as TestEngine } from 'claude-code/testing'
import type { On } from 'claude-code'

import { compact, keptHandOver, say, summarizer } from './testing/conversation'
import { HAND_OVER, HAND_OVER_WITH_WORKING_KNOWLEDGE, OPTIONS, session } from './testing/session'

/** Takes a session past the threshold and through all that the mod acts on, and answers what came of it. */
async function pastTheThreshold($: TestEngine, on: On) {
  const { seen, toasts, end, batch, stored } = await session($, on, { tokens: 400_000 })
  const told = await batch(503_000)
  const ended = await batch(560_000)
  await end('')
  await end(HAND_OVER)
  return { seen, toasts, told, ended, stored: stored() }
}

/** Compacts a conversation that ends with a hand-over, and answers what the summarizer was told, what stood afterwards, and what the hooks that follow were handed. */
async function compactedAfterAHandOver($: TestEngine, on: On) {
  const handed: unknown[] = []
  on('classic.SessionStart', (_, e) => {
    handed.push(e)
    return {}
  })
  const told = summarizer(on)
  const stood = await compact($, [say('user', 'hi'), keptHandOver('row-7')], { instructions: 'stress the parser work' })
  await $.classic.SessionStart({ source: 'compact' })
  return { told, stood, handed }
}

/** The ways the reset is off: by the person's word, and where nobody has said anything. */
const TURNED_OFF = [
  ['turned off', { options: { autoContext: false, autoContextThreshold: 500_000 } }],
  ['left at its default', { options: { autoContextThreshold: 500_000 } }],
] as const

for (const [how, options] of TURNED_OFF) {
  test(`with the reset ${how}, a session past the threshold is asked for nothing, told nothing, ended nowhere`, options, async ($, on) => {
    const { seen, toasts, told, ended, stored } = await pastTheThreshold($, on)
    expect(seen).toEqual({ reviews: [], compactions: [], prompts: [] })
    expect(toasts).toEqual([])
    expect(told).toEqual({})
    expect(ended).toEqual({})
    expect(stored).toBeNull()
  })

  test(`with the reset ${how}, a compaction is passed on as it came, and the hooks after it are told nothing`, options, async ($, on) => {
    const { told, stood, handed } = await compactedAfterAHandOver($, on)
    expect(told).toEqual(['stress the parser work'])
    expect(stood.map(message => message.text)).toEqual(['the summary'])
    expect(handed[0]).not.toHaveProperty('auto_context_kept_row')
  })
}

test('with the reset turned on, the same session is told to end, ended, reviewed, compacted and started again', OPTIONS, async ($, on) => {
  const { seen, toasts, told, ended } = await pastTheThreshold($, on)
  expect(told.additionalContext?.length).toBe(1)
  expect(ended.preventContinuation).toBe(true)
  expect(seen).toEqual({ reviews: [expect.any(String)], compactions: [expect.any(String)], prompts: [expect.any(String)] })
  expect(toasts.length).toBeGreaterThan(0)
})

test('all that the mod says as it resets a session names it auto-context, and nothing calls the reset or its review a handoff', OPTIONS, async ($, on) => {
  const { seen, toasts, told, ended } = await pastTheThreshold($, on)
  const notices = toasts.map(toast => JSON.parse(toast).text as string)
  const said = [...notices, ...(told.additionalContext ?? []), ended.stopReason ?? '', ...seen.prompts]
  expect(said.length).toBe(4)
  expect(said.filter(text => !text.startsWith('auto-context: '))).toEqual([])
  expect([...said, ...seen.reviews, ...seen.compactions].filter(text => /handoff/i.test(text))).toEqual([])
})

test('with the reset turned on, the same compaction keeps the hand-over, and the hooks after it are told so', OPTIONS, async ($, on) => {
  const { told, stood, handed } = await compactedAfterAHandOver($, on)
  expect(told).toEqual([])
  expect(stood.at(-1)?.text).toBe(HAND_OVER_WITH_WORKING_KNOWLEDGE)
  expect(handed).toEqual([expect.objectContaining({ auto_context_kept_row: 'row-7' })])
})

test('the threshold that a person set is the one the mod asks at, and below it nothing is asked', { options: { autoContext: true, autoContextThreshold: 300_000 } }, async ($, on) => {
  const engine = { tokens: 299_999 }
  const { seen, end, batch } = await session($, on, engine)
  expect(await batch(299_999)).toEqual({})
  await end('ok')
  expect(seen.reviews).toEqual([])
  expect((await batch(300_000)).additionalContext?.length).toBe(1)
  await end('ok')
  expect(seen.reviews.length).toBe(1)
  expect(seen.reviews[0]).toEqual(expect.stringContaining('its threshold is 300k'))
})
