//! Single source of truth for Lens tool descriptors and slash commands.
//!
//! Leaf module at the feature layer: it must never depend on `crate::commands`
//! or `crate::repl`, so tools, goal execution, completion, help rendering and
//! dispatch can all share these catalogs without introducing module cycles.

use crate::theme::THEME_NAMES;

/// One workspace tool exposed to the goal executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDescriptor {
    /// Canonical tool name as used in goal actions and dispatch.
    pub name: &'static str,
    /// Accepted short/alternate names normalized to `name`.
    pub aliases: &'static [&'static str],
    /// Exact JSON argument usage string shown in the goal system prompt.
    pub args_schema: &'static str,
    /// `tool` kind reported to Harriet by the policy gate (empty = read-only, no gate).
    pub harriet_kind: &'static str,
    /// Whether execution passes through the interactive policy confirmation gate.
    pub requires_confirmation: bool,
    /// Short human-readable description of the tool.
    pub help: &'static str,
}

/// All 14 goal tools, in the exact order of the goal executor system prompt.
pub const TOOLS: &[ToolDescriptor] = &[
    ToolDescriptor {
        name: "fs.list_dir",
        aliases: &["ls", "list_dir"],
        args_schema: r#"{ "path"?: string }"#,
        harriet_kind: "",
        requires_confirmation: false,
        help: "List entries in a workspace directory",
    },
    ToolDescriptor {
        name: "fs.read_file",
        aliases: &["cat", "read_file"],
        args_schema: r#"{ "path": string }"#,
        harriet_kind: "",
        requires_confirmation: false,
        help: "Read a bounded file within the workspace",
    },
    ToolDescriptor {
        name: "fs.read_many",
        aliases: &["read_many"],
        args_schema: r#"{ "paths": string[] }"#,
        harriet_kind: "",
        requires_confirmation: false,
        help: "Read up to four bounded workspace files",
    },
    ToolDescriptor {
        name: "fs.apply_patch",
        aliases: &["apply_patch", "patch"],
        args_schema: r#"{ "path": string, "search": string, "replace": string }"#,
        harriet_kind: "Edit",
        requires_confirmation: true,
        help: "Apply a single exact-match patch to a workspace file",
    },
    ToolDescriptor {
        name: "fs.write_file",
        aliases: &["write_file"],
        args_schema: r#"{ "path": string, "content": string }"#,
        harriet_kind: "Write",
        requires_confirmation: true,
        help: "Write content to a file within the workspace",
    },
    ToolDescriptor {
        name: "fs.grep",
        aliases: &["grep", "search"],
        args_schema: r#"{ "pattern": string }"#,
        harriet_kind: "",
        requires_confirmation: false,
        help: "Search workspace files with rg/grep",
    },
    ToolDescriptor {
        name: "project.inspect",
        aliases: &["inspect", "project_inspect"],
        args_schema: "{}",
        harriet_kind: "",
        requires_confirmation: false,
        help: "Inspect known root project manifests",
    },
    ToolDescriptor {
        name: "test.run",
        aliases: &["test", "test_run"],
        args_schema: "{}",
        harriet_kind: "Bash",
        requires_confirmation: true,
        help: "Run the detected project test command",
    },
    ToolDescriptor {
        name: "git.status",
        aliases: &["git", "git_status"],
        args_schema: "{}",
        harriet_kind: "",
        requires_confirmation: false,
        help: "Show short Git working tree status",
    },
    ToolDescriptor {
        name: "git.diff",
        aliases: &["git_diff"],
        args_schema: "{}",
        harriet_kind: "",
        requires_confirmation: false,
        help: "Show unstaged Git diff",
    },
    ToolDescriptor {
        name: "git.log",
        aliases: &["git_log"],
        args_schema: "{}",
        harriet_kind: "",
        requires_confirmation: false,
        help: "Show the last ten Git commits",
    },
    ToolDescriptor {
        name: "ssh.list_hosts",
        aliases: &["ssh_list"],
        args_schema: "{}",
        harriet_kind: "",
        requires_confirmation: false,
        help: "List explicit SSH aliases from ~/.ssh/config",
    },
    ToolDescriptor {
        name: "ssh.inspect_host",
        aliases: &["ssh_inspect"],
        args_schema: r#"{ "host": string, "check"?: "uptime"|"uname"|"df" }"#,
        harriet_kind: "Bash",
        requires_confirmation: true,
        help: "Run a fixed read-only check on a known SSH alias",
    },
    ToolDescriptor {
        name: "run_command",
        aliases: &["shell", "exec"],
        args_schema: r#"{ "command": string }"#,
        harriet_kind: "Bash",
        requires_confirmation: true,
        help: "Run a policy-gated shell command in the workspace",
    },
];

