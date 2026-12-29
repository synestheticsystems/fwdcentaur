import { atom, read, update } from 'claude-code'
import type { EngineInterface } from 'claude-code'

import type { AutoContextState } from '../../types'

/** The place in the session's state, which outlives a reload of this module, that holds where the mod stands. */
const state = atom({ plugin: 'fwd', key: 'autoContext' } as const, null as AutoContextState | null)

/** The plugin this mod belongs to: the engine names by it what the mod runs, and the skills that come with the plugin. */
export const PLUGIN = state.ref.plugin

/** The state in one of its phases. */
export type Phase<P extends AutoContextState['phase']> = Extract<AutoContextState, { phase: P }>

/**
 * How far the context grows before the mod acts again: past a review that never began, one that was
 * left to the person or one that the agent ran with nobody having told it that it was due, and past
 * the last attempt of a reset.
 * A turn that runs on after a review the mod asked for was cut off has as much before it is told to end.
 */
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
  return steppedBackAt === undefined ? threshold : grownFrom(steppedBackAt, threshold)
}

/** The size at which the context has grown enough past this one for the mod to act again, which is never below the threshold. */
function grownFrom(size: number, threshold: number): number {
  return Math.max(threshold, size + ASK_AGAIN_AFTER)
}

/** The states in which the size of a running turn is watched: while the mod waits for no review, and once the turn of one that it waits for has been cut off. */
type SizeWatched = Phase<'watching'> | (Phase<'reviewing'> & { cutOffAt: number })

/**
 * Whether the size of a running turn is watched. From the moment a review is asked for until its
 * reset is settled no turn is told or ended, not even one that queued input starts ahead of the
 * review, and that can run on to the window's edge. A turn that is cut off meanwhile begins the
 * watch again: a turn that input begins after it can run for hours, and the mod cannot tell it from
 * one that goes on with the review.
 */
export function isSizeWatched(current: AutoContextState): current is SizeWatched {
  return current.phase === 'watching' || (current.phase === 'reviewing' && current.cutOffAt !== undefined)
}

/**
 * The size from which a running turn is told to end: where the review is due. After a review was cut
 * off it is due already, but the mod cannot tell whether the turn goes on with it, and one that does
 * would leave the hand-over out if it were told to end: so the context grows first.
 */
export function toldToEndAt(current: SizeWatched, threshold: number): number {
  return current.phase === 'watching' ? nextAskAt(current, threshold) : grownFrom(current.cutOffAt, threshold)
}

/** The size from which the room that a running turn has to come to an end is counted. */
export function roomCountedFrom(current: SizeWatched, threshold: number): number {
  const toldAt = toldToEndAt(current, threshold)
  return current.phase === 'watching' ? Math.max(toldAt, current.roomFrom ?? 0) : toldAt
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

/**
 * Where the mod stands once a turn is cut off while a review is due from it: the review it asked for,
 * begun or still to begin, or the one that the agent ran in a turn that was told to end, in the place
 * of the one the mod was about to ask for. Either is waited for from here on, with nothing left of
 * the turn itself but whether it had the hand-over for its last answer. The mod has asked for none in
 * the agent's place, so it has no request, and the attempts that failed are counted from none. Below
 * the threshold another hand has made the reset, and the mod watches again.
 */
export function afterReviewCutOff(due: Phase<'watching' | 'reviewing'>, handedOver: boolean, size: number | undefined, threshold: number): AutoContextState {
  if (size !== undefined && size < threshold) {
    return WATCHING
  }
  if (due.phase === 'reviewing') {
    const { told, review, reviewAfter, request, ...lasting } = due
    // A command of the mod's still in the queue has a review to run only while the hand-over is to come.
    const kept = handedOver ? { handedOver } : request === undefined ? {} : { request }
    return { ...lasting, cutOffAt: size ?? due.cutOffAt ?? due.askedAt, ...kept }
  }
  // With no size to read, the last that is known of is the one from which the turn's room was counted.
  const cutOffAt = size ?? roomCountedFrom(due, threshold)
  return { phase: 'reviewing', askedAt: cutOffAt, attempt: 0, ...(due.reviewAfter === undefined ? {} : { askedAfter: due.reviewAfter }), cutOffAt, ...(handedOver ? { handedOver } : {}) }
}

/**
 * What a size just read leaves of the wait for a review, the same state where it changes nothing.
 * Once the context has shrunk below the size of a cut-off, as a rewind leaves it, a running turn has
 * its room from there: counted from the size before, that room could lie past the window's edge. A
 * hand-over seen at the cut-off may be gone with what the context has lost, and is forgotten.
 * Whether the review is still due is left to the turn's end, whatever the size.
 */
export function cutOffReviewAt(pending: Phase<'reviewing'>, size: number): Phase<'reviewing'> {
  if (pending.cutOffAt === undefined || size >= pending.cutOffAt) {
    return pending
  }
  const { handedOver, ...rest } = pending
  return { ...rest, cutOffAt: size }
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
 * Whether the mod still stands where a hook found it, but for the mark of a review. The engine's types
 * do not say that the hooks of two events never overlap: another hand's compaction, or a command the
 * person runs, can be taken in between a hook's read of the state and its write. What the hook made
 * of its read then no longer holds. A compaction that leaves the state as it found it, as one does
 * while the mod only watches, is not told from none.
 */
export function standsAs(found: AutoContextState, now: AutoContextState): boolean {
  const unmarked = ({ review, reviewAfter, ...rest }: AutoContextState) => new Map<string, unknown>(Object.entries(rest))
  const [before, after] = [unmarked(found), unmarked(now)]
  return before.size === after.size && [...before].every(([field, value]) => after.get(field) === value)
}

/**
 * Stores where the mod now stands. A hook stores the state once at most, after all it reads of it:
 * every read of one dispatch answers one moment, the engine's types say, and they leave open what
 * a read made after the hook's own write would answer.
 */
export async function moveTo($: EngineInterface, next: AutoContextState): Promise<void> {
  await changeStored($, () => next)
}
