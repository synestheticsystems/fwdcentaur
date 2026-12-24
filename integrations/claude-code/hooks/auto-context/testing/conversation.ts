import type { Engine as TestEngine } from 'claude-code/testing'
import type { On, SessionMessage } from 'claude-code'

import { HAND_OVER_WITH_WORKING_KNOWLEDGE } from './session'

/** Stands for the engine's summarizer beneath the mod, and records what each compaction was told. */
export function summarizer(on: On): string[] {
  const told: string[] = []
  on('session.compact', (_, e) => {
    told.push(e.instructions ?? '')
    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })
  return told
}

/** One message of a conversation, in the person's words or the session's. */
export const say = (role: SessionMessage['role'], text: string): SessionMessage => ({ role, text, toolUses: [] })

/** What the engine puts into the conversation as it loads a skill. */
export const skill = (folder: string, body: string) => say('user', `Base directory for this skill: ${folder}\n\n${body}`)

/** The kept hand-over as the engine hands it in, under the id of its transcript row. */
export const keptHandOver = (row: string): SessionMessage => ({ ...say('assistant', HAND_OVER_WITH_WORKING_KNOWLEDGE), handle: row })

/** Raises a compaction of a conversation as the engine does, with the whole of the event's input, and answers what stood afterwards. */
export async function compact($: TestEngine, messages: SessionMessage[], rest: { instructions?: string; agentId?: string } = {}) {
  const { messages: stood } = await $.session.compact({ trigger: 'manual', messages, ...rest })
  return stood ?? []
}

/** Raises a compaction the mod did not start, of a conversation that holds no hand-over. */
export function compactByHand($: TestEngine, instructions?: string) {
  return compact($, [say('user', 'earlier talk')], { instructions })
}
