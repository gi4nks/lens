use crate::ai::list_models;
use crate::config::{resolve_endpoint, LensConfig};
use crate::daemon::{send_request_with_timeout, DaemonRequest, PING_PROBE_TIMEOUT};
use crate::db::LensDb;
use crate::harriet::run_doctor as harriet_doctor;
use crate::sapiens::{health_check as sapiens_health, resolve_sapiens_url};
use owo_colors::OwoColorize;
use std::path::Path;
use tokio::runtime::Runtime;

/// Structured result for a single doctor section. Serializes to JSON when
/// `lens doctor --json` is requested; the human path keeps printing text.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum DoctorCheck {
    /// config.json present at `path`.
    Present { path: String },
    /// config.json missing (defaults in use).
    Missing,
    /// Operation succeeded; `detail` carries the human-readable result.
    Ok { detail: String },
    /// Operation succeeded with numeric DB stats.
    DbOk { entries: usize, success_rate: f64 },
    /// LLM endpoint unreachable (`endpoint` + error).
    Unreachable { endpoint: String, error: String },
    /// Section failed with an error message.
    Error { error: String },
    /// Section explicitly disabled by the user.
    Disabled,
    /// Section not configured.
    Unconfigured,
    /// Daemon socket exists but ping failed.
    StaleSocket,
    /// Daemon not running.
    Stopped,
}

/// Full `lens doctor --json` payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct DoctorReport {
    pub config: DoctorCheck,
    pub db: DoctorCheck,
    pub llm: DoctorCheck,
    pub harriet: DoctorCheck,
    pub sapiens: DoctorCheck,
    pub daemon: DoctorCheck,
}

pub(super) fn build_doctor_report(
    cfg: &LensConfig,
    home: &Path,
    cwd: &Path,
    rt: &Runtime,
) -> DoctorReport {
    let cfg_path = home.join("config.json");
    let config = if cfg_path.exists() {
        DoctorCheck::Present {
            path: cfg_path.display().to_string(),
        }
    } else {
        DoctorCheck::Missing
    };

    let db = match LensDb::open(&home.join("lens.db")).and_then(|db| db.stats()) {
        Ok(st) => DoctorCheck::DbOk {
            entries: st.total,
            success_rate: st.success_rate,
        },
        Err(e) => DoctorCheck::Error {
            error: e.to_string(),
        },
    };

    let ep = resolve_endpoint(cfg);
    let llm = match rt.block_on(list_models(cfg)) {
        Ok(models) => DoctorCheck::Ok {
            detail: format!("{} ({} models)", ep, models.len()),
        },
        Err(e) => DoctorCheck::Unreachable {
            endpoint: ep,
            error: e,
        },
    };

    let harriet = if !cfg.harriet_enabled {
        DoctorCheck::Disabled
    } else {
        match harriet_doctor(cwd) {
            Ok(out) => DoctorCheck::Ok {
                detail: out.lines().next().unwrap_or("OK").to_string(),
            },
            Err(e) => DoctorCheck::Error { error: e },
        }
    };

    let sapiens = if resolve_sapiens_url(cfg).is_none() {
        DoctorCheck::Unconfigured
    } else {
        match rt.block_on(sapiens_health(cfg)) {
            Ok(msg) => DoctorCheck::Ok { detail: msg },
            Err(e) => DoctorCheck::Error { error: e },
        }
    };

    let sock = home.join("lens-rust.sock");
    let daemon = if sock.exists() {
        match rt.block_on(send_request_with_timeout(
            &sock,
            &DaemonRequest::Ping,
            PING_PROBE_TIMEOUT,
        )) {
            Ok(resp) if resp.ok => DoctorCheck::Ok {
                detail: "running".to_string(),
            },
            _ => DoctorCheck::StaleSocket,
        }
    } else {
        DoctorCheck::Stopped
    };

    DoctorReport {
        config,
        db,
        llm,
        harriet,
        sapiens,
        daemon,
    }
}

pub fn run_lens_doctor(cfg: &LensConfig, home: &Path, cwd: &Path, rt: &Runtime, json: bool) {
    if json {
        let report = build_doctor_report(cfg, home, cwd, rt);
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{}", text),
            Err(e) => eprintln!("{}", format!("doctor JSON error: {}", e).red()),
        }
        return;
    }
    println!("{}", "Lens System Doctor".bright_white().bold());

    let cfg_path = home.join("config.json");
    println!(
        "  {:<14} {}",
        "config.json",
        if cfg_path.exists() {
            cfg_path.display().to_string().green().to_string()
        } else {
            "missing (using defaults; run `lens setup`)"
                .yellow()
                .to_string()
        }
    );

    match LensDb::open(&home.join("lens.db")).and_then(|db| db.stats()) {
        Ok(st) => println!(
            "  {:<14} {} entries ({:.1}% ok)",
            "lens.db", st.total, st.success_rate
        ),
        Err(e) => println!("  {:<14} {}", "lens.db", format!("error: {}", e).red()),
    }

    let ep = resolve_endpoint(cfg);
    match rt.block_on(list_models(cfg)) {
        Ok(models) => println!(
            "  {:<14} {} ({}, {} models)",
            "llm_endpoint",
            "reachable".green(),
            ep,
            models.len()
        ),
        Err(e) => println!(
            "  {:<14} {} ({}: {})",
            "llm_endpoint",
            "unreachable".red(),
            ep,
            e
        ),
    }

    if cfg.harriet_enabled {
        match harriet_doctor(cwd) {
            Ok(out) => {
                let first_line = out.lines().next().unwrap_or("OK");
                println!("  {:<14} {}", "harriet", first_line.green());
            }
            Err(e) => println!("  {:<14} {}", "harriet", e.yellow()),
        }
    } else {
        println!(
            "  {:<14} {}",
            "harriet",
            "disabled (policy_harriet off)".yellow()
        );
    }

    if let Some(sap) = resolve_sapiens_url(cfg) {
        match rt.block_on(sapiens_health(cfg)) {
            Ok(msg) => println!("  {:<14} {} ({})", "sapiens", msg.green(), sap),
            Err(e) => println!("  {:<14} {} ({})", "sapiens", e.red(), sap),
        }
    } else {
        println!("  {:<14} {}", "sapiens", "unconfigured".dimmed());
    }

    let sock = home.join("lens-rust.sock");
    if sock.exists() {
        match rt.block_on(send_request_with_timeout(
            &sock,
            &DaemonRequest::Ping,
            PING_PROBE_TIMEOUT,
        )) {
            Ok(resp) if resp.ok => println!("  {:<14} {}", "daemon", "running".green()),
            _ => println!("  {:<14} {}", "daemon", "stale socket".yellow()),
        }
    } else {
        println!("  {:<14} {}", "daemon", "stopped".dimmed());
    }
}
