import type { Engine } from 'claude-code/testing'
import type { On, SessionCompactTrigger, SessionMessage } from 'claude-code'

import type { EngineBehavior } from './engine'

/** The conversation as `holdConversation` keeps it. */
export type HeldConversation = ReturnType<typeof holdConversation>

/**
 * Holds the session's conversation beneath the mod: stands for the summarizer, and compacts the
 * conversation as the engine does. `summarized` holds what each compaction that reached the
 * summarizer was told.
 */
export function holdConversation($: Engine, on: On, behavior: EngineBehavior) {
  const summarized: string[] = []
  let conversation: readonly SessionMessage[] = [{ role: 'user', text: 'earlier talk', toolUses: [] }]
  on('session.compact', (_, e) => {
    if (behavior.compactionBlocked !== undefined) {
      return { skip: behavior.compactionBlocked }
    }
    summarized.push(e.instructions ?? '')
    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })

  /** The conversation is compacted to these messages: no size to read is left, unless the test says that the context stands as it was. */
  function compacted(messages: readonly SessionMessage[]) {
    conversation = messages
    if (!behavior.compactLeavesContext) {
      behavior.tokens = undefined
    }
  }

  /** The conversation, as the session has written it, is compacted as the engine does it; a compaction that a hook leaves out answers why. One computed ahead of time installs nothing. */
  async function compactAs(trigger: SessionCompactTrigger, instructions?: string) {
    const words = [instructions, behavior.compactionWordsAdded].filter(Boolean).join('\n\n')
    const { skip, messages } = await $.session.compact({ trigger, messages: conversation, ...(words === '' ? {} : { instructions: words }) })
    if (messages !== undefined && trigger !== 'precompute') {
      compacted(messages)
    }
    return skip
  }

  return {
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
