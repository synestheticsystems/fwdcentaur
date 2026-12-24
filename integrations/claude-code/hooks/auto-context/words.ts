import type { EngineInterface } from 'claude-code'

/**
 * What each notice, request and note of the mod's begins with, by which the skill's text tells an agent
 * whose words they are, and the scripts leave them out of the user's own at the next review. The words
 * of its /compact are for the summarizer and do not begin so.
 */
const PREFIX = 'auto-context: '

/**
 * What every compaction of the conversation tells its summarizer, whoever starts it. Left to its
 * own prompt, a summary spends a quarter of its words quoting the user's messages and a tenth on
 * code, and gives what the work is for a line. This puts the intentions first, in full, and keeps
 * the rest to what the session cannot get back from the record, the repository or the transcript.
 */
export const SUMMARY_SHAPE =
  'Open the summary with what the work is for, before any other section. ' +
  'When the conversation ends with a hand-over from a record review (an assistant message whose last line reads "Record reviewed at <time>"), ' +
  'copy that hand-over whole as the opening, character for character: do not shorten it, reorder it, renumber it or merge its entries, and keep every quotation in it exact. ' +
  'If it does not begin with the intentions the work operates under, write them above it, as described next. ' +
  'When there is no such hand-over, write the opening yourself. First the intentions the work operates under, the goal and then the principles that decide between ways of reaching it: ' +
  "each in full, as a plain statement followed by the user's own words quoted exactly with their date, never as a decision number or a label alone, " +
  'and say of each whether it is clear and whether the work in hand is aligned with it. ' +
  'Then, briefly: where the work stands against the goal; what is in flight (agents still running, uncommitted or unpushed work and where it is, open pull requests); ' +
  'the next step and the intention it serves; and each open question, both ways, with the recommendation already given. ' +
  'After the opening, add only what it does not say and the session needs in order to go on, in about 1,500 words at most: ' +
  'what was learned about the system that would be costly to learn again; the files that matter, a line each; what was tried and failed, where it would otherwise be tried again; ' +
  'and the rulings that govern the work in flight, each once, as a line of plain statement with its id or date. ' +
  'Say nothing twice: what the opening states is not repeated in a later section. ' +
  'Leave out code and diffs, test and gate counts, digests, lists of files touched, the history of errors already fixed, tool commands and their flags, ' +
  'and rules about how to work that CLAUDE.md or memory already hold. ' +
  "Do not list the user's messages: quote one only where a line above needs its exact words. The transcript keeps everything, and the session is told where it is."

/** What the mod's own /compact tells the summarizer: the shape of every summary, and first, where the reset runs with no hand-over of a review, that none was found. */
export function summaryInstructions(reviewed: boolean): string {
  const unreviewed = reviewed
    ? ''
    : 'A record review was asked for twice and no hand-over from either was found, so the record may not match this conversation: say so first, and name what the next review must check. '
  return unreviewed + SUMMARY_SHAPE
}

/** What stands before a kept hand-over, in the conversation's place. */
export const RESET_NOTE =
  `${PREFIX}this session was reset. What was said before is in the transcript. The next message is the hand-over this ` +
  'session wrote, kept as it was: it opens with the intentions the work operates under. Any messages after it are what ' +
  'happened between the hand-over and the reset, kept as they were. Together they are all this session knows. ' +
  'Before relying on a skill its record names as still in force, load that skill again with the Skill tool.'

/**
 * What starts the session again after a reset. It names no hand-over, since what stands above may
 * be a summary. After a reset that ran with no review it says that none is asked now: the /compact
 * command stands in the conversation with its arguments, which tell the summarizer that no
 * hand-over was found, and an agent started again took them for a request to run a review.
 */
