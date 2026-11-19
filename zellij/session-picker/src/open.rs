//! What Enter does with the entry the pointer is on: switch to its session,
//! creating it in the entry's folder when there is none.
//!
//! A folder's session is the one Zellij last saw in that folder (`facts`).
//! Failing that, it is found by name, as tmux's picker named sessions: the
//! declared name, or the folder's own name, made session-safe; a session of
//! that name counts when its folder is unknown or inside the entry's folder
//! (its shell `cd`'d into a subfolder). When the name is taken by a session
//! elsewhere, the parent folder's name goes in front, as tmux's picker did:
//! `parent_name`, then `parent_name_2`, and so on.
//!
//! A session's folder follows its focused pane, so a session whose shell
//! `cd`'d into another project's folder counts as that project's session.

use std::path::PathBuf;

use crate::entry::{Entry, Source};
use crate::projects::{self, comparable, folder_name, within};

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
    /// Its folder, as the list shows folders, when Zellij knows it.
    pub folder: Option<String>,
    /// Whether it is the session the picker was opened from.
    pub here: bool,
}

impl Known {
    fn action(&self) -> Action {
        if self.here {
            Action::Stay
        } else {
            Action::Switch(self.name.clone())
        }
    }
}

/// What opening `entry` does, given the `known` sessions, most recently used
/// first. `home_name` is the home folder's name, the parent's name for a
/// folder right inside it.
pub fn action(entry: &Entry, known: &[Known], home_name: Option<&str>) -> Action {
    if entry.source == Source::Open {
        return match known.iter().find(|session| session.name == entry.label) {
            Some(session) => session.action(),
            None => Action::Switch(entry.label.clone()),
        };
    }
    let folder = comparable(&entry.path);
    let in_folder = known.iter().find(|session| {
        session
            .folder
            .as_deref()
            .is_some_and(|f| comparable(f) == folder)
    });
    if let Some(session) = in_folder {
        return session.action();
    }
    for name in candidate_names(entry, home_name) {
        match known.iter().find(|session| session.name == name) {
            None => {
                let folder =
                    projects::in_host(&entry.path).unwrap_or_else(|| PathBuf::from(&entry.path));
                return Action::Create { name, folder };
            }
            Some(session)
                if session
                    .folder
                    .as_deref()
                    .is_none_or(|f| within(f, &entry.path)) =>
            {
                return session.action();
            }
            Some(_) => {}
        }
    }
    unreachable!("candidate_names never ends")
}

/// The names `entry`'s session may have, in the order tmux's picker tried
/// them: its own, then with its parent folder's name in front, then that
/// numbered from 2.
fn candidate_names<'a>(
    entry: &'a Entry,
    home_name: Option<&'a str>,
) -> impl Iterator<Item = String> + 'a {
    let name = session_name(&entry.label);
    let prefixed = format!(
        "{}_{name}",
        session_name(&parent_name(&entry.path, home_name))
    );
    let numbered = (2..).map({
        let prefixed = prefixed.clone();
        move |n| format!("{prefixed}_{n}")
    });
    [name, prefixed].into_iter().chain(numbered)
}

