import { expect, mock, test } from 'claude-code/testing'
import type { Engine as TestEngine } from 'claude-code/testing'
import type { On, SkillPromptArgs } from 'claude-code'

import { OPTIONS } from '../testing/session'
import { REVIEW_DROPPED, reviewArgs } from '../words'
import { INPUTS_GATHERED_WITHIN } from './inputs'

/** Where a skill comes from, as the engine says it of the skill it expands. */
type Origin = Pick<SkillPromptArgs, 'source' | 'pluginName' | 'path'>

/** The review's skill as the fwd plugin brings it. */
const PLUGINS_SKILL: Origin = { source: 'plugin', pluginName: 'fwd', path: '/home/dana/fwd/skills/auto-context/SKILL.md' }

/** The skill that passes the work on, as the fwd plugin brings it. */
const HANDOFF_SKILL: Origin = { ...PLUGINS_SKILL, path: '/home/dana/fwd/skills/handoff/SKILL.md' }

/** The skill's text as the engine expands it, the words typed after its command last. */
const SKILL_TEXT = '# The review\n\n## 2. Read what the user said since the last review\nIt stands at the end of this message.\n\nARGUMENTS: next: the array case'

/** What `review-inputs.sh` prints. */
const INPUTS =
  "Time now: 2026-11-13T23:32Z\n\nThe user's own messages since the last review, oldest first (time, kind, text):\n" +
  '2026-11-13T23:30:00.000Z\tturn\tLand parity first.\n\nRepository in the working directory:\n(not a git repository)\n'

/** How long the engine lets a script run that is given no limit, in milliseconds. */
const ENGINES_OWN_LIMIT = 30_000

/** How a run of the script ends: with a status and what it printed, without ever starting, or not before the time it is given is over, when the engine stops it. */
type Run = { exitCode: number; stdout: string } | { cannotStart: string } | 'neverEnds'

/**
 * Stands for the engine beneath the mod: expands a skill to the text it was given, answers the
 * session's id, and in the script's place records each command line and ends the run as `run` says.
 */