/// Resolve a tool name or alias to its canonical descriptor.
pub fn find_tool(name: &str) -> Option<&'static ToolDescriptor> {
    let key = name.trim();
    TOOLS
        .iter()
        .find(|d| d.name == key || d.aliases.contains(&key))
}

/// Normalize a tool alias to the canonical tool name; unknown names are
/// returned trimmed, preserving the previous `tools::normalize_tool_name` behavior.
pub fn normalize_tool_name(name: &str) -> &str {
    let trimmed = name.trim();
    find_tool(trimmed).map(|d| d.name).unwrap_or(trimmed)
}

/// Exact `- <name> <args_schema>` lines for the goal executor system prompt.
pub fn tool_prompt_listing() -> String {
    TOOLS
        .iter()
        .map(|d| format!("- {} {}", d.name, d.args_schema))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Help categories in the exact order rendered by `print_help`.
pub const HELP_CATEGORIES: &[&str] = &[
    "AI & Agent",
    "OpenAI-Compatible AI & Models",
    "History & Tasks",
    "Policy, Memory & Config",
];

/// One grouped line of `/help` output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpRow {
    pub category: &'static str,
    pub cmd: &'static str,
    pub args: &'static str,
    pub description: &'static str,
}

const H_GPT: HelpRow = HelpRow {
    category: "AI & Agent",
    cmd: "/gpt | ? | cmd | ?",
    args: "<query>",
    description: "Ask AI or pipe command output (`cmd | ? ...`)",
};
const H_GOAL: HelpRow = HelpRow {
    category: "AI & Agent",
    cmd: "/goal",
    args: "<obj> | --resume <id>",
    description: "Run or resume budgeted agent loop",
};
const H_GOALS: HelpRow = HelpRow {
    category: "AI & Agent",
    cmd: "/goals",
    args: "[id]",
    description: "List saved goal runs or inspect one by ID",
};
const H_FIX: HelpRow = HelpRow {
    category: "AI & Agent",
    cmd: "/fix",
    args: "",
    description: "Diagnose and fix the last failed command",
};
const H_NL: HelpRow = HelpRow {
    category: "AI & Agent",
    cmd: "/nl",
    args: "[on | off]",
    description: "Auto-route non-shell natural language to AI",
};
const H_USE: HelpRow = HelpRow {
    category: "OpenAI-Compatible AI & Models",
    cmd: "/use",
    args: "<preset|url> [url|key]",
    description: "Switch preset (openrouter, omlx, ollama, openai) or URL",
};
const H_PRESETS: HelpRow = HelpRow {
    category: "OpenAI-Compatible AI & Models",
    cmd: "/openrouter | /omlx | /ollama",
    args: "[url] [key]",
    description: "Quick switch shortcut",
};
const H_MODELS: HelpRow = HelpRow {
    category: "OpenAI-Compatible AI & Models",
    cmd: "/model | /models",
    args: "[name]",
    description: "Show, switch, or list available models",
};
const H_ENDPOINT: HelpRow = HelpRow {
    category: "OpenAI-Compatible AI & Models",
    cmd: "/endpoint | /apikey",
    args: "<url> | <p> <k>",
    description: "Set custom endpoint URL or API key",
};
const H_HISTORY: HelpRow = HelpRow {
    category: "History & Tasks",
    cmd: "/history",
    args: "[--failed|--cwd|--since] [q]",
    description: "Search history (or `clear confirm`)",
};
const H_LAST: HelpRow = HelpRow {
    category: "History & Tasks",
    cmd: "/last",
    args: "[n] [--failed]",
    description: "Show last N commands (or failed only)",
};
const H_RERUN: HelpRow = HelpRow {
    category: "History & Tasks",
    cmd: "/rerun | !<id> | !!",
    args: "<id> [--dry-run]",
    description: "Re-run command by ID or last (!!)",
};
const H_STATS: HelpRow = HelpRow {
    category: "History & Tasks",
    cmd: "/stats",
    args: "",
    description: "Command stats, success rate & alias suggestions",
};
const H_TASKS: HelpRow = HelpRow {
    category: "History & Tasks",
    cmd: "/bg | /tasks | /output | /kill",
    args: "<cmd|id>",
    description: "Run, inspect, and stop background tasks",
};
const H_HARRIET: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/harriet",
    args: "[on | off | doctor]",
    description: "Manage Harriet deterministic policy engine",
};
const H_SAPIENS: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/sapiens",
    args: "<url|scope|test|search|...>",
    description: "Query or remember personal memories",
};
const H_ALLOW: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/allow",
    args: "[list | add <cmd> | rm <cmd> | clear]",
    description: "Manage exact-match auto-approved commands",
};
const H_ALIAS: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/alias",
    args: "[name <cmd> | rm <name>]",
    description: "List, set, or remove shell aliases",
};
const H_THEME: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/theme",
    args: "[name]",
    description: "Preview and switch color theme",
};
const H_CONFIG: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/config | /settings",
    args: "[set <k> <v>]",
    description: "Show or update all configurable options",
};
const H_SETUP: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/setup",
    args: "",
    description: "Run interactive setup wizard (~/.lens/config.json)",
};
const H_EXPORT: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/export | /clear | /copy",
    args: "[file|id]",
    description: "Export Q&A, clear screen, or copy to clipboard",
};
const H_EDIT: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/edit",
    args: "",
    description: "Compose multi-line command/query in shell_editor",
};
const H_MISC: HelpRow = HelpRow {
    category: "Policy, Memory & Config",
    cmd: "/help | /doctor | /version | /q",
    args: "",
    description: "Show help, diagnostics, version, or exit Lens",
};

