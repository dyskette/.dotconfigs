//! What the picker lists: open sessions and folders, each from a source.

use zellij_tile::prelude::SessionInfo;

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
    /// The folder, ~ for the home folder. Empty for a session: Zellij does
    /// not tell plugins a session's folder.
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
    /// session, or the same folder from the same source.
    pub fn same_as(&self, other: &Entry) -> bool {
        self.source == other.source && self.label == other.label && self.path == other.path
    }
}

/// The open sessions, as the list shows them: newest first, and the one the
/// picker was opened from last, as tmux's picker orders them. (Zellij does not
/// tell plugins when a session was last used, so newest stands in for most
/// recently used.)
///
/// `creation_time` is a session's age, not a date: Zellij sets it to how long
/// ago the session's socket was created. The youngest is the newest.
pub fn sessions(infos: &[SessionInfo]) -> Vec<Entry> {
    let mut infos: Vec<&SessionInfo> = infos.iter().collect();
    infos.sort_by_key(|info| (info.is_current_session, info.creation_time));
    infos
        .into_iter()
        .map(|info| Entry {
            here: info.is_current_session,
            ..Entry::new(Source::Open, &info.name, "")
        })
        .collect()
}

/// The roots' folders and zoxide's, fixed until they are read: one of each.
/// The declared projects are read already (`projects`).
pub fn sample_folders() -> Vec<Entry> {
    vec![
        Entry::new(Source::Root, "web", "~/Projects/web"),
        Entry::new(Source::Zoxide, "notes", "~/notes"),
    ]
}

/// Where the pointer goes when the list changes from `old` to `new`: to the
/// entry it was on, if it is still there, otherwise the same row, kept
/// inside the list.
pub fn follow(old: &[Entry], current: usize, new: &[Entry]) -> usize {
    old.get(current)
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

    #[test]
    fn sessions_list_newest_first_and_the_current_one_last() {
        let infos = [
            session("old", 30, false),
            session("here", 10, true),
            session("new", 20, false),
        ];
        let entries = sessions(&infos);
        assert_eq!(labels(&entries), ["new", "old", "here"]);
        assert!(entries
            .iter()
            .all(|e| e.source == Source::Open && e.path.is_empty()));
        assert_eq!(entries.iter().filter(|e| e.here).count(), 1);
        assert!(entries[2].here);
    }

    #[test]
    fn no_sessions_list_nothing() {
        assert!(sessions(&[]).is_empty());
    }

    #[test]
    fn each_folder_source_has_its_marker() {
        let markers: String = sample_folders().iter().map(|e| e.source.marker()).collect();
        assert_eq!(markers, "▸z");
    }

    #[test]
    fn the_pointer_follows_its_entry_when_the_list_changes() {
        // a (newest), b; then c opens and goes on top.
        let old = sessions(&[session("a", 1, false), session("b", 2, false)]);
        let new = sessions(&[
            session("c", 0, false),
            session("a", 1, false),
            session("b", 2, false),
        ]);
        assert_eq!(labels(&new), ["c", "a", "b"]);
        assert_eq!(follow(&old, 1, &new), 2);
    }

    #[test]
    fn the_pointer_keeps_its_row_when_its_entry_is_gone() {
        let old = sessions(&[
            session("a", 1, false),
            session("b", 2, false),
            session("c", 3, false),
        ]);
        let new = sessions(&[session("a", 1, false), session("c", 3, false)]);
        assert_eq!(follow(&old, 1, &new), 1);
        assert_eq!(follow(&old, 2, &sessions(&[session("a", 1, false)])), 0);
        assert_eq!(follow(&old, 2, &[]), 0);
    }

    #[test]
    fn a_session_and_a_folder_with_the_same_name_are_different_entries() {
        let open = sessions(&[session("dotconfigs", 1, false)]);
        let project = Entry::new(Source::Project, "dotconfigs", "~/.dotconfigs");
        assert!(!open[0].same_as(&project));
    }
}
