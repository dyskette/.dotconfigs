//! How the picker looks: fzf's layout as fzf/fzfrc sets it, drawn with
//! Zellij's `Text` so the colors come from the Zellij theme.
//!
//! ```text
//!  project ❯                                 5/5
//! ─────────────────────────────────────────────────
//! ▌● api
//!  ● dotconfigs                ● here
//!  z notes                   ~/notes
//!  ★ dotconfigs              ~/.dotconfigs
//!  ▸ web                     ~/Projects/web
//!
//!  ● open · ★ project · ▸ root · z zoxide · ctrl-x twice: kill
//! ```
//!
//! The current row is marked as fzf/fzfrc marks it: a green `▌` and bold
//! text, no background. Zellij draws all `Text` bold unless told otherwise,
//! so every other row is unbolded instead.

use zellij_tile::graphemes::display_width;
use zellij_tile::prelude::Text;

use crate::entry::{Entry, Source};

/// The theme's emphasis colors, by what they mark here. Zellij's themes
/// define four (`emphasis_0` to `emphasis_3`).
const PROMPT_COLOR: usize = 1;
const HEADER_COLOR: usize = 1;
const PROJECT_COLOR: usize = 0;
const ROOT_COLOR: usize = 1;
const OPEN_COLOR: usize = 3;
/// Green in the terminal's palette, as fzf/fzfrc's `hl:green`.
const MATCH_COLOR: usize = 2;

const PROMPT: &str = " project ❯ ";
const POINTER: &str = "▌";
const SEPARATOR: char = '─';
const HEADER: &str = " ● open · ★ project · ▸ root · z zoxide · ctrl-x twice: kill";
/// Columns the label takes before the path, as tmux's picker (`%-24s`).
const LABEL_WIDTH: usize = 24;
const HERE: &str = "● here";

/// The prompt line: the prompt (`asking`, when the picker asks something,
/// as tmux's picker changed fzf's prompt), the query, and the dim match
/// count at the right edge, as fzf's `--info=inline-right` draws it. The
/// query is plain, not bold (fzf/fzfrc's `query:-1:regular`).
pub fn prompt_line(
    asking: Option<&str>,
    query: &str,
    matched: usize,
    total: usize,
    cols: usize,
) -> Text {
    let prompt = asking.unwrap_or(PROMPT);
    let typed = if query.is_empty() {
        String::new()
    } else {
        format!("{query} ")
    };
    let count = format!(" {matched}/{total} ");
    let used = display_width(prompt) + display_width(&typed) + display_width(&count);
    let fill = " ".repeat(cols.saturating_sub(used));
    let line = format!("{prompt}{typed}{fill}{count}");
    let prompt_end = prompt.chars().count();
    let typed_end = prompt_end + typed.chars().count();
    Text::from(line)
        .color_range(PROMPT_COLOR, 0..prompt_end)
        .unbold_range(prompt_end..typed_end)
        .dim_range(typed_end..)
}

/// The dim line under the prompt, across the list's width, as fzf/fzfrc's
/// `--separator='─'` draws it.
pub fn separator_line(cols: usize) -> Text {
    Text::from(SEPARATOR.to_string().repeat(cols))
        .dim_all()
        .unbold_all()
}

