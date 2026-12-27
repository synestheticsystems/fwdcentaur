import { expect, test } from 'claude-code/testing'
import type { On, SessionMessage } from 'claude-code'

import { compact, keptHandOver, say, skill, summarizer } from '../testing/raised-compaction'
import { HAND_OVER, HAND_OVER_WITH_WORKING_KNOWLEDGE, OPTIONS, session } from '../testing/session'
import type { EngineBehavior } from '../testing/engine'

test('a compaction that follows a hand-over with working knowledge keeps a note and the hand-over, and no summarizer runs', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const stood = await compact($, [say('user', 'hi'), skill('/x/skills/fwd-lead', 'a skill body'), say('assistant', HAND_OVER_WITH_WORKING_KNOWLEDGE)])
  expect(told).toEqual([])
  expect(stood.map(message => message.role)).toEqual(['user', 'assistant'])
  expect(stood[0]?.text.startsWith('auto-context: this session was reset.')).toBe(true)
  expect(stood[0]?.text).toEqual(expect.stringContaining('load that skill again with the Skill tool'))
  expect(stood[1]?.text).toBe(HAND_OVER_WITH_WORKING_KNOWLEDGE)
})

test('a hand-over with no working knowledge leaves the compaction to the summarizer, told what the summary opens with', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const stood = await compact($, [say('user', 'hi'), say('assistant', HAND_OVER)])
  expect(told.length).toBe(1)
  expect(told[0]?.startsWith('Open the summary with what the work is for')).toBe(true)
  expect(stood.map(message => message.text)).toEqual(['the summary'])
})

/** The turn a background task's notification started between the hand-over and the compaction, each message under its row's id. */
const notificationTurn = (resultText: string): SessionMessage[] => [
  { ...say('user', '<task-notification><task-id>b1</task-id><status>completed</status></task-notification>'), handle: 'row-8' },
  { ...say('assistant', ''), toolUses: [{ tool_use_id: 'tu1', tool: 'Bash', input: { command: 'cat /tmp/b1.output' }, text: resultText }], handle: 'row-9' },
  { ...say('user', ''), toolResults: [{ tool_use_id: 'tu1', text: resultText, isError: false }], handle: 'row-10' },
  { ...say('assistant', 'The check printed its token.'), handle: 'row-11' },
]

test('what was said after the hand-over is kept after it, each message as the engine handed it in, and no summarizer runs', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const after = notificationTurn('The token is MARIGOLD-7319.')
  const stood = await compact($, [say('user', 'hi'), keptHandOver('row-7'), ...after])
  expect(told).toEqual([])
  expect(stood[0]?.text.startsWith('auto-context: this session was reset.')).toBe(true)
  expect(stood.slice(1)).toEqual([keptHandOver('row-7'), ...after])
})

test('a turn as long as the longest seen after a hand-over, 130,000 characters, is kept after it, and no summarizer runs', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const after = notificationTurn('x'.repeat(130_000))
  const stood = await compact($, [say('user', 'hi'), keptHandOver('row-7'), ...after])
  expect(told).toEqual([])
  expect(stood.slice(1)).toEqual([keptHandOver('row-7'), ...after])
})

/** What can stand after a hand-over in bulk, each past the bound by itself. */
const PAST_THE_BOUND: readonly (readonly [string, SessionMessage[]])[] = [
  ['tool output', notificationTurn('x'.repeat(160_000))],
  ['text', [say('assistant', 'x'.repeat(160_001))]],
  ['tool input', [{ ...say('assistant', ''), toolUses: [{ tool_use_id: 'tu1', tool: 'Write', input: { content: 'x'.repeat(160_000) } }] }]],
]

for (const [what, after] of PAST_THE_BOUND) {
  test(`a hand-over followed by more ${what} than the bound is left to the summarizer`, OPTIONS, async ($, on) => {
    const told = summarizer(on)
    await compact($, [say('user', 'hi'), keptHandOver('row-7'), ...after])
    expect(told).toEqual([expect.stringContaining('Open the summary with what the work is for')])
  })
}

test('a hand-over that never got its last line is left to the summarizer', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compact($, [say('user', 'hi'), say('assistant', '1. **Intentions.** Land parity first.\n\n6. **Working knowledge**, the scheduler lives in core.')])
  expect(told).toEqual([expect.stringContaining('Open the summary with what the work is for')])
})

test('a hand-over that names working knowledge only inside a sentence is left to the summarizer', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compact($, [say('user', 'hi'), say('assistant', HAND_OVER.replace('In flight: nothing.', 'In flight: the list of working knowledge.'))])
  expect(told.length).toBe(1)
})

test('a hand-over that the person pasted is not kept as the session’s own', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compact($, [say('user', HAND_OVER_WITH_WORKING_KNOWLEDGE), say('assistant', 'Read.')])
  expect(told.length).toBe(1)
})

test('a hand-over whose message also calls a tool is left to the summarizer', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const calling = { ...say('assistant', HAND_OVER_WITH_WORKING_KNOWLEDGE), toolUses: [{ tool_use_id: 'tu1', tool: 'Bash', input: { command: 'date -u' } }] }
  await compact($, [say('user', 'hi'), calling])
  expect(told).toEqual([expect.stringContaining('Open the summary with what the work is for')])
})

