use crate::theme::Theme;
use owo_colors::OwoColorize;

pub struct AnsiMarkdownRenderer {
    buf: String,
    in_code_block: bool,
    theme: Theme,
}

impl AnsiMarkdownRenderer {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new() -> Self {
        Self::with_theme(Theme::default())
    }

    pub fn with_theme(theme: Theme) -> Self {
        Self {
            buf: String::new(),
            in_code_block: false,
            theme,
        }
    }

    pub fn push_chunk(&mut self, chunk: &str) -> String {
        self.buf.push_str(chunk);
        let mut out = String::new();
        while let Some(pos) = self.buf.find('\n') {
            let line = self.buf[..pos].trim_end_matches('\r').to_string();
            self.buf.drain(..=pos);
            out.push_str(&self.format_line(&line));
            out.push('\n');
        }
        out
    }

    pub fn finish(&mut self) -> String {
        if self.buf.is_empty() {
            return String::new();
        }
        let rem = std::mem::take(&mut self.buf);
        self.format_line(&rem)
    }

    fn format_line(&mut self, line: &str) -> String {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            self.in_code_block = !self.in_code_block;
            return line.style(self.theme.muted).to_string();
        }
        if self.in_code_block {
            return format!("  {}", line.style(self.theme.code_block));
        }
        if trimmed.starts_with("### ") || trimmed.starts_with("## ") || trimmed.starts_with("# ") {
            return line.style(self.theme.heading).to_string();
        }
        format_inline(line, &self.theme)
    }
}

impl Default for AnsiMarkdownRenderer {
    fn default() -> Self {
        Self::new()
    }
}

fn format_inline(line: &str, theme: &Theme) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        out.push_str(&format_bold(&rest[..start]));
        let after = &rest[start + 1..];
        if let Some(end) = after.find('`') {
            out.push_str(&(&after[..end]).style(theme.inline_code).to_string());
            rest = &after[end + 1..];
        } else {
            out.push('`');
            rest = after;
        }
    }
    out.push_str(&format_bold(rest));
    out
}

fn format_bold(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    let mut rest = segment;
    while let Some(start) = rest.find("**") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("**") {
            out.push_str(&(&after[..end]).bold().to_string());
            rest = &after[end + 2..];
        } else {
            out.push_str("**");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_headings_inline_code_and_code_blocks() {
        let mut r = AnsiMarkdownRenderer::new();
        let out = r.push_chunk("# Title\nUse `git status` and **bold**\n```\nlet x = 1;\n```\n");
        assert!(out.contains("Title"));
        assert!(out.contains("git status"));
        assert!(out.contains("let x = 1;"));
        assert!(r.finish().is_empty());
    }
}
