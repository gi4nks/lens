use crate::ai::{stream_chat, CancellationToken, STREAM_TOTAL_TIMEOUT};
use crate::config::{lens_home_dir, LensConfig};
use crate::harriet::{eval_turn_with_binary, HarrietDecision};
use crate::policy::ApprovalMode;
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::tools::{
    build_cwd_context, execute_tool_with_approval, extract_mentioned_files_context,
};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

/// Maximum number of model turns in a single goal run. Parse errors, rejected
/// Harriet `stop` checks, and stagnation warnings consume one model turn each
/// (F-14); 8 is a turn cap, not a count of successful tool executions.
const MAX_GOAL_STEPS: usize = 8;
/// Wall-clock cap for an entire goal run (one per-turn stream budget per model turn).
pub const GOAL_TOTAL_TIMEOUT: Duration =
    Duration::from_secs(STREAM_TOTAL_TIMEOUT.as_secs() * MAX_GOAL_STEPS as u64);
const MAX_ID_BYTES: usize = 128;
const MAX_STATUS_BYTES: usize = 64;
const MAX_OBJECTIVE_BYTES: usize = 2048;
const MAX_TOOL_NAME_BYTES: usize = 128;
const MAX_TEXT_BYTES: usize = 2048;
const MAX_SUMMARY_BYTES: usize = 4096;
const MAX_ARGS_BYTES: usize = 4096;
const MAX_REPLY_BYTES: usize = 4096;
const MAX_TOOL_OUTPUT_BYTES: usize = 16 * 1024;
const MAX_PREVIEW_BYTES: usize = 2048;
const MAX_TRANSCRIPT_BYTES: usize = 64 * 1024;
const MAX_TRANSCRIPT_CHARS: usize = 24 * 1024;
const MAX_TRANSCRIPT_TURNS: usize = MAX_GOAL_STEPS + 2;
const MAX_GROUNDING_BYTES: usize = 4 * 1024;
const MAX_PROGRESS_BYTES: usize = 1024;
const PROGRESS_SPLIT_GUARD: usize = 64;

fn char_boundary_before(s: &str, max_bytes: usize) -> usize {
    let mut end = max_bytes.min(s.len());
    while !s.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    end
}

fn truncate_goal_text(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let end = char_boundary_before(s, max_bytes);
    format!("{}\n... [truncated]", &s[..end])
}

/// Redact known secrets and cap byte length while preserving newlines.
fn redact_bounded(s: &str, max_bytes: usize) -> String {
    truncate_goal_text(&redact_secrets(s), max_bytes)
}

/// Single-line redacted/bounded text for stderr, stdout, and one-line fields.
fn redact_goal_line(s: &str, max_bytes: usize) -> String {
    truncate_goal_text(&redact_secrets(s).replace(['\r', '\n'], " "), max_bytes)
}

/// Bound cumulative goal transcript by turn blocks and characters, redacting
/// secrets first. Keeps the opening objective and the most recent progress so
/// each model turn stays grounded without unbounded context growth (F-17).
fn bound_transcript(s: &str) -> String {
    let redacted = redact_secrets(s);
    let parts: Vec<&str> = redacted.split("\nStep ").collect();
    let bounded = if parts.len() > MAX_TRANSCRIPT_TURNS + 1 {
        let mut out = String::from(parts[0]);
        for part in &parts[parts.len() - MAX_TRANSCRIPT_TURNS..] {
            out.push_str("\nStep ");
            out.push_str(part);
        }
        out
    } else {
        redacted.to_string()
    };
    if bounded.chars().count() <= MAX_TRANSCRIPT_CHARS {
        return truncate_goal_text(&bounded, MAX_TRANSCRIPT_BYTES);
    }
    let head: String = bounded.chars().take(MAX_TRANSCRIPT_CHARS / 4).collect();
    let tail: String = bounded
        .chars()
        .rev()
        .take(MAX_TRANSCRIPT_CHARS * 3 / 4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    truncate_goal_text(
        &format!("{}\n... [truncated]\n{}", head, tail),
        MAX_TRANSCRIPT_BYTES,
    )
}

/// Ground a goal turn with real workspace context (ADR-007, invariant 6).
/// Both helper outputs are redacted and byte-bounded before entering the prompt.
fn goal_grounding(cwd: &Path, goal_desc: &str) -> String {
    let cwd_ctx = redact_bounded(&build_cwd_context(cwd), MAX_GROUNDING_BYTES);
    let files_ctx = redact_bounded(
        &extract_mentioned_files_context(cwd, goal_desc),
        MAX_GROUNDING_BYTES,
    );
    let mut out = format!("Workspace context:\n{}", cwd_ctx);
    if !files_ctx.trim().is_empty() {
        out.push_str(&format!("\n\nMentioned workspace files:\n{}", files_ctx));
    }
    out
}

/// Bounded, secret-redacted streaming progress for goal model turns (F-17).
/// Holds back a short guard window so secrets split across SSE chunks are
/// redacted as complete text before anything is printed.
struct StreamProgress {
    pending: String,
    printed: usize,
    started: bool,
}

impl StreamProgress {
    fn new() -> Self {
        Self {
            pending: String::new(),
            printed: 0,
            started: false,
        }
    }

    fn redact_fragment(raw: &str, remaining: usize) -> Option<String> {
        if remaining == 0 {
            return None;
        }
        let clean = redact_secrets(raw).replace(['\r', '\n'], " ");
        if clean.trim().is_empty() {
            return None;
        }
        let end = char_boundary_before(&clean, remaining);
        if end == 0 {
            return None;
        }
        Some(clean[..end].to_string())
    }

    fn display(&mut self, safe: &str) {
        if safe.is_empty() {
            return;
        }
        if !self.started {
            print!("  {} ", "↳ model:".dimmed());
            self.started = true;
        }
        print!("{}", safe.dimmed());
        let _ = std::io::stdout().flush();
    }

    /// Accept a provider chunk and return the redacted fragment to display.
    fn push_chunk(&mut self, chunk: &str) -> Option<String> {
        if self.printed >= MAX_PROGRESS_BYTES {
            return None;
        }
        self.pending.push_str(chunk);
        if self.pending.len() <= PROGRESS_SPLIT_GUARD {
            return None;
        }
        let cut = char_boundary_before(&self.pending, self.pending.len() - PROGRESS_SPLIT_GUARD);
        let ready: String = self.pending.drain(..cut).collect();
        let safe = Self::redact_fragment(&ready, MAX_PROGRESS_BYTES - self.printed)?;
        self.printed += safe.len();
        Some(safe)
    }

    /// Flush the guarded tail once the provider stream ends.
    fn finish_chunk(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.pending);
        let safe = Self::redact_fragment(&rest, MAX_PROGRESS_BYTES.saturating_sub(self.printed))?;
        self.printed += safe.len();
        Some(safe)
    }

    fn on_chunk(&mut self, chunk: &str) {
        if let Some(safe) = self.push_chunk(chunk) {
            self.display(&safe);
        }
    }

    fn finish(&mut self) {
        if let Some(safe) = self.finish_chunk() {
            self.display(&safe);
        }
        if self.started {
            println!();
            self.started = false;
        }
    }
}

