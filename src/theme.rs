use owo_colors::Style;

pub const THEME_NAMES: &[&str] = &[
    "default",
    "tokyo-night",
    "catppuccin-mocha",
    "nord",
    "gruvbox",
    "dracula",
    "rose-pine",
    "light",
    "mono",
];

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub accent: Style,
    pub path: Style,
    pub branch: Style,
    pub ok: Style,
    pub warn: Style,
    pub err: Style,
    pub muted: Style,
    pub text: Style,
    pub heading: Style,
    pub code_block: Style,
    pub inline_code: Style,
    pub ls_dir: Style,
    pub ls_exec: Style,
    pub ls_link: Style,
    pub ls_code: Style,
    pub ls_config: Style,
    pub ls_archive: Style,
    pub ls_media: Style,
    pub ls_doc: Style,
}

impl Default for Theme {
    fn default() -> Self {
        Self::default_ansi()
    }
}

impl Theme {
    pub fn is_valid(name: &str) -> bool {
        let norm = normalize_name(name);
        THEME_NAMES.contains(&norm.as_str())
    }

    pub fn resolve(name: &str) -> Self {
        let theme = match normalize_name(name).as_str() {
            "tokyo-night" | "tokyonight" => Self::tokyo_night(),
            "catppuccin-mocha" | "catppuccin" => Self::catppuccin_mocha(),
            "nord" => Self::nord(),
            "gruvbox" => Self::gruvbox(),
            "dracula" => Self::dracula(),
            "rose-pine" | "rosepine" => Self::rose_pine(),
            "light" => Self::light(),
            "mono" | "none" => Self::mono(),
            _ => Self::default_ansi(),
        };
        // NO_COLOR suppresses colored styling without rewriting the selected theme name
        // (which would otherwise persist `mono` when `/theme` saves the config).
        if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            let mut monochrome = Self::mono();
            monochrome.name = theme.name;
            return monochrome;
        }
        theme
    }

    pub fn default_ansi() -> Self {
        Self {
            name: "default",
            accent: Style::new().cyan().bold(),
            path: Style::new().blue().bold(),
            branch: Style::new().magenta(),
            ok: Style::new().green().bold(),
            warn: Style::new().yellow(),
            err: Style::new().red().bold(),
            muted: Style::new().dimmed(),
            text: Style::new().bright_white().bold(),
            heading: Style::new().cyan().bold(),
            code_block: Style::new().yellow(),
            inline_code: Style::new().cyan(),
            ls_dir: Style::new().cyan().bold(),
            ls_exec: Style::new().green().bold(),
            ls_link: Style::new().magenta().bold(),
            ls_code: Style::new().yellow(),
            ls_config: Style::new().green(),
            ls_archive: Style::new().red(),
            ls_media: Style::new().magenta(),
            ls_doc: Style::new().bright_white().bold(),
        }
    }

    pub fn tokyo_night() -> Self {
        let blue = Style::new().truecolor(122, 162, 247);
        let cyan = Style::new().truecolor(125, 207, 255);
        let purple = Style::new().truecolor(187, 154, 247);
        let green = Style::new().truecolor(158, 206, 106);
        let yellow = Style::new().truecolor(224, 175, 104);
        let red = Style::new().truecolor(247, 118, 142);
        let muted = Style::new().truecolor(86, 95, 137);
        let text = Style::new().truecolor(192, 202, 245);
        Self {
            name: "tokyo-night",
            accent: blue.bold(),
            path: cyan.bold(),
            branch: purple,
            ok: green.bold(),
            warn: yellow,
            err: red.bold(),
            muted,
            text: text.bold(),
            heading: blue.bold(),
            code_block: yellow,
            inline_code: cyan,
            ls_dir: blue.bold(),
            ls_exec: green.bold(),
            ls_link: purple.bold(),
            ls_code: yellow,
            ls_config: green,
            ls_archive: red,
            ls_media: purple,
            ls_doc: text.bold(),
        }
    }

    pub fn catppuccin_mocha() -> Self {
        let blue = Style::new().truecolor(137, 180, 250);
        let teal = Style::new().truecolor(148, 226, 213);
        let mauve = Style::new().truecolor(203, 166, 247);
        let green = Style::new().truecolor(166, 227, 161);
        let yellow = Style::new().truecolor(249, 226, 175);
        let red = Style::new().truecolor(243, 139, 168);
        let muted = Style::new().truecolor(108, 112, 134);
        let text = Style::new().truecolor(205, 214, 244);
        Self {
            name: "catppuccin-mocha",
            accent: blue.bold(),
            path: teal.bold(),
            branch: mauve,
            ok: green.bold(),
            warn: yellow,
            err: red.bold(),
            muted,
            text: text.bold(),
            heading: blue.bold(),
            code_block: yellow,
            inline_code: teal,
            ls_dir: blue.bold(),
            ls_exec: green.bold(),
            ls_link: mauve.bold(),
            ls_code: yellow,
            ls_config: teal,
            ls_archive: red,
            ls_media: mauve,
            ls_doc: text.bold(),
        }
    }

    pub fn nord() -> Self {
        let frost_cyan = Style::new().truecolor(136, 192, 208);
        let frost_blue = Style::new().truecolor(129, 161, 193);
        let purple = Style::new().truecolor(180, 142, 173);
        let green = Style::new().truecolor(163, 190, 140);
        let yellow = Style::new().truecolor(235, 203, 139);
        let red = Style::new().truecolor(191, 97, 106);
        let muted = Style::new().truecolor(97, 110, 136);
        let text = Style::new().truecolor(236, 239, 244);
        Self {
            name: "nord",
            accent: frost_cyan.bold(),
            path: frost_blue.bold(),
            branch: purple,
            ok: green.bold(),
            warn: yellow,
            err: red.bold(),
            muted,
            text: text.bold(),
            heading: frost_cyan.bold(),
            code_block: yellow,
            inline_code: frost_cyan,
            ls_dir: frost_cyan.bold(),
            ls_exec: green.bold(),
            ls_link: purple.bold(),
            ls_code: yellow,
            ls_config: green,
            ls_archive: red,
            ls_media: purple,
            ls_doc: text.bold(),
        }
    }

    pub fn gruvbox() -> Self {
        let aqua = Style::new().truecolor(142, 192, 124);
        let blue = Style::new().truecolor(131, 165, 152);
        let purple = Style::new().truecolor(211, 134, 155);
        let green = Style::new().truecolor(184, 187, 38);
        let yellow = Style::new().truecolor(250, 189, 47);
        let red = Style::new().truecolor(251, 73, 52);
        let muted = Style::new().truecolor(146, 131, 116);
        let text = Style::new().truecolor(235, 219, 178);
        Self {
            name: "gruvbox",
            accent: blue.bold(),
            path: aqua.bold(),
            branch: purple,
            ok: green.bold(),
            warn: yellow,
            err: red.bold(),
            muted,
            text: text.bold(),
            heading: yellow.bold(),
            code_block: aqua,
            inline_code: blue,
            ls_dir: blue.bold(),
            ls_exec: green.bold(),
            ls_link: purple.bold(),
            ls_code: yellow,
            ls_config: aqua,
            ls_archive: red,
            ls_media: purple,
            ls_doc: text.bold(),
        }
    }

    pub fn dracula() -> Self {
        let cyan = Style::new().truecolor(139, 233, 253);
        let purple = Style::new().truecolor(189, 147, 249);
        let pink = Style::new().truecolor(255, 121, 198);
        let green = Style::new().truecolor(80, 250, 123);
        let yellow = Style::new().truecolor(241, 250, 140);
        let red = Style::new().truecolor(255, 85, 85);
        let muted = Style::new().truecolor(98, 114, 164);
        let text = Style::new().truecolor(248, 248, 242);
        Self {
            name: "dracula",
            accent: cyan.bold(),
            path: purple.bold(),
            branch: pink,
            ok: green.bold(),
            warn: yellow,
            err: red.bold(),
            muted,
            text: text.bold(),
            heading: purple.bold(),
            code_block: yellow,
            inline_code: cyan,
            ls_dir: cyan.bold(),
            ls_exec: green.bold(),
            ls_link: pink.bold(),
            ls_code: yellow,
            ls_config: green,
            ls_archive: red,
            ls_media: pink,
            ls_doc: text.bold(),
        }
    }

    pub fn rose_pine() -> Self {
        let foam = Style::new().truecolor(156, 207, 216);
        let iris = Style::new().truecolor(196, 167, 231);
        let rose = Style::new().truecolor(235, 188, 186);
        let pine = Style::new().truecolor(62, 143, 176);
        let gold = Style::new().truecolor(246, 193, 119);
        let love = Style::new().truecolor(235, 111, 146);
        let muted = Style::new().truecolor(110, 106, 134);
        let text = Style::new().truecolor(224, 222, 244);
        Self {
            name: "rose-pine",
            accent: foam.bold(),
            path: iris.bold(),
            branch: rose,
            ok: pine.bold(),
            warn: gold,
            err: love.bold(),
            muted,
            text: text.bold(),
            heading: iris.bold(),
            code_block: gold,
            inline_code: foam,
            ls_dir: foam.bold(),
            ls_exec: pine.bold(),
            ls_link: rose.bold(),
            ls_code: gold,
            ls_config: foam,
            ls_archive: love,
            ls_media: iris,
            ls_doc: text.bold(),
        }
    }

    pub fn light() -> Self {
        let accent = Style::new().truecolor(0, 115, 168);
        let path = Style::new().truecolor(29, 78, 216);
        let branch = Style::new().truecolor(126, 34, 206);
        let ok = Style::new().truecolor(21, 128, 61);
        let warn = Style::new().truecolor(161, 98, 7);
        let err = Style::new().truecolor(185, 28, 28);
        let muted = Style::new().truecolor(100, 116, 139);
        let text = Style::new().truecolor(15, 23, 42);
        Self {
            name: "light",
            accent: accent.bold(),
            path: path.bold(),
            branch,
            ok: ok.bold(),
            warn,
            err: err.bold(),
            muted,
            text: text.bold(),
            heading: accent.bold(),
            code_block: warn,
            inline_code: path,
            ls_dir: accent.bold(),
            ls_exec: ok.bold(),
            ls_link: branch.bold(),
            ls_code: warn,
            ls_config: ok,
            ls_archive: err,
            ls_media: branch,
            ls_doc: text.bold(),
        }
    }

    pub fn mono() -> Self {
        let bold = Style::new().bold();
        let plain = Style::new();
        let dim = Style::new().dimmed();
        Self {
            name: "mono",
            accent: bold,
            path: bold,
            branch: plain,
            ok: bold,
            warn: plain,
            err: bold,
            muted: dim,
            text: bold,
            heading: bold,
            code_block: plain,
            inline_code: bold,
            ls_dir: bold,
            ls_exec: bold,
            ls_link: plain,
            ls_code: plain,
            ls_config: plain,
            ls_archive: plain,
            ls_media: plain,
            ls_doc: bold,
        }
    }
}

fn normalize_name(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static NO_COLOR_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn resolves_all_named_themes_and_aliases() {
        let _guard = NO_COLOR_LOCK.lock().unwrap();
        for name in THEME_NAMES {
            assert!(Theme::is_valid(name), "expected valid theme: {}", name);
            let t = Theme::resolve(name);
            assert_eq!(t.name, *name);
        }
        assert_eq!(Theme::resolve("rose_pine").name, "rose-pine");
        assert_eq!(Theme::resolve("TokyoNight").name, "tokyo-night");
        assert_eq!(Theme::resolve("unknown").name, "default");
    }

    #[test]
    fn no_color_keeps_theme_name_while_suppressing_colors() {
        let _guard = NO_COLOR_LOCK.lock().unwrap();
        let previous = std::env::var_os("NO_COLOR");
        std::env::set_var("NO_COLOR", "1");
        let resolved = Theme::resolve("tokyo-night");
        match previous {
            Some(value) => std::env::set_var("NO_COLOR", value),
            None => std::env::remove_var("NO_COLOR"),
        }
        assert_eq!(resolved.name, "tokyo-night");
        assert_eq!(resolved.accent, Theme::mono().accent);
    }
}