/// Exact `help_row.cmd` order emitted by `print_help`.
const HELP_ROW_ORDER: &[&str] = &[
    H_GPT.cmd,
    H_GOAL.cmd,
    H_GOALS.cmd,
    H_FIX.cmd,
    H_NL.cmd,
    H_USE.cmd,
    H_PRESETS.cmd,
    H_MODELS.cmd,
    H_ENDPOINT.cmd,
    H_HISTORY.cmd,
    H_LAST.cmd,
    H_RERUN.cmd,
    H_STATS.cmd,
    H_TASKS.cmd,
    H_HARRIET.cmd,
    H_SAPIENS.cmd,
    H_ALLOW.cmd,
    H_ALIAS.cmd,
    H_THEME.cmd,
    H_CONFIG.cmd,
    H_SETUP.cmd,
    H_EXPORT.cmd,
    H_EDIT.cmd,
    H_MISC.cmd,
];

/// Dispatch target for a slash command; grouped to mirror the existing handler arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashHandler {
    Help,
    Version,
    Theme,
    Doctor,
    Copy,
    Edit,
    Setup,
    Config,
    Alias,
    Provider,
    Model,
    Endpoint,
    ApiKey,
    Models,
    Gpt,
    Goal,
    Goals,
    Preset,
    Bg,
    Tasks,
    Output,
    Kill,
    Clear,
    Quit,
    Export,
    Allow,
    Sapiens,
    Nl,
    Harriet,
    Fix,
    Last,
    Rerun,
    Stats,
    History,
}

/// One slash command entry shared by dispatch, completion and help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub args: &'static str,
    pub description: &'static str,
    pub help_row: Option<HelpRow>,
    pub handler: SlashHandler,
    pub completion_hints: &'static [&'static str],
    pub preset: Option<&'static str>,
}

const NO_HINTS: &[&str] = &[];
const PROVIDER_HINTS: &[&str] = &[
    "openrouter",
    "omlx",
    "ollama",
    "opencode",
    "openai",
    "gemini",
];
const HARRIET_HINTS: &[&str] = &["on", "off", "doctor"];
const NL_HINTS: &[&str] = &["on", "off"];
const SAPIENS_HINTS: &[&str] = &[
    "url",
    "scope",
    "test",
    "search",
    "documents",
    "remember",
    "proposals",
    "confirm",
    "reject",
    "facts",
    "fact-set",
    "fact-del",
];
const CONFIG_HINTS: &[&str] = &["set"];
const CONFIG_KEY_HINTS: &[&str] = &[
    "ui_theme",
    "llm_provider",
    "llm_model",
    "llm_endpoint",
    "shell_default",
    "shell_editor",
    "history_max",
    "history_show_id",
    "ai_nl_auto",
    "policy_harriet",
    "sapiens_url",
    "sapiens_scope",
    "sapiens_token",
];
const HISTORY_HINTS: &[&str] = &["--failed", "--cwd", "--since", "clear"];

/// Emit both the slash-command table and its name array from one row list.
macro_rules! slash_command_table {
    ($(
        $name:literal => {
            aliases: $aliases:expr,
            args: $args:literal,
            description: $description:literal,
            help: $help:expr,
            handler: $handler:ident,
            hints: $hints:expr,
            preset: $preset:expr,
        }
    ),+ $(,)?) => {
        pub const SLASH_COMMANDS: &[SlashCommand] = &[
            $( SlashCommand {
                name: $name,
                aliases: $aliases,
                args: $args,
                description: $description,
                help_row: $help,
                handler: SlashHandler::$handler,
                completion_hints: $hints,
                preset: $preset,
            } ),+
        ];
        pub const SLASH_COMMAND_NAMES: &[&str] = &[ $( $name ),+ ];
    };
}

