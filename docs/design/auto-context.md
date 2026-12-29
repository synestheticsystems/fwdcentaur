# Auto-context: the automatic reset of a session's context

A Claude Code session has a context of limited size. Auto-context resets it before it is full, so that the session goes on by itself with what it needs: the session reviews the record it keeps, writes a short note, the hand-over, is compacted to that note, and is started again. It is part of the fwd plugin for Claude Code (`integrations/claude-code/`) and has three parts:

- **the mod**, `hooks/auto-context/`: a hooks module, code that Claude Code runs inside the session. It decides when a reset is due, asks for the review, compacts and starts the session again.
- **the skill**, `skills/auto-context/SKILL.md`: the steps of the record review and the form of the hand-over.
- **the scripts**, `skills/auto-context/scripts/`: `review-inputs.sh` prints what a review reads first, `user-messages.sh` the user's own words from a transcript, `hand-over.sh` one hand-over from it, and `after-compaction.sh` what a session is told after a compaction. `transcript.jq` says for all of them which rows of a transcript are the user's own words, and what a hand-over is known by.

A second skill, `skills/handoff/SKILL.md`, runs the same review for work that passes to another agent or a fresh session ("Passing the work on", below).

## Why the reset is managed

A plain compaction summary cannot tell a ruling from a remark, cannot correct a note that went stale, and says what the work is for in a line. The session that wakes up on it follows its rules and has stopped steering by its aims. So this project's rule for its own agents is that plain auto-compaction is off and this reset is the one they get (`../DECISIONS.md`, D197, "No agent session runs plain auto-compaction: the managed reset is the only one"). The plugin itself changes no setting of Claude Code's. The review corrects the record where it lives, in fwd and in memory (D196), and the hand-over opens with the intentions the work operates under and an assessment of each (D198).

## Off until it is turned on

The plugin's option `autoContext` turns the reset on, and it is off by default: a plugin that someone installs for its other parts does not take over their sessions' context unasked. While it is off, the module registers no hook, so a session is asked for nothing and its compactions are passed on as they came, and `after-compaction.sh` prints nothing. The engine hands a plugin's hook the options that a person has set, as `CLAUDE_PLUGIN_OPTION_<KEY>`, and none that stands at its default, so the script takes a missing one for off. Both skills can still be run by hand: they say how to gather what the mod would have gathered.

## One reset, from start to end

1. **The size is reached.** The plugin's option `autoContextThreshold` sets the context size at which a review is due. The mod reads the size as each turn of the main conversation ends and after each batch of its tool calls. In a session whose context window is no larger than the threshold no review is asked for, and no turn is told to end or ended. Its compactions are answered or instructed like any other's ("What the compaction keeps", below).
2. **The review.** At a turn's end past the threshold the mod runs the skill's command. The review corrects the record and prints the hand-over, whose last line is `Record reviewed at <time>`.
3. **The compaction.** On that line the mod runs `/compact`, once.
4. **The new start.** The mod starts the session again, to go on from its hand-over.

Where the mod stands is one value of the session's state, `AutoContextState` in `types/index.d.ts`: watching, reviewing, compacting or measuring. It outlives a reload of the module. It does not hold the threshold, so a session that already runs takes a changed one up.

### A turn that runs past the size

One turn can run for hours, far past the size where the reset is due. Twice between 2026-11-15 and 2026-12-16 one ran to where the review no longer fit in the window: nothing was handed over, and the session answered nothing until something compacted it. So a running turn that passes the size is told, once, to bring its work to a point where it can be left and end. One that runs on is ended, 50,000 tokens further. After a dropped reset the 50,000 are counted from the size at which it was dropped, and after a wait for growth that a rewind ended, from the size that ended it ("What is the person's", below).

One limit is left open. The size is not watched from the moment a review is asked for until its reset is settled, so that the review is neither told to end nor ended. A turn that queued input starts ahead of the review is not told or ended either, however long it runs, and it can come to the window's edge, as one has in a real session.

Once a turn has been cut off in a review that a reset waits for, or ahead of one, the size is watched again: the next turn can be one that input begins, and run for hours. It can as well go on with the review, which the mod cannot tell, and told to end at once it would then leave the hand-over out. So it is told only once the context has grown by 100,000 tokens past the size at the cut-off, and is ended 50,000 further. Where the context has shrunk since, as a rewind leaves it, both are counted from the smaller size. A size below the threshold that a running turn shows decides nothing more: whether another hand has made the reset is decided once, as the turn ends.

