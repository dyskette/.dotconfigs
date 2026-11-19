//! What Enter does with the entry the pointer is on: switch to its session,
//! creating it in the entry's folder when there is none.
//!
//! A folder's session is found by name: the declared name, or the folder's
//! own name, made session-safe as tmux's picker made it. Zellij does not tell
//! plugins which folder a session runs in, so tmux's way (a session is the
//! one running in that folder) is not available: two folders with the same
//! name share a session.

use std::path::PathBuf;

use crate::entry::{Entry, Source};
use crate::projects;

/// What opening an entry comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The session the picker was opened from: nothing to switch to.
    Stay,
    /// Switch to this open session.
    Switch(String),
    /// Create the session `name` in `folder` and switch to it. The folder is
    /// as Zellij takes it from a plugin: `/host/...` for one in the home
    /// folder (Zellij maps it back), otherwise as written.
    Create { name: String, folder: PathBuf },
}

/// What opening `entry` does, given the open `sessions` (entries of the
/// list).
pub fn action(entry: &Entry, sessions: &[Entry]) -> Action {
    let name = match entry.source {
        Source::Open => entry.label.clone(),
        Source::Project | Source::Root | Source::Zoxide => session_name(&entry.label),
    };
    match sessions.iter().find(|session| session.label == name) {
        Some(session) if session.here => Action::Stay,
        Some(_) => Action::Switch(name),
        None => Action::Create {
            name,
            folder: projects::in_host(&entry.path).unwrap_or_else(|| PathBuf::from(&entry.path)),
        },
    }
}

/// `label` as a session name: `.`, `:` and spaces become `_`, as tmux's
/// picker made them, and so do `/` and `\`, which Zellij does not allow.
pub fn session_name(label: &str) -> String {
    label
        .chars()
        .map(|c| match c {
            '.' | ':' | ' ' | '/' | '\\' => '_',
            c => c,
        })
        .collect()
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

    fn sessions() -> Vec<Entry> {
        vec![
            entry(Source::Open, "api", "", false),
            entry(Source::Open, "dotconfigs", "", true),
        ]
    }

    #[test]
    fn an_open_session_is_switched_to() {
        let api = entry(Source::Open, "api", "", false);
        assert_eq!(action(&api, &sessions()), Action::Switch("api".into()));
    }

    #[test]
    fn the_session_the_picker_was_opened_from_stays() {
        let here = entry(Source::Open, "dotconfigs", "", true);
        assert_eq!(action(&here, &sessions()), Action::Stay);
    }

    #[test]
    fn a_folder_whose_session_is_open_switches_to_it() {
        let folder = entry(Source::Root, "api", "~/Projects/api", false);
        assert_eq!(action(&folder, &sessions()), Action::Switch("api".into()));
        let project = entry(Source::Project, "dotconfigs", "~/.dotconfigs", false);
        assert_eq!(action(&project, &sessions()), Action::Stay);
    }

    #[test]
    fn a_folder_without_a_session_gets_one_there() {
        let folder = entry(Source::Root, "web", "~/Projects/web", false);
        assert_eq!(
            action(&folder, &sessions()),
            Action::Create {
                name: "web".into(),
                folder: PathBuf::from("/host/Projects/web"),
            }
        );
    }

    #[test]
    fn a_folder_outside_the_home_folder_keeps_its_path() {
        let folder = entry(Source::Zoxide, "ide", "C:\\s\\ide", false);
        assert_eq!(
            action(&folder, &sessions()),
            Action::Create {
                name: "ide".into(),
                folder: PathBuf::from("C:\\s\\ide"),
            }
        );
    }

    #[test]
    fn the_session_name_is_made_safe() {
        let folder = entry(
            Source::Root,
            "Asp.Net Core",
            "~/Projects/Asp.Net Core",
            false,
        );
        let Action::Create { name, .. } = action(&folder, &sessions()) else {
            panic!("expected a new session");
        };
        assert_eq!(name, "Asp_Net_Core");
        assert_eq!(session_name("a:b/c\\d"), "a_b_c_d");
    }
}