fn sanitize_goal_record(rec: &mut GoalRecord) {
    rec.id = redact_goal_line(&rec.id, MAX_ID_BYTES);
    rec.status = redact_goal_line(&rec.status, MAX_STATUS_BYTES);
    rec.objective = redact_bounded(&rec.objective, MAX_OBJECTIVE_BYTES);
    rec.cwd = redact_goal_line(&rec.cwd, MAX_TEXT_BYTES);
    rec.summary = redact_goal_line(&rec.summary, MAX_SUMMARY_BYTES);
    rec.transcript = redact_bounded(&rec.transcript, MAX_TRANSCRIPT_BYTES);
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalRecord {
    pub id: String,
    pub status: String,
    pub objective: String,
    pub cwd: String,
    pub steps: usize,
    pub summary: String,
    pub timestamp: u64,
    #[serde(default)]
    pub transcript: String,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Monotonic, sub-second nonce for goal IDs and unique temp file names.
static GOAL_NONCE: AtomicU64 = AtomicU64::new(0);

fn goal_nonce() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let counter = GOAL_NONCE.fetch_add(1, Ordering::Relaxed);
    nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn generate_goal_id() -> String {
    format!(
        "goal-{}-{}-{:016x}",
        now_secs(),
        std::process::id(),
        goal_nonce()
    )
}

#[cfg(unix)]
struct GoalsLock(fs::File);

#[cfg(unix)]
impl GoalsLock {
    fn acquire(home: &Path) -> Result<Self, String> {
        fs::create_dir_all(home)
            .map_err(|e| format!("failed to create {}: {}", home.display(), e))?;
        let lock_path = home.join("goals.json.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| format!("failed to open {}: {}", lock_path.display(), e))?;
        // SAFETY: `file` owns a valid fd kept alive for the guard's lifetime.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(format!(
                "failed to lock {}: {}",
                lock_path.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(file))
    }
}

#[cfg(unix)]
impl Drop for GoalsLock {
    fn drop(&mut self) {
        // SAFETY: `self.0` owns a valid fd until after this unlock.
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

#[cfg(not(unix))]
struct GoalsLock;

#[cfg(not(unix))]
impl GoalsLock {
    fn acquire(home: &Path) -> Result<Self, String> {
        fs::create_dir_all(home)
            .map_err(|e| format!("failed to create {}: {}", home.display(), e))?;
        Ok(Self)
    }
}

/// Load goal records, distinguishing a missing file from corrupt JSON so a
/// subsequent save cannot silently overwrite damaged persistence data (F-19).
pub fn load_goal_records_checked(home: &Path) -> Result<Vec<GoalRecord>, String> {
    let path = home.join("goals.json");
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("failed to read {}: {}", path.display(), e)),
    };
    serde_json::from_str(&raw).map_err(|e| format!("corrupt {}: {}", path.display(), e))
}

pub fn load_goal_records(home: &Path) -> Vec<GoalRecord> {
    match load_goal_records_checked(home) {
        Ok(records) => records,
        Err(e) => {
            eprintln!("lens: {}", e);
            Vec::new()
        }
    }
}

pub fn save_goal_record(home: &Path, record: &GoalRecord) {
    if let Err(e) = save_goal_record_checked(home, record) {
        eprintln!("lens: {}", e);
    }
}

fn save_goal_record_checked(home: &Path, record: &GoalRecord) -> Result<(), String> {
    let _lock = GoalsLock::acquire(home)?;
    let mut sanitized = record.clone();
    sanitize_goal_record(&mut sanitized);
    let mut records = load_goal_records_checked(home)?;
    for existing in &mut records {
        sanitize_goal_record(existing);
    }
    records.retain(|r| r.id != sanitized.id);
    records.insert(0, sanitized);
    records.truncate(50);
    let json = serde_json::to_string_pretty(&records)
        .map_err(|e| format!("failed to serialize goals.json: {}", e))?;
    let target = home.join("goals.json");
    for _ in 0..8 {
        let tmp = home.join(format!(
            "goals.json.tmp.{}-{:016x}",
            std::process::id(),
            goal_nonce()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut file) => {
                let result = file
                    .write_all(json.as_bytes())
                    .and_then(|_| file.sync_all());
                drop(file);
                if let Err(e) = result {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("failed to write {}: {}", tmp.display(), e));
                }
                return match fs::rename(&tmp, &target) {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let _ = fs::remove_file(&tmp);
                        Err(format!("failed to replace {}: {}", target.display(), e))
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("failed to create {}: {}", tmp.display(), e)),
        }
    }
    Err("failed to create a unique goals.json temp file".into())
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum GoalAction {
    Tool {
        tool: String,
        #[serde(default)]
        args: Value,
        #[serde(default)]
        thought: Option<String>,
    },
    Done {
        summary: String,
    },
}

pub fn parse_goal_action(raw: &str) -> Result<GoalAction, String> {
    let trimmed = raw.trim();
    let cleaned = if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end_matches("```").trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end_matches("```").trim()
    } else {
        trimmed
    };

    fn sanitize_action(action: GoalAction) -> GoalAction {
        match action {
            GoalAction::Tool {
                tool,
                args,
                thought,
            } => GoalAction::Tool {
                tool: redact_goal_line(&tool, MAX_TOOL_NAME_BYTES),
                args,
                thought: thought.map(|t| redact_goal_line(&t, MAX_TEXT_BYTES)),
            },
            GoalAction::Done { summary } => GoalAction::Done {
                summary: redact_goal_line(&summary, MAX_SUMMARY_BYTES),
            },
        }
    }

    if let Ok(action) = serde_json::from_str::<GoalAction>(cleaned) {
        return Ok(sanitize_action(action));
    }
    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if start < end {
            if let Ok(action) = serde_json::from_str::<GoalAction>(&cleaned[start..=end]) {
                return Ok(sanitize_action(action));
            }
        }
    }
    Err(format!(
        "Invalid JSON action from model: {}",
        redact_goal_line(cleaned, MAX_REPLY_BYTES)
    ))
}

pub fn run_goal(
    rt: &Runtime,
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
) {
    run_goal_with_approval(rt, cfg, goal_desc, cwd, safety, ApprovalMode::Interactive);
}

/// Approval-mode shim; T5 threads `NonInteractiveStrict` through daemon goals.
pub fn run_goal_with_approval(
    rt: &Runtime,
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
) {
    let rec = rt.block_on(run_goal_async_with_approval(
        cfg,
        goal_desc,
        cwd,
        safety,
        approval_mode,
        None,
    ));
    save_goal_record(&lens_home_dir(), &rec);
}

/// Canonicalize and validate a persisted resume `cwd` against the active
/// workspace root. Rejects missing/non-directory roots, non-canonical or
/// symlinked components, and paths outside the current workspace instead of
/// silently falling back to another directory (F-20, invariant 1).
fn validate_resume_cwd(recorded: &str, workspace_root: &Path) -> Result<PathBuf, String> {
    let root_canon = workspace_root
        .canonicalize()
        .map_err(|e| format!("Invalid workspace root: {}", e))?;
    let trimmed = recorded.trim();
    if trimmed.is_empty() {
        return Err("Resume cwd is empty.".to_string());
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(format!("Resume cwd must be absolute: {}", trimmed));
    }
    let mut cursor = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => cursor.push(comp.as_os_str()),
            Component::CurDir => return Err(format!("Resume cwd is not canonical: {}", trimmed)),
            Component::ParentDir => {
                return Err(format!("Resume cwd escapes workspace: {}", trimmed));
            }
            Component::Normal(part) => {
                cursor.push(part);
                match fs::symlink_metadata(&cursor) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        return Err(format!("Resume cwd contains a symlink: {}", trimmed));
                    }
                    Ok(meta) if !meta.is_dir() => {
                        return Err(format!("Resume cwd is not a directory: {}", trimmed));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        return Err(format!("Resume cwd does not exist: {} ({})", trimmed, e));
                    }
                }
            }
        }
    }
    let canon = path
        .canonicalize()
        .map_err(|e| format!("Resume cwd does not exist: {} ({})", trimmed, e))?;
    if canon.as_os_str() != path.as_os_str() {
        return Err(format!("Resume cwd is not canonical: {}", trimmed));
    }
    if !canon.starts_with(&root_canon) {
        return Err(format!(
            "Resume cwd is outside the current workspace ({}): {}",
            root_canon.display(),
            trimmed
        ));
    }
    Ok(canon)
}