function engine(on: On, run: Run) {
  const ran: (readonly string[])[] = []
  const toasts: string[] = []
  const clock = mock.clock(on)
  on('ui.toast', (_, e) => {
    toasts.push(JSON.stringify(e))
    return { value: undefined }
  })
  on('session.id', () => ({ value: 'session-1' }))
  on('skill.prompt', (_, e) => ({ text: e.text }))
  on('process.run', async (_, e) => {
    ran.push(e.argv)
    if (run === 'neverEnds') {
      await clock.sleep(e.init?.timeoutMs ?? ENGINES_OWN_LIMIT)
      throw new Error('it is still running')
    }
    if ('cannotStart' in run) {
      throw new Error(run.cannotStart)
    }
    return { value: { ...run, stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  return { ran, toasts, clock }
}

/** Loads a skill as the engine does when it expands the skill's text for the model, and answers the text the model reads. */
async function load($: TestEngine, from: Origin, skill = 'fwd:auto-context', skillText = SKILL_TEXT): Promise<string> {
  const { text } = await $.skill.prompt({ skill, text: skillText, ...from })
  return text
}

test("as the auto-context skill loads, its script is run for this session and what it prints stands at the end of the skill's text", OPTIONS, async ($, on) => {
  const { ran, toasts } = engine(on, { exitCode: 0, stdout: INPUTS })
  expect(await load($, PLUGINS_SKILL)).toBe(`${SKILL_TEXT}\n\n## Gathered for this review\n\n${INPUTS.trimEnd()}`)
  expect(ran).toEqual([['/home/dana/fwd/skills/auto-context/scripts/review-inputs.sh', 'session-1']])
  expect(toasts).toEqual([])
})

test("as the handoff skill loads, the review's inputs stand at the end of its text", OPTIONS, async ($, on) => {
  const { ran, toasts } = engine(on, { exitCode: 0, stdout: INPUTS })
  expect(await load($, HANDOFF_SKILL, 'fwd:handoff')).toBe(`${SKILL_TEXT}\n\n## Gathered for this review\n\n${INPUTS.trimEnd()}`)
  expect(ran).toEqual([['/home/dana/fwd/skills/auto-context/scripts/review-inputs.sh', 'session-1']])
  expect(toasts).toEqual([])
})

test("a script that cannot be run leaves the skill's text as it was, and the mod says so", OPTIONS, async ($, on) => {
  const { toasts } = engine(on, { cannotStart: 'ENOENT' })
  expect(await load($, PLUGINS_SKILL)).toBe(SKILL_TEXT)
  expect(toasts.some(toast => toast.includes('review-inputs.sh did not run') && toast.includes('the review fetches its inputs itself'))).toBe(true)
})

test('a script that is still running after the two minutes it is given is not waited for, and the mod says that it did not finish', OPTIONS, async ($, on) => {
  const { toasts, clock } = engine(on, 'neverEnds')
  const loading = load($, PLUGINS_SKILL)
  await clock.advance(INPUTS_GATHERED_WITHIN - 1)
  expect(toasts).toEqual([])
  await clock.advance(1)
  expect(await loading).toBe(SKILL_TEXT)
  expect(toasts).toEqual([expect.stringContaining('review-inputs.sh did not finish within 120 seconds; the review fetches its inputs itself')])
})

test('a script that fails leaves the text as it was, whatever it printed, and the mod says so', OPTIONS, async ($, on) => {
  const { toasts } = engine(on, { exitCode: 2, stdout: 'Time now: 2026-11-13T23:32Z\n' })
  expect(await load($, PLUGINS_SKILL)).toBe(SKILL_TEXT)
  expect(toasts.some(toast => toast.includes('review-inputs.sh gave nothing to read (exit status 2)'))).toBe(true)
})

test('a script that prints nothing leaves the text as it was, and the mod says so', OPTIONS, async ($, on) => {
  const { toasts } = engine(on, { exitCode: 0, stdout: '\n' })
  expect(await load($, PLUGINS_SKILL)).toBe(SKILL_TEXT)
  expect(toasts.some(toast => toast.includes('review-inputs.sh gave nothing to read (exit status 0)'))).toBe(true)
})

test('a skill of the same name that does not come from the fwd plugin is left alone, and its script is not run', OPTIONS, async ($, on) => {
  const { ran } = engine(on, { exitCode: 0, stdout: INPUTS })
  const elsewhere: Origin[] = [
    { source: 'projectSettings', path: '/work/repo/.claude/skills/auto-context/SKILL.md' },
    { source: 'projectSettings', pluginName: 'fwd', path: '/work/repo/.claude/skills/auto-context/SKILL.md' },
    { source: 'plugin', pluginName: 'another-plugin', path: '/home/dana/another-plugin/skills/auto-context/SKILL.md' },
  ]
  for (const from of elsewhere) {
    expect(await load($, from)).toBe(SKILL_TEXT)
  }
  expect(ran).toEqual([])
  await load($, PLUGINS_SKILL)
  expect(ran.length).toBe(1)
})

test('for a review the mod asked for and no longer waits for, no script is run, and a line stands in place of the text', OPTIONS, async ($, on) => {
  const { ran } = engine(on, { exitCode: 0, stdout: INPUTS })
  expect(await load($, PLUGINS_SKILL, 'fwd:auto-context', `${SKILL_TEXT}\n\nARGUMENTS: ${reviewArgs(512_000, 500_000, false)}`)).toBe(REVIEW_DROPPED)
  expect(ran).toEqual([])
  await load($, PLUGINS_SKILL)
  expect(ran.length).toBe(1)
})

test('another skill of the fwd plugin is left alone, and no script is run for it', OPTIONS, async ($, on) => {
  const { ran } = engine(on, { exitCode: 0, stdout: INPUTS })
  expect(await load($, { ...PLUGINS_SKILL, path: '/home/dana/fwd/skills/fwd-lead/SKILL.md' }, 'fwd:fwd-lead')).toBe(SKILL_TEXT)
  expect(ran).toEqual([])
  await load($, PLUGINS_SKILL)
  expect(ran.length).toBe(1)
})
