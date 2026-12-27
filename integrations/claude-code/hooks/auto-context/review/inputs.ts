import type { EngineInterface, SkillPromptInput, SkillPromptResult } from 'claude-code'

import { PLUGIN } from '../state'
import { notice } from '../words'
import { isReviewSkill } from './starter'

/** The heading the gathered inputs stand under at the end of a review's text; the steps of the review name it, and the handoff skill does. */
const GATHERED_HEADING = '## Gathered for this review'

/**
 * How long the script may run, in milliseconds. The engine's own limit, 30 seconds, passed in a real
 * session of a long transcript on a busy machine, and all that had been gathered was lost. The review
 * comes once in a session's whole context, and re-reads all of it to gather the same by itself, so
 * waiting costs less. The engine allows ten minutes at most, and does not count the wait against the
 * time that this hook has.
 */
export const INPUTS_GATHERED_WITHIN = 120_000

/**
 * Puts what a review reads first at the end of the text of a review's skill, so that the review,
 * which re-reads the whole conversation with every request it makes, spends none on fetching it.
 * The skill's text runs no command of its own, so nothing here can keep it from loading: when the
 * script cannot be run, the text goes on as it was, and it tells the review to run the script.
 */
export async function withReviewInputs($: EngineInterface, prompt: SkillPromptResult, skill: SkillPromptInput): Promise<SkillPromptResult> {
  // Only for a review's skill that comes with this plugin. One of the same name can come from
  // elsewhere, a repository's own skills folder among the places: a script found by its path would
  // be run here with nobody asked.
  if (!isReviewSkill(skill.skill) || skill.source !== 'plugin' || skill.pluginName !== PLUGIN || skill.path === undefined) {
    return prompt
  }
  const gathered = await reviewInputs($, skill.path)
  return gathered === undefined ? prompt : { text: `${prompt.text}\n\n${GATHERED_HEADING}\n\n${gathered}` }
}

/**
 * Runs `review-inputs.sh` for this session, and answers what it printed: the time, the session's
 * Active Intentions, the user's own messages since the last review, and the state of the repository in
 * the working directory. The scripts stand once, with the auto-context skill, which each of the
 * plugin's skills has beside it. When the script cannot be run, does not finish in time, fails or
 * prints nothing, it says so and answers nothing.
 */
async function reviewInputs($: EngineInterface, skillFile: string): Promise<string | undefined> {
  const skills = skillFile.split('/').slice(0, -2).join('/')
  const script = `${skills}/auto-context/scripts/review-inputs.sh`
  const began = await $.clock.now()
  let outcome: string
  try {
    const { exitCode, stdout } = await $.process.run([script, await $.session.id()], { timeoutMs: INPUTS_GATHERED_WITHIN })
    if (exitCode === 0 && stdout.trim() !== '') {
      return stdout.trimEnd()
    }
    outcome = `gave nothing to read (exit status ${exitCode})`
  } catch (error) {
    // The engine refuses a script that cannot start and one that it stopped in the same way. Only the
    // time tells them apart.
    const isStopped = (await $.clock.now()) - began >= INPUTS_GATHERED_WITHIN
    outcome = isStopped ? `did not finish within ${INPUTS_GATHERED_WITHIN / 1000} seconds` : `did not run (${String(error)})`
  }
  await notice($, `review-inputs.sh ${outcome}; the review fetches its inputs itself`)
  return undefined
}
