//! The built-in slash commands. Completion and skill names need them without
//! the terminal front-end.

/// Commands only the FrankenTUI routing handles: neither `SlashCommand` nor
/// the completion table knows them, but a skill must not take their names.
/// `ui_only_commands_own_their_names` checks the list against the routing.
pub const UI_ONLY_COMMANDS: &[&str] = &[
    "branch",
    "context",
    "delete",
    "dirs",
    "dump",
    "extensions",
    "jobs",
    "open",
    "pin",
    "plan-review",
    "provider",
    "queue",
    "reload-plugins",
    "rename",
    "restart",
    "shake",
    "skillful",
    "skills",
    "stats",
    "status",
    "switch",
    "todo",
    "tools",
];

/// Commands handled by classic, including guidance for FrankenTUI-only features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashCommand {
    Help,
    Login,
    Logout,
    Clear,
    Model,
    Thinking,
    Fast,
    ScopedModels,
    Exit,
    History,
    Export,
    Session,
    Settings,
    Theme,
    Resume,
    New,
    Copy,
    Name,
    Hotkeys,
    Changelog,
    Tree,
    Fork,
    Compact,
    Reload,
    Template,
    Share,
    Mcp,
    Plan,
    Goal,
    Prewalk,
    Advisor,
    Checkpoint,
    Rewind,
    Fresh,
    Retry,
    Undo,
    Redo,
    Usage,
    Approval,
    Handoff,
    Rules,
    Omfg,
    Commit,
    Review,
    AddDir,
    RemoveDir,
    Crash,
    Btw,
    Tan,
    Web,
}