/// The name of `path`'s parent folder: the home folder's for `~/x`
/// (`home` when that is unknown).
fn parent_name(path: &str, home_name: Option<&str>) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let parent = trimmed
        .rsplit_once(['/', '\\'])
        .map_or("", |(parent, _)| parent);
    match parent {
        "~" => home_name.unwrap_or("home").to_owned(),
        "" => "root".to_owned(),
        parent => folder_name(parent),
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

    fn entry(source: Source, label: &str, path: &str) -> Entry {
        Entry {
            source,
            label: label.to_owned(),
            path: path.to_owned(),
            here: false,
        }
    }

    fn known(name: &str, folder: Option<&str>, here: bool) -> Known {
        Known {
            name: name.to_owned(),
            folder: folder.map(str::to_owned),
            here,
        }
    }

    fn sessions() -> Vec<Known> {
        vec![
            known("api", Some("~/Projects/api/src"), false),
            known("tools", Some("~/Projects/web"), false),
            known("ide", None, false),
            known("dotconfigs", None, true),
        ]
    }

    fn create(name: &str, folder: &str) -> Action {
        Action::Create {
            name: name.into(),
            folder: PathBuf::from(folder),
        }
    }

    #[test]
    fn an_open_session_is_switched_to_and_the_current_one_stays() {
        let api = entry(Source::Open, "api", "~/Projects/api/src");
        assert_eq!(
            action(&api, &sessions(), None),
            Action::Switch("api".into())
        );
        let here = Entry {
            here: true,
            ..entry(Source::Open, "dotconfigs", "")
        };
        assert_eq!(action(&here, &sessions(), None), Action::Stay);
    }

    #[test]
    fn a_folder_goes_to_the_session_in_it_whatever_its_name() {
        let web = entry(Source::Root, "web", "~/projects/web/");
        assert_eq!(
            action(&web, &sessions(), None),
            Action::Switch("tools".into())
        );
    }

    #[test]
    fn a_folder_goes_to_its_named_session_when_that_is_inside_it_or_unknown() {
        let api = entry(Source::Root, "api", "~/Projects/api");
        assert_eq!(
            action(&api, &sessions(), None),
            Action::Switch("api".into())
        );
        let ide = entry(Source::Zoxide, "ide", "C:\\s\\ide");
        assert_eq!(
            action(&ide, &sessions(), None),
            Action::Switch("ide".into())
        );
        let here = entry(Source::Project, "dotconfigs", "~/.dotconfigs");
        assert_eq!(action(&here, &sessions(), None), Action::Stay);
    }

    #[test]
    fn a_folder_without_a_session_gets_one_there() {
        let folder = entry(Source::Root, "docs", "~/Projects/docs");
        assert_eq!(
            action(&folder, &sessions(), None),
            create("docs", "/host/Projects/docs")
        );
        let outside = entry(Source::Zoxide, "notes", "C:\\s\\notes");
        assert_eq!(
            action(&outside, &sessions(), None),
            create("notes", "C:\\s\\notes")
        );
    }

    #[test]
    fn a_name_taken_elsewhere_gets_the_parent_folders_name_in_front() {
        let other_api = entry(Source::Zoxide, "api", "C:\\src\\api");
        assert_eq!(
            action(&other_api, &sessions(), None),
            create("src_api", "C:\\src\\api")
        );
        let mut taken = sessions();
        taken.push(known("src_api", Some("D:\\src\\api"), false));
        taken.push(known("src_api_2", Some("E:\\src\\api"), false));
        assert_eq!(
            action(&other_api, &taken, None),
            create("src_api_3", "C:\\src\\api")
        );
        // A prefixed session already made for this folder is found again.
        taken.push(known("src_api_3", None, false));
        assert_eq!(
            action(&other_api, &taken, None),
            Action::Switch("src_api_3".into())
        );
    }

    #[test]
    fn right_inside_the_home_folder_the_parent_is_the_home_folders_name() {
        let taken = [known("api", Some("~/Projects/api"), false)];
        let api = entry(Source::Zoxide, "api", "~/api");
        assert_eq!(
            action(&api, &taken, Some("eddyca")),
            create("eddyca_api", "/host/api")
        );
        assert_eq!(action(&api, &taken, None), create("home_api", "/host/api"));
    }

    #[test]
    fn the_session_name_is_made_safe() {
        let folder = entry(Source::Root, "Asp.Net Core", "~/Projects/Asp.Net Core");
        let Action::Create { name, .. } = action(&folder, &sessions(), None) else {
            panic!("expected a new session");
        };
        assert_eq!(name, "Asp_Net_Core");
        assert_eq!(session_name("a:b/c\\d"), "a_b_c_d");
    }
}
