//! What the picker lists: open sessions and folders, each from a source.

use std::collections::HashMap;

use zellij_tile::prelude::SessionInfo;

use crate::facts::Facts;

/// Where an entry comes from, which decides its marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// An open session.
    Open,
    /// A folder declared as a project in projects.jsonc.
    Project,
    /// A folder inside one of projects.jsonc's roots.
    Root,
    /// One of zoxide's most frecent folders.
    Zoxide,
}

impl Source {
    /// The marker shown before the entry, as in tmux's picker.
    pub fn marker(self) -> char {
        match self {
            Source::Open => '●',
            Source::Project => '★',
            Source::Root => '▸',
            Source::Zoxide => 'z',
        }
    }
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub source: Source,
    /// The session name, or the folder's name.
    pub label: String,
    /// The folder, ~ for the home folder. For a session, the folder Zellij
    /// last saw it in (`facts`); empty when unknown.
    pub path: String,
    /// Whether this is the session the picker was opened from.
    pub here: bool,
}

impl Entry {
    fn new(source: Source, label: &str, path: &str) -> Self {
        Entry {
            source,
            label: label.to_owned(),
            path: path.to_owned(),
            here: false,
        }
    }

    /// Whether `self` and `other` are the same thing to point at: the same
    /// session (whose folder may have moved), or the same folder from the
    /// same source.
    pub fn same_as(&self, other: &Entry) -> bool {
        self.source == other.source
            && self.label == other.label
            && (self.source == Source::Open || self.path == other.path)
    }
}

/// The open sessions, as the list shows them: most recently used first, and
/// the one the picker was opened from last, as tmux's picker orders them;
/// each with its folder from `facts` (empty when Zellij does not know it).
///
/// A session without facts (Zellij has not indexed it yet, and the current
/// one, which Zellij leaves out) counts as used when it was created:
/// `creation_time` is its age, not a date.
pub fn sessions(infos: &[SessionInfo], facts: &HashMap<String, Facts>) -> Vec<Entry> {
    let unused_for = |info: &SessionInfo| {
        facts
            .get(&info.name)
            .map_or(info.creation_time.as_secs(), |f| f.last_used_secs_ago)
    };
    let mut infos: Vec<&SessionInfo> = infos.iter().collect();
    infos.sort_by_key(|info| (info.is_current_session, unused_for(info)));
    infos
        .into_iter()
        .map(|info| {
            let folder = facts.get(&info.name).and_then(|f| f.folder.as_deref());
            Entry {
                here: info.is_current_session,
                ..Entry::new(Source::Open, &info.name, folder.unwrap_or(""))
            }
        })
        .collect()
}

/// Where the pointer goes when the rows shown change to `new`: to the entry
/// it was on (`selected`, at row `current`), if it is still shown, otherwise
/// the same row, kept inside the list.
pub fn follow<'a>(
    selected: Option<&Entry>,
    current: usize,
    new: impl IntoIterator<Item = &'a Entry>,
) -> usize {
    let new: Vec<&Entry> = new.into_iter().collect();
    selected
        .and_then(|entry| new.iter().position(|candidate| candidate.same_as(entry)))
        .unwrap_or_else(|| current.min(new.len().saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A session `age` seconds old (Zellij's `creation_time` is an age).
    fn session(name: &str, age: u64, current: bool) -> SessionInfo {
        SessionInfo {
            name: name.to_owned(),
            is_current_session: current,
            creation_time: Duration::from_secs(age),
            ..SessionInfo::default()
        }
    }

    fn labels(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.label.as_str()).collect()
    }

    fn none() -> HashMap<String, Facts> {
        HashMap::new()
    }

    fn facts(name: &str, folder: Option<&str>, last_used: u64) -> (String, Facts) {
        let facts = Facts {
            folder: folder.map(str::to_owned),
            last_used_secs_ago: last_used,
            running: true,
        };
        (name.to_owned(), facts)
    }

    #[test]
    fn sessions_list_most_recently_used_first_with_their_folders() {
        let infos = [
            session("old", 30, false),
            session("here", 10, true),
            session("new", 20, false),
            session("unindexed", 5, false),
        ];
        let known = HashMap::from([
            facts("old", Some("~/Projects/old"), 1),
            facts("new", None, 9),
        ]);
        let entries = sessions(&infos, &known);
        assert_eq!(labels(&entries), ["old", "unindexed", "new", "here"]);
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["~/Projects/old", "", "", ""]);
    }

    #[test]
    fn a_session_stays_the_same_entry_when_its_folder_moves() {
        let before = sessions(&[session("web", 1, false)], &none());
        let after = sessions(
            &[session("web", 1, false)],
            &HashMap::from([facts("web", Some("~/Projects/web"), 0)]),
        );
        assert!(after[0].same_as(&before[0]));
        let folder = Entry::new(Source::Root, "web", "~/Projects/web");
        assert!(!folder.same_as(&Entry::new(Source::Root, "web", "~/src/web")));
    }

    #[test]
    fn sessions_without_facts_list_newest_first_and_the_current_one_last() {
        let infos = [
            session("old", 30, false),
            session("here", 10, true),
            session("new", 20, false),
        ];
        let entries = sessions(&infos, &none());
        assert_eq!(labels(&entries), ["new", "old", "here"]);
        assert!(entries
            .iter()
            .all(|e| e.source == Source::Open && e.path.is_empty()));
        assert_eq!(entries.iter().filter(|e| e.here).count(), 1);
        assert!(entries[2].here);
    }

    #[test]
    fn no_sessions_list_nothing() {
        assert!(sessions(&[], &none()).is_empty());
    }

    #[test]
    fn each_source_has_its_marker() {
        let sources = [Source::Open, Source::Project, Source::Root, Source::Zoxide];
        let markers: String = sources.iter().map(|source| source.marker()).collect();
        assert_eq!(markers, "●★▸z");
    }

    #[test]
    fn the_pointer_follows_its_entry_when_the_list_changes() {
        // a (newest), b; then c opens and goes on top.
        let old = sessions(&[session("a", 1, false), session("b", 2, false)], &none());
        let new = sessions(
            &[
                session("c", 0, false),
                session("a", 1, false),
                session("b", 2, false),
            ],
            &none(),
        );
        assert_eq!(labels(&new), ["c", "a", "b"]);
        assert_eq!(follow(old.get(1), 1, &new), 2);
    }

    #[test]
    fn the_pointer_keeps_its_row_when_its_entry_is_gone() {
        let old = sessions(
            &[
                session("a", 1, false),
                session("b", 2, false),
                session("c", 3, false),
            ],
            &none(),
        );
        let new = sessions(&[session("a", 1, false), session("c", 3, false)], &none());
        assert_eq!(follow(old.get(1), 1, &new), 1);
        assert_eq!(
            follow(old.get(2), 2, &sessions(&[session("a", 1, false)], &none())),
            0
        );
        assert_eq!(follow(old.get(2), 2, &[]), 0);
    }

    #[test]
    fn a_session_and_a_folder_with_the_same_name_are_different_entries() {
        let open = sessions(&[session("dotconfigs", 1, false)], &none());
        let project = Entry::new(Source::Project, "dotconfigs", "~/.dotconfigs");
        assert!(!open[0].same_as(&project));
    }
}