export function goOn(reviewed: boolean): string {
  return (
    `${PREFIX}the reset is done, so go on with the work in hand. ` +
    (reviewed
      ? ''
      : 'It ran without a record review, and none is asked of you now: the /compact command above is the reset itself, and its arguments were written for the summarizer, not for you. ') +
    'Start from the next step named above, and look at everything listed above as in flight: it may have moved on, or be about to run out of time. ' +
    'An agent or a task that still runs reports by itself. ' +
    `Do what does not need the user; ${reviewed ? 'what the user has said since the review' : 'what the user said last'} comes first. ` +
    'If nothing is left to do, or all of it waits on the user, say so in a line or two, with what it waits for, and end your turn.'
  )
}

/** What a running turn is told once its session's review is due. */
export function endSoon(tokens: number, endedAt: number): string {
  return (
    `${PREFIX}this session's context is at ${thousands(tokens)} tokens, so its record review and reset are due. They come when this turn ends. ` +
    'Bring the work in hand to a point where it can be left, start nothing new, and end this turn with a line that says where the work stands. ' +
    `After the reset you go on from the next step your hand-over names. At ${thousands(endedAt)} tokens the turn is ended where it stands.`
  )
}

/**
 * What is said of a turn the mod ended. The person reads it there; the model reads it as the review
 * begins, and took a shorter wording to mean that the review had been stopped.
 */
export function endedHere(tokens: number): string {
  return (
    `${PREFIX}the turn that was running ended here, at ${thousands(tokens)} tokens, since the record review was due. ` +
    'The review comes next, in a turn of its own that nothing cuts short, and after the reset the session goes on.'
  )
}

/** How the request for a review this mod runs opens, before the size the review is asked at. */
const REVIEW_OPENING = `${PREFIX}this session's context reached `

/** Those words with the size after them, as a skill's text carries them. */
const REVIEW_ASKED_AT = new RegExp(`${REVIEW_OPENING}(\\d+k) tokens`)

/**
 * The size a review was asked at, as the mod says it, where a skill's text carries the words the mod
 * asks with. The mod knows a review it asked for by them, and which one it is.
 */
export function sizeAskedAt(skillText: string): string | undefined {
  return REVIEW_ASKED_AT.exec(skillText)?.[1]
}

/**
 * The circumstances of a review this mod runs; what the hand-over holds is the skill's to say. Asked
 * to "say exactly where that stands", a review answered with that line and no hand-over, so the
 * sentence names the hand-over as the place for it. That the review asked for before this one ended
 * without its hand-over is said only where the mod looked through what that review wrote.
 */
export function reviewArgs(tokens: number, threshold: number, endedWithoutHandOver: boolean): string {
  return (
    `${REVIEW_OPENING}${thousands(tokens)} tokens (its threshold is ${thousands(threshold)}). ` +
    (endedWithoutHandOver ? 'The review asked for before this one ended without its hand-over: do the review now and print the hand-over whole, down to its last line. ' : '') +
    'The turn before this review may have ended early for it, with work under way: the hand-over says exactly where that work stands. ' +
    "This same session compacts as soon as the hand-over's last line is printed, with the hand-over at the head of what it then knows, " +
    'and goes on by itself from the next step and what is in flight there: write no restart prompt.'
  )
}

/** What stands in place of a review's text where the mod asked for the review and no longer waits for it. */
export const REVIEW_DROPPED =
  `${PREFIX}the review that was asked for here is no longer due, since the reset it was for has been dropped or has gone on without it. ` +
  'Do nothing for it: gather nothing, correct nothing, write no hand-over, and end this turn.'

/** Why a /compact the mod had queued is left out when its turn comes. */
export const RESET_DROPPED = `${PREFIX}the reset this /compact was queued for has been dropped since`

/** Says what the mod is doing: a toast for whoever is watching, and a notice in the transcript for whoever reads it later. */
export async function notice($: EngineInterface, text: string): Promise<void> {
  const line = `${PREFIX}${text}`
  $.ui.toast(line)
  try {
    await $.session.append({ message: { type: 'system', content: [{ type: 'text', text: line }] } })
  } catch {
    // A notice the session refuses is lost; the toast was shown.
  }
}

/** A number of tokens as the mod says it, to the thousand. */
export function thousands(tokens: number): string {
  return `${Math.round(tokens / 1000)}k`
}
