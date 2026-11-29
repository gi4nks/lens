mod ai;
mod config;
mod daemon;
mod db;
mod goal;
mod helper;
mod markdown;
mod repl;
mod safety;
mod sapiens;
mod shell;
mod tools;

use clap::{Parser, Subcommand};
use config::{lens_home_dir, load_config_from};
use daemon::{run_daemon, send_request, DaemonRequest};
use db::LensDb;
use goal::run_goal;
use repl::run_ai_stream;
use safety::SafetyChecker;
use shell::execute_shell;
use tokio::runtime::Runtime;
use tools::build_cwd_context;

#[derive(Parser)]
#[command(name = "lens", version, about = "Native Rust inline terminal wrapper & AI assistant")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Ask AI a question (streaming inline to stdout, or via --daemon)
    Ask {
        /// Route request through running `lens daemon` Unix socket
        #[arg(long)]
        daemon: bool,
        #[arg(required = true, trailing_var_arg = true)]
        prompt: Vec<String>,
    },
    /// Run a budgeted goal loop with workspace tools and safety confirmation
    Goal {
        #[arg(required = true, trailing_var_arg = true)]
        objective: Vec<String>,
    },
    /// Start the Unix socket daemon (`~/.lens/lens-rust.sock`)
    Daemon,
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
        Some(Commands::Ask { daemon: use_daemon, prompt }) => {
            let query = prompt.join(" ");
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let rt = Runtime::new().expect("failed to start tokio runtime");
            if use_daemon {
                let sock = home.join("lens-rust.sock");
                let req = DaemonRequest::Ask {
                    prompt: query,
                    cwd: Some(cwd.display().to_string()),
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
            } else {
                let sys = format!(
                    "You are Lens, a concise terminal assistant. OS: {}. {}\nAnswer directly using the observed CWD entries above; do not invent files or folders not listed.",
                    std::env::consts::OS,
                    build_cwd_context(&cwd)
                );
                run_ai_stream(&rt, &cfg, &sys, &query);
            }
        }
        Some(Commands::Goal { objective }) => {
            let desc = objective.join(" ");
            let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
            let rt = Runtime::new().expect("failed to start tokio runtime");
            let safety = SafetyChecker::load_default();
            run_goal(&rt, &cfg, &desc, &cwd, &safety);
        }
        Some(Commands::Daemon) => {
            let sock = home.join("lens-rust.sock");
            let rt = Runtime::new().expect("failed to start tokio runtime");
            if let Err(e) = rt.block_on(run_daemon(&sock, cfg)) {
                eprintln!("daemon error: {}", e);
                std::process::exit(1);
            }
        }
        Some(Commands::Config) => {
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap());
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
            let db = LensDb::open(&home.join("lens.db")).expect("failed to open lens.db");
            let res = execute_shell(&line, &cwd, &cfg.default_shell);
            let _ = db.record_command(&line, &cwd.display().to_string(), res.exit_code, res.duration_ms);
            std::process::exit(res.exit_code);
        }
    }
}