/// One row of the list. Columns: pointer, marker, label (padded), path, and
/// "● here" for the session the picker was opened from.
///
/// `matched` are the characters the query matched, as positions in
/// `filter::haystack(entry)` (the label, a space, the path): bold green, as
/// fzf/fzfrc's `hl:green:bold`. They are kept out of the path's dimming and
/// the row's unbolding, which would otherwise win over them.
pub fn entry_line(entry: &Entry, current: bool, matched: &[usize]) -> Text {
    let row = Row::new(entry, current);
    let highlighted = row.highlighted(entry, matched);
    let plain = |range: std::ops::Range<usize>| -> Vec<usize> {
        range.filter(|at| !highlighted.contains(at)).collect()
    };
    let Row {
        line,
        marker_at,
        path_start,
        path_end,
        ..
    } = row;
    let line_length = line.chars().count();

    let mut text = Text::from(line);
    if current {
        text = text.success_color_range(0..marker_at);
    }
    text = match entry.source {
        Source::Open => text.color_range(OPEN_COLOR, marker_at..=marker_at),
        Source::Project => text.color_range(PROJECT_COLOR, marker_at..=marker_at),
        Source::Root => text.color_range(ROOT_COLOR, marker_at..=marker_at),
        Source::Zoxide => text.dim_range(marker_at..=marker_at),
    };
    text = text.dim_indices(plain(path_start..path_end));
    if entry.here {
        text = text
            .color_range(OPEN_COLOR, path_end..)
            .italic_range(path_end..);
    }
    if !highlighted.is_empty() {
        text = text.color_indices(MATCH_COLOR, highlighted.clone());
    }
    if !current {
        text = text.unbold_indices(plain(0..line_length));
    }
    text
}

/// A row's text and where its parts start, as character positions.
struct Row {
    line: String,
    marker_at: usize,
    label_start: usize,
    path_start: usize,
    path_end: usize,
}

impl Row {
    fn new(entry: &Entry, current: bool) -> Self {
        let pointer = if current { POINTER } else { " " };
        let label = pad(&entry.label, LABEL_WIDTH);
        let here = if entry.here {
            format!("  {HERE}")
        } else {
            String::new()
        };
        let line = format!(
            "{pointer}{} {label} {}{here}",
            entry.source.marker(),
            entry.path
        );
        let marker_at = pointer.chars().count();
        let label_start = marker_at + 2;
        let path_start = label_start + label.chars().count() + 1;
        let path_end = path_start + entry.path.chars().count();
        Row {
            line,
            marker_at,
            label_start,
            path_start,
            path_end,
        }
    }

    /// `matched` (positions in `filter::haystack(entry)`: the label, a
    /// space, the path) as positions in this row.
    fn highlighted(&self, entry: &Entry, matched: &[usize]) -> Vec<usize> {
        let label_length = entry.label.chars().count();
        matched
            .iter()
            .filter_map(|&at| match at.checked_sub(label_length + 1) {
                None if at < label_length => Some(self.label_start + at),
                None => None, // the space between them
                Some(in_path) => Some(self.path_start + in_path),
            })
            .filter(|&at| at < self.path_end.max(self.label_start + label_length))
            .collect()
    }
}

/// The header, at the bottom: what the markers mean and the keys.
pub fn header_line() -> Text {
    Text::from(HEADER)
        .color_all(HEADER_COLOR)
        .italic_all()
        .unbold_all()
}

/// A line about the list itself (eg. sessions that cannot be read), in place
/// of rows: dim and italic, so it does not read as an entry.
pub fn notice_line(message: &str) -> Text {
    Text::from(format!("   {message}"))
        .dim_all()
        .italic_all()
        .unbold_all()
}

