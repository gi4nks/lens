mod action;
mod ai;
mod colorize;
mod commands;
mod config;
mod daemon;
mod db;
mod fastpath;
mod goal;
mod harriet;
mod helper;
mod markdown;
mod orchestration;
mod policy;
#[allow(dead_code)]
mod registry;
mod repl;
mod safety;
mod sapiens;
mod setup;
mod shell;
mod tasks;
mod theme;
mod tools;
mod ui;

use clap::{Parser, Subcommand};
use config::{lens_home_dir, load_config_from};
use daemon::{run_daemon, send_request, stop_daemon, DaemonRequest};
use db::LensDb;
use goal::{load_goal_records, resume_goal, run_goal};
use orchestration::run_ai_stream;
use safety::SafetyChecker;
use shell::execute_shell;
use tokio::runtime::Runtime;
use tools::{build_cwd_context, extract_mentioned_files_context};

#[derive(Parser)]
#[command(
    name = "lens",
    version,
    about = "Native Rust inline terminal wrapper & AI assistant"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Ask AI a question (streaming inline to stdout, or via --daemon / --goal)
    Ask {
        /// Route request through running `lens daemon` Unix socket
        #[arg(long)]
        daemon: bool,
        /// Execute as a budgeted goal loop
        #[arg(long)]
        goal: bool,
        /// Opt-in strict non-interactive policy profile for daemon goals
        #[arg(long)]
        non_interactive_policy: bool,
        #[arg(required = true, trailing_var_arg = true)]
        prompt: Vec<String>,
    },
    /// Run or resume a budgeted goal loop with workspace tools and safety confirmation
    Goal {
        /// Resume a saved goal run by ID
        #[arg(long)]
        resume: Option<String>,
        #[arg(trailing_var_arg = true)]
        objective: Vec<String>,
    },
    /// List recent goal runs or inspect one by ID
    Goals { id: Option<String> },
    /// Start or stop the Unix socket daemon (`~/.lens/lens-rust.sock`)
    Daemon {
        /// Stop the running daemon
        #[arg(long)]
        stop: bool,
    },
    /// Search or inspect command history
    History {
        /// Optional FTS5 search query
        query: Option<String>,
        /// Maximum entries to display
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
    },
    /// Show resolved configuration
    Config,
    /// Interactive setup wizard to configure ~/.lens/config.json
    Setup,
    /// Show version and active configuration summary
    Version,
    /// Run unified diagnostics across config, DB, LLM, Harriet, Sapiens, and daemon
    Doctor {
        /// Emit the diagnostics report as structured JSON
        #[arg(long)]
        json: bool,
    },
    /// Execute a single shell command and record it
    Exec {
        #[arg(required = true, trailing_var_arg = true)]
        cmd: Vec<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    let home = lens_home_dir();
    let cfg = load_config_from(&home);

    match cli.command {
        None => {
            if let Err(e) = repl::run_repl(cfg) {
                eprintln!("lens error: {}", e);
                std::process::exit(1);
            }
        }
        Some(Commands::Ask {
            daemon: use_daemon,
            goal: as_goal,
            non_interactive_policy,
            prompt,
        }) => {
            if non_interactive_policy && !(use_daemon && as_goal) {
                eprintln!("Usage: lens ask --daemon --goal --non-interactive-policy <objective>");
                std::process::exit(1);
            }
            let query = prompt.join(" ");
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let rt = Runtime::new().expect("failed to start tokio runtime");
            if use_daemon {
                let sock = home.join("lens-rust.sock");
                let req = if as_goal {
                    if non_interactive_policy {
                        DaemonRequest::GoalNonInteractive {
                            objective: query,
                            cwd: Some(cwd.display().to_string()),
                        }
                    } else {
                        DaemonRequest::Goal {
                            objective: query,
                            cwd: Some(cwd.display().to_string()),
                        }
                    }
                } else {
                    DaemonRequest::Ask {
                        prompt: query,
                        cwd: Some(cwd.display().to_string()),
                    }
                };
                match rt.block_on(send_request(&sock, &req)) {
                    Ok(resp) if resp.ok => {
                        println!("{}", resp.answer.unwrap_or_default());
                    }
                    Ok(resp) => {
                        eprintln!("Daemon error: {}", resp.error.unwrap_or_default());
                        std::process::exit(1);
                    }
                    Err(e) => {
                        eprintln!("{}", e);
                        std::process::exit(1);
                    }
                }
            } else if as_goal {
                let safety = SafetyChecker::load_default();
                run_goal(&rt, &cfg, &query, &cwd, &safety);
            } else {
                let grounded_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.clone());
                let sys = format!(
                    "You are Lens, a concise terminal assistant. OS: {}. {}\n{}\nRules: Answer ONLY from observed files and context above. Never guess or invent contents of files not shown; if more file inspection is needed, tell the user to run `lens goal <objective>`.",
                    std::env::consts::OS,
                    build_cwd_context(&grounded_cwd),
                    extract_mentioned_files_context(&grounded_cwd, &query)
                );
                run_ai_stream(&rt, &cfg, &sys, &query);
            }
        }
        Some(Commands::Goal { resume, objective }) => {
            let desc = objective.join(" ");
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let rt = Runtime::new().expect("failed to start tokio runtime");
            let safety = SafetyChecker::load_default();
            if let Some(id) = resume {
                let note = if desc.trim().is_empty() {
                    None
                } else {
                    Some(desc.as_str())
                };
                resume_goal(&rt, &cfg, &id, note, &cwd, &safety);
            } else if desc.trim().is_empty() {
                eprintln!("Usage: lens goal <objective> | lens goal --resume <id> [note]");
                std::process::exit(1);
            } else {
                run_goal(&rt, &cfg, &desc, &cwd, &safety);
            }
        }
        Some(Commands::Goals { id }) => {
            let runs = load_goal_records(&home);
            let filtered: Vec<_> = match id {
                Some(ref target) => runs.into_iter().filter(|r| &r.id == target).collect(),
                None => runs.into_iter().take(20).collect(),
            };
            if filtered.is_empty() {
                println!("No saved goal runs.");
            } else {
                for r in filtered {
                    println!("{}  {} ({} steps)", r.status.to_uppercase(), r.id, r.steps);
                    println!("  Goal: {}", r.objective);
                    println!("  CWD:  {}", r.cwd);
                    println!("  Summary: {}", r.summary);
                }
            }
        }
        Some(Commands::Daemon { stop }) => {
            let sock = home.join("lens-rust.sock");
            if stop {
                match stop_daemon(&sock) {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => {
                        eprintln!("{}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                let rt = Runtime::new().expect("failed to start tokio runtime");
                if let Err(e) = rt.block_on(run_daemon(&sock, cfg)) {
                    eprintln!("daemon error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Config) => {
            println!(
                "{}",
                safety::redact_secrets(&serde_json::to_string_pretty(&cfg).unwrap())
            );
        }
        Some(Commands::Setup) => {
            if let Err(e) = setup::run_setup(&home) {
                eprintln!("setup error: {}", e);
                std::process::exit(1);
            }
        }
        Some(Commands::Version) => {
            ui::print_version(&cfg);
        }
        Some(Commands::Doctor { json }) => {
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let rt = Runtime::new().expect("failed to start tokio runtime");
            commands::run_lens_doctor(&cfg, &home, &cwd, &rt, json);
        }
        Some(Commands::History { query, limit }) => {
            let db = LensDb::open(&home.join("lens.db")).expect("failed to open lens.db");
            let entries = match query {
                Some(q) => db.search(&q, limit),
                None => db.recent(limit),
            }
            .expect("failed to query history");
            for e in entries {
                println!("[{}] {} ({})", e.exit_code, e.command, e.cwd);
            }
        }
        Some(Commands::Exec { cmd }) => {
            let line = cmd.join(" ");
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let safety = SafetyChecker::load_default();
            let req = policy::PolicyRequest {
                tool: "Bash",
                command: Some(&line),
                path: None,
                cwd: &cwd,
                safety: &safety,
                approval_mode: policy::ApprovalMode::Interactive,
                confirm_prompt: None,
                choice_confirm: false,
                auto_approved: false,
                harriet_binary: None,
            };
            if let policy::PolicyDecision::Deny(reason) = policy::enforce_policy(&req) {
                eprintln!("{}", reason);
                std::process::exit(1);
            }
            let db = LensDb::open(&home.join("lens.db")).expect("failed to open lens.db");
            let res = execute_shell(&line, &cwd, &cfg.default_shell);
            let _ = db.record_command(
                &safety::redact_secrets(&line),
                &safety::redact_secrets(&cwd.display().to_string()),
                res.exit_code,
                res.duration_ms,
            );
            std::process::exit(res.exit_code);
        }
    }
}