test("a subagent's own compaction is left to the summarizer", OPTIONS, async ($, on) => {
  const told = summarizer(on)
  await compact($, [say('user', 'hi'), say('assistant', HAND_OVER_WITH_WORKING_KNOWLEDGE)], { agentId: 'a1' })
  expect(told).toEqual([expect.stringContaining('Open the summary with what the work is for')])
})

test("the mod's own compaction keeps such a hand-over too, whatever it was to tell the summarizer", OPTIONS, async ($, on) => {
  const { seen, summarized, conversationNow, end } = await session($, on, { tokens: 512_000 })
  await end('ok')
  await end(HAND_OVER_WITH_WORKING_KNOWLEDGE)
  expect(seen.compactions.length).toBe(1)
  expect(summarized).toEqual([])
  expect(conversationNow()[1]?.text).toBe(HAND_OVER_WITH_WORKING_KNOWLEDGE)
})

test('a hand-over that an earlier reset kept is not kept again: the next compaction goes to the summarizer, told what the person typed with it', OPTIONS, async ($, on) => {
  const told = summarizer(on)
  const left = await compact($, [say('user', 'hi'), keptHandOver('row-7')])
  expect(left.at(-1)).toEqual(keptHandOver('row-7'))
  const stood = await compact($, [...left, say('user', 'go on'), say('assistant', 'Parity has landed.')], { instructions: 'stress the parser work' })
  expect(told).toEqual([expect.stringContaining('stress the parser work')])
  expect(stood.map(message => message.text)).toEqual(['the summary'])
})

test('at a second reset the hand-over written for it is kept, and not the one the first reset kept', OPTIONS, async ($, on) => {
  const second = HAND_OVER_WITH_WORKING_KNOWLEDGE.replace('Land parity first', 'Ship the array fix')
  const left = await compact($, [say('user', 'hi'), keptHandOver('row-7')])
  const stood = await compact($, [...left, say('user', 'go on'), say('assistant', second)])
  expect(stood.slice(1).map(message => message.text)).toEqual([second])
})

test('where two reviews after a reset end without a hand-over, the compaction goes to the summarizer, told so, and the hand-over of the reset before is not kept again', OPTIONS, async ($, on) => {
  const engine: EngineBehavior = { tokens: 512_000 }
  const { summarized, conversationNow, end, beginReview } = await session($, on, engine)
  await end('ok')
  await end(HAND_OVER_WITH_WORKING_KNOWLEDGE)
  expect(conversationNow().at(-1)?.text).toBe(HAND_OVER_WITH_WORKING_KNOWLEDGE)
  engine.tokens = 45_000
  await end('went on from the hand-over')
  engine.tokens = 512_000
  await end('and went on')
  await beginReview()
  await end('Where the work stands: fourteen of twenty.')
  await beginReview()
  await end('Still where it stood.')
  expect(summarized).toEqual([expect.stringContaining('A record review was asked for twice and no hand-over from either was found')])
})

/** Stands for the command hooks beneath the mod, the plugin's own `after-compaction.sh` among them, and records what each SessionStart hands them on standard input. */
function commandHooks(on: On): unknown[] {
  const handed: unknown[] = []
  on('classic.SessionStart', (_, e) => {
    handed.push(e)
    return {}
  })
  return handed
}

test('the hooks that follow a compaction that kept the hand-over are told which row was kept', OPTIONS, async ($, on) => {
  const handed = commandHooks(on)
  await compact($, [say('user', 'hi'), keptHandOver('row-7')])
  await $.classic.SessionStart({ source: 'compact' })
  expect(handed).toEqual([expect.objectContaining({ source: 'compact', auto_context_kept_row: 'row-7' })])
})

test('the row they are told of is the hand-over’s when what followed it was kept too', OPTIONS, async ($, on) => {
  const handed = commandHooks(on)
  await compact($, [say('user', 'hi'), keptHandOver('row-7'), ...notificationTurn('The token is MARIGOLD-7319.')])
  await $.classic.SessionStart({ source: 'compact' })
  expect(handed).toEqual([expect.objectContaining({ auto_context_kept_row: 'row-7' })])
})

test('they are told once: the hooks of a later compaction hear nothing of it', OPTIONS, async ($, on) => {
  const handed = commandHooks(on)
  await compact($, [say('user', 'hi'), keptHandOver('row-7')])
  await $.classic.SessionStart({ source: 'compact' })
  await $.classic.SessionStart({ source: 'compact' })
  expect(handed[1]).not.toHaveProperty('auto_context_kept_row')
})

test('a compaction left to the summarizer forgets the row an earlier one kept, and its hooks are told nothing', OPTIONS, async ($, on) => {
  const handed = commandHooks(on)
  summarizer(on)
  expect(await compact($, [say('user', 'hi'), keptHandOver('row-7')])).toContainEqual(keptHandOver('row-7'))
  await compact($, [say('user', 'hi'), say('assistant', HAND_OVER)])
  await $.classic.SessionStart({ source: 'compact' })
  expect(handed[0]).not.toHaveProperty('auto_context_kept_row')
})

test('a session start that follows no compaction is told nothing', OPTIONS, async ($, on) => {
  const handed = commandHooks(on)
  await compact($, [say('user', 'hi'), keptHandOver('row-7')])
  await $.classic.SessionStart({ source: 'clear' })
  expect(handed[0]).not.toHaveProperty('auto_context_kept_row')
})