/// Build the initial grounded transcript for a resumed goal using the shared
/// workspace-context helpers (F-22).
fn build_resume_transcript(
    target_cwd: &Path,
    existing: &GoalRecord,
    extra_note: Option<&str>,
) -> String {
    let safe_objective = redact_bounded(&existing.objective, MAX_OBJECTIVE_BYTES);
    let mut transcript = if existing.transcript.trim().is_empty() {
        format!(
            "{}\n\nGoal: {}\nPrevious summary: {}\n",
            goal_grounding(target_cwd, &safe_objective),
            safe_objective,
            redact_bounded(&existing.summary, MAX_SUMMARY_BYTES)
        )
    } else {
        format!(
            "{}\n\n{}",
            goal_grounding(target_cwd, &safe_objective),
            bound_transcript(&existing.transcript)
        )
    };
    if let Some(note) = extra_note.map(str::trim).filter(|s| !s.is_empty()) {
        transcript.push_str(&format!(
            "\nUser guidance on resume: {}\n",
            redact_bounded(note, MAX_TEXT_BYTES)
        ));
    } else {
        transcript.push_str("\nSystem: Resuming goal. Continue from the progress above.\n");
    }
    bound_transcript(&transcript)
}

/// Confirmation-injectable resume entry point for deterministic tests.
/// `confirm` receives the redacted resume-cwd confirmation prompt; returning
/// `false` cancels without executing or persisting a new goal record.
#[allow(clippy::too_many_arguments)]
fn resume_goal_with_confirm<F>(
    home: &Path,
    rt: &Runtime,
    cfg: &LensConfig,
    id: &str,
    extra_note: Option<&str>,
    workspace_root: &Path,
    safety: &SafetyChecker,
    mut confirm: F,
) -> bool
where
    F: FnMut(&str) -> bool,
{
    let records = match load_goal_records_checked(home) {
        Ok(records) => records,
        Err(e) => {
            eprintln!(
                "{} {}",
                "Cannot resume goal:".red().bold(),
                redact_goal_line(&e, MAX_SUMMARY_BYTES)
            );
            return false;
        }
    };
    let Some(existing) = records.into_iter().find(|r| r.id == id) else {
        eprintln!(
            "Goal run `{}` not found.",
            redact_goal_line(id, MAX_ID_BYTES)
        );
        return false;
    };
    let target_cwd = match validate_resume_cwd(&existing.cwd, workspace_root) {
        Ok(cwd) => cwd,
        Err(reason) => {
            eprintln!(
                "{} {} Refusing to resume `{}`.",
                "Resume cwd rejected:".red().bold(),
                redact_goal_line(&reason, MAX_SUMMARY_BYTES),
                redact_goal_line(&existing.id, MAX_ID_BYTES)
            );
            return false;
        }
    };
    let safe_objective = redact_bounded(&existing.objective, MAX_OBJECTIVE_BYTES);
    let safe_id = redact_goal_line(&existing.id, MAX_ID_BYTES);
    let prompt = format!(
        "Resume goal `{}` in `{}`?",
        safe_id,
        redact_goal_line(&target_cwd.display().to_string(), MAX_TEXT_BYTES)
    );
    if !confirm(&prompt) {
        println!("{}", "Resume cancelled.".dimmed());
        return false;
    }
    let transcript = build_resume_transcript(&target_cwd, &existing, extra_note);
    println!(
        "{} {} ({})",
        "↻ Resuming Goal:".cyan().bold(),
        safe_id,
        safe_objective.bold()
    );
    let rec = rt.block_on(execute_goal_loop_with_approval(
        cfg,
        existing.id,
        &safe_objective,
        &target_cwd,
        safety,
        transcript,
        ApprovalMode::Interactive,
        CancellationToken::new(),
        None,
    ));
    save_goal_record(home, &rec);
    true
}

pub fn resume_goal(
    rt: &Runtime,
    cfg: &LensConfig,
    id: &str,
    extra_note: Option<&str>,
    fallback_cwd: &Path,
    safety: &SafetyChecker,
) {
    resume_goal_with_confirm(
        &lens_home_dir(),
        rt,
        cfg,
        id,
        extra_note,
        fallback_cwd,
        safety,
        confirm_stdin,
    );
}

/// Interactive async goal entry point (library API; daemon goals use
/// `run_goal_async_with_approval` with `NonInteractiveStrict`).
#[allow(dead_code)]
pub async fn run_goal_async(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
) -> GoalRecord {
    run_goal_async_with_approval(cfg, goal_desc, cwd, safety, ApprovalMode::Interactive, None).await
}

/// Cancellable goal entry point. An optional external `cancel` token (e.g. a
/// daemon client disconnect) and a wall-clock budget token are combined so an
/// in-flight provider stream or inter-step wait cannot outlive either one.
pub async fn run_goal_async_with_approval(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    cancel: Option<CancellationToken>,
) -> GoalRecord {
    let (deadline_tx, deadline_token) = CancellationToken::pair();
    let (combined_tx, effective) = CancellationToken::pair();
    // Propagate an already-cancelled caller token synchronously so the first
    // step check cannot race the forwarding task.
    if cancel.as_ref().is_some_and(CancellationToken::is_cancelled) {
        let _ = combined_tx.send(true);
    }
    let deadline_task = {
        let deadline_tx = deadline_tx.clone();
        let combined_tx = combined_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(GOAL_TOTAL_TIMEOUT).await;
            let _ = deadline_tx.send(true);
            let _ = combined_tx.send(true);
        })
    };
    let external_task = cancel.map(|token| {
        let combined_tx = combined_tx.clone();
        tokio::spawn(async move {
            token.cancelled().await;
            let _ = combined_tx.send(true);
        })
    });

    let mut rec = run_goal_async_with_approval_inner(
        cfg,
        goal_desc,
        cwd,
        safety,
        approval_mode,
        effective,
        None,
    )
    .await;
    deadline_task.abort();
    if let Some(task) = external_task {
        task.abort();
    }
    if rec.status == "cancelled" && deadline_token.is_cancelled() {
        rec.summary = format!(
            "Goal wall-clock budget ({}s) exceeded.",
            GOAL_TOTAL_TIMEOUT.as_secs()
        );
    }
    rec
}