slash_command_table! {
    "/alias" => {
        aliases: &[],
        args: "[name <cmd> | rm <name>]",
        description: "List, set, or remove shell aliases",
        help: Some(H_ALIAS),
        handler: Alias,
        hints: NO_HINTS,
        preset: None,
    },
    "/allow" => {
        aliases: &[],
        args: "[list | add <cmd> | rm <cmd> | clear]",
        description: "Manage exact-match auto-approved commands",
        help: Some(H_ALLOW),
        handler: Allow,
        hints: NO_HINTS,
        preset: None,
    },
    "/apikey" => {
        aliases: &[],
        args: "<p> <k>",
        description: "Set custom endpoint URL or API key",
        help: Some(H_ENDPOINT),
        handler: ApiKey,
        hints: NO_HINTS,
        preset: None,
    },
    "/bg" => {
        aliases: &[],
        args: "<cmd>",
        description: "Run, inspect, and stop background tasks",
        help: Some(H_TASKS),
        handler: Bg,
        hints: NO_HINTS,
        preset: None,
    },
    "/clear" => {
        aliases: &[],
        args: "",
        description: "Export Q&A, clear screen, or copy to clipboard",
        help: Some(H_EXPORT),
        handler: Clear,
        hints: NO_HINTS,
        preset: None,
    },
    "/config" => {
        aliases: &[],
        args: "[set <k> <v>]",
        description: "Show or update all configurable options",
        help: Some(H_CONFIG),
        handler: Config,
        hints: CONFIG_HINTS,
        preset: None,
    },
    "/copy" => {
        aliases: &[],
        args: "[id]",
        description: "Export Q&A, clear screen, or copy to clipboard",
        help: Some(H_EXPORT),
        handler: Copy,
        hints: NO_HINTS,
        preset: None,
    },
    "/doctor" => {
        aliases: &[],
        args: "",
        description: "Show help, diagnostics, version, or exit Lens",
        help: Some(H_MISC),
        handler: Doctor,
        hints: NO_HINTS,
        preset: None,
    },
    "/edit" => {
        aliases: &[],
        args: "",
        description: "Compose multi-line command/query in shell_editor",
        help: Some(H_EDIT),
        handler: Edit,
        hints: NO_HINTS,
        preset: None,
    },
    "/endpoint" => {
        aliases: &[],
        args: "<url>",
        description: "Set custom endpoint URL or API key",
        help: Some(H_ENDPOINT),
        handler: Endpoint,
        hints: NO_HINTS,
        preset: None,
    },
    "/export" => {
        aliases: &[],
        args: "[file]",
        description: "Export Q&A, clear screen, or copy to clipboard",
        help: Some(H_EXPORT),
        handler: Export,
        hints: NO_HINTS,
        preset: None,
    },
    "/fix" => {
        aliases: &[],
        args: "",
        description: "Diagnose and fix the last failed command",
        help: Some(H_FIX),
        handler: Fix,
        hints: NO_HINTS,
        preset: None,
    },
    "/goal" => {
        aliases: &[],
        args: "<obj> | --resume <id>",
        description: "Run or resume budgeted agent loop",
        help: Some(H_GOAL),
        handler: Goal,
        hints: NO_HINTS,
        preset: None,
    },
    "/goals" => {
        aliases: &[],
        args: "[id]",
        description: "List saved goal runs or inspect one by ID",
        help: Some(H_GOALS),
        handler: Goals,
        hints: NO_HINTS,
        preset: None,
    },
    "/gpt" => {
        aliases: &[],
        args: "<query>",
        description: "Ask AI or pipe command output (`cmd | ? ...`)",
        help: Some(H_GPT),
        handler: Gpt,
        hints: NO_HINTS,
        preset: None,
    },
    "/harriet" => {
        aliases: &[],
        args: "[on | off | doctor]",
        description: "Manage Harriet deterministic policy engine",
        help: Some(H_HARRIET),
        handler: Harriet,
        hints: HARRIET_HINTS,
        preset: None,
    },
    "/help" => {
        aliases: &["/"],
        args: "",
        description: "Show help, diagnostics, version, or exit Lens",
        help: Some(H_MISC),
        handler: Help,
        hints: NO_HINTS,
        preset: None,
    },
    "/history" => {
        aliases: &[],
        args: "[--failed|--cwd|--since] [q]",
        description: "Search history (or `clear confirm`)",
        help: Some(H_HISTORY),
        handler: History,
        hints: HISTORY_HINTS,
        preset: None,
    },
    "/kill" => {
        aliases: &[],
        args: "<task_id>",
        description: "Run, inspect, and stop background tasks",
        help: Some(H_TASKS),
        handler: Kill,
        hints: NO_HINTS,
        preset: None,
    },
    "/last" => {
        aliases: &[],
        args: "[n] [--failed]",
        description: "Show last N commands (or failed only)",
        help: Some(H_LAST),
        handler: Last,
        hints: NO_HINTS,
        preset: None,
    },
    "/model" => {
        aliases: &[],
        args: "[name]",
        description: "Show, switch, or list available models",
        help: Some(H_MODELS),
        handler: Model,
        hints: NO_HINTS,
        preset: None,
    },
    "/models" => {
        aliases: &[],
        args: "",
        description: "Show, switch, or list available models",
        help: Some(H_MODELS),
        handler: Models,
        hints: NO_HINTS,
        preset: None,
    },
    "/nl" => {
        aliases: &[],
        args: "[on | off]",
        description: "Auto-route non-shell natural language to AI",
        help: Some(H_NL),
        handler: Nl,
        hints: NL_HINTS,
        preset: None,
    },
    "/ollama" => {
        aliases: &[],
        args: "[url] [key]",
        description: "Quick switch shortcut",
        help: Some(H_PRESETS),
        handler: Preset,
        hints: NO_HINTS,
        preset: Some("ollama"),
    },
    "/omlx" => {
        aliases: &[],
        args: "[url] [key]",
        description: "Quick switch shortcut",
        help: Some(H_PRESETS),
        handler: Preset,
        hints: NO_HINTS,
        preset: Some("omlx"),
    },
    "/opencode" => {
        aliases: &[],
        args: "[url] [key]",
        description: "Quick switch shortcut",
        help: None,
        handler: Preset,
        hints: NO_HINTS,
        preset: Some("opencode"),
    },
    "/openrouter" => {
        aliases: &[],
        args: "[url] [key]",
        description: "Quick switch shortcut",
        help: Some(H_PRESETS),
        handler: Preset,
        hints: NO_HINTS,
        preset: Some("openrouter"),
    },
    "/output" => {
        aliases: &[],
        args: "<task_id>",
        description: "Run, inspect, and stop background tasks",
        help: Some(H_TASKS),
        handler: Output,
        hints: NO_HINTS,
        preset: None,
    },
    "/provider" => {
        aliases: &[],
        args: "<preset|url> [url|key]",
        description: "Switch preset (openrouter, omlx, ollama, openai) or URL",
        help: Some(H_USE),
        handler: Provider,
        hints: PROVIDER_HINTS,
        preset: None,
    },
    "/q" => {
        aliases: &[],
        args: "",
        description: "Show help, diagnostics, version, or exit Lens",
        help: Some(H_MISC),
        handler: Quit,
        hints: NO_HINTS,
        preset: None,
    },
    "/quit" => {
        aliases: &[],
        args: "",
        description: "Exit Lens",
        help: None,
        handler: Quit,
        hints: NO_HINTS,
        preset: None,
    },
    "/rerun" => {
        aliases: &[],
        args: "<id> [--dry-run]",
        description: "Re-run command by ID or last (!!)",
        help: Some(H_RERUN),
        handler: Rerun,
        hints: NO_HINTS,
        preset: None,
    },
    "/sapiens" => {
        aliases: &[],
        args: "<url|scope|test|search|...>",
        description: "Query or remember personal memories",
        help: Some(H_SAPIENS),
        handler: Sapiens,
        hints: SAPIENS_HINTS,
        preset: None,
    },
    "/settings" => {
        aliases: &[],
        args: "[set <k> <v>]",
        description: "Show or update all configurable options",
        help: Some(H_CONFIG),
        handler: Config,
        hints: CONFIG_HINTS,
        preset: None,
    },
    "/setup" => {
        aliases: &[],
        args: "",
        description: "Run interactive setup wizard (~/.lens/config.json)",
        help: Some(H_SETUP),
        handler: Setup,
        hints: NO_HINTS,
        preset: None,
    },
    "/stats" => {
        aliases: &[],
        args: "",
        description: "Command stats, success rate & alias suggestions",
        help: Some(H_STATS),
        handler: Stats,
        hints: NO_HINTS,
        preset: None,
    },
    "/tasks" => {
        aliases: &[],
        args: "",
        description: "Run, inspect, and stop background tasks",
        help: Some(H_TASKS),
        handler: Tasks,
        hints: NO_HINTS,
        preset: None,
    },
    "/theme" => {
        aliases: &[],
        args: "[name]",
        description: "Preview and switch color theme",
        help: Some(H_THEME),
        handler: Theme,
        hints: THEME_NAMES,
        preset: None,
    },
    "/use" => {
        aliases: &[],
        args: "<preset|url> [url|key]",
        description: "Switch preset (openrouter, omlx, ollama, openai) or URL",
        help: Some(H_USE),
        handler: Provider,
        hints: PROVIDER_HINTS,
        preset: None,
    },
    "/version" => {
        aliases: &[],
        args: "",
        description: "Show help, diagnostics, version, or exit Lens",
        help: Some(H_MISC),
        handler: Version,
        hints: NO_HINTS,
        preset: None,
    },
}