impl SlashCommand {
    /// The spelling this command is written as in the help text and the
    /// completion menu — the first alternative [`Self::parse`] accepts.
    ///
    /// Exhaustive on purpose. A new variant will not compile until it is named
    /// here, and the tests below then force it into `/help` and the completion
    /// menu. Four commands had reached users without either (`/checkpoint`,
    /// `/rewind`, `/fresh`, `/retry`) and three more without a completion
    /// (`/add-dir`, `/remove-dir`, `/crash`), because nothing connected the
    /// parser to the two lists that advertise it.
    ///
    /// Adding a variant means adding it here AND to [`Self::ALL`].
    #[must_use]
    pub const fn canonical(self) -> &'static str {
        match self {
            Self::Help => "/help",
            Self::Login => "/login",
            Self::Logout => "/logout",
            Self::Clear => "/clear",
            Self::Model => "/model",
            Self::Thinking => "/thinking",
            Self::Fast => "/fast",
            Self::ScopedModels => "/scoped-models",
            Self::Exit => "/exit",
            Self::History => "/history",
            Self::Export => "/export",
            Self::Session => "/session",
            Self::Settings => "/settings",
            Self::Theme => "/theme",
            Self::Resume => "/resume",
            Self::New => "/new",
            Self::Copy => "/copy",
            Self::Name => "/name",
            Self::Hotkeys => "/hotkeys",
            Self::Changelog => "/changelog",
            Self::Tree => "/tree",
            Self::Fork => "/fork",
            Self::Compact => "/compact",
            Self::Reload => "/reload",
            Self::Template => "/template",
            Self::Share => "/share",
            Self::Mcp => "/mcp",
            Self::Plan => "/plan",
            Self::Goal => "/goal",
            Self::Prewalk => "/prewalk",
            Self::Advisor => "/advisor",
            Self::Checkpoint => "/checkpoint",
            Self::Rewind => "/rewind",
            Self::Fresh => "/fresh",
            Self::Retry => "/retry",
            Self::Undo => "/undo",
            Self::Redo => "/redo",
            Self::Usage => "/usage",
            Self::Approval => "/approval",
            Self::Handoff => "/handoff",
            Self::Review => "/review",
            Self::Rules => "/rules",
            Self::AddDir => "/add-dir",
            Self::RemoveDir => "/remove-dir",
            Self::Btw => "/btw",
            Self::Tan => "/tan",
            Self::Crash => "/crash",
            Self::Omfg => "/omfg",
            Self::Commit => "/commit",
            Self::Web => "/web",
        }
    }

    /// Every slash command, so the help text and the completion menu can be
    /// checked against the parser rather than against each other.
    ///
    /// Hand-kept, unavoidably: Rust cannot enumerate a plain enum. The
    /// mitigation is that [`Self::canonical`] is exhaustive, so a new variant
    /// stops the build at a doc comment that says to add it here too; and
    /// `every_listed_command_parses_back_to_itself` catches a wrong entry.
    /// A forgotten entry is the one mistake that still slips.
    pub const ALL: &'static [Self] = &[
        Self::Help,
        Self::Login,
        Self::Logout,
        Self::Clear,
        Self::Model,
        Self::Thinking,
        Self::Fast,
        Self::ScopedModels,
        Self::Exit,
        Self::History,
        Self::Export,
        Self::Session,
        Self::Settings,
        Self::Theme,
        Self::Resume,
        Self::New,
        Self::Copy,
        Self::Name,
        Self::Hotkeys,
        Self::Changelog,
        Self::Tree,
        Self::Fork,
        Self::Compact,
        Self::Reload,
        Self::Template,
        Self::Share,
        Self::Mcp,
        Self::Plan,
        Self::Goal,
        Self::Prewalk,
        Self::Advisor,
        Self::Checkpoint,
        Self::Rewind,
        Self::Fresh,
        Self::Retry,
        Self::Undo,
        Self::Redo,
        Self::Usage,
        Self::Approval,
        Self::Handoff,
        Self::Review,
        Self::Rules,
        Self::AddDir,
        Self::RemoveDir,
        Self::Btw,
        Self::Tan,
        Self::Crash,
        Self::Omfg,
        Self::Commit,
        Self::Web,
    ];

    /// Parse a slash command from input.
    pub fn parse(input: &str) -> Option<(Self, &str)> {
        let input = input.trim();
        if !input.starts_with('/') {
            return None;
        }

        let (cmd, args) = input.split_once(char::is_whitespace).unwrap_or((input, ""));

        let command = match cmd.to_lowercase().as_str() {
            "/help" | "/h" | "/?" => Self::Help,
            "/login" => Self::Login,
            "/logout" => Self::Logout,
            "/clear" | "/cls" => Self::Clear,
            // `/models` and `/effort` are OMP's spellings.
            "/model" | "/m" | "/models" => Self::Model,
            "/thinking" | "/think" | "/t" | "/effort" => Self::Thinking,
            "/fast" => Self::Fast,
            "/scoped-models" | "/scoped" => Self::ScopedModels,
            "/exit" | "/quit" | "/q" => Self::Exit,
            "/history" | "/hist" => Self::History,
            "/export" => Self::Export,
            "/session" | "/info" => Self::Session,
            "/settings" => Self::Settings,
            "/theme" => Self::Theme,
            "/resume" | "/r" => Self::Resume,
            "/new" => Self::New,
            "/copy" | "/cp" => Self::Copy,
            "/name" => Self::Name,
            "/hotkeys" | "/keys" | "/keybindings" => Self::Hotkeys,
            "/changelog" => Self::Changelog,
            "/tree" => Self::Tree,
            "/fork" => Self::Fork,
            "/compact" => Self::Compact,
            "/reload" => Self::Reload,
            "/template" => Self::Template,
            "/share" => Self::Share,
            "/mcp" => Self::Mcp,
            "/plan" => Self::Plan,
            "/goal" => Self::Goal,
            "/prewalk" => Self::Prewalk,
            "/advisor" => Self::Advisor,
            "/checkpoint" | "/cp2" => Self::Checkpoint,
            "/rewind" => Self::Rewind,
            "/fresh" => Self::Fresh,
            "/retry" => Self::Retry,
            "/undo" => Self::Undo,
            "/redo" => Self::Redo,
            "/usage" => Self::Usage,
            "/approval" => Self::Approval,
            "/handoff" => Self::Handoff,
            "/review" => Self::Review,
            "/rules" => Self::Rules,
            "/add-dir" => Self::AddDir,
            "/remove-dir" => Self::RemoveDir,
            "/btw" => Self::Btw,
            "/tan" => Self::Tan,
            "/crash" => Self::Crash,
            "/omfg" => Self::Omfg,
            "/commit" => Self::Commit,
            "/web" => Self::Web,
            _ => return None,
        };

        Some((command, args.trim()))
    }

    /// Get help text for all commands.
    pub const fn help_text() -> &'static str {
        r"Available commands:
  /help, /h, /?      - Show this help message
  /login [provider]  - Login/setup credentials; without provider shows status table
  /logout [provider] - Remove stored credentials
  /clear, /cls       - Clear conversation history
  /model, /m [id|provider/id] - Open model selector or switch directly
  /thinking, /t [level] - Set thinking level (off/minimal/low/medium/high/xhigh/max)
  /fast [on|off|status|default|flex|scale|priority|ultrafast] - Select a supported serving tier
  /scoped-models [patterns|clear] - Show or set scoped models for cycling
  /history, /hist    - Show input history
  /export [path]     - Export conversation to HTML
  /session, /info    - Show session info (path, tokens, cost)
  /settings          - Open settings selector
  /theme [name]      - List or switch themes (dark/light/auto/custom)
  /resume, /r        - Pick and resume a previous session
  /new               - Start a new session
  /copy, /cp         - Copy last assistant message to clipboard
  /name <name>       - Set session display name
  /hotkeys, /keys    - Show keyboard shortcuts
  /changelog         - Show changelog entries
  /tree              - Show session branch tree summary
  /fork [id|index]   - Fork from a user message (default: last on current path)
  /compact [shake|aggressive] [notes] - Compact older context (shake: instant no-LLM tool-result dropping)
  /reload            - Reload skills/prompts from disk
  /template <name> [args] - Expand a prompt template by name
  /share             - Upload current branch to an unlisted gist (not private; inspect sensitive context)
  /mcp               - Manage MCP servers: list, add, remove, test, trust, reauth, unauth
  /plan [enter|status|review|approve <id>|reject <id>|off|save|restore] - Review plans
  /goal              - Review goals, manage budgets, and run bounded goal work
  /prewalk [into]    - Arm a model handoff; restart [from] [into], status, off
  /approval [always-ask|write|yolo|status] - Set or show tool approval mode
  /handoff [focus]   - Compact context into a continuation brief in this session
  /handoff --report [to] [path] - Generate or deliver a local session report
  /rules [list|remove|toggle] - Manage time-traveling stream rules (TTSR)
  /add-dir <dir>     - Grant access to an additional workspace root
  /remove-dir <dir>  - Revoke an additional workspace root immediately
  /crash [show|delete] - Inspect or clear redacted crash bundles
  /btw <question>    - Ephemeral side question on the smol role (never persisted)
  /tan <work>        - Run tangential work in a background task-role child
  /omfg <complaint>  - Record user grievance and draft a candidate stream rule
  /commit [dry-run|all|bead] - Create dependency-ordered atomic commits from changes
  /review [target]   - Run prioritized code review on changes with ship verdict card
  /advisor [status|pause|resume] - Manage the turn-review advisor model
  /checkpoint, /cp2 [name] [note] - Mark a restore point on the current branch
  /rewind [name]     - Collapse everything since a checkpoint into a summary
  /fresh             - Reset provider stream state; the transcript is untouched
  /retry             - Re-send the last user turn as a sibling branch
  /undo [n] [force]  - Roll back the last n agent file edits (force: skip external-change guard)
  /redo [n] [force]  - Re-apply previously undone file edits
  /usage [refresh]   - Show provider usage/quota state
  /web               - Browser companion (requires FrankenTUI; run without --classic)
  /exit, /quit, /q   - Exit Pi

  Tips:
    • Use ↑/↓ arrows to navigate input history
    • Use Ctrl+L to open model selector
    • Use Ctrl+P to cycle scoped models
    • Use Shift+Enter (Ctrl+Enter on Windows) to insert a newline
    • Use PageUp/PageDown to scroll conversation history
    • Use Escape to cancel current input
    • Use /name to run a skill (/skill:name when the name is taken) or /template to expand a prompt template"
    }
}