/// `text` padded with spaces to `width` columns; longer text is kept whole.
fn pad(text: &str, width: usize) -> String {
    let fill = width.saturating_sub(display_width(text));
    format!("{text}{}", " ".repeat(fill))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: Source, label: &str, path: &str, here: bool) -> Entry {
        Entry {
            source,
            label: label.to_owned(),
            path: path.to_owned(),
            here,
        }
    }

    /// One row of each kind; the first two are sessions, without folders.
    fn sample() -> Vec<Entry> {
        vec![
            entry(Source::Open, "dotconfigs", "", true),
            entry(Source::Open, "api", "", false),
            entry(Source::Project, "dotconfigs", "~/.dotconfigs", false),
            entry(Source::Root, "web", "~/Projects/web", false),
            entry(Source::Zoxide, "notes", "~/notes", false),
        ]
    }

    #[test]
    fn the_prompt_line_fills_the_width_with_the_count_at_the_right() {
        let line = prompt_line(None, "", 5, 42, 40);
        assert_eq!(display_width(line.content()), 40);
        assert!(line.content().starts_with(" project ❯  "));
        assert!(line.content().ends_with("  5/42 "));
        assert!(!line.content().contains(SEPARATOR));
    }

    #[test]
    fn the_query_follows_the_prompt() {
        let line = prompt_line(None, "api", 2, 42, 40);
        assert_eq!(display_width(line.content()), 40);
        assert!(line.content().starts_with(" project ❯ api  "));
        assert!(line.content().ends_with("  2/42 "));
    }

    #[test]
    fn a_question_takes_the_prompts_place() {
        let line = prompt_line(Some(" kill api? ctrl-x again ❯ "), "", 5, 42, 40);
        assert_eq!(display_width(line.content()), 40);
        assert!(line.content().starts_with(" kill api? ctrl-x again ❯  "));
    }

    #[test]
    fn a_narrow_prompt_line_keeps_the_prompt_and_the_count() {
        let line = prompt_line(None, "", 5, 42, 3);
        assert_eq!(line.content(), " project ❯  5/42 ");
    }

    #[test]
    fn the_separator_spans_the_width() {
        let line = separator_line(12);
        assert_eq!(line.content(), "─".repeat(12));
    }

    #[test]
    fn the_current_row_has_the_pointer_and_the_others_a_blank() {
        let entries = sample();
        assert!(entry_line(&entries[1], true, &[])
            .content()
            .starts_with("▌● api"));
        assert!(entry_line(&entries[1], false, &[])
            .content()
            .starts_with(" ● api"));
    }

    /// The characters of `entry`'s row at the positions its `matched`
    /// haystack positions map to.
    fn highlighted_text(entry: &Entry, matched: &[usize]) -> String {
        let row = Row::new(entry, false);
        let chars: Vec<char> = row.line.chars().collect();
        row.highlighted(entry, matched)
            .iter()
            .map(|&at| chars[at])
            .collect()
    }

    #[test]
    fn matched_characters_map_onto_the_row() {
        let web = entry(Source::Root, "web", "~/Projects/web", false);
        // haystack "web ~/Projects/web": "we" in the label, "Proj" in the path.
        assert_eq!(highlighted_text(&web, &[0, 1, 6, 7, 8, 9]), "weProj");
        // the space between label and path is not a row position
        assert_eq!(highlighted_text(&web, &[3]), "");
    }

    #[test]
    fn a_session_highlights_in_its_name() {
        let session = entry(Source::Open, "dotconfigs", "", true);
        assert_eq!(highlighted_text(&session, &[0, 3]), "dc");
    }

    #[test]
    fn paths_line_up_after_the_padded_label() {
        let entries = sample();
        // The screen column of the path: markers take one column but up to
        // three bytes, so bytes would not line up.
        let column = |i: usize| {
            let line = entry_line(&entries[i], false, &[]);
            let before_path = &line.content()[..line.content().find('~').unwrap()];
            display_width(before_path)
        };
        assert!((3..entries.len()).all(|i| column(i) == column(2)));
    }

    #[test]
    fn only_the_session_the_picker_was_opened_from_says_here() {
        let entries = sample();
        assert!(entry_line(&entries[0], false, &[])
            .content()
            .ends_with("  ● here"));
        assert!(!entry_line(&entries[1], false, &[])
            .content()
            .contains("here"));
    }

    #[test]
    fn a_session_row_is_its_name_alone() {
        let entries = sample();
        assert_eq!(
            entry_line(&entries[1], false, &[]).content().trim_end(),
            " ● api"
        );
    }

    #[test]
    fn a_notice_is_indented_past_the_pointer_and_marker() {
        assert_eq!(notice_line("no sessions").content(), "   no sessions");
    }

    #[test]
    fn each_source_has_its_marker() {
        let markers: String = sample().iter().map(|e| e.source.marker()).collect();
        assert_eq!(markers, "●●★▸z");
    }

    #[test]
    fn a_label_longer_than_its_column_is_kept_whole() {
        assert_eq!(
            pad("a-very-long-session-name-indeed", 24),
            "a-very-long-session-name-indeed"
        );
        assert_eq!(pad("api", 6), "api   ");
    }
}
