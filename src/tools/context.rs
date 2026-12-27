use super::git::current_git_branch;
use super::workspace::{checked_within_workspace, resolve_within_workspace, truncate_str};
use std::fs;
use std::path::Path;

pub fn build_cwd_context(cwd: &Path) -> String {
    build_cwd_context_with_docs(cwd, true)
}

pub fn build_cwd_context_with_docs(cwd: &Path, include_docs: bool) -> String {
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(cwd) {
        for entry in rd.flatten().take(40) {
            let name = entry.file_name().to_string_lossy().to_string();
            let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                "/"
            } else {
                ""
            };
            entries.push(format!("{}{}", name, suffix));
        }
    }
    entries.sort();
    let list = if entries.is_empty() {
        "(empty directory)".to_string()
    } else {
        entries.join(", ")
    };
    let mut ctx = format!("CWD `{}` entries: {}", cwd.display(), list);

    if let Some(branch) = current_git_branch(cwd) {
        ctx.push_str(&format!("\nGit branch: {}", branch));
    }

    if include_docs {
        for doc_name in ["AGENTS.md", "README.md"] {
            let doc_path = resolve_within_workspace(cwd, doc_name)
                .and_then(|p| checked_within_workspace(cwd, &p));
            if let Ok(doc_path) = doc_path {
                if let Ok(raw) = fs::read_to_string(&doc_path) {
                    let excerpt: String = raw.lines().take(15).collect::<Vec<_>>().join("\n");
                    if !excerpt.trim().is_empty() {
                        ctx.push_str(&format!(
                            "\nProject `{}` excerpt:\n{}",
                            doc_name,
                            truncate_str(excerpt.trim(), 1024)
                        ));
                        break;
                    }
                }
            }
        }
    }

    ctx
}

pub fn extract_mentioned_files_context(cwd: &Path, query: &str) -> String {
    let mut attached = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let dir_entries: Vec<String> = fs::read_dir(cwd)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    for raw_tok in query.split_whitespace() {
        if attached.len() >= 2 {
            break;
        }
        let tok = raw_tok.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && c != '.' && c != '_' && c != '-' && c != '/'
        });
        if tok.len() < 3 {
            continue;
        }
        let candidate_name = if let Some(exact_name) = dir_entries
            .iter()
            .find(|name| name.eq_ignore_ascii_case(tok))
        {
            resolve_within_workspace(cwd, exact_name)
                .ok()
                .map(|p| (exact_name.clone(), p))
        } else if let Ok(p) = resolve_within_workspace(cwd, tok) {
            if p.is_file() {
                Some((tok.to_string(), p))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((label, path)) = candidate_name {
            if seen.insert(label.clone()) {
                if let Ok(path) = checked_within_workspace(cwd, &path) {
                    if let Ok(content) = fs::read_to_string(&path) {
                        attached.push(format!(
                            "--- File `{}` ---\n{}",
                            label,
                            truncate_str(&content, 4096)
                        ));
                    }
                }
            }
        }
    }

    attached.join("\n\n")
}
