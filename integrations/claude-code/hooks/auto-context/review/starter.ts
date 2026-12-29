import type { EngineInterface, PromptOrigin } from 'claude-code'

import type { AutoContextState } from '../../../types'
import { changeStored, PLUGIN, standing, stored } from '../state'
import type { Phase } from '../state'
import { sizeAskedAt, thousands } from '../words'
import { rowBeforeReview } from './hand-over'

/**
 * The plugin's skills that run a review, each with what that review is when the session's own agent
 * starts it. A skill stands here by the names it can be loaded by: its full one, and the bare one,
 * which works while no other command has it.
 */
const REVIEW_SKILLS: ReadonlyMap<unknown, 'agent' | 'agent-handoff'> = new Map([
  ['fwd:auto-context', 'agent'],
  ['auto-context', 'agent'],
  ['fwd:handoff', 'agent-handoff'],
  ['handoff', 'agent-handoff'],
])

/** One call of a batch of tool calls: the tool's name and what it was called with. */
export type ToolCall = { readonly tool_name: string; readonly tool_input: unknown }

/** Whether a skill, by its name, is one of the plugin's that run a review. */
export function isReviewSkill(skill: string): boolean {
  return REVIEW_SKILLS.has(skill)
}

/** Whether a command run comes from this mod, which the engine knows by its plugin's name. */
export function isTheModsOwn(origin: PromptOrigin): boolean {
  return origin.kind === 'plugin' && origin.name === PLUGIN
}

/**
 * Notes that a review's command has been raised by someone other than the mod: the review that
 * begins when its skill's text is expanded is the person's. Until then nothing runs, and a command
 * that never comes to a review must not pass for one. It takes over a review the mod or the agent
 * started in the turn it is taken up in: what follows that turn is then the person's to decide.
 */
export async function reviewRaisedByHand($: EngineInterface): Promise<void> {
  await changeStored($, held => {
    const current = standing(held)
    return current.review === 'person' || current.review === 'raised' ? current : takenOverBy('raised', current)
  })
}

/**
 * Records the review that begins as a skill's text is expanded, where one does and the expansion can
 * be told to be the main conversation's. The engine expands the text the same way for the main
 * conversation and for a subagent and does not say which. The mod's own review is known by the
 * words the mod asked with, which the text then carries, and not by the skill's name: another mod
 * can answer the command with a skill of its own. The person's is known by the command raised for it
 * just before, and by the name, since any other skill can be loaded in between. Any other expansion
 * is left unrecorded here: a subagent's load of a review's skill is no review of the main
 * conversation, and the agent's own is taken from the main loop's call of the Skill tool.
 *
 * Answers whether the text goes on to the model. It does not where the mod asked for the review and
 * no longer waits for it: a command cannot be taken back out of the queue, and the review would run
 * whole, at the fullest context, for a reset that does not follow it. The mod waits for one only while
 * a request of its own stands, and none that comes once the person has raised a review of theirs, or
 * runs one, or the work is being passed on: what follows is then theirs, and so is their mark. The
 * words do not say which of two requests at one size a command is of, and need not: the first to have
 * its turn runs the review, and takes the request with it, so that the second is answered so.
 */
export async function skillExpanded($: EngineInterface, skill: string, text: string): Promise<boolean> {
  const askedAt = sizeAskedAt(text)
  const current = await stored($)
  if (askedAt === undefined) {
    if (current?.review === 'raised' && isReviewSkill(skill)) {
      await changeStored($, held => (held?.review === 'raised' ? takenOverBy('person', held) : held))
    }
    return true
  }
  const isAwaited = (held: AutoContextState | null): held is Phase<'reviewing'> =>
    held?.phase === 'reviewing' && held.request !== undefined && thousands(held.askedAt) === askedAt && !isLeftToThePerson(held)
  let taken = isAwaited(current)
  if (taken) {
    // Decided on the state as it stands when the write lands: the person can raise a review meanwhile.
    await changeStored($, held => {
      if (!isAwaited(held)) {
        taken = false
        return held
      }
      taken = true
      const { request, ...awaited } = held
      return takenOverBy('mod', awaited)
    })
  }
  return taken
}

/** A review that the session's own agent has started: one for a reset, with the row it writes its hand-over after where that could be read, or a handoff. */
type AgentsReview = { review: 'agent'; reviewAfter?: string } | { review: 'agent-handoff' }

/** The review that the session's own agent started in a batch of the main loop's tool calls, if it did. */
export async function reviewStartedIn($: EngineInterface, calls: readonly ToolCall[]): Promise<AgentsReview | undefined> {
  const started = calls.map(call => REVIEW_SKILLS.get(skillLoadedBy(call)))
  if (started.includes('agent-handoff')) {
    return { review: 'agent-handoff' }
  }
  if (!started.includes('agent')) {
    return undefined
  }
  const reviewAfter = await rowBeforeReview($)
  return { review: 'agent', ...(reviewAfter === undefined ? {} : { reviewAfter }) }
}

/**
 * The state with a review that the session's own agent has started, or the same state without one. A
 * review for a reset leaves the mark of one that runs already. A handoff takes it over from the
 * mod's and the agent's own, since the work then passes on, and leaves the person's: either way what
 * follows is theirs.
 */
export function withAgentsReview(current: AutoContextState, started: AgentsReview | undefined): AutoContextState {
  if (started?.review === 'agent-handoff') {
    return isLeftToThePerson(current) ? current : takenOverBy(started.review, current)
  }
  return started !== undefined && current.review === undefined ? { ...current, ...started } : current
}

/** The state with its review now this one's, whoever's it was: the row that one of the agent's began after goes with the agent's mark. */
function takenOverBy(review: Exclude<AutoContextState['review'], 'agent' | undefined>, { reviewAfter, ...held }: AutoContextState): AutoContextState {
  return { ...held, review }
}

/** The name of the skill that a call of the Skill tool loads, as the agent wrote it. */
function skillLoadedBy({ tool_name, tool_input }: ToolCall): unknown {
  return tool_name === 'Skill' && typeof tool_input === 'object' && tool_input !== null && 'skill' in tool_input ? tool_input.skill : undefined
}

/** Whether what follows the review is the person's to decide: one they ran or have raised, and any that passes the work on. */
export function isLeftToThePerson({ review }: AutoContextState): boolean {
  return review === 'person' || review === 'raised' || review === 'agent-handoff'
}

/** Whether a review runs in the main conversation's turn: one whose command is raised and whose skill's text is still to be expanded has not begun. */
export function reviewRuns(current: AutoContextState): boolean {
  return current.review !== undefined && current.review !== 'raised'
}

/** Where the mod stands next, with the mark of the review that is raised or runs meanwhile in place of any it had, which only its turn's end takes away. */
export function keepingReview({ review: _mark, reviewAfter: _row, ...next }: AutoContextState, { review, reviewAfter }: AutoContextState): AutoContextState {
  return review === undefined ? next : { ...next, review, ...(reviewAfter === undefined ? {} : { reviewAfter }) }
}

/** Forgets the review that ran in the turn that ended, or was raised in it, where nothing else of the state changes. */
export async function forgetReview($: EngineInterface): Promise<void> {
  await changeStored($, held => {
    if (held === null) {
      return held
    }
    const { review: _over, reviewAfter: _row, ...rest } = held
    return rest
  })
}
