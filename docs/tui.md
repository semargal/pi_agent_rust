# Interactive Interface (TUI)

[Documentation home](README.md) · **Audience:** people using Pi in a terminal.

Pi's interactive mode provides a full-screen terminal UI for chatting, streaming
responses, and managing sessions.

## Stacks and launch flags

| Invocation | Stack | Notes |
|---|---|---|
| `pi` | FrankenTUI (`ftui`, default since v0.4.0) | Alternate screen; markdown render cache; busy spinner chain; inline ask cards |
| `pi --inline` | FrankenTUI, inline | UI drawn at the bottom of the terminal; shell scrollback preserved |
| `pi --classic` | charmed_rust / bubbletea (`src/interactive.rs`) | Previous stack, kept until removal; aliases `--classic-tui`, `--charmed`, `--bubbletea` |

The stacks share the agent-event vocabulary (`PiMsg`), keybinding catalog,
autocomplete infrastructure, and session persistence. Both interactive stacks
support `/goal` (first released in `v0.9.0`). See
[goal availability](goal-mode.md#availability) before trying the examples.

## Layout

### Header
Shows high-level session context (current model, status, hints). Exact contents
may vary as the UI evolves.

### Conversation View
The main area shows the conversation history.
- **User messages**: Highlighted in accent color.
- **Assistant messages**: Rendered as Markdown.
- **Thinking blocks**: Muted and italicized.
- **Tool calls/results**: Structured blocks showing tool execution and output.

### Editor
The input area at the bottom.
- **Single-line + multi-line editing** (see shortcuts below).
- **Autocomplete** for `@file` references, `/commands`, and resource names.
  The menu also opens while the agent works: Up, Down and Tab move or take a row,
  and Enter with a row selected takes it without sending anything. Enter with no row
  selected sends or queues the message as usual. Escape closes the menu first; the next
  Escape stops the agent. A command taken from the menu never runs during the turn.
  The first `@` shows its list as soon as the file list has loaded. `/theme`, `/thinking`,
  `/provider` and `/compact` offer their values. The default UI lists its own commands
  too, such as `/provider`, `/context`, `/skills` and `/status`.
- Paste and editing behaviors follow the configured keybindings.
- Pasted images (Ctrl+V) are saved in the `pastes` folder of the config directory.
  At the start, Pi deletes `pi-paste-*.png` files there that are older than 7 days.

### Footer
Displays session statistics and status.
- Token usage (input/output) and estimated cost.
- Editor mode hints (Single-line vs Multi-line).
- Current status messages.

## Display Controls

| Action | Shortcut | Description |
|--------|----------|-------------|
| **Toggle Thinking** | `Ctrl+T` | Hide/show thinking blocks to reduce noise. |
| **Scroll History** | `PageUp` / `PageDown` | Scroll conversation view. |

## Operator Telemetry

Setting `PI_PERF_TELEMETRY=1` enables bounded in-process timing samples for
operator diagnosis during long swarm runs. The samples are timing-only: they do
not include prompts, tool arguments, provider payloads, transcript text, or
credentials. Runtime summaries use the `pi.operator_tail_latency.v1` schema and
include p95, p99, and p999 windows for provider streaming, local tools,
extension hostcalls, session append/index work, and TUI render phases.
Frame-budget snapshots use the `pi.tui.frame_budget.v1` schema for large
conversation, tool preview, model selector, branch picker, and tree selector
surfaces. The deterministic regression evidence for those snapshots is recorded
in `docs/evidence/large-session-tui-frame-budget.json`.

This telemetry is an operator handoff aid, not release performance evidence.
Release-facing speed claims still require the measured artifacts and freshness
gates under `tests/perf/reports/`, `docs/evidence/`, and the perf SLI contract.

## Navigation & Overlays

### Keyboard shortcuts (`/hotkeys`)
Use `/hotkeys` to see the current shortcut list (including any user overrides
from `~/.pi/agent/keybindings.json`).

## Slash commands

Type a slash command into Pi's message editor (prefix with `/`) and press Enter.
Use `/help` to see in-app help, or type a prefix such as `/go` and press Tab
to complete a command. These are interactive commands, not shell subcommands.

The table below covers commonly used commands on current `main`. Interface
exceptions are marked explicitly. A published release can predate these docs;
check the full `pi --version` output, including the commit hash.

| Command | Description |
|---------|-------------|
| `/help` (`/h`, `/?`) | Show help text and shortcut tips. |
| `/goal [status]` | Inspect an objective and its review receipt. **Shipped in v0.9.0.** See the [goal quick start](goal-mode.md#terminal-quick-start) for create, step, run, pause, and complete. |
| `/login [provider]` | Login/setup credentials (OAuth for built-ins; API key prompts for supported providers). Run without args to see status table. |
| `/logout [provider]` | Remove stored OAuth credentials. |
| `/clear` (`/cls`) | Clear conversation view/history. |
| `/model [id|provider/id]` (`/m`, `/models`) | Show or change the current model. |
| `/provider [name]` | List the providers and open the models of one. Turns on the bundled Claude Code provider when it is off, or says what is missing. FrankenTUI only. |
| `/thinking [level]` (`/think`, `/t`, `/effort`) | Set thinking level (`off|minimal|low|medium|high|xhigh|max`). |
| `/scoped-models [patterns\|clear]` (`/scoped`) | Show or set model patterns used for Ctrl+P cycling. |
| `/history` (`/hist`) | Show input history. |
| `/export [path]` | Export conversation to HTML. |
| `/session` (`/info`) | Show session info (path, tokens, cost). |
| `/settings` | Open settings selector UI. |
| `/theme [name]` | List or switch themes (see `docs/themes.md`). |
| `/resume` (`/r`) | Pick and resume a previous session. |
| `/new` | Start a new session. |
| `/copy` (`/cp`) | Copy last assistant message to clipboard. |
| `/name <name>` | Set session display name. |
| `/hotkeys` (`/keys`, `/keybindings`) | Show keyboard shortcuts. |
| `/changelog` | Show changelog entries. |
| `/tree` | Show session branch tree summary. |
| `/fork [id\|index]` | Fork from a user message (default: last on current path). |
| `/compact [shake\|aggressive] [notes]` | Compact older context with optional instructions; `aggressive` keeps a smaller recent window, and `shake` drops bulky old tool output without a model request. |
| `/compact auto [percent\|off]` | Default UI only. Show, set (1 to 100, turns automatic compaction on) or turn off the automatic compaction trigger. It does not start a compaction. |
| `/shake [notes]` | Alias for `/compact shake [notes]`. |
| `/reload` | Reload skills/prompts from disk. |
| `/template <name> [args]` | Expand a prompt template by name. |
| `/<skill> [args]` | Run a skill by its bare name. A built-in command, extension command or prompt template with the same name wins; use `/skill:<name>` then. |
| `/share` | Upload the current branch as bounded HTML to a secret, unlisted GitHub gist and show its URL. Secret gists are not private; anyone with the URL can view them. Pi redacts recognized secrets and the exact workspace cwd, but the transcript may still contain other sensitive local context. |
| `/exit` (`/quit`, `/q`) | Exit Pi. |

Language-server operations use the agent-facing `lsp` tool, not a `/lsp`
command. Ask Pi to use LSP in ordinary language; see
[supported servers and setup](lsp-configuration.md).

### Editing a forked message

`/fork` returns the selected message to the editor without submitting it.
Image, audio, and video attachments retain their original bytes and order in
both terminal interfaces, even if the original files have moved or changed.
Edit the prose and press Enter to send it with those attachments. Clearing
only the prose permits an attachment-only prompt; Ctrl+C clears the entire
fork draft. Fork drafts wait behind newer text and private input prompts.
While reviewing a structured fork draft, text is sent literally: file
references and slash commands are not expanded again. Clear the draft to
start a new command.

### Model selection
- Use `/model` to switch models (by `provider/id` or fuzzy match).
- Some builds also define shortcuts like `Ctrl+L` (model selector) and `Ctrl+P`
  (cycle models). If a shortcut appears in `/hotkeys` but does nothing, it
  hasn’t been wired in that build yet.

### Session Picker (`/resume`)
Browse and resume previous sessions without restarting Pi.
- `Enter`: Select session
- `Ctrl+D`: Delete session (with confirmation)

### Tree Navigator (`/tree`)
Visualize the conversation branching structure.
- `Up` / `Down`: Navigate nodes
- `Enter`: Switch to selected node (forks if not a leaf)
- `Ctrl+U`: Toggle user-only view (hides assistant/tool noise)

### Settings (`/settings`)

On the default FrankenTUI stack, `/settings` or **F2** opens an editor for
automatic retry and provider fallback, automatic context compaction, the
"Compact at" share of the context window (40, 50, 60, 70, 80 or near full),
steering and follow-up delivery, image resizing, persistent activation of the optional
`eval`, `github`, `security_scan`, and `subagent` tools, thinking-block
visibility, transcript spacing, the double-Escape action, and completion menu
height. It also holds three optional features, which are off by default and
saved to your own settings file: input keys (normal or Helix), next-message
suggestions, and the Claude subscription provider (see
[Settings](settings.md#optional-features-and-the-first-start-screen)). Type to filter
the list, press Enter to choose a setting, and press Enter again to save the
selected value. Escape returns from a value list to settings, then closes the
editor. Your unfinished prompt stays in the editor.

Changes apply to the current session and persist to the explicit
`PI_CONFIG_PATH` file when configured. Optional-tool activation is the
exception: those four switches persist immediately but take effect when a new
session is constructed, such as after a restart or session replacement. This
avoids replacing stateful tool instances and preserves an explicit `--tools`
selection as the higher-precedence choice. Otherwise, trusted workspaces save to
the project's `.pi/settings.json`; untrusted workspaces save to the global
`settings.json` shown in the picker title. This follows the same configuration
layers used when starting or reloading a session. Without an explicit override,
untrusted project settings remain ignored and untouched. A save failure leaves
the live preferences unchanged and reports the error. Disabling automatic
recovery preserves its retry budgets and fallback state for re-enabling;
disabling compaction invalidates any pending background summary. Settings open
when the agent is idle. Custom `openSettings` keybindings are supported.

The "Compact at" and automatic compaction rows are personal: they always save
to your own settings file, like the input keys. A project file that sets
compaction itself still wins at the next start.

The status line shows the context use and where automatic compaction starts,
for example `CTX ██░░░ 42% / 50%`. The second number is the effective trigger
as a percent of the context window, rounded. It also covers
`compaction.threshold_tokens` and the reserve limit. On a narrow line the
` / 50%` part goes first. It is not shown when automatic compaction is off.

Use `/thinking` to change reasoning level and `/theme` to select a theme. The
classic stack retains its own settings selector and exposes the same four
persistent optional-tool switches. Classic toggles also persist immediately and
apply when a new session is constructed; they do not hot-swap the running tool
registry.

## Light and Dark Theme

Pi follows the light or dark theme of your terminal while it runs. This works
when the `theme` setting is `system`, `auto`, `light/dark` or not set.

- Pi asks the terminal for its theme at the start and listens for changes
  (terminal mode 2031, `CSI ? 2031 h` and `CSI ? 996 n`). This works through
  SSH too. Ghostty and other terminals that support the mode send the change.
- When the theme changes, the colors change at once. Pi writes no chat line,
  does not scroll and does not save a setting. This also works while an answer
  runs.
- `COLORFGBG` stays the first guess for terminals that do not answer.
- On a light theme, Pi uses a second, fixed set of darker colors for text, markdown,
  code and the usage meters, and no dim text, so that all text can be read on white.
  Markdown tables get light backgrounds.
  The colors that a theme file defines come from the theme.
- `/theme` lists `system` first. Choosing it follows the terminal and saves
  `system`. Choosing a named theme, `--theme <name>` or an extension that sets
  a theme stops the following. `/theme auto` starts it again.
- Pi switches the mode off at exit, before Ctrl+Z and before the external
  editor, and on again after them.

## Message Queue

When Pi is busy generating a response or running tools, you can still type.

- **Queue Steering (`Enter`)**: Sends your message as a steering interrupt after
  the current step completes. The conversation shows it as `(queued, next step)`.
- **Queue Follow-up (`Alt+Enter`)**: Adds your message to the follow-up queue to
  be processed when the agent becomes idle. The conversation shows it as
  `(queued, after answer)`.
- **Restore queued messages (`Alt+Up`)**: Pull queued messages back into the
  editor (useful if you queued something by mistake).

The queue is visible above the editor when not empty.

The default UI also accepts `/compact [focus]`, `/compact aggressive [focus]`,
`/compact shake [focus]`, and `/shake [focus]` while working. The mode flags
`--aggressive` and `--shake` are accepted too. Aggressive compaction halves the
configured keep-recent window for this request, preserving the latest authored
turn and complete tool-call/result pairs. Shake keeps conversation text and
drops bulky older tool output without asking the model to summarize it; focus
text remains available to compaction extension hooks.

These commands wait after earlier queued messages and hold later input
until the current work is saved and compaction finishes. `Alt+Up` recalls
waiting input for review, keeping a compaction command separate from model
messages and preserving its chosen mode and focus. Interrupting active
compaction cancels its summary request and
preserves complete unclaimed input, including attachments. During recovered
input replay, `Alt+Up` and new compaction requests are refused; Escape returns
the unsent sequence. See [session compaction](session.md#compaction-compact)
for cancellation and persistence behavior.