/// Resolve a slash command name or dispatch alias.
pub fn find_slash_command(token: &str) -> Option<&'static SlashCommand> {
    let key = token.trim();
    if key.is_empty() {
        return None;
    }
    SLASH_COMMANDS
        .iter()
        .find(|c| c.name == key)
        .or_else(|| SLASH_COMMANDS.iter().find(|c| c.aliases.contains(&key)))
}

/// Grouped `/help` rows in exact display order.
pub fn help_rows() -> Vec<HelpRow> {
    HELP_ROW_ORDER
        .iter()
        .map(|&key| {
            SLASH_COMMANDS
                .iter()
                .find_map(|c| c.help_row.filter(|r| r.cmd == key))
                .unwrap_or_else(|| panic!("help row `{key}` missing from SLASH_COMMANDS"))
        })
        .collect()
}

/// Static subcommand completion pools; dynamic `cd`, `make`, `git` branch and
/// `ssh` host resolution stays in the completion helper.
pub fn subcommand_completion(prefix: &str) -> Option<(usize, Vec<String>)> {
    let word_start = prefix.rfind(' ').map(|i| i + 1).unwrap_or(0);
    let current = &prefix[word_start..];
    let head = prefix[..word_start].trim_end();

    let pool: &'static [&'static str] = match head {
        "/use" | "/provider" => PROVIDER_HINTS,
        "/harriet" => HARRIET_HINTS,
        "/nl" => NL_HINTS,
        "/sapiens" => SAPIENS_HINTS,
        "/theme"
        | "/config set theme"
        | "/config set ui_theme"
        | "/settings set theme"
        | "/settings set ui_theme" => THEME_NAMES,
        "/config" | "/settings" => CONFIG_HINTS,
        "/config set" | "/settings set" => CONFIG_KEY_HINTS,
        "/history" => HISTORY_HINTS,
        _ => return None,
    };

    let matches = pool
        .iter()
        .filter(|item| item.starts_with(current))
        .map(|s| (*s).to_string())
        .collect();
    Some((word_start, matches))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tools_match_goal_prompt_order_and_count() {
        let expected = [
            "fs.list_dir",
            "fs.read_file",
            "fs.read_many",
            "fs.apply_patch",
            "fs.write_file",
            "fs.grep",
            "project.inspect",
            "test.run",
            "git.status",
            "git.diff",
            "git.log",
            "ssh.list_hosts",
            "ssh.inspect_host",
            "run_command",
        ];
        let names: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
        assert_eq!(names, expected);
        assert_eq!(TOOLS.len(), 14);
        let unique: HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), expected.len());
    }

    #[test]
    fn normalize_tool_name_preserves_previous_alias_mapping() {
        let cases = [
            ("git", "git.status"),
            ("git_status", "git.status"),
            ("git_diff", "git.diff"),
            ("git_log", "git.log"),
            ("ls", "fs.list_dir"),
            ("list_dir", "fs.list_dir"),
            ("cat", "fs.read_file"),
            ("read_file", "fs.read_file"),
            ("grep", "fs.grep"),
            ("search", "fs.grep"),
            ("inspect", "project.inspect"),
            ("project_inspect", "project.inspect"),
            ("read_many", "fs.read_many"),
            ("apply_patch", "fs.apply_patch"),
            ("patch", "fs.apply_patch"),
            ("write_file", "fs.write_file"),
            ("test", "test.run"),
            ("test_run", "test.run"),
            ("ssh_list", "ssh.list_hosts"),
            ("ssh_inspect", "ssh.inspect_host"),
            ("shell", "run_command"),
            ("exec", "run_command"),
            ("  fs.read_file  ", "fs.read_file"),
            ("unknown_tool", "unknown_tool"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_tool_name(input), expected, "input: {input}");
        }
    }

    #[test]
    fn find_tool_resolves_descriptors_and_aliases() {
        assert_eq!(find_tool("patch").unwrap().name, "fs.apply_patch");
        assert_eq!(find_tool("fs.apply_patch").unwrap().harriet_kind, "Edit");
        assert_eq!(find_tool("run_command").unwrap().harriet_kind, "Bash");
        assert!(find_tool("nonexistent").is_none());
        assert!(find_tool("   ").is_none());
    }

    #[test]
    fn tool_policy_metadata_matches_policy_gates() {
        let gated = [
            ("fs.apply_patch", "Edit"),
            ("fs.write_file", "Write"),
            ("test.run", "Bash"),
            ("ssh.inspect_host", "Bash"),
            ("run_command", "Bash"),
        ];
        for (name, kind) in gated {
            let d = find_tool(name).unwrap();
            assert_eq!(d.harriet_kind, kind);
            assert!(d.requires_confirmation, "{name} must be gated");
        }
        for d in TOOLS {
            if !gated.iter().any(|(name, _)| *name == d.name) {
                assert_eq!(d.harriet_kind, "", "{} must not be gated", d.name);
                assert!(!d.requires_confirmation, "{} must not be gated", d.name);
            }
        }
    }

    #[test]
    fn tool_prompt_listing_matches_goal_system_prompt() {
        let expected = [
            r#"- fs.list_dir { "path"?: string }"#,
            r#"- fs.read_file { "path": string }"#,
            r#"- fs.read_many { "paths": string[] }"#,
            r#"- fs.apply_patch { "path": string, "search": string, "replace": string }"#,
            r#"- fs.write_file { "path": string, "content": string }"#,
            r#"- fs.grep { "pattern": string }"#,
            "- project.inspect {}",
            "- test.run {}",
            "- git.status {}",
            "- git.diff {}",
            "- git.log {}",
            "- ssh.list_hosts {}",
            r#"- ssh.inspect_host { "host": string, "check"?: "uptime"|"uname"|"df" }"#,
            r#"- run_command { "command": string }"#,
        ]
        .join("\n");
        assert_eq!(tool_prompt_listing(), expected);
    }

    #[test]
    fn slash_command_names_match_previous_completion_list() {
        let expected = [
            "/alias", "/allow", "/apikey", "/bg", "/clear", "/config", "/copy",
            "/doctor", "/edit", "/endpoint", "/export", "/fix", "/goal", "/goals",
            "/gpt", "/harriet", "/help", "/history", "/kill", "/last", "/model",
            "/models", "/nl", "/ollama", "/omlx", "/opencode", "/openrouter",
            "/output", "/provider", "/q", "/quit", "/rerun", "/sapiens",
            "/settings", "/setup", "/stats", "/tasks", "/theme", "/use",
            "/version",
        ];
        assert_eq!(SLASH_COMMAND_NAMES.len(), 40);
        assert_eq!(SLASH_COMMANDS.len(), 40);
        assert_eq!(SLASH_COMMAND_NAMES, expected);
        let derived: Vec<_> = SLASH_COMMANDS.iter().map(|c| c.name).collect();
        assert_eq!(derived, SLASH_COMMAND_NAMES);
        let unique: HashSet<_> = SLASH_COMMAND_NAMES.iter().collect();
        assert_eq!(unique.len(), 40);
    }

    #[test]
    fn find_slash_command_resolves_names_and_dispatch_aliases() {
        let cases = [
            ("/", "/help", SlashHandler::Help),
            ("/settings", "/settings", SlashHandler::Config),
            ("/config", "/config", SlashHandler::Config),
            ("/q", "/q", SlashHandler::Quit),
            ("/quit", "/quit", SlashHandler::Quit),
            ("/use", "/use", SlashHandler::Provider),
            ("/provider", "/provider", SlashHandler::Provider),
            ("/goal", "/goal", SlashHandler::Goal),
            ("/openrouter", "/openrouter", SlashHandler::Preset),
        ];
        for (input, name, handler) in cases {
            let cmd = find_slash_command(input).unwrap_or_else(|| panic!("missing {input}"));
            assert_eq!(cmd.name, name);
            assert_eq!(cmd.handler, handler);
        }
        let aliases: Vec<_> = SLASH_COMMANDS
            .iter()
            .flat_map(|c| c.aliases.iter().copied())
            .collect();
        assert_eq!(aliases, ["/"]);
        assert!(find_slash_command("").is_none());
        assert!(find_slash_command("/unknown").is_none());
    }

    #[test]
    fn preset_commands_carry_expected_provider_names() {
        let presets: Vec<_> = SLASH_COMMANDS
            .iter()
            .filter_map(|c| c.preset.map(|p| (c.name, p)))
            .collect();
        assert_eq!(
            presets,
            [
                ("/ollama", "ollama"),
                ("/omlx", "omlx"),
                ("/opencode", "opencode"),
                ("/openrouter", "openrouter"),
            ]
        );
    }

    #[test]
    fn help_rows_match_print_help_snapshot() {
        let expected = [
            ("AI & Agent", "/gpt | ? | cmd | ?", "<query>", "Ask AI or pipe command output (`cmd | ? ...`)"),
            ("AI & Agent", "/goal", "<obj> | --resume <id>", "Run or resume budgeted agent loop"),
            ("AI & Agent", "/goals", "[id]", "List saved goal runs or inspect one by ID"),
            ("AI & Agent", "/fix", "", "Diagnose and fix the last failed command"),
            ("AI & Agent", "/nl", "[on | off]", "Auto-route non-shell natural language to AI"),
            ("OpenAI-Compatible AI & Models", "/use", "<preset|url> [url|key]", "Switch preset (openrouter, omlx, ollama, openai) or URL"),
            ("OpenAI-Compatible AI & Models", "/openrouter | /omlx | /ollama", "[url] [key]", "Quick switch shortcut"),
            ("OpenAI-Compatible AI & Models", "/model | /models", "[name]", "Show, switch, or list available models"),
            ("OpenAI-Compatible AI & Models", "/endpoint | /apikey", "<url> | <p> <k>", "Set custom endpoint URL or API key"),
            ("History & Tasks", "/history", "[--failed|--cwd|--since] [q]", "Search history (or `clear confirm`)"),
            ("History & Tasks", "/last", "[n] [--failed]", "Show last N commands (or failed only)"),
            ("History & Tasks", "/rerun | !<id> | !!", "<id> [--dry-run]", "Re-run command by ID or last (!!)"),
            ("History & Tasks", "/stats", "", "Command stats, success rate & alias suggestions"),
            ("History & Tasks", "/bg | /tasks | /output | /kill", "<cmd|id>", "Run, inspect, and stop background tasks"),
            ("Policy, Memory & Config", "/harriet", "[on | off | doctor]", "Manage Harriet deterministic policy engine"),
            ("Policy, Memory & Config", "/sapiens", "<url|scope|test|search|...>", "Query or remember personal memories"),
            ("Policy, Memory & Config", "/allow", "[list | add <cmd> | rm <cmd> | clear]", "Manage exact-match auto-approved commands"),
            ("Policy, Memory & Config", "/alias", "[name <cmd> | rm <name>]", "List, set, or remove shell aliases"),
            ("Policy, Memory & Config", "/theme", "[name]", "Preview and switch color theme"),
            ("Policy, Memory & Config", "/config | /settings", "[set <k> <v>]", "Show or update all configurable options"),
            ("Policy, Memory & Config", "/setup", "", "Run interactive setup wizard (~/.lens/config.json)"),
            ("Policy, Memory & Config", "/export | /clear | /copy", "[file|id]", "Export Q&A, clear screen, or copy to clipboard"),
            ("Policy, Memory & Config", "/edit", "", "Compose multi-line command/query in shell_editor"),
            ("Policy, Memory & Config", "/help | /doctor | /version | /q", "", "Show help, diagnostics, version, or exit Lens"),
        ];
        let rows: Vec<_> = help_rows()
            .into_iter()
            .map(|r| (r.category, r.cmd, r.args, r.description))
            .collect();
        assert_eq!(rows, expected);
    }

    #[test]
    fn subcommand_completion_matches_previous_pools() {
        assert_eq!(
            subcommand_completion("/use "),
            Some((5, vec![
                "openrouter".into(), "omlx".into(), "ollama".into(),
                "opencode".into(), "openai".into(), "gemini".into(),
            ]))
        );
        assert_eq!(
            subcommand_completion("/harriet o"),
            Some((9, vec!["on".into(), "off".into()]))
        );
        assert_eq!(
            subcommand_completion("/nl "),
            Some((4, vec!["on".into(), "off".into()]))
        );
        assert_eq!(
            subcommand_completion("/sapiens f"),
            Some((9, vec!["facts".into(), "fact-set".into(), "fact-del".into()]))
        );
        assert_eq!(
            subcommand_completion("/theme to"),
            Some((7, vec!["tokyo-night".into()]))
        );
        assert_eq!(
            subcommand_completion("/config "),
            Some((8, vec!["set".into()]))
        );
        assert_eq!(
            subcommand_completion("/config set ui"),
            Some((12, vec!["ui_theme".into()]))
        );
        assert_eq!(
            subcommand_completion("/config set theme de"),
            Some((18, vec!["default".into()]))
        );
        assert_eq!(
            subcommand_completion("/settings set "),
            Some((14, CONFIG_KEY_HINTS.iter().map(|s| (*s).to_string()).collect()))
        );
        assert_eq!(
            subcommand_completion("/history --"),
            Some((9, vec!["--failed".into(), "--cwd".into(), "--since".into()]))
        );
        assert_eq!(subcommand_completion("cd "), None);
        assert_eq!(subcommand_completion("make "), None);
        assert_eq!(subcommand_completion("git branch "), None);
        assert_eq!(subcommand_completion("ssh "), None);
    }

    #[test]
    fn slash_table_has_no_duplicate_names_or_help_rows() {
        let mut names = HashSet::new();
        for cmd in SLASH_COMMANDS {
            assert!(names.insert(cmd.name), "duplicate name: {}", cmd.name);
        }
        let mut rows = HashSet::new();
        for row in help_rows() {
            assert!(rows.insert(row.cmd), "duplicate help row: {}", row.cmd);
            assert!(HELP_CATEGORIES.contains(&row.category));
        }
        assert_eq!(rows.len(), 24);
    }
}
