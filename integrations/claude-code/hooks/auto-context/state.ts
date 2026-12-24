import { atom, read, update } from 'claude-code'
import type { EngineInterface } from 'claude-code'

import type { AutoContextState } from '../../types'

/** The place in the session's state, which outlives a reload of this module, that holds where the mod stands. */
const state = atom({ plugin: 'fwd', key: 'autoContext' } as const, null as AutoContextState | null)

/** The plugin this mod belongs to: the engine names by it what the mod runs, and the skills that come with the plugin. */
export const PLUGIN = state.ref.plugin

/** The state in one of its phases. */
export type Phase<P extends AutoContextState['phase']> = Extract<AutoContextState, { phase: P }>

/** How far the context grows past a review that was cut off, that never began or that was left to the person, or past the last attempt of a reset, before the mod acts again. */
export const ASK_AGAIN_AFTER = 100_000

/** Watching for the context to reach the threshold: where a session starts, and where a reset that is done leaves it. */
export const WATCHING: Phase<'watching'> = { phase: 'watching' }

/** The state as stored, or as it stands before anything was: watching from the threshold. */
export function standing(stored: AutoContextState | null): AutoContextState {
  return stored ?? WATCHING
}

/** Watching, and asking again only once the context has grown past this size: where the mod stands after what it steps back from. With no size to count from there is no wait. */
export function waitingForGrowth(size: number | undefined): Phase<'watching'> {
  return size === undefined ? WATCHING : { ...WATCHING, steppedBackAt: size }
}

/**
 * Watching, with the review still due at the threshold: where the mod stands once a turn that was cut
 * off has dropped a reset. The session can stand far past the threshold by then, so the next running
 * turn has its room from the size of the drop: counted from the threshold, it could be ended with no
 * warning.
 */
export function watchingAfterDrop(size: number | undefined): Phase<'watching'> {
  return size === undefined ? WATCHING : { ...WATCHING, roomFrom: size }
}

/** The size at which the review is next due. The threshold is not stored, so it is always the one that is set now. */
export function nextAskAt({ steppedBackAt }: Phase<'watching'>, threshold: number): number {
  return steppedBackAt === undefined ? threshold : Math.max(threshold, steppedBackAt + ASK_AGAIN_AFTER)
}

/**
 * What a size just read leaves of a watching state, the same state where it changes nothing. The
 * wait for growth is over once the context has shrunk below the size it is counted from, by a
 * compaction, a rewind or a /clear: the review is then due at the threshold again. A rewind can
 * leave the context far past the threshold, so the next running turn has its room from the size
 * just read, as after a dropped reset. That room is over below the threshold. A state holds the size
 * of a wait or that of a room, never both.
 */
export function watchingAt(watching: Phase<'watching'>, size: number, threshold: number): Phase<'watching'> {
  const { steppedBackAt, roomFrom, ...rest } = watching
  if (steppedBackAt !== undefined && size < steppedBackAt) {
    return size < threshold ? rest : { ...rest, roomFrom: size }
  }
  return roomFrom !== undefined && size < threshold ? rest : watching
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