### Finding the hand-over

A hand-over is not always its turn's last answer. Input queued while the review ran, a person's message or a subagent's report, is taken up as the hand-over's response ends, and the turn goes on with it. Were the last answer read alone, such a hand-over would get no compaction. So at a review's end the hand-over is looked for in everything the session wrote since the review was asked for, or since the agent started one of its own accord. The line it is known by, `Record reviewed at <time>`, counts only as the last line of its message, in the mod and in the scripts alike: a session can quote that line, or show a hand-over as an example. The rule stands once in TypeScript and once in jq, and `review/hand-over.cases.ts` is one set of cases that both are tested against.

A review can also end with no hand-over at all. Left there, a session whose turn the mod ended would stand with its work cut off. So the review is asked for once more at once, and after the second the reset runs without one: its compaction goes to the summarizer, told that the record may not match the conversation. A review whose turn was cut off is not counted among the two: it has not failed, and however many are cut off, none of them brings a compaction without a hand-over.

### What the compaction keeps

A hand-over with a working-knowledge section was written to be all the session knows, and a summarizer would reword it. The mod answers that compaction itself: the conversation becomes a short note and the hand-over, kept as the session's own message, and no summarizer runs. A turn can start between the hand-over and the compaction, since the engine lets a background task's queued notification in first, so what was said after the hand-over is kept after it as it stood, up to a bound. A hand-over that an earlier reset kept is not kept again: the session has gone on from it since, and a compaction that did so would leave the conversation as it is. A compaction is not handed the text of the skills loaded before it, so the hand-over names the ones still in force and the note has the session load them again.

Any other compaction goes to the summarizer, told to open its summary with the intentions. That holds for one that a person or the engine starts as much as for the mod's own.

After every compaction `after-compaction.sh`, a `SessionStart` hook of the plugin, says where the transcript is and prints the hand-over the session wrote before it. It would print a kept one a second time, so the mod tells it which transcript row was kept, in the field `auto_context_kept_row` of what the hook reads. A row it is not told of, or cannot match, it prints: a hand-over said twice, never one lost. Where the conversation went on after the hand-over, it says so first, and that what the user said there takes precedence over it. Where it cannot read the transcript, it says why.

### Whether the compaction worked

What a compaction left cannot be read as it ends: the context's size is absent until the next response. Read as nothing, it would call every compaction done, and a context that was still large would bring the next review with the first turn and the next compaction after it, with nothing to end the round. So the reset stays open until a size is read. The session is started, since only a response gives one, and the first size says which it was. Below the threshold the reset is done. At the threshold still, the compaction left the context as large as before, and is tried once more; after the second the mod gives up, says so, and waits for the context to grow. Where the `/compact` is refused, or the size can be read at once and is as large as before, no reset was made and no start follows. The session then stands idle, so the mod says what came of the `/compact`, and that it is tried once more at the end of the next turn.

### The new start

A reset often comes with work in flight that only the session looks after, and a session left to wait there stands still until somebody writes: of 213 resets from 2026-11-15 to 2026-12-16, a person had to start 107 again, 35 of them with nothing but a full stop. So the mod starts the session after a compaction that it ran. A session with nothing to do says so in a line. After a `/compact` the person typed, what comes next is theirs.

## Whose review it is

A review is what a reset waits for, so the turn it runs in is neither told to end nor ended, and who started it decides what follows its hand-over. The engine expands the skill's text the same way for the main conversation and for a subagent and does not say which, so each start is taken from where it can be told apart:

- the mod's own, from the words it asked with, which the skill's text carries, whatever the skill is called: another mod can answer the command with a skill of its own;
- the person's, from the command raised just before the text of a review's skill is expanded, by its full name or its bare one, since an engine may raise a command by the name it was typed by;
- the agent's own, from the main loop's call of the Skill tool, which names the skill too.

The mod compacts after its own review. After the agent's own it does so where the turn had been told to end, or where it was waiting for a review it had asked for. Who started the review is kept in the session's state and forgotten when the turn ends.

