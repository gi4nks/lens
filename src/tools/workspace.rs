use super::{ToolOutput, MAX_READ_BYTES};
use crate::safety::redact_secrets;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolves `rel` inside `root`, rejecting symlink components and dangling links.
/// For creation targets that do not yet exist, the deepest existing ancestor is
/// canonicalized and verified against `root_canon` before the missing components
/// are appended.
///
/// TOCTOU limitation: calls to this helper (including `checked_within_workspace`)
/// narrow but do not eliminate symlink-swap races. Because Rust's std FS API does
/// not expose directory-descriptor-relative `openat(O_NOFOLLOW)` operations here,
/// a component swapped between the check and the subsequent read/write can still
/// redirect the target.
pub(super) fn resolve_within_workspace(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("Invalid workspace root: {}", e))?;
    let target = if Path::new(rel).is_absolute() {
        PathBuf::from(rel)
    } else {
        root_canon.join(rel)
    };

    let mut cursor = target.as_path();
    let mut missing = Vec::new();
    loop {
        match fs::symlink_metadata(cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!("Symlink component not allowed: {}", rel));
            }
            Ok(_) => {
                let canon = cursor
                    .canonicalize()
                    .map_err(|e| format!("Path error ({}): {}", rel, e))?;
                if !canon.starts_with(&root_canon) {
                    return Err(format!("Path escapes workspace: {}", rel));
                }
                let mut resolved = canon;
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = cursor.file_name() else {
                    return Err(format!("Path error ({}): {}", rel, e));
                };
                missing.push(name.to_os_string());
                cursor = match cursor.parent() {
                    Some(parent) => parent,
                    None => return Err(format!("Path error ({}): {}", rel, e)),
                };
            }
            Err(e) => return Err(format!("Path error ({}): {}", rel, e)),
        }
    }
}

/// Re-validates a resolved path immediately before a read/write syscall.
/// See `resolve_within_workspace` for the TOCTOU/openat limitation.
pub(super) fn checked_within_workspace(root: &Path, path: &Path) -> Result<PathBuf, String> {
    resolve_within_workspace(root, &path.to_string_lossy())
}

pub(super) fn truncate_str(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    format!("{}\n... [truncated]", &s[..end])
}

/// Single choke point for every `ToolOutput`: redact known secret patterns,
/// then enforce a uniform byte ceiling on success and error results alike.
pub(super) fn redact_tool_output(mut out: ToolOutput) -> ToolOutput {
    out.output = truncate_str(&redact_secrets(&out.output), MAX_READ_BYTES);
    out
}
