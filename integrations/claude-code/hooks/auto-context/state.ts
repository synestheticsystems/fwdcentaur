import { atom, read, update } from 'claude-code'
import type { EngineInterface } from 'claude-code'

import type { AutoContextState } from '../../types'

/** The place in the session's state, which outlives a reload of this module, that holds where the mod stands. */
const state = atom({ plugin: 'fwd', key: 'autoContext' } as const, null as AutoContextState | null)

/** The plugin this mod belongs to: the engine names by it what the mod runs, and the skills that come with the plugin. */
export const PLUGIN = state.ref.plugin

/** The state in one of its phases. */
export type Phase<P extends AutoContextState['phase']> = Extract<AutoContextState, { phase: P }>

/** How far the context grows past a turn the person stopped with a review or a reset under way, a review that never began or that the person ran, or a compaction that failed, before the mod acts again. */
export const ASK_AGAIN_AFTER = 100_000

/** The state as stored, or as it stands before anything was: watching from the threshold. */
export function standing(stored: AutoContextState | null, threshold: number): AutoContextState {
  return stored ?? watchingFrom(threshold)
}

/** Watching for the context to reach the threshold: where a session starts, and where a reset that is done leaves it. */
export function watchingFrom(threshold: number): AutoContextState {
  return { phase: 'watching', nextAskAt: threshold }
}

/** Watching, and asking again only once the context has grown: where the mod stands after what it steps back from. */
export function waitingForGrowth(tokens: number, threshold: number): AutoContextState {
  return { phase: 'watching', nextAskAt: Math.max(threshold, tokens + ASK_AGAIN_AFTER) }
}

/** What the session's state holds of where the mod stands, or nothing before the mod has stored any. */
export async function stored($: EngineInterface): Promise<AutoContextState | null> {
  return read($, state)
}

/** Changes what the session's state holds by what `change` makes of it as it stands when the write lands. */
export async function changeStored($: EngineInterface, change: (stored: AutoContextState | null) => AutoContextState | null): Promise<void> {
  await update($, state, change)
}

/**
 * Stores where the mod now stands. A hook stores the state once at most, after all it reads of it:
 * every read of one dispatch answers one moment, the engine's types say, and they leave open what
 * a read made after the hook's own write would answer.
 */
export async function moveTo($: EngineInterface, next: AutoContextState): Promise<void> {
  await changeStored($, () => next)
}
