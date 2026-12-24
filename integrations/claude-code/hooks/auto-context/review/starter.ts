import type { EngineInterface, PromptOrigin } from 'claude-code'

import type { AutoContextState } from '../../../types'
import { changeStored, PLUGIN, standing, stored } from '../state'
import { reviewOpening } from '../words'

/** The names the Skill tool takes the review's skill by: the skill's full one, and the bare one, which works while no other command has it. */
const REVIEW_SKILL_NAMES: readonly unknown[] = ['fwd:auto-context', 'auto-context']

/** One call of a batch of tool calls: the tool's name and what it was called with. */
export type ToolCall = { readonly tool_name: string; readonly tool_input: unknown }

/** Whether a command run comes from this mod, which the engine knows by its plugin's name. */
export function isTheModsOwn(origin: PromptOrigin): boolean {
  return origin.kind === 'plugin' && origin.name === PLUGIN
}

/**
 * Notes that the review's command has been raised by someone other than the mod: the review that
 * begins when its skill's text is expanded is the person's. Until then nothing runs, and a command
 * that never comes to a review must not pass for one. It takes over a review the mod or the agent
 * started in the turn it is taken up in: what follows that turn is then the person's to decide.
 */
export async function reviewRaisedByHand($: EngineInterface, threshold: number): Promise<void> {
  await changeStored($, held => {
    const current = standing(held, threshold)
    return current.review === 'person' || current.review === 'raised' ? current : { ...current, review: 'raised' }
  })
}

/**
 * Records the review that begins as its skill's text is expanded, where the expansion can be told
 * to be the main conversation's. The engine expands the text the same way for the main conversation
 * and for a subagent and does not say which: the mod's own review is known by the words the mod
 * asked with, which the text then carries, and the person's by the command raised for it just
 * before. Any other expansion is left unrecorded here: a subagent's load of the skill is no review
 * of the main conversation, and the agent's own is taken from the main loop's call of the Skill tool.
 */
export async function reviewBegins($: EngineInterface, skillText: string, threshold: number): Promise<void> {
  // The person's comes first: once their command is raised or their review runs, no expansion
  // makes the review the mod's.
  const starter = (current: AutoContextState | null) =>
    current?.review === 'raised'
      ? 'person'
      : current?.review !== 'person' && current?.phase === 'reviewing' && skillText.includes(reviewOpening(current.askedAt, threshold))
        ? 'mod'
        : undefined
  if (starter(await stored($)) === undefined) {
    return
  }
  await changeStored($, held => {
    const review = starter(held)
    return held === null || review === undefined ? held : { ...held, review }
  })
}

/**
 * Whether a tool call loads the review's skill: in a batch of the main loop's, the session's own
 * agent has started a review. The call names the skill as the agent wrote it, by either name.
 */
export function loadsReviewSkill(call: ToolCall): boolean {
  const input = call.tool_input
  return call.tool_name === 'Skill' && typeof input === 'object' && input !== null && 'skill' in input && REVIEW_SKILL_NAMES.includes(input.skill)
}

/** Whether a review runs in the main conversation's turn: one whose command is raised and whose skill's text is still to be expanded has not begun. */
export function reviewRuns(current: AutoContextState): boolean {
  return current.review !== undefined && current.review !== 'raised'
}

/** Forgets the review that ran in the turn that ended, or was raised in it, where nothing else of the state changes. */
export async function forgetReview($: EngineInterface): Promise<void> {
  await changeStored($, held => {
    if (held === null) {
      return held
    }
    const { review: _over, ...rest } = held
    return rest
  })
}
