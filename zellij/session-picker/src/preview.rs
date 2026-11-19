//! The folder preview, right of the list as in tmux's picker (fzf's
//! `--preview-window right:50%:border-left`): `eza --tree` of the folder the
//! pointer is on, with eza's colors and icons.
//!
//! eza runs through Zellij (`run_command`, the RunCommands permission), which
//! costs a process each time, about 0.1–0.4 s on Windows. So it runs only
//! once the pointer rests on a folder (`DELAY`), and once per folder while
//! the picker is open (`Previews`).

use std::collections::HashMap;
use std::path::Path;

use zellij_tile::graphemes::display_width;

/// How long the pointer must rest on a folder before eza runs, in seconds.
pub const DELAY: f64 = 0.15;

/// How many lines of a preview to keep: more than any pane shows.
const MAX_LINES: usize = 500;

/// eza's arguments for `folder`, as tmux's picker ran it.
pub fn command(folder: &str) -> Vec<String> {
    [
        "eza",
        "--tree",
        "--git-ignore",
        "--level",
        "2",
        "--colour=always",
        "--icons=always",
        folder,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The folder `path` (as the list shows it) on the host, for eza: a `~` path
/// joined onto `home`, with the home folder's separator (`\` on Windows),
/// any other path as it is. `None` for a `~` path when
/// the home folder is unknown.
pub fn host_folder(path: &str, home: Option<&Path>) -> Option<String> {
    let Some(rest) = path.strip_prefix('~') else {
        return Some(path.to_owned());
    };
    let home = home?.to_string_lossy().into_owned();
    let rest = rest.trim_start_matches(['/', '\\']);
    if rest.is_empty() {
        return Some(home);
    }
    let separator = if home.contains('\\') { '\\' } else { '/' };
    let rest = rest.replace(['/', '\\'], &separator.to_string());
    Some(format!(
        "{}{separator}{rest}",
        home.trim_end_matches(['/', '\\'])
    ))
}

/// A folder's preview: eza's lines, or why there are none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    Lines(Vec<String>),
    Failed(String),
}

impl Preview {
    /// The preview from eza's result.
    pub fn from_output(exit: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Self {
        if exit == Some(0) {
            let text = String::from_utf8_lossy(stdout);
            return Preview::Lines(text.lines().take(MAX_LINES).map(str::to_owned).collect());
        }
        let reason = String::from_utf8_lossy(stderr).trim().to_owned();
        Preview::Failed(match (reason.is_empty(), exit) {
            (false, _) => reason,
            (true, Some(code)) => format!("eza failed (exit code {code})"),
            (true, None) => "eza did not start: is it on the PATH Zellij started with?".to_owned(),
        })
    }
}

/// The previews asked for while the picker is open, by folder.
#[derive(Debug, Default)]
pub struct Previews {
    /// `None` while eza runs.
    by_folder: HashMap<String, Option<Preview>>,
}

impl Previews {
    /// Whether eza should run for `folder`: it has not been asked for yet.
    /// Marks it asked for.
    pub fn should_run(&mut self, folder: &str) -> bool {
        if self.by_folder.contains_key(folder) {
            return false;
        }
        self.by_folder.insert(folder.to_owned(), None);
        true
    }

    pub fn store(&mut self, folder: &str, preview: Preview) {
        self.by_folder.insert(folder.to_owned(), Some(preview));
    }

    /// `folder`'s preview, once eza has answered.
    pub fn get(&self, folder: &str) -> Option<&Preview> {
        self.by_folder.get(folder)?.as_ref()
    }
}

/// What the preview area shows, `height` lines of at most `width` columns:
/// eza's lines for `folder`, or a dim note when there is no folder, eza has
/// not answered yet, or it failed.
pub fn area(folder: Option<&str>, previews: &Previews, height: usize, width: usize) -> Vec<String> {
    let note = |text: &str| vec![fit(&format!("\u{1b}[2;3m{text}"), width)];
    let lines = match folder {
        None => note("no folder"),
        Some(folder) => match previews.get(folder) {
            None => note("…"),
            Some(Preview::Failed(why)) => note(why),
            Some(Preview::Lines(lines)) => lines.iter().map(|l| fit(l, width)).collect(),
        },
    };
    lines.into_iter().take(height).collect()
}

/// `line` (text with ANSI escape sequences) cut to `width` columns, keeping
/// every escape sequence so the colors stay right, and resetting them at the
/// end so they do not run on.
pub fn fit(line: &str, width: usize) -> String {
    let mut fitted = String::with_capacity(line.len() + 4);
    let mut used = 0;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            fitted.push(c);
            // CSI: ESC [ parameters, ended by a letter.
            if chars.peek() == Some(&'[') {
                for next in chars.by_ref() {
                    fitted.push(next);
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\t' || c.is_control() {
            continue;
        }
        let w = display_width(c.encode_utf8(&mut [0; 4]));
        if used + w > width {
            // The rest may still hold colors to undo; the reset below does.
            break;
        }
        used += w;
        fitted.push(c);
    }
    fitted.push_str("\u{1b}[0m");
    fitted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eza_runs_as_in_tmuxs_picker() {
        assert_eq!(
            command("C:/x").join(" "),
            "eza --tree --git-ignore --level 2 --colour=always --icons=always C:/x"
        );
    }

    #[test]
    fn tilde_paths_become_host_paths() {
        let home = Some(Path::new("C:\\Users\\eddyca"));
        assert_eq!(
            host_folder("~/Projects/web", home).as_deref(),
            Some("C:\\Users\\eddyca\\Projects\\web")
        );
        assert_eq!(host_folder("~", home).as_deref(), Some("C:\\Users\\eddyca"));
        assert_eq!(
            host_folder("C:\\s\\ide", home).as_deref(),
            Some("C:\\s\\ide")
        );
        assert_eq!(
            host_folder("~/a/b", Some(Path::new("/home/me/"))).as_deref(),
            Some("/home/me/a/b")
        );
        assert_eq!(host_folder("~/x", None), None);
    }

    #[test]
    fn each_folder_runs_eza_once() {
        let mut previews = Previews::default();
        assert!(previews.should_run("a"));
        assert!(!previews.should_run("a"), "running already");
        assert_eq!(previews.get("a"), None);
        previews.store("a", Preview::Lines(vec!["x".into()]));
        assert!(!previews.should_run("a"));
        assert_eq!(previews.get("a"), Some(&Preview::Lines(vec!["x".into()])));
    }

    #[test]
    fn eza_failing_says_why() {
        assert_eq!(
            Preview::from_output(Some(2), b"", b"no such folder\n"),
            Preview::Failed("no such folder".into())
        );
        let Preview::Failed(why) = Preview::from_output(None, b"", b"") else {
            panic!("expected a failure");
        };
        assert!(why.contains("PATH"), "{why}");
        assert_eq!(
            Preview::from_output(Some(0), b"a\nb\n", b""),
            Preview::Lines(vec!["a".into(), "b".into()])
        );
    }

    #[test]
    fn the_area_shows_the_lines_or_a_note() {
        let mut previews = Previews::default();
        previews.store(
            "a",
            Preview::Lines(vec!["one".into(), "two".into(), "three".into()]),
        );
        previews.store("b", Preview::Failed("gone".into()));
        assert_eq!(
            area(Some("a"), &previews, 2, 3),
            ["one\u{1b}[0m", "two\u{1b}[0m"]
        );
        let note = |text: &str| vec![format!("\u{1b}[2;3m{text}\u{1b}[0m")];
        assert_eq!(area(Some("b"), &previews, 5, 10), note("gone"));
        assert_eq!(area(Some("c"), &previews, 5, 10), note("…"));
        assert_eq!(area(None, &previews, 5, 10), note("no folder"));
    }

    #[test]
    fn lines_are_cut_to_the_width_keeping_their_colors() {
        let line = "\u{1b}[1;90m├── \u{1b}[0m\u{1b}[32m\u{1b}[1mkey.pem\u{1b}[0m";
        assert_eq!(
            fit(line, 6),
            "\u{1b}[1;90m├── \u{1b}[0m\u{1b}[32m\u{1b}[1mke\u{1b}[0m"
        );
        assert_eq!(fit(line, 100), format!("{line}\u{1b}[0m"));
        assert_eq!(fit("ab\tc", 10), "abc\u{1b}[0m");
        assert_eq!(fit("日本", 3), "日\u{1b}[0m");
    }
}