The command of a review that the mod asked for cannot be taken back out of the queue. Where its reset is dropped, or goes on without it, before the review has begun, the review would run whole, with the context at its fullest, and no reset would follow its hand-over. So the mod answers it with one line in place of the skill's text: the review is no longer due, do nothing for it, end the turn. The mod knows the review by the size it was asked at, which those words name, so the line answers an earlier request as well where the review has been asked for again. It answers any request of the mod's that comes while the mod has none outstanding, as while it waits for a review of the agent's own, or once the person has raised a review of theirs or the work is being passed on. Of two requests at one size either command can begin the review; the request ends with it, so the other is answered with the line. A refusal can come late too: a request has an id in the session's state, which its refusal is known by, so that of an earlier one changes nothing for the one that took its place. Where a request has ended with no review of the mod's begun, as with one that is refused while the agent runs a review of its own, the review is asked for again at the next turn's end that brings an answer and no hand-over.

## Passing the work on

A handoff is not a reset: the work goes to another agent or a fresh session, whose reader has nothing but the hand-over, and what becomes of this session is the person's to decide. So the skill `fwd:handoff`, typed `/handoff`, is a skill of its own, and the mod leaves all that follows it to the person, as it does after a review they typed. That holds as well when the session's own agent loads the skill, even in a turn that was told to end: the mod knows by the skill's name that this review is not one a reset waits for. One gap stays open: where another mod answers a typed `/handoff` with a skill of another name, no compaction and no start follow, but that turn is still told to end, and ended, as any other is, since a subagent's load of any skill would otherwise pass for the person's review.

The last item of the hand-over, before its last line, is a line that starts the other agent. It holds the command that prints the hand-over. That command names it by the time on its last line, since this session can go on and write another before the other agent starts.

The steps of the review stand once, in the text of the `auto-context` skill. The automatic review is the frequent one and runs with the context at its fullest, so it has them without a request spent on reading them; the handoff skill has its agent read that file. A file that is read is not filled in as a loaded skill is, so the handoff skill gives the values of the two placeholders in the steps. It never has its agent load the other skill: that would bring the steps, and what is gathered for a review, into the context a second time, with a last heading that does not hold for a handoff. What holds only for a session that goes on after its own reset stands in the `auto-context` skill under a last heading, outside the steps.

## What is the person's

The mod keeps out of four things.

- **A turn that was cut off** is itself followed by no review, compaction or new start, whatever the mod had under way. The engine reports such a turn as aborted and names no cause: the person's Stop does it, and input that arrives while the turn runs can do it too. What the mod does next turns on how far the reset had come.
  - Where its `/compact` was still to make the reset, the reset is dropped. That `/compact` waited to run, and is left out when its turn comes; or it had left the context as large as before, and is not tried a second time. Nothing else would show the person why no compaction followed the hand-over, so the mod says it in one notice, which names no cause either. Where the turn was cut off before any response gave the size that the compaction left, the notice comes with the first size that shows it as large as before.

    The reset is still due, so the review is asked for again at the end of the next turn that ends with an answer. The session can stand far past the threshold by then: the next running turn is told to end at the mod's first look, and is ended 50,000 tokens past the size at which the reset was dropped. Counted from the threshold, that turn could be ended with no warning. Where the agent runs the review itself in that turn, and the dropped reset's `/compact` has still not had its turn, that `/compact` makes the new reset, and no second one is queued behind it.
  - Where the mod was waiting for a review it had asked for, the review stays asked for, and the mod says nothing. Input that ended the review's turn begins the next one, and that turn can end in two ways. It has gone on with the review and written the hand-over, or the hand-over stood already as the turn was cut off: the compaction and the new start follow, as after a review that nothing cut off. Or it has answered the person and left the review: the review is asked for again at the end of the first turn that ends with an answer. Were the mod to wait for growth here, a session past its threshold would stand with its hand-over written until someone typed `/compact`.
  - Where the session's own agent ran the review in a turn that had been told to end, the same holds: the agent's review stands in the place of the one the mod was about to ask for. A review that it ran in any other turn is left alone, hand-over and all, and the mod says nothing and lets the context grow by 100,000 tokens before it asks for one.
