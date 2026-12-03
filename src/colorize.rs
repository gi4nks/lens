use crate::theme::Theme;
use owo_colors::OwoColorize;
use std::fs;
use std::path::Path;

pub fn is_plain_ls_command(command: &str) -> bool {
    let trimmed = command.trim();
    let is_ls = trimmed == "ls" || trimmed.starts_with("ls ");
    if !is_ls {
        return false;
    }
    !trimmed.contains('|')
        && !trimmed.contains('>')
        && !trimmed.contains('<')
        && !trimmed.contains("&&")
        && !trimmed.contains("||")
        && !trimmed.contains(';')
        && !trimmed.contains('&')
        && !trimmed.contains('`')
        && !trimmed.contains("$(")
}

fn colorize_by_extension(
    name: &str,
    is_dir: bool,
    is_link: bool,
    is_exec: bool,
    theme: &Theme,
) -> String {
    if is_link {
        if let Some((left, right)) = name.split_once(" -> ") {
            return format!(
                "{} {} {}",
                left.style(theme.ls_link),
                "->".style(theme.muted),
                right.style(theme.ls_dir)
            );
        }
        return name.style(theme.ls_link).to_string();
    }
    if is_dir {
        return name.style(theme.ls_dir).to_string();
    }
    if is_exec {
        return name.style(theme.ls_exec).to_string();
    }

    let clean = name.trim_end_matches('*');
    if clean.starts_with('.') {
        return name.style(theme.muted).to_string();
    }

    let ext = Path::new(clean)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "cpp" | "cc" | "h" | "hpp"
        | "java" | "rb" | "sh" | "zsh" | "swift" => name.style(theme.ls_code).to_string(),
        "json" | "toml" | "yaml" | "yml" | "xml" | "ini" | "conf" | "env" | "sql" | "db"
        | "lock" => name.style(theme.ls_config).to_string(),
        "md" | "txt" | "rst" | "pdf" | "doc" | "docx" => name.style(theme.ls_doc).to_string(),
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "dmg" => {
            name.style(theme.ls_archive).to_string()
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "mp4" | "mov" | "mp3" | "wav" => {
            name.style(theme.ls_media).to_string()
        }
        _ => name.to_string(),
    }
}

fn looks_like_ls_perms(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() >= 10
        && matches!(bytes[0], b'-' | b'd' | b'l' | b'c' | b'b' | b'p' | b's')
        && bytes[1..10]
            .iter()
            .all(|b| matches!(b, b'r' | b'w' | b'x' | b'-' | b's' | b'S' | b't' | b'T'))
}

fn split_long_ls_line(line: &str) -> Option<(&str, &str)> {
    let mut chars = line.char_indices().peekable();
    let mut fields = 0usize;
    while let Some(&(idx, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if fields == 8 {
            return Some((&line[..idx], &line[idx..]));
        }
        fields += 1;
        while let Some(&(_, c)) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            chars.next();
        }
    }
    None
}

fn colorize_short_token(token: &str, cwd: &Path, theme: &Theme) -> String {
    let trimmed = token.trim_end_matches('/');
    let path = cwd.join(trimmed);
    let is_dir = token.ends_with('/') || path.is_dir();
    let is_link = fs::symlink_metadata(&path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    #[cfg(unix)]
    let is_exec = !is_dir
        && fs::metadata(&path)
            .map(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o111 != 0
            })
            .unwrap_or(false);
    #[cfg(not(unix))]
    let is_exec = false;

    colorize_by_extension(token, is_dir, is_link, is_exec, theme)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn colorize_ls_output(raw: &str, cwd: &Path) -> String {
    colorize_ls_output_with_theme(raw, cwd, &Theme::default())
}

pub fn colorize_ls_output_with_theme(raw: &str, cwd: &Path, theme: &Theme) -> String {
    let mut out = String::with_capacity(raw.len() + 128);
    for line in raw.split_inclusive('\n') {
        let (body, nl) = if let Some(stripped) = line.strip_suffix('\n') {
            (stripped, "\n")
        } else {
            (line, "")
        };

        let first = body.split_whitespace().next().unwrap_or("");
        if body.starts_with("total ") {
            out.push_str(&format!("{}{}", body.style(theme.muted), nl));
            continue;
        }

        if looks_like_ls_perms(first) {
            if let Some((meta, name)) = split_long_ls_line(body) {
                let is_dir = first.starts_with('d');
                let is_link = first.starts_with('l');
                let is_exec = !is_dir && first[1..10].contains('x');
                let colored_name = colorize_by_extension(name, is_dir, is_link, is_exec, theme);
                out.push_str(&format!(
                    "{}{}{}",
                    meta.style(theme.muted),
                    colored_name,
                    nl
                ));
                continue;
            }
        }

        // Short format (`ls` / `ls -a` / `ls -1`): preserve whitespace runs
        let mut idx = 0usize;
        for (start, ch) in body.char_indices() {
            if ch.is_whitespace() {
                if idx < start {
                    out.push_str(&colorize_short_token(&body[idx..start], cwd, theme));
                }
                out.push(ch);
                idx = start + ch.len_utf8();
            }
        }
        if idx < body.len() {
            out.push_str(&colorize_short_token(&body[idx..], cwd, theme));
        }
        out.push_str(nl);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn detects_plain_ls_commands_only() {
        assert!(is_plain_ls_command("ls"));
        assert!(is_plain_ls_command("ls -la"));
        assert!(!is_plain_ls_command("ls -la | grep foo"));
        assert!(!is_plain_ls_command("ssh dev-box"));
    }

    #[test]
    fn colorizes_long_ls_entries_by_type() {
        let tmp = tempdir().unwrap();
        let sample = "\
total 16
drwxr-xr-x@  5 alice     staff   160 Mar 18  2026 learning
-rw-r--r--@  1 alice     staff  6148 Mar  8  2026 .DS_Store
-rw-r--r--   1 alice     staff   420 Nov 29 21:00 main.rs
-rw-r--r--   1 alice     staff   200 Nov 29 21:00 Cargo.toml
-rwxr-xr-x   1 alice     staff  1000 Nov 29 21:00 run.sh
";
        let rendered = colorize_ls_output(sample, tmp.path());
        assert!(rendered.contains("learning"));
        assert!(rendered.contains(".DS_Store"));
        assert!(rendered.contains("main.rs"));
        assert!(rendered.contains("Cargo.toml"));
        assert!(rendered.contains("\x1b["));
    }
}
