import type { Engine } from 'claude-code/testing'
import type { On, SessionCompactTrigger, SessionMessage } from 'claude-code'

import type { EngineBehavior } from './engine'

/** The conversation as `holdConversation` keeps it. */
export type HeldConversation = ReturnType<typeof holdConversation>

/**
 * Holds the session's conversation beneath the mod: answers the mod's reads of its rows as `engine`
 * says, stands for the summarizer, and compacts it as the engine does. `summarized` holds what each
 * compaction that reached the summarizer was told.
 */
export function holdConversation($: Engine, on: On, engine: EngineBehavior) {
  const rowReads: string[] = []
  const summarized: string[] = []
  let conversation: readonly SessionMessage[] = [{ role: 'user', text: 'earlier talk', toolUses: [] }]
  // A read of the newest row answers two, as the engine does when one would part a call from its
  // result; a read of the rows after one answers what the test says was written since.
  on('session.messages', (_, e) => {
    rowReads.push(JSON.stringify({ last: e.last, after: e.after }))
    if (e.after !== undefined) {
      if (engine.rowsSince === 'throws') {
        return { deny: 'the transcript is locked' }
      }
      return { value: engine.rowsSince === 'refused' ? { deny: `no row ${e.after}` } : (engine.since ?? []) }
    }
    // A refusal answered in the rows' place resolves the mod's call; a hook's own refusal rejects it.
    if (engine.newestRow === 'refused') {
      return { value: { deny: 'the conversation is being swapped' } }
    }
    if (engine.newestRow === 'throws') {
      return { deny: 'the transcript is locked' }
    }
    if (engine.newestRow === 'empty') {
      return { value: [] }
    }
    return {
      value: [
        { role: 'user', text: 'a tool result', toolUses: [], uuid: 'the-row-before' },
        { role: 'assistant', text: 'ok', toolUses: [], uuid: 'the-newest-row' },
      ],
    }
  })
  on('session.compact', (_, e) => {
    if (engine.compactionBlocked !== undefined) {
      return { skip: engine.compactionBlocked }
    }
    summarized.push(e.instructions ?? '')
    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })

  /** The conversation is compacted to these messages: no size to read is left, unless the test says that the context stands as it was. */
  function compacted(messages: readonly SessionMessage[]) {
    conversation = messages
    if (!engine.compactLeavesContext) {
      engine.tokens = undefined
    }
  }

  /** The conversation, as the session has written it, is compacted as the engine does it; a compaction that a hook leaves out answers why. One computed ahead of time installs nothing. */
  async function compactAs(trigger: SessionCompactTrigger, instructions?: string) {
    const words = [instructions, engine.compactionWordsAdded].filter(Boolean).join('\n\n')
    const { skip, messages } = await $.session.compact({ trigger, messages: conversation, ...(words === '' ? {} : { instructions: words }) })
    if (messages !== undefined && trigger !== 'precompute') {
      compacted(messages)
    }
    return skip
  }

  return {
    rowReads,
    summarized,
    compactAs,
    /** Another mod has answered the compaction, and left the conversation as it was. */
    compactedElsewhere: () => compacted(conversation),
    /** The session has said this. */
    said(text: string) {
      conversation = [...conversation, { role: 'assistant', text, toolUses: [] }]
    },
    /** The conversation as it stands: what the session has written since the last compaction, after what that one left. */
    now: () => conversation,
  }
}