- **A review the person started, and a handoff whoever started it,** leave the compaction to them, and a new start that an earlier reset still owes is not brought. Such a review takes over one that the mod or the agent had started, and the mod says that its own reset is dropped. That holds too where the turn of such a review is cut off, and where it ends before any response gave the size that a compaction left: that compaction is then not tried again. The mod then waits for the same growth of 100,000 tokens. It counts the growth from the size at which it stepped back, and stops waiting once the context has shrunk below that size. A rewind can leave the context past the threshold still: the next running turn then has its 50,000 tokens from the size to which the context had shrunk, as after a dropped reset.
- **A compaction by another hand,** the person's `/compact` or the engine's own, ends the reset the mod had under way, wherever it stood. The review it was waiting for leads to no second compaction, a `/compact` of its own that still waits is left out, and no new start comes. The mod watches from the threshold again. A context that is below the threshold as a turn ends says the same, where the mod was waiting for a review or had a `/compact` still to try.
- **The start, once the person has written** since the compaction began: their message starts the session, and the mod's own start is left out. A message that entered earlier, while the `/compact` waited its turn, was answered before the compaction and starts nothing after it, so the mod's start still comes. What the person types while the compaction runs is held by the engine until it is over, and enters only after the compaction's result has come back to the mod. So the start stays owed until the session has stood idle for a moment, and goes in only then.

## What the review is given

A review re-reads the whole conversation with every request it makes, so it should spend none on fetching what it reads first. As the skill of a review loads, `auto-context` or `handoff`, the mod runs `review-inputs.sh` and puts what it prints at the end of the skill's text: the time, the session's Active Intentions as fwd holds them (`fwd context`), the user's own messages since the last review, and the state of the repository in the working directory. The skill's text runs no command of its own, so a script that fails cannot keep it from loading; the review then runs the script itself. The script is run only for these two skills as this plugin brings them, since a repository can ship a skill of the same name.

The transcript of a long session runs to hundreds of megabytes, and what the review needs of it is a few kilobytes. So the script goes through it once, and parses only the lines that can hold the user's words or a review's last line. The mod gives it two minutes, four times what the engine would, since a busy machine can hold up even that; a script that is still running then is stopped, and the review fetches its inputs itself.

## What is held where

The session's state holds what must outlive a reload of the module: the phase, and whose review runs. The module's own variables hold what a copy of the module has heard for itself: whether a turn runs, how many prompts of the person's have entered, the start that is owed, which reset a queued `/compact` is to make, and which row was kept. Each is lost at a reload, and the comment on each says what that costs. The new start is decided on these variables alone, with nothing awaited, so that nothing changes between the look and the start; and only the module's one clock brings it, since the engine stops that clock when it replaces the copy.

The engine knows the mod by the plugin's name: the session's state stands under `fwd`, a command or a prompt of the mod's has the plugin `fwd` as its origin, and its options, `autoContext` and `autoContextThreshold`, stand among the plugin's, which is why their names say whose they are.

## Where the code is

In `integrations/claude-code/hooks/auto-context/`, each file with its tests beside it, but for `state.ts` and `words.ts`, which the tests of the files that use them hold:

| File | What it holds |
|---|---|
| `register.ts` | the switch and the hooks, and nothing more |
| `state.ts` | where the mod stands, in the session's state |
| `turn.ts` | what the context's size means for a running turn, and what a turn's end leads to |
| `review/request.ts` | asking for a review |
| `review/starter.ts` | whose review it is |
| `review/hand-over.ts` | finding the hand-over that a review wrote |
| `review/inputs.ts` | gathering what the review reads first |
| `reset/compaction.ts` | queueing the mod's own `/compact`, and what it came to |
| `reset/answer.ts` | what any compaction is answered or told, and what one by another hand ends |
| `reset/kept.ts` | what a compaction keeps |
| `reset/new-start.ts` | the new start and its clock |
| `words.ts` | what the mod tells the session and the summarizer, and how it shows the person a notice, whose words stand where it is given |
| `testing/` | the stand-in engine and conversation that the tests share |

`claude plugin validate integrations/claude-code` reads the module as the engine will, and `claude plugin test integrations/claude-code` runs its tests in the engine. Run both before a change is committed: a module that the engine refuses does not load, the plugin's other hooks and its skills still work, and the session then looks normal and has no reset. The scripts carry their own tests, which `cargo test -p fwd --test auto_context` runs, with a test of what the text of one skill relies on in the other's.
