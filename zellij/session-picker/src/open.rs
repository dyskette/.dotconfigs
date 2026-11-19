//! What Enter does with the entry the pointer is on: switch to its session,
//! creating it in the entry's folder when there is none.
//!
//! A folder's session is the one with its name (`naming`): switched to when
//! it is open, resurrected when it has exited, created otherwise.

use std::path::PathBuf;

use crate::entry::{Entry, Source};
use crate::naming;
use crate::projects;

/// What opening an entry comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The session the picker was opened from: nothing to switch to.
    Stay,
    /// Switch to this session (an exited one is resurrected).
    Switch(String),
    /// Create the session `name` in `folder` and switch to it. The folder is
    /// as Zellij takes it from a plugin: `/host/...` for one in the home
    /// folder (Zellij maps it back), otherwise as written.
    Create { name: String, folder: PathBuf },
}

/// A session the picker knows of, running or exited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    /// Whether it is the session the picker was opened from.
    pub here: bool,
}

/// The session name of `entry`: a session's own, a project's label (its
/// declared name or its folder's), any other folder's from `naming`.
pub fn session_of(entry: &Entry, home_name: Option<&str>) -> String {
    match entry.source {
        Source::Open => entry.label.clone(),
        Source::Project => naming::session_name(&entry.label),
        Source::Root | Source::Zoxide => naming::folder_session(&entry.path, home_name),
    }
}

/// What opening `entry` does, given the `known` sessions. `home_name` is the
/// home folder's name (`naming::folder_session`).
pub fn action(entry: &Entry, known: &[Known], home_name: Option<&str>) -> Action {
    let name = session_of(entry, home_name);
    match known.iter().find(|session| session.name == name) {
        Some(session) if session.here => Action::Stay,
        Some(_) => Action::Switch(name),
        None if entry.source == Source::Open => Action::Switch(name),
        None => Action::Create {
            folder: projects::in_host(&entry.path).unwrap_or_else(|| PathBuf::from(&entry.path)),
            name,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: Source, label: &str, path: &str) -> Entry {
        Entry {
            source,
            label: label.to_owned(),
            path: path.to_owned(),
            here: false,
        }
    }

    fn known(name: &str, here: bool) -> Known {
        Known {
            name: name.to_owned(),
            here,
        }
    }

    fn web() -> String {
        naming::folder_session("~/Projects/web", Some("eddyca"))
    }

    fn sessions() -> Vec<Known> {
        vec![
            known("api", false),
            known(&web(), false),
            known("dotconfigs", true),
        ]
    }

    #[test]
    fn a_session_is_switched_to_and_the_current_one_stays() {
        let api = entry(Source::Open, "api", "~/Projects/api");
        let home = Some("eddyca");
        assert_eq!(
            action(&api, &sessions(), home),
            Action::Switch("api".into())
        );
        let here = entry(Source::Open, "dotconfigs", "");
        assert_eq!(action(&here, &sessions(), home), Action::Stay);
    }

    #[test]
    fn a_folder_goes_to_the_session_of_its_name() {
        let folder = entry(Source::Root, "web", "~/Projects/web");
        assert_eq!(
            action(&folder, &sessions(), Some("eddyca")),
            Action::Switch(web())
        );
        let project = entry(Source::Project, "dotconfigs", "~/.dotconfigs");
        assert_eq!(action(&project, &sessions(), Some("eddyca")), Action::Stay);
    }

    #[test]
    fn a_folder_without_a_session_gets_one_there() {
        let folder = entry(Source::Root, "docs", "~/Projects/docs");
        assert_eq!(
            action(&folder, &sessions(), Some("eddyca")),
            Action::Create {
                name: naming::folder_session("~/Projects/docs", Some("eddyca")),
                folder: PathBuf::from("/host/Projects/docs"),
            }
        );
        let outside = entry(Source::Zoxide, "notes", "C:\\s\\notes");
        let Action::Create { folder, .. } = action(&outside, &sessions(), None) else {
            panic!("expected a new session");
        };
        assert_eq!(folder, PathBuf::from("C:\\s\\notes"));
    }

    #[test]
    fn a_project_is_named_by_its_label_made_safe() {
        let project = entry(Source::Project, "my.app", "~/src/app");
        assert_eq!(session_of(&project, None), "my_app");
    }
}
