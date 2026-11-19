//! Narrowing the list to a query, as fzf does: fzf's matching algorithm and
//! query syntax (`nucleo-matcher`), smart case (all lower case ignores case),
//! best match first.
//!
//! The query is matched against what a row shows: its name and its path.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

use crate::entry::Entry;

/// A row that matches: which entry, and which characters of its `haystack`
/// matched, to be highlighted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The entry's index in the full list.
    pub index: usize,
    /// Character positions in `haystack(entry)`, ascending.
    pub positions: Vec<usize>,
}

/// What the query is matched against: the entry's name, a space, its path.
pub fn haystack(entry: &Entry) -> String {
    if entry.path.is_empty() {
        entry.label.clone()
    } else {
        format!("{} {}", entry.label, entry.path)
    }
}

/// The entries `query` matches, best first; equal scores keep the list's
/// order, as tmux's picker asked fzf to (`--tiebreak index`). An empty query
/// matches every entry, in order.
pub fn filter(entries: &[Entry], query: &str, matcher: &mut Matcher) -> Vec<Match> {
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buffer = Vec::new();
    let mut scored: Vec<(u32, Match)> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let text = haystack(entry);
        let haystack = Utf32Str::new(&text, &mut buffer);
        let mut positions = Vec::new();
        if let Some(score) = pattern.indices(haystack, matcher, &mut positions) {
            // One position per matched character; atoms may repeat some.
            let mut positions: Vec<usize> = positions.into_iter().map(|p| p as usize).collect();
            positions.sort_unstable();
            positions.dedup();
            scored.push((score, Match { index, positions }));
        }
    }
    // Stable, so equal scores keep the list's order.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, found)| found).collect()
}

/// Edits the query with fzf's keys; returns whether it changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// A typed character.
    Insert(char),
    /// Backspace: the last character.
    DeleteChar,
    /// Ctrl-w: the last word, and the spaces after it.
    DeleteWord,
    /// Ctrl-u: everything.
    Clear,
}

impl Edit {
    /// Applies the edit to `query`; returns whether it changed.
    pub fn apply(self, query: &mut String) -> bool {
        let before = query.len();
        match self {
            Edit::Insert(c) => query.push(c),
            Edit::DeleteChar => {
                query.pop();
            }
            Edit::DeleteWord => {
                let kept = query
                    .trim_end()
                    .trim_end_matches(|c: char| !c.is_whitespace())
                    .len();
                query.truncate(kept);
            }
            Edit::Clear => query.clear(),
        }
        query.len() != before || matches!(self, Edit::Insert(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Source;

    fn entry(label: &str, path: &str) -> Entry {
        Entry {
            source: Source::Root,
            label: label.to_owned(),
            path: path.to_owned(),
            here: false,
        }
    }

    fn sample() -> Vec<Entry> {
        vec![
            entry("dotconfigs", "~/.dotconfigs"),
            entry("api", "~/Projects/api"),
            entry("web", "~/Projects/web"),
            entry("notes", "C:\\s\\notes"),
        ]
    }

    fn found(entries: &[Entry], query: &str) -> Vec<String> {
        let mut matcher = Matcher::default();
        filter(entries, query, &mut matcher)
            .into_iter()
            .map(|m| entries[m.index].label.clone())
            .collect()
    }

    #[test]
    fn an_empty_query_matches_everything_in_order() {
        assert_eq!(found(&sample(), ""), ["dotconfigs", "api", "web", "notes"]);
    }

    #[test]
    fn a_fuzzy_query_matches_names_and_paths() {
        assert_eq!(found(&sample(), "dcf"), ["dotconfigs"]);
        assert_eq!(found(&sample(), "projects"), ["api", "web"]);
    }

    #[test]
    fn the_best_match_comes_first() {
        let entries = vec![entry("a-p-i-x", "~/x"), entry("api", "~/api")];
        assert_eq!(found(&entries, "api"), ["api", "a-p-i-x"]);
    }

    #[test]
    fn equal_scores_keep_the_lists_order() {
        let entries = vec![entry("web", "~/one"), entry("web", "~/two")];
        assert_eq!(found(&entries, "web"), ["web", "web"]);
        let mut matcher = Matcher::default();
        let order: Vec<usize> = filter(&entries, "web", &mut matcher)
            .iter()
            .map(|m| m.index)
            .collect();
        assert_eq!(order, [0, 1]);
    }

    #[test]
    fn smart_case_ignores_case_only_for_lower_case_queries() {
        let entries = vec![entry("Api", "~/Api"), entry("api", "~/api")];
        assert_eq!(found(&entries, "api").len(), 2);
        assert_eq!(found(&entries, "Api"), ["Api"]);
    }

    #[test]
    fn fzfs_query_syntax_works() {
        assert_eq!(found(&sample(), "'web"), ["web"]);
        assert_eq!(found(&sample(), "^no"), ["notes"]);
        assert_eq!(found(&sample(), "api$"), ["api"]);
        assert_eq!(found(&sample(), "projects !web"), ["api"]);
    }

    #[test]
    fn nothing_matches_an_unrelated_query() {
        assert!(found(&sample(), "zzz").is_empty());
    }

    #[test]
    fn the_matched_characters_are_reported_in_order() {
        let mut matcher = Matcher::default();
        let matches = filter(&[entry("web", "~/web")], "'web", &mut matcher);
        assert_eq!(matches[0].positions, [0, 1, 2]);
    }

    #[test]
    fn a_session_is_matched_by_its_name_alone() {
        assert_eq!(haystack(&entry("dev", "")), "dev");
        assert_eq!(haystack(&entry("api", "~/api")), "api ~/api");
    }

    #[test]
    fn editing_follows_fzfs_keys() {
        let mut query = "proj api".to_owned();
        assert!(Edit::DeleteChar.apply(&mut query));
        assert_eq!(query, "proj ap");
        assert!(Edit::DeleteWord.apply(&mut query));
        assert_eq!(query, "proj ");
        assert!(Edit::DeleteWord.apply(&mut query));
        assert_eq!(query, "");
        assert!(!Edit::DeleteChar.apply(&mut query));
        assert!(Edit::Insert('w').apply(&mut query));
        assert_eq!(query, "w");
        assert!(Edit::Clear.apply(&mut query));
        assert!(!Edit::Clear.apply(&mut query));
    }
}
