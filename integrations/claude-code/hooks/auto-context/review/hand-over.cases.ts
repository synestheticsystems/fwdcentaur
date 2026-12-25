/**
 * What the last line of a hand-over is, case by case: a text, and the time that its last line gives, or
 * none where the text is no hand-over. The rule stands twice, in the mod (hand-over.ts beside this
 * file) and in the scripts (skills/auto-context/scripts/transcript.jq), and each is held to these.
 * The scripts' test, test-transcript.sh, reads what stands after the equals sign as JSON, so it is
 * written as JSON: quoted keys, no comment, no comma after the last of a list, and nothing after its
 * closing bracket.
 */
export const LAST_LINE_CASES: readonly { what: string; text: string; reviewedAt: string | null }[] = [
  { "what": "a hand-over whose last line gives the time to the minute", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a hand-over whose last line gives the time to the second", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40:07Z", "reviewedAt": "2026-11-03T21:40:07Z" },
  { "what": "a hand-over with blank lines after its last line", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\n \n\n", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a text that is that line alone", "text": "Record reviewed at 2026-11-03T21:40Z", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a hand-over that shows the last line of an earlier one above its own", "text": "The one before ended so:\n\nRecord reviewed at 2026-11-02T08:00Z\n\nNext: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a sentence that quotes the last line of a hand-over", "text": "The one before ends with: Record reviewed at 2026-11-03T21:40Z", "reviewedAt": null },
  { "what": "a hand-over shown as an example in a code block", "text": "It looks so:\n\n```\nNext: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\n```", "reviewedAt": null },
  { "what": "a hand-over with a line of words after its last line", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\n\nShall I write it so?", "reviewedAt": null },
  { "what": "a last line with words after the time", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z, in haste", "reviewedAt": null },
  { "what": "a last line that is indented", "text": "Next: land parity.\n\n  Record reviewed at 2026-11-03T21:40Z", "reviewedAt": null },
  { "what": "a last line whose time names no zone", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40", "reviewedAt": null },
  { "what": "a last line that gives the day alone", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03", "reviewedAt": null },
  { "what": "a hand-over with spaces after the time, on its last line", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z  ", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a hand-over with a tab after the time, on a last line that ends in a carriage return and a line feed", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\t\r\n", "reviewedAt": "2026-11-03T21:40Z" },
  { "what": "a last line whose time gives an offset", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40+00:00", "reviewedAt": null },
  { "what": "a last line whose time gives parts of a second", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40:07.123Z", "reviewedAt": null },
  { "what": "a last line in bold", "text": "Next: land parity.\n\n**Record reviewed at 2026-11-03T21:40Z**", "reviewedAt": null },
  { "what": "a last line with a byte order mark after the time", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\ufeff", "reviewedAt": null },
  { "what": "a last line with a next-line character after the time", "text": "Next: land parity.\n\nRecord reviewed at 2026-11-03T21:40Z\u0085", "reviewedAt": null }
]