async fn run_goal_async_with_approval_inner(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
    harriet_binary: Option<&str>,
) -> GoalRecord {
    let id = generate_goal_id();
    let safe_desc = redact_bounded(goal_desc, MAX_OBJECTIVE_BYTES);
    println!("{} {}", "🎯 Goal:".cyan().bold(), safe_desc.bold());
    let mut transcript = format!("Goal: {}\n", safe_desc);
    if cfg.harriet_enabled {
        match eval_turn_with_binary(harriet_binary, "prompt", goal_desc, cwd) {
            HarrietDecision::Context(ctx) => {
                let safe_ctx = redact_goal_line(&ctx, MAX_TEXT_BYTES);
                println!("{} {}", "[harriet]".cyan().bold(), safe_ctx.dimmed());
                transcript.push_str(&format!("System (Harriet): {}\n", safe_ctx));
            }
            HarrietDecision::Unavailable(reason) => {
                let safe_reason = redact_goal_line(&reason, MAX_TEXT_BYTES);
                eprintln!(
                    "{} {}",
                    "[harriet unavailable]".yellow().bold(),
                    safe_reason.dimmed()
                );
                transcript.push_str(&format!("System (Harriet unavailable): {}\n", safe_reason));
            }
            HarrietDecision::Pass | HarrietDecision::Block(_) => {}
        }
    }
    execute_goal_loop_with_approval(
        cfg,
        id,
        &safe_desc,
        cwd,
        safety,
        transcript,
        approval_mode,
        cancel,
        harriet_binary,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn execute_goal_loop_with_approval(
    cfg: &LensConfig,
    id: String,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    transcript: String,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
    harriet_binary: Option<&str>,
) -> GoalRecord {
    let mut rec = execute_goal_loop_inner(
        cfg,
        id,
        goal_desc,
        cwd,
        safety,
        transcript,
        approval_mode,
        cancel,
        harriet_binary,
    )
    .await;
    sanitize_goal_record(&mut rec);
    rec
}

fn cancelled_goal_record(
    id: String,
    goal_desc: &str,
    cwd: &Path,
    steps: usize,
    ts: u64,
    transcript: &str,
) -> GoalRecord {
    GoalRecord {
        id,
        status: "cancelled".into(),
        objective: goal_desc.into(),
        cwd: cwd.display().to_string(),
        steps,
        summary: "Goal cancelled.".into(),
        timestamp: ts,
        transcript: bound_transcript(transcript),
    }
}

/// Build the goal executor system prompt from the single tool catalog in
/// `registry` so prompt, dispatch, completion, and help stay in lockstep.
fn build_goal_system_prompt(cwd: &Path) -> String {
    format!(
        "You are Lens Goal Executor in directory `{}` (OS: {}).\n\
         Available tools:\n\
         {}\n\n\
         Respond with ONLY a single JSON object:\n\
         {{\"action\":\"tool\",\"tool\":\"<name>\",\"args\":{{...}},\"thought\":\"<brief reason>\"}}\n\
         OR when the goal is verified complete:\n\
         {{\"action\":\"done\",\"summary\":\"<concise summary>\"}}",
        redact_goal_line(&cwd.display().to_string(), MAX_TEXT_BYTES),
        std::env::consts::OS,
        crate::registry::tool_prompt_listing()
    )
}

#[allow(clippy::too_many_arguments)]
async fn execute_goal_loop_inner(
    cfg: &LensConfig,
    id: String,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    mut transcript: String,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
    harriet_binary: Option<&str>,
) -> GoalRecord {
    let ts = now_secs();

    let system_prompt = build_goal_system_prompt(cwd);

    let mut seen_calls: HashSet<String> = HashSet::new();
    let mut repeat_warnings = 0usize;
    let mut steps_taken = 0usize;

    for step in 1..=MAX_GOAL_STEPS {
        if cancel.is_cancelled() {
            return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
        }
        steps_taken = step;
        let turn_prompt = format!(
            "{}\n\n{}",
            goal_grounding(cwd, goal_desc),
            bound_transcript(&transcript)
        );
        let mut progress = StreamProgress::new();
        let reply = stream_chat(
            cfg,
            &system_prompt,
            &turn_prompt,
            |chunk| progress.on_chunk(chunk),
            cancel.clone(),
            STREAM_TOTAL_TIMEOUT,
        )
        .await;
        progress.finish();
        let reply = match reply {
            Ok(r) => r,
            Err(e) => {
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
                let safe_err = redact_goal_line(&e.to_string(), MAX_SUMMARY_BYTES);
                eprintln!("{} {}", "Goal AI error:".red().bold(), safe_err);
                return GoalRecord {
                    id,
                    status: "failed".into(),
                    objective: goal_desc.into(),
                    cwd: cwd.display().to_string(),
                    steps: steps_taken,
                    summary: format!("Goal AI error: {}", safe_err),
                    timestamp: ts,
                    transcript: bound_transcript(&transcript),
                };
            }
        };
        if cancel.is_cancelled() {
            return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
        }

        let action = match parse_goal_action(&reply) {
            Ok(a) => a,
            Err(err) => {
                let safe_err = redact_goal_line(&err, MAX_REPLY_BYTES);
                eprintln!("{} {}", "[goal parse error]".yellow(), safe_err);
                transcript.push_str(&format!(
                    "\nSystem: {}\nRespond ONLY with valid JSON.\n",
                    safe_err
                ));
                transcript = bound_transcript(&transcript);
                continue;
            }
        };

        match action {
            GoalAction::Done { summary } => {
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
                let summary = redact_goal_line(&summary, MAX_SUMMARY_BYTES);
                // Every `done` summary, including the final allowed model turn,
                // must pass the fail-closed Harriet `stop` gate (F-15).
                if cfg.harriet_enabled {
                    match eval_turn_with_binary(harriet_binary, "stop", &summary, cwd) {
                        HarrietDecision::Block(msg)
                        | HarrietDecision::Context(msg)
                        | HarrietDecision::Unavailable(msg) => {
                            let safe_msg = redact_goal_line(&msg, MAX_TEXT_BYTES);
                            println!("{} {}", "[harriet verify]".yellow().bold(), safe_msg);
                            transcript.push_str(&format!(
                                "\nSystem (Harriet verification): {}\nVerify or run checks before returning done.\n",
                                safe_msg
                            ));
                            transcript = bound_transcript(&transcript);
                            continue;
                        }
                        HarrietDecision::Pass => {}
                    }
                }
                println!("{} {}", "✓ Goal complete:".green().bold(), summary);
                return GoalRecord {
                    id,
                    status: "completed".into(),
                    objective: goal_desc.into(),
                    cwd: cwd.display().to_string(),
                    steps: steps_taken,
                    summary,
                    timestamp: ts,
                    transcript: bound_transcript(&transcript),
                };
            }
            GoalAction::Tool {
                tool,
                args,
                thought,
            } => {
                let safe_tool = redact_goal_line(&tool, MAX_TOOL_NAME_BYTES);
                let safe_args = redact_goal_line(&args.to_string(), MAX_ARGS_BYTES);
                let sig = format!("{}:{}", safe_tool, safe_args);
                if !seen_calls.insert(sig) {
                    repeat_warnings += 1;
                    if repeat_warnings >= 2 {
                        let msg = "Stagnation detected (repeated tool call).".to_string();
                        eprintln!("{}", format!("⚠ {} Stopping goal.", msg).yellow().bold());
                        return GoalRecord {
                            id,
                            status: "stagnated".into(),
                            objective: goal_desc.into(),
                            cwd: cwd.display().to_string(),
                            steps: steps_taken,
                            summary: msg,
                            timestamp: ts,
                            transcript: bound_transcript(&transcript),
                        };
                    }
                    transcript.push_str(&format!(
                        "\nSystem: You already called `{}` with `{}` and received its result above. Do NOT repeat it. Either call a different tool or return {{\"action\":\"done\",\"summary\":\"...\"}}.\n",
                        safe_tool, safe_args
                    ));
                    transcript = bound_transcript(&transcript);
                    continue;
                }

                if let Some(t) = thought {
                    let safe_thought = redact_goal_line(&t, MAX_TEXT_BYTES);
                    println!(
                        "  {} {}",
                        format!("[{}/{}]", step, MAX_GOAL_STEPS).dimmed(),
                        safe_thought.dimmed()
                    );
                }
                println!(
                    "  {} {} {}",
                    "→".cyan(),
                    safe_tool.bold(),
                    safe_args.dimmed()
                );

                let out = execute_tool_with_approval(
                    &tool,
                    &args,
                    cwd,
                    &cfg.default_shell,
                    safety,
                    approval_mode,
                );
                let display_out = if out.output.trim().is_empty() {
                    "(no output)".to_string()
                } else {
                    redact_bounded(&out.output, MAX_TOOL_OUTPUT_BYTES)
                };
                let preview: String = redact_goal_line(
                    &display_out.lines().take(6).collect::<Vec<_>>().join("\n"),
                    MAX_PREVIEW_BYTES,
                );
                println!("{}", preview.dimmed());
                transcript.push_str(&format!(
                    "\nStep {} tool `{}` ({}) -> ok={}\nOutput:\n{}\n",
                    step, safe_tool, safe_args, out.ok, display_out
                ));
                transcript = bound_transcript(&transcript);
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
            }
        }
    }

    let msg = format!("Goal model-turn cap ({} turns) exhausted.", MAX_GOAL_STEPS);
    eprintln!("{}", format!("⚠ {}", msg).yellow().bold());
    GoalRecord {
        id,
        status: "budget_exhausted".into(),
        objective: goal_desc.into(),
        cwd: cwd.display().to_string(),
        steps: steps_taken,
        summary: msg,
        timestamp: ts,
        transcript: bound_transcript(&transcript),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_system_prompt_matches_pre_refactor_string_byte_for_byte() {
        let cwd = Path::new("/work");
        let expected = format!(
            "You are Lens Goal Executor in directory `{}` (OS: {}).\n\
             Available tools:\n\
             - fs.list_dir {{ \"path\"?: string }}\n\
             - fs.read_file {{ \"path\": string }}\n\
             - fs.read_many {{ \"paths\": string[] }}\n\
             - fs.apply_patch {{ \"path\": string, \"search\": string, \"replace\": string }}\n\
             - fs.write_file {{ \"path\": string, \"content\": string }}\n\
             - fs.grep {{ \"pattern\": string }}\n\
             - project.inspect {{}}\n\
             - test.run {{}}\n\
             - git.status {{}}\n\
             - git.diff {{}}\n\
             - git.log {{}}\n\
             - ssh.list_hosts {{}}\n\
             - ssh.inspect_host {{ \"host\": string, \"check\"?: \"uptime\"|\"uname\"|\"df\" }}\n\
             - run_command {{ \"command\": string }}\n\n\
             Respond with ONLY a single JSON object:\n\
             {{\"action\":\"tool\",\"tool\":\"<name>\",\"args\":{{...}},\"thought\":\"<brief reason>\"}}\n\
             OR when the goal is verified complete:\n\
             {{\"action\":\"done\",\"summary\":\"<concise summary>\"}}",
            cwd.display(),
            std::env::consts::OS
        );
        assert_eq!(build_goal_system_prompt(cwd), expected);
    }

    #[test]
    fn parses_tool_and_done_json_with_or_without_fences() {
        let tool = parse_goal_action(
            "```json\n{\"action\":\"tool\",\"tool\":\"git.status\",\"args\":{},\"thought\":\"check repo\"}\n```",
        )
        .unwrap();
        assert!(matches!(tool, GoalAction::Tool { .. }));

        let done = parse_goal_action(r#"{"action":"done","summary":"All checks pass"}"#).unwrap();
        assert_eq!(
            done,
            GoalAction::Done {
                summary: "All checks pass".into()
            }
        );
    }

    #[test]
    fn saves_and_loads_goal_records() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = GoalRecord {
            id: "goal-1".into(),
            status: "completed".into(),
            objective: "check status".into(),
            cwd: "/tmp".into(),
            steps: 2,
            summary: "clean".into(),
            timestamp: 1,
            transcript: "Goal: check status".into(),
        };
        save_goal_record(tmp.path(), &rec);
        let loaded = load_goal_records(tmp.path());
        assert_eq!(loaded, vec![rec]);
    }

    #[test]
    fn strict_approval_mode_denies_dangerous_tool_without_prompting() {
        let tmp = tempfile::tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        // Even interactive answers queued for tests must not be consumed in
        // NonInteractiveStrict: every gated call fails closed without stdin.
        crate::policy::set_test_confirmations(&["y", "y", "a"]);
        let out = crate::tools::execute_tool_with_approval(
            "run_command",
            &serde_json::json!({"command": "rm -rf /"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::NonInteractiveStrict,
        );
        crate::policy::clear_test_confirmations();
        assert!(!out.ok, "dangerous tool must be denied in strict mode");
        assert!(
            out.output.contains("Blocked") || out.output.contains("unavailable"),
            "expected structured policy denial, got: {}",
            out.output
        );
    }

    #[test]
    fn parse_error_is_bounded_and_redacted() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let bearer = "Bearer mysecrettoken12345";
        let password = "password=hunter2secret";
        let raw = format!(
            "invalid model reply {} {} {} {}",
            api_key,
            bearer,
            password,
            "x".repeat(20_000)
        );
        let err = parse_goal_action(&raw).unwrap_err();
        assert!(err.contains("[REDACTED]"), "expected redaction: {}", err);
        assert!(!err.contains(api_key));
        assert!(!err.contains("mysecrettoken12345"));
        assert!(!err.contains("hunter2secret"));
        assert!(
            err.len() <= MAX_REPLY_BYTES + 128,
            "parse error must be bounded, got {} bytes",
            err.len()
        );
    }

    #[test]
    fn parsed_action_strings_are_redacted() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let done = parse_goal_action(&format!(
            r#"{{"action":"done","summary":"finished {} with password=hunter2secret"}}"#,
            api_key
        ))
        .unwrap();
        assert_eq!(
            done,
            GoalAction::Done {
                summary: "finished [REDACTED] with password=[REDACTED]".into()
            }
        );

        let tool = parse_goal_action(&format!(
            r#"{{"action":"tool","tool":"git.status","args":{{}},"thought":"use Bearer tokensecret999 and {}"}}"#,
            api_key
        ))
        .unwrap();
        match tool {
            GoalAction::Tool { thought, .. } => {
                let thought = thought.unwrap_or_default();
                assert!(thought.contains("[REDACTED]"));
                assert!(!thought.contains(api_key));
                assert!(!thought.contains("tokensecret999"));
            }
            other => panic!("expected tool action, got {:?}", other),
        }
    }

    #[test]
    fn printed_and_transcript_payloads_redact_and_bound_secrets() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let payloads = [
            "{\"command\":\"curl -H 'Authorization: Bearer mysecrettoken123' -d password=hunter2secret\"}".to_string(),
            format!("Harriet verification: {} Bearer mysecrettoken123", api_key),
            format!("AI error: {} password=hunter2secret", api_key),
            format!("tool output: {} Bearer mysecrettoken123", api_key),
        ];
        for raw in payloads {
            let line = redact_goal_line(&raw, MAX_ARGS_BYTES);
            let bounded = redact_bounded(&raw, MAX_TOOL_OUTPUT_BYTES);
            for sanitized in [&line, &bounded] {
                assert!(!sanitized.contains(api_key));
                assert!(!sanitized.contains("mysecrettoken123"));
                assert!(!sanitized.contains("hunter2secret"));
                assert!(sanitized.contains("[REDACTED]"));
            }
        }
        let huge = "x".repeat(20_000);
        assert!(redact_goal_line(&huge, MAX_TEXT_BYTES).len() <= MAX_TEXT_BYTES + 32);
        assert!(redact_bounded(&huge, MAX_TRANSCRIPT_BYTES).len() <= MAX_TRANSCRIPT_BYTES + 32);
    }

    #[test]
    fn save_goal_record_redacts_all_string_fields_and_goal_json() {
        let tmp = tempfile::tempdir().unwrap();
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let bearer = "Bearer mysecrettoken12345";
        let password = "password=hunter2secret";
        let secret_cwd = format!("/tmp/{}", api_key);

        // Seed a pre-existing record so the rewritten goals.json must also be clean.
        let existing = format!(
            r#"[{{"id":"goal-old-{}","status":"completed","objective":"old {}","cwd":"{}","steps":1,"summary":"old {}","timestamp":1,"transcript":"old {}"}}]"#,
            api_key, api_key, secret_cwd, bearer, password
        );
        fs::write(tmp.path().join("goals.json"), existing).unwrap();

        let rec = GoalRecord {
            id: format!("goal-{}", api_key),
            status: format!("completed {}", bearer),
            objective: format!("deploy {} {}", api_key, password),
            cwd: secret_cwd.clone(),
            steps: 2,
            summary: format!("summary {} {} {}", api_key, bearer, password),
            timestamp: 2,
            transcript: format!("transcript {} {} {}", api_key, bearer, password),
        };
        save_goal_record(tmp.path(), &rec);

        let raw = fs::read_to_string(tmp.path().join("goals.json")).unwrap();
        for secret in [api_key, "mysecrettoken12345", "hunter2secret"] {
            assert!(
                !raw.contains(secret),
                "goals.json leaked {}: {}",
                secret,
                raw
            );
        }
        assert!(raw.contains("[REDACTED]"));

        let loaded = load_goal_records(tmp.path());
        assert_eq!(loaded.len(), 2);
        for entry in &loaded {
            for field in [
                &entry.id,
                &entry.status,
                &entry.objective,
                &entry.cwd,
                &entry.summary,
                &entry.transcript,
            ] {
                assert!(!field.contains(api_key));
                assert!(!field.contains("mysecrettoken12345"));
                assert!(!field.contains("hunter2secret"));
            }
        }
        assert_eq!(loaded[0].id, "goal-[REDACTED]");
        assert_eq!(loaded[0].steps, rec.steps);
    }

    #[tokio::test]
    async fn cancellation_short_circuits_goal_before_provider_call() {
        let (tx, cancel) = CancellationToken::pair();
        let _ = tx.send(true);
        let cfg = LensConfig {
            endpoint: Some("http://127.0.0.1:1".to_string()),
            ..LensConfig::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let rec = run_goal_async_with_approval(
            &cfg,
            "say hello",
            tmp.path(),
            &safety,
            ApprovalMode::NonInteractiveStrict,
            Some(cancel),
        )
        .await;
        assert_eq!(rec.status, "cancelled");
        assert_eq!(rec.steps, 0);
        assert_eq!(rec.summary, "Goal cancelled.");
    }

    #[test]
    fn bound_transcript_caps_turns_and_redacts_secrets() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let mut raw = format!("Goal: inspect {} workspace\n", api_key);
        for step in 1..=40 {
            raw.push_str(&format!(
                "\nStep {} tool `fs.read_file` -> ok=true\nOutput:\nline for step {}\n",
                step, step
            ));
        }
        let bounded = bound_transcript(&raw);
        assert!(!bounded.contains(api_key));
        assert!(bounded.contains("[REDACTED]"));
        assert!(bounded.starts_with("Goal: inspect [REDACTED] workspace"));
        assert!(bounded.contains("Step 40 tool `fs.read_file`"));
        assert_eq!(bounded.matches("\nStep ").count(), MAX_TRANSCRIPT_TURNS);
    }

    #[test]
    fn bound_transcript_caps_characters_keeping_latest_progress() {
        let mut raw = String::from("Goal: inspect repository\n");
        for step in 1..=12 {
            raw.push_str(&format!(
                "\nStep {} tool `fs.read_file` -> ok=true\nOutput:\n{}\n",
                step,
                "z".repeat(4000)
            ));
        }
        let bounded = bound_transcript(&raw);
        assert!(bounded.starts_with("Goal: inspect repository"));
        assert!(bounded.contains("Step 12 tool `fs.read_file`"));
        assert!(
            bounded.chars().count() <= MAX_TRANSCRIPT_CHARS + 32,
            "transcript exceeded char cap: {}",
            bounded.chars().count()
        );
        assert!(bounded.len() <= MAX_TRANSCRIPT_BYTES + 32);
    }

    #[test]
    fn goal_grounding_injects_bounded_redacted_workspace_context() {
        let tmp = tempfile::tempdir().unwrap();
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        fs::write(
            tmp.path().join("AGENTS.md"),
            format!("# Rules\nUse {}\n", api_key),
        )
        .unwrap();
        fs::write(
            tmp.path().join("notes.txt"),
            format!("token: {}\n", api_key),
        )
        .unwrap();
        let ctx = goal_grounding(tmp.path(), "check notes.txt");
        assert!(ctx.contains("Workspace context:"));
        assert!(ctx.contains("CWD `"));
        assert!(ctx.contains("Mentioned workspace files:"));
        assert!(ctx.contains("notes.txt"));
        assert!(!ctx.contains(api_key));
        assert!(ctx.contains("[REDACTED]"));
        assert!(ctx.len() <= 2 * MAX_GROUNDING_BYTES + 128);
    }

    #[test]
    fn streaming_progress_redacts_split_secrets_and_bounds_output() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let mut progress = StreamProgress::new();
        let mut shown = String::new();
        for piece in api_key.as_bytes().chunks(5) {
            if let Some(safe) = progress.push_chunk(&String::from_utf8_lossy(piece)) {
                shown.push_str(&safe);
            }
        }
        if let Some(safe) = progress.finish_chunk() {
            shown.push_str(&safe);
        }
        assert!(!shown.contains(api_key));
        assert!(shown.contains("[REDACTED]"));

        let mut huge = StreamProgress::new();
        let mut total = 0usize;
        for _ in 0..20 {
            if let Some(safe) = huge.push_chunk(&"x".repeat(512)) {
                total += safe.len();
            }
        }
        if let Some(safe) = huge.finish_chunk() {
            total += safe.len();
        }
        assert_eq!(total, MAX_PROGRESS_BYTES);
    }

    #[cfg(unix)]
    fn mock_stop_harriet(dir: &Path, stop_body: &str, log: &Path) -> String {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("mock-harriet.sh");
        let body = format!(
            "#!/bin/sh\nif [ \"$3\" = \"stop\" ]; then\n  echo stop >> '{}'\n  {}\nelse\n  printf '%s' '{{\"kind\":\"prompt\",\"band\":\"pass\",\"actions\":[]}}'\nfi\n",
            log.display(),
            stop_body
        );
        fs::write(&bin, body).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        bin.display().to_string()
    }

    #[cfg(unix)]
    struct DoneAi {
        addr: String,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    #[cfg(unix)]
    impl DoneAi {
        fn start(summary: &str) -> Self {
            use std::io::{BufRead, BufReader, Read, Write};
            use std::net::TcpListener;
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::Arc;
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap().to_string();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_srv = Arc::clone(&stop);
            let action = serde_json::json!({"action": "done", "summary": summary}).to_string();
            let sse = format!(
                "data: {}\n\ndata: [DONE]\n\n",
                serde_json::json!({"choices": [{"delta": {"content": action}}]})
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                sse.len(),
                sse
            );
            let thread = std::thread::spawn(move || {
                while !stop_srv.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let mut reader = BufReader::new(stream.try_clone().unwrap());
                            let mut headers = String::new();
                            loop {
                                if reader.read_line(&mut headers).unwrap_or(0) == 0
                                    || headers.ends_with("\r\n\r\n")
                                    || headers.ends_with("\n\n")
                                {
                                    break;
                                }
                            }
                            let len = headers
                                .lines()
                                .find_map(|line| {
                                    let (k, v) = line.split_once(':')?;
                                    if k.eq_ignore_ascii_case("content-length") {
                                        v.trim().parse::<usize>().ok()
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                            let mut body = vec![0u8; len];
                            if len > 0 {
                                let _ = reader.read_exact(&mut body);
                            }
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                addr,
                stop,
                thread: Some(thread),
            }
        }

        fn endpoint(&self) -> String {
            format!("http://{}", self.addr)
        }
    }

    #[cfg(unix)]
    impl Drop for DoneAi {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(&self.addr);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    #[cfg(unix)]
    async fn run_done_goal_with_stop_body(stop_body: &str, summary: &str) -> (GoalRecord, usize) {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("stop-events.log");
        let stop_body = stop_body.replace("{LOG}", &log.display().to_string());
        let harriet = mock_stop_harriet(tmp.path(), &stop_body, &log);
        let ai = DoneAi::start(summary);
        let cfg = LensConfig {
            endpoint: Some(ai.endpoint()),
            harriet_enabled: true,
            ..LensConfig::default()
        };
        let safety = SafetyChecker::load(None);
        let rec = execute_goal_loop_with_approval(
            &cfg,
            "goal-stop-test".into(),
            "finish the goal",
            tmp.path(),
            &safety,
            "Goal: finish the goal\n".into(),
            ApprovalMode::NonInteractiveStrict,
            CancellationToken::new(),
            Some(&harriet),
        )
        .await;
        let calls = fs::read_to_string(&log).unwrap_or_default().lines().count();
        (rec, calls)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn harriet_stop_check_runs_on_every_done_including_final_turn() {
        let stop_body = format!(
            "if [ \"$(wc -l < '{{LOG}}')\" -ge {} ]; then printf '%s' '{{\"kind\":\"stop\",\"band\":\"pass\",\"actions\":[]}}'; else printf '%s' '{{\"kind\":\"stop\",\"band\":\"block\",\"actions\":[{{\"kind\":\"gate_deny\",\"reason\":\"Verify first\"}}]}}'; fi",
            MAX_GOAL_STEPS
        );
        let (rec, calls) = run_done_goal_with_stop_body(&stop_body, "verified at final turn").await;
        assert_eq!(calls, MAX_GOAL_STEPS, "stop gate must run on every done");
        assert_eq!(rec.status, "completed");
        assert_eq!(rec.steps, MAX_GOAL_STEPS);
        assert_eq!(rec.summary, "verified at final turn");
        assert!(rec
            .transcript
            .contains("System (Harriet verification): Verify first"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn harriet_stop_fail_closed_on_block_context_and_unavailable() {
        let cases = [
            (
                r#"printf '%s' '{"kind":"stop","band":"block","actions":[{"kind":"gate_deny","reason":"Verify before done"}]}'"#,
                "Verify before done",
            ),
            (
                r#"printf '%s' '{"kind":"stop","band":"nudge","actions":[{"kind":"inject_context","text":"Run tests before claiming done."}]}'"#,
                "Run tests before claiming done.",
            ),
            (
                r#"printf '%s' 'not json'"#,
                "invalid Harriet turn eval JSON",
            ),
        ];
        for (stop_body, expected) in cases {
            let (rec, calls) = run_done_goal_with_stop_body(stop_body, "premature done").await;
            assert_eq!(
                calls, MAX_GOAL_STEPS,
                "stop gate must reject every done (F-15): {}",
                stop_body
            );
            assert_ne!(
                rec.status, "completed",
                "rejected stop decision must never complete a goal: {}",
                stop_body
            );
            assert_eq!(rec.status, "budget_exhausted");
            assert!(rec.summary.contains("model-turn cap"));
            assert!(
                rec.transcript.contains(expected),
                "transcript must record {}: {}",
                expected,
                rec.transcript
            );
        }
    }

    #[test]
    fn concurrent_saves_goal_records_are_not_lost() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let home = home.clone();
                std::thread::spawn(move || {
                    let rec = GoalRecord {
                        id: format!("goal-concurrent-{}", i),
                        status: "completed".into(),
                        objective: format!("objective {}", i),
                        cwd: "/tmp".into(),
                        steps: i,
                        summary: "ok".into(),
                        timestamp: i as u64,
                        transcript: String::new(),
                    };
                    save_goal_record(&home, &rec);
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let loaded = load_goal_records_checked(tmp.path()).unwrap();
        assert_eq!(loaded.len(), 8, "all concurrent saves must be retained");
        for i in 0..8 {
            assert!(loaded
                .iter()
                .any(|r| r.id == format!("goal-concurrent-{}", i)));
        }
        assert!(
            !tmp.path().read_dir().unwrap().any(|e| {
                e.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("goals.json.tmp.")
            }),
            "temp files must be cleaned up"
        );
    }

    #[test]
    fn corrupt_goal_json_is_reported_and_not_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let broken = "{\"id\":\"goal-broken\", not valid json";
        fs::write(tmp.path().join("goals.json"), broken).unwrap();
        assert!(load_goal_records_checked(tmp.path())
            .unwrap_err()
            .contains("corrupt"));

        save_goal_record(
            tmp.path(),
            &GoalRecord {
                id: "goal-new".into(),
                status: "completed".into(),
                objective: "do work".into(),
                cwd: "/tmp".into(),
                steps: 1,
                summary: "ok".into(),
                timestamp: 1,
                transcript: String::new(),
            },
        );
        assert_eq!(
            fs::read_to_string(tmp.path().join("goals.json")).unwrap(),
            broken,
            "corrupt goals.json must never be silently overwritten"
        );
    }

    #[test]
    fn generated_goal_ids_have_unique_suffixes() {
        let ids: Vec<String> = (0..200).map(|_| generate_goal_id()).collect();
        let unique: HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "goal IDs must not collide");
        for id in &ids {
            let parts: Vec<&str> = id.split('-').collect();
            assert_eq!(parts.len(), 4, "expected goal-<secs>-<pid>-<nonce>: {}", id);
            assert_eq!(parts[0], "goal");
            assert!(parts[1].parse::<u64>().is_ok());
            assert_eq!(parts[2], std::process::id().to_string());
            assert_eq!(parts[3].len(), 16);
        }
    }

    #[test]
    fn resume_rejects_unvalidated_cwd_without_confirmation() {
        let home = tempfile::tempdir().unwrap();
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let ws_canon = ws.path().canonicalize().unwrap();
        let outside_canon = outside.path().canonicalize().unwrap();
        let file = ws.path().join("not-a-dir.txt");
        fs::write(&file, "x").unwrap();
        #[cfg(unix)]
        let link = ws.path().join("escape");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();

        let mut cases: Vec<(&str, String)> = vec![
            (
                "goal-missing",
                ws.path().join("does-not-exist").display().to_string(),
            ),
            ("goal-outside", outside_canon.display().to_string()),
            ("goal-relative", "relative/dir".into()),
            ("goal-noncanonical", format!("{}/./", ws_canon.display())),
            ("goal-parent", format!("{}/..", ws_canon.display())),
            ("goal-file", file.display().to_string()),
        ];
        #[cfg(unix)]
        cases.push(("goal-symlink", link.display().to_string()));

        let records: Vec<GoalRecord> = cases
            .iter()
            .map(|(id, cwd)| GoalRecord {
                id: (*id).into(),
                status: "escalated".into(),
                objective: "do work".into(),
                cwd: cwd.clone(),
                steps: 1,
                summary: "waiting".into(),
                timestamp: 1,
                transcript: String::new(),
            })
            .collect();
        fs::write(
            home.path().join("goals.json"),
            serde_json::to_string(&records).unwrap(),
        )
        .unwrap();

        let rt = Runtime::new().unwrap();
        let cfg = LensConfig::default();
        let safety = SafetyChecker::load(None);
        let confirm_calls = std::cell::Cell::new(0usize);
        for (id, _) in &cases {
            let resumed = resume_goal_with_confirm(
                home.path(),
                &rt,
                &cfg,
                id,
                None,
                ws.path(),
                &safety,
                |_| {
                    confirm_calls.set(confirm_calls.get() + 1);
                    true
                },
            );
            assert!(!resumed, "resume of `{}` must be rejected", id);
        }
        assert_eq!(
            confirm_calls.get(),
            0,
            "rejected cwd must never be confirmed or executed"
        );
        assert_eq!(
            load_goal_records_checked(home.path()).unwrap(),
            records,
            "rejected resumes must not rewrite goals.json"
        );
    }

    #[test]
    fn resume_requires_explicit_confirmation_for_valid_cwd() {
        let home = tempfile::tempdir().unwrap();
        let ws = tempfile::tempdir().unwrap();
        let ws_canon = ws.path().canonicalize().unwrap();
        let rec = GoalRecord {
            id: "goal-valid".into(),
            status: "escalated".into(),
            objective: "do work".into(),
            cwd: ws_canon.display().to_string(),
            steps: 1,
            summary: "waiting".into(),
            timestamp: 1,
            transcript: String::new(),
        };
        fs::write(
            home.path().join("goals.json"),
            serde_json::to_string(&[&rec]).unwrap(),
        )
        .unwrap();

        let rt = Runtime::new().unwrap();
        let cfg = LensConfig::default();
        let safety = SafetyChecker::load(None);
        let mut prompts = Vec::new();
        let resumed = resume_goal_with_confirm(
            home.path(),
            &rt,
            &cfg,
            "goal-valid",
            None,
            ws.path(),
            &safety,
            |prompt| {
                prompts.push(prompt.to_string());
                false
            },
        );
        assert!(!resumed, "declined confirmation must cancel the resume");
        assert_eq!(prompts.len(), 1, "valid cwd must prompt exactly once");
        assert!(prompts[0].contains("goal-valid"));
        assert!(prompts[0].contains(&ws_canon.display().to_string()));
        assert_eq!(
            load_goal_records_checked(home.path()).unwrap(),
            vec![rec],
            "declined resume must not rewrite goals.json"
        );
    }

    #[test]
    fn resume_transcript_includes_workspace_grounding() {
        let ws = tempfile::tempdir().unwrap();
        fs::write(ws.path().join("RESUME-MARKER.txt"), "marker").unwrap();
        let canon = ws.path().canonicalize().unwrap();
        let rec = GoalRecord {
            id: "goal-valid".into(),
            status: "escalated".into(),
            objective: "inspect RESUME-MARKER.txt".into(),
            cwd: canon.display().to_string(),
            steps: 1,
            summary: "paused".into(),
            timestamp: 1,
            transcript: "Step 1 tool `fs.list_dir` ({}) -> ok=true\nOutput:\nRESUME-MARKER.txt\n"
                .into(),
        };
        let transcript = build_resume_transcript(&canon, &rec, Some("check marker"));
        assert!(transcript.contains("Workspace context:"));
        assert!(
            transcript.contains("RESUME-MARKER.txt"),
            "resume must be grounded with shared cwd helpers: {}",
            transcript
        );
        assert!(transcript.contains("User guidance on resume: check marker"));
        assert!(transcript.contains("Step 1 tool"));
        assert_eq!(transcript, bound_transcript(&transcript));
    }
}
