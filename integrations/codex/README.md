# fwd, the Codex plugin

This plugin lets a Codex thread work in a fwdcentaur project's graph as an agent of its own, with no user to name and no command to remember each session. Codex tells fwd which thread makes each tool call, so what a thread writes is attributed to that thread's principal, and a subagent's to its own (`docs/DECISIONS.md`, D141, "The daemon serves a CLI-aligned MCP interface with automatic caller attachment"). It brings:

- **The fwd tools**: the fwd CLI's commands, served by the fwd daemon on this machine, named by their words (`fwd task start` is `task_start`). Their rules, refusals and wording are the CLI's. Every project tool takes the project's name, since a tool has no checkout to find it from.
- **The skills** for each role: `fwd:fwd-lead`, `fwd:fwd-triage` and `fwd:fwd-implementer`.

Nothing here authenticates anyone. The daemon answers only processes on this machine, and the caller fwd attaches is what the local Codex reports, which a program on this machine could imitate: it attributes work, it does not secure it.

## What is here

- `.agents/plugins/marketplace.json`: the marketplace, named `fwdcentaur`, that lists the plugin.
- `plugins/fwd/plugin.json`: the plugin's manifest, in the portable Agent Plugins form, naming it `fwd`.
- `plugins/fwd/mcp.json`: the plugin's one MCP server, `fwd`, which Codex starts as `fwd mcp stdio`. It declares no authentication, since there is none: Codex 0.159.2 drops a stdio server whose entry declares `extensions.com.openai.auth` at all, even `{"type": "none"}` (checked 2026-10-09).
- `plugins/fwd/skills/`: the three skills.

`fwd mcp stdio` (`crates/fwd/src/mcp_stdio.rs`) is how a Codex thread reaches the daemon. The daemon listens on whatever port it got at its last start, which a URL written into the plugin would not follow, so Codex starts the fwd binary instead. Before each message it finds the daemon as every fwd command does, the one the port file names answering as that instance, starting it when none runs, and passes the message to the daemon's `/mcp` unchanged. A daemon that restarts, on the same port or another, costs a thread nothing but a call in flight, and a call whose connection broke after it was sent is answered with an error saying it may have been made, never sent twice. The plugin installs no hooks.

## Installing

Once per machine, with Codex 0.159.2 (checked 2026-10-09).

1. Install fwd from the checkout, in a build that has `fwd mcp stdio`: `cargo install --path crates/fwd`. Codex starts `fwd` by name from the `PATH` it starts MCP servers with, which must include `~/.cargo/bin` (see "The relay's environment", below).
2. Add the marketplace and the plugin. The marketplace lives at `integrations/codex`, not at the repository's root, so Codex does not find it in the checkout on its own; add it once:

   ```sh
   codex plugin marketplace add /path/to/fwdcentaur/integrations/codex   # the checkout, not a worktree that may go away
   codex plugin add fwd@fwdcentaur
   ```

   In the ChatGPT desktop app, restart the app after adding the marketplace; the plugin is then also offered in the Plugins Directory under fwdcentaur. Installing copies the plugin into `~/.codex/plugins/cache/fwdcentaur/fwd/<version>/`, and Codex runs that copy.

Nothing else is needed. Codex asks before a fwd tool runs as your approval policy says, as it does for any MCP server: it asks you, and the call runs once you allow it (checked with an approval policy that asks, 2026-10-09).

Only a client that runs with no one to ask, a `codex exec` worker or a thread whose approval policy is `never`, needs the tools approved beforehand, since Codex refuses a call that needs approval where it may not ask. If you run such a client, you may approve fwd's tools for it in that client's configuration:

```toml
[plugins."fwd@fwdcentaur".mcp_servers.fwd]
default_tools_approval_mode = "approve"
```

That lets every fwd tool run without asking, the ones that write to the graph included. It is a choice for unattended clients, not part of installing.

A thread's sandbox does not hold back the tools: a thread with a read-only sandbox called them (checked 2026-10-09).

### The relay's environment

Of the variables in its own environment, Codex hands the relay `HOME`, `PATH` and `TMPDIR` (besides a few the shell sets, and its own `PLUGIN_ROOT` and `PLUGIN_DATA`); it filters out the rest, `FWD_DATA_DIR`, `FWD_RUNTIME_DIR`, `FWD_PROJECT` and `FWD_AS` among them, and a plugin's server has no setting to pass one on: `env_vars` under `[plugins."fwd@fwdcentaur".mcp_servers.fwd]` is not applied (checked 2026-10-09). So:

- The relay always uses fwd's default directories: the data folder under your home, and the runtime folder `$TMPDIR/fwd-<uid>`, where the daemon's port file and locks are. It reaches the daemon a terminal's fwd reaches only when both see the same `TMPDIR`; on the machine this was checked on there is one runtime folder, so they do, but not every way of starting Codex has been checked. If you run fwd with `FWD_DATA_DIR` or `FWD_RUNTIME_DIR` set, Codex's threads do not reach that daemon; the plugin offers no way to point them elsewhere, and none should be improvised by hand, since a relay that found another runtime folder over the same data folder would start a second daemon on the same databases.
- `fwd` is found on Codex's `PATH`. A desktop app started from the Dock may not have `~/.cargo/bin` on its `PATH`. After installing, check that the plugin's `fwd` server connects (in a thread, call fwd's `whoami`); if Codex cannot start it, put `fwd` where that `PATH` looks, a link in `/usr/local/bin` for instance (`ln -s ~/.cargo/bin/fwd /usr/local/bin/fwd`), and restart the app. Whether the ChatGPT desktop app's `PATH` includes `~/.cargo/bin` has not been checked.

## Checking it works

1. `codex mcp list` shows `fwd`, with command `fwd` and args `mcp stdio`, enabled. It reads the configuration only; it does not start the server.
2. In a new thread, ask Codex to call fwd's `whoami` for your project. That starts the relay and the daemon if need be. `subject` is `codex:<the session's root thread>/<this thread>`. `whoami` makes no one, so until the thread names itself or calls a tool that acts as it, `principal` is `null`.

### When the model cannot see some fwd tools

Codex shows the model the MCP tools of plugins like this one, in the portable form (a `plugin.json` at the plugin's root, with the Agent Plugins schema), only within one budget of 64,000 bytes of tool definitions that all of them share (by Codex's source at 0.169.0, and the same at 0.159.2). A tool past it is not shown to the model and `tool_search` does not find it, though Codex still runs it when it is named exactly. Codex does not say that it left a tool out.

fwd takes up to 59,000 of those bytes, which leaves 5,000 for your other plugins of this form. With fwd alone every tool is shown. With others installed, which tools are left out follows from the order Codex goes in, by the name of the tools' server and then by the tool's own:

- Plugins whose server's name sorts before `fwd` are counted first. Where they take more than 5,000 bytes, some of fwd's tools may be left out, those late in name order first (`task_*`, `unlink`, `whoami`); a small one may still fit after a larger one did not.
- Plugins whose server's name sorts after `fwd` are counted after it. Where they need more than what is left, it is their tools that are left out.

To see whether this has happened, ask a thread for the tool by its name, `whoami` for instance. If it says that the tool does not exist, see which plugins are installed (`codex plugin list`). The same goes for a tool of another plugin that is missing since you installed fwd. Removing plugins you do not use is one way out. The other is to run fwd as a server you configure yourself, which is outside the budget (`docs/design/mcp.md`, "Transport"). Name it `fwd`, as `[mcp_servers.fwd]`: it then takes the place of the plugin's server of that name (by Codex's source at 0.169.0), and the whole budget is left to your other plugins. Nothing in fwd works around the budget, and nothing here changes your configuration.

If the call says the running daemon predates the MCP endpoint, restart it (`fwd daemon stop`, then any fwd command) after installing the new fwd.

## Updating

After pulling a fwdcentaur that changes the plugin, run `codex plugin add fwd@fwdcentaur` again, which replaces the copy Codex runs, and start a new thread (or restart the desktop app). A change to `fwd mcp stdio` arrives with `cargo install`; a change to the tools also needs the daemon restarted (`fwd daemon stop`, then any fwd command), since the daemon serves them.

## Who a thread is

A thread's first call that acts as it, a write or a read of what is its own (`context`, `inbox`, `inbox_pop`, `task_next`, `task_list` and `memory_list` of its own, `session_fading` of its own session), gives it a principal of its own: an implementer named `codex-` and part of the thread's id, whether the thread is a top-level one or a subagent. It then selects another role with `principal_role` and takes a name with `principal_rename`, keeping one principal. Or it names itself first with `principal_add`, which the skills tell it to do. Each subagent is its own caller. A thread resumed later is still the same principal. No tool takes a user to act as. Discovery (`project_list`, `whoami`) makes no one, and neither does a read that names a session (`context` and `session_fading` with `session`) or another principal (`inbox` with `for`), nor `memory_list` with `all`, nor `memory_show`. Typed in the thread's shell, a command makes no principal but `fwd principal add`: what acts as the thread is refused there until the thread has named itself ("Without the plugin", below).

A call Codex did not make for a thread, one without the thread and turn Codex attaches to a model's call, is refused rather than attributed to anyone.

### An existing principal

A principal that a thread worked as by `--as`, and that no agent is bound to, the thread binds to itself, once, from its shell: `fwd --as <its name> principal bind <its name>`. The page of the thread's session then shows that principal's work. One that had retired is retired still, and the thread's commands that name no principal are refused their writes until the thread brings it back, as the bind says on standard error: `fwd principal add <its name>`, with neither `--as` nor `FWD_AS`. In a Codex started from a Claude Code session the shell is not known as the thread's, and the bind is refused. A lead that no thread is bound to, such as one another harness held, you can bind to a Codex thread, from a terminal: `fwd admin bind <its name> --subject codex:<session>/<thread>`, where the `whoami` tool in that thread shows the subject. Do either before that thread calls anything but `whoami` or `project_list`. Any other call, a read of the thread's own inbox or tasks or a write, even one that is refused, makes the thread a `codex-…` principal of its own; retire that one first (`fwd principal retire <its id>`), and your bind then takes the thread, while the thread's own is still refused. Yours binds only a lead at work that no one is bound to, to a subject no principal at work holds, and retires or replaces nothing itself.

## Not yet

- **Waking an idle thread.** A lead's notifications are meant to reach it through a watcher that sets itself up, with nothing to arm and no model turns while nothing arrives (D140, "A lead receives inbox notifications through an automatically established watcher"; task JpOUl0V6, "Local inbox delivery"). The ChatGPT desktop app offers no supported way for another program to start a turn in one of its threads, so for now a thread sees its notifications when it reads its inbox, and the skills tell agents not to poll for them. The daemon's MCP endpoint has a place for a delivery adapter to hear of each calling thread, so a working adapter needs nothing from the plugin unless it needs the host to announce a thread before its first call.
- **Triage on Sonnet.** The triage agent is a Sonnet agent (D129, "The triage agent is a Sonnet agent that annotates and relays"), and Codex's own subagents run OpenAI's models, so a Codex lead never spawns one as triage: it launches a persistent Claude agent on Sonnet where it has a way you authorized to do so, else asks you to start one (`integrations/claude-code/README.md`).

## Without the plugin

The CLI works in Codex as anywhere: `fwd` in a shell. fwd knows a command typed in a thread's shell as that thread's, by two variables Codex sets there, `CODEX_SESSION_ID` and `CODEX_THREAD_ID` (not in a Codex started from a Claude Code session, where `--as` names the thread's principal), and under the subject the thread's tool calls have, so a thread has one principal in a project whichever way it works. `fwd principal add <name> --role <role>`, with neither `--as` nor `FWD_AS`, names a thread that has no principal in the project yet (one that has takes a name with `fwd principal rename`), and says so on standard error; the thread's commands act as that principal from then on. Until then a command that names none acts as no one, and never as you, the project's person: it reads the graph, and is refused every write, and every read of its own inbox, tasks or memories, with the command that names the thread. Once that principal has retired, a write is refused with the command that brings it back. `--as` and `FWD_AS` name a principal there as in any other shell, and bind nothing. `fwd whoami` shows the thread under `codex_thread`, whoever the command acts as (`docs/design/agents-and-inbox.md`, "A Codex thread's shell").

The two variables are all that tells fwd whose command it is, so they bear on what you run yourself:

- **You, in a thread's shell.** fwd cannot tell you from the thread: give `--as <your name>` on every command. Without it, what you write is refused while the thread has no principal at work, except `fwd principal add`, which then names the thread, not the helper you meant to add; and once the thread has one, what you write is written as that principal, with no warning. Whether a command you type in Codex's own app carries the variables is not known.
- **A script started from a thread's shell** inherits them, so an `fwd` in it that names no principal is the thread's: its writes are refused while the thread has no principal at work, except a `principal add`, which names the thread, and are written as that principal once it has one. A script that is to act for you takes both variables out (`env -u CODEX_SESSION_ID -u CODEX_THREAD_ID <the script>`), or gives `--as`.
- **One variable without the other**, or with a value that is no id, is half a thread: a command that names no principal is refused before it runs, and says what each holds, unless it names the session it reads of, such as `fwd context --session <session>`. Give `--as`, or set both, or neither.
- **The machine's commands** (`admin`, `daemon`, `init`, `ui`, `project`) are no agent's, and run in a thread's shell as in yours, `fwd admin bind` among them.
- **A Codex started from a Claude Code session** is not known as a thread. Its commands that name no principal act as no one where an agent of that session is bound, and as you where none is.
