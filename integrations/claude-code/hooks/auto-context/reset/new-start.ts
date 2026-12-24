import type { EngineInterface, PromptOrigin, TurnCompleteReason } from 'claude-code'

import { goOn, notice } from '../words'

/**
 * The moment a session stands idle before the new start a reset owes it goes in, in milliseconds,
 * and how often the mod looks: the start goes in at the second look in a row that finds the
 * session idle, so after one such moment at least and two at most. What the person types while a
 * compaction runs enters the session only once the compaction is over, after its result has come
 * back to the mod: 8 milliseconds after, in the one case timed (2026-12-22, engine build 2.1.354).
 * A person who writes in that moment starts the session too.
 */
export const IDLE_MOMENT = 1_500

/**
 * Where a prompt comes from when it is the person's own, in the engine's words for it: Enter at
 * the terminal, a message through Remote Control, the host's own turn, which is how a message typed
 * in the desktop app arrives, and the owner's ping from Slack. A background task's notice, a
 * scheduled prompt, another session's message and a plugin's prompt are not.
 */
const THE_PERSONS_OWN: readonly PromptOrigin['kind'][] = ['composer', 'bridge', 'sdk', 'slack-ping']

/**
 * The new start of a reset: whether a review came before the reset, how many prompts of the
 * person's own had entered before its compaction began, and whether its /compact has made the
 * reset yet, which is when the start is owed. The prompts are counted as the /compact is queued,
 * and again as its compaction begins. The first count is the one that stands where another mod
 * answers the compaction and this one never hears it begin.
 */
export type NewStart = { readonly reviewed: boolean; enteredBefore: number; readonly owed: boolean }

/**
 * Whether a turn of the main conversation runs, as this copy of the module has heard it begin and
 * end: from its start until what its end leads to has been decided, since the review or the
 * /compact that an end queues is not known while that is still open. A copy loaded in the middle
 * of a turn takes the session for idle until that turn ends.
 */
let mainTurnRuns = false

/**
 * How many prompts of the person's own have entered the session, as this copy of the module has
 * heard them: a reset's new start is left out where one has entered since its compaction began.
 * Counted here and not in the session's state, so that a start is decided on what one moment
 * holds: a read of the state is awaited, and a turn can begin while it is.
 */
let personsPrompts = 0

/**
 * The new start of the latest reset, from the moment its /compact is queued: still to come while
 * that /compact has yet to make the reset, and owed once it has. An owed start goes in once the
 * session has stood idle for a moment with no prompt of the person's entered since the compaction
 * began. It is dropped by one that has, by a turn that is cut off, by a compaction of another hand's,
 * by a size that gives the reset up, by a review or a handoff left to the person, and by the next
 * review the mod asks for or the next reset; and one dropped while still to come is never owed,
 * however late the word that its /compact made the reset comes back, as one whose /compact does not
 * make it never is. Held here and not in the session's state, with all it turns on: this module
 * starts over when its files or its options change and when the engine replaces its copy, and only
 * the copy that is the session's brings a start, on what that copy has heard. A start owed or to
 * come at that moment is lost, and the session then waits for the person, as after a /compact they
 * typed.
 */
let newStart: NewStart | undefined

/**
 * The owed start that the look before this one found the session standing idle with. A start goes
 * in at a look that finds it here: so only after one whole moment of standing idle, and only for
 * the reset that owed it when that moment began. A turn's end begins the moment anew, and so does
 * a look that finds a turn running.
 */
let foundIdleWith: NewStart | undefined

/** Notes that a turn of the main conversation has begun: no start goes in while it runs. */
export function mainTurnStarted(): void {
  mainTurnRuns = true
}

/**
 * Notes that a turn of the main conversation has ended and that what its end leads to is decided.
 * A start still owed was not this turn's to bring. A turn that was cut off drops it, and one still to
 * come with it; after any other end it waits again, from here, for the session to have stood idle.
 */
export function mainTurnEnded(reason: TurnCompleteReason): void {
  mainTurnRuns = false
  foundIdleWith = undefined
  if (reason === 'aborted') {
    dropNewStart()
  }
}

/**
 * Counts a prompt that enters where it is the person's own: one that has entered since a reset's
 * compaction began starts the session after it, and the mod's own start is left out.
 */
export function promptEntered(origin: PromptOrigin): void {
  if (THE_PERSONS_OWN.includes(origin.kind)) {
    personsPrompts += 1
  }
}

/** The new start of a reset whose /compact is about to be queued, on the prompts that have entered by now. */
export function startAfter(reviewed: boolean): NewStart {
  return { reviewed, enteredBefore: personsPrompts, owed: false }
}

/** Notes that the /compact of `start` is queued: the start is to come, in place of any that an earlier reset still owes. */
export function startIsToCome(start: NewStart): void {
  newStart = start
}

/**
 * Notes that the compaction of the reset whose start is to come has begun. The /compact waits for
 * the turns that run ahead of it, so what the person wrote until now has been answered and starts
 * nothing once the session is compacted. Only a prompt that enters from here on takes the place of
 * the mod's start.
 */
export function compactionBegan(): void {
  if (newStart !== undefined) {
    newStart.enteredBefore = personsPrompts
  }
}

/**
 * Notes that the /compact of `start` has made its reset. The start is owed only while it is still
 * the one to come: what drops it, as a turn that is cut off does, can come before the word that the
 * reset was made has come back to the mod.
 */
export function startIsOwed(start: NewStart): void {
  if (newStart === start) {
    newStart = { ...start, owed: true }
  }
}

/** Drops the start that is owed or to come, if there is one. */
export function dropNewStart(): void {
  newStart = undefined
}

/**
 * The clock's look, once every moment: brings the new start a reset owes once the session has
 * stood idle from one look to the next. A turn that runs at a look keeps the start owed, and its
 * end begins the moment anew: sent in behind a running turn the start would wait there, whatever
 * the person then wrote into that turn. Where a prompt of the person's own has entered since the
 * reset's compaction began, their message has started the session and the start is dropped: it
 * would run after their turn as one more that nobody asked for. The moment is for what they typed
 * while the compaction ran, which the engine hands in only when it is over. Nothing is awaited
 * between the look at where the session stands and the start, so nothing changes in between.
 */
export function startIfIdle($: EngineInterface): void {
  const owed = !mainTurnRuns && newStart?.owed ? newStart : undefined
  if (owed === undefined || owed !== foundIdleWith) {
    foundIdleWith = owed
    return
  }
  dropNewStart()
  foundIdleWith = undefined
  if (personsPrompts === owed.enteredBefore) {
    startAgain($, owed.reviewed)
  }
}

/**
 * Starts the session again after a reset. Not waited for: the prompt's turn may begin only after
 * one that input queued meanwhile started. A start the engine refuses, as it does while a Stop of
 * the person's stands, is said.
 */
function startAgain($: EngineInterface, reviewed: boolean): void {
  const unstarted = (why: string) => notice($, `the session was not started again (${why})`)
  $.prompt.submit({ text: goOn(reviewed) }).then(
    entered => (entered.drop === undefined ? undefined : unstarted(entered.drop)),
    (error: unknown) => unstarted(String(error)),
  )
}
