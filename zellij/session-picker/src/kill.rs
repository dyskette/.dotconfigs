//! What Ctrl-x does: kill the session of the entry the pointer is on, asked
//! twice as tmux's picker asks, since a session can hold hours of work. The
//! first press turns the prompt into the question; a second one on the same
//! session kills it. Any other key puts the prompt back.
//!
//! A folder's session is the one Enter would switch to, when it is running.
//! The session the picker was opened from is refused: killing it would take
//! the picker down with it.
//!
//! Killing is `zellij kill-session`'s: a session Zellij has saved stays
//! listed as exited (resurrectable) outside the picker.

use crate::entry::{Entry, Source};
use crate::open::{self, Known};

/// What one Ctrl-x press comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// Ask before killing this session.
    Ask(String),
    /// Kill this session: it was asked about on the press before.
    Kill(String),
    /// Nothing to kill; the prompt says why.
    Refuse(String),
}

impl Press {
    /// The prompt shown after this press (killing restores the usual one).
    pub fn prompt(&self) -> Option<String> {
        match self {
            Press::Ask(name) => Some(format!(" kill {name}? ctrl-x again ❯ ")),
            Press::Kill(_) => None,
            Press::Refuse(why) => Some(format!(" {why} ❯ ")),
        }
    }
}

/// What pressing Ctrl-x on `entry` does, given the `known` sessions (as
/// `open::action` takes them; `running` names the running ones) and the
/// session `asked` about by the press before, if the prompt still asks.
pub fn press(
    entry: Option<&Entry>,
    known: &[Known],
    running: &[&str],
    home_name: Option<&str>,
    asked: Option<&str>,
) -> Press {
    let Some(entry) = entry else {
        return Press::Refuse("no session here".to_owned());
    };
    let name = match open::action(entry, known, home_name) {
        open::Action::Stay => {
            let name = match entry.source {
                Source::Open => entry.label.clone(),
                _ => known
                    .iter()
                    .find(|k| k.here)
                    .map_or_else(|| "it".to_owned(), |k| k.name.clone()),
            };
            return Press::Refuse(format!("{name} is the session you are in"));
        }
        open::Action::Switch(name) if running.contains(&name.as_str()) => name,
        open::Action::Switch(_) | open::Action::Create { .. } => {
            return Press::Refuse("no session here".to_owned());
        }
    };
    if asked == Some(name.as_str()) {
        Press::Kill(name)
    } else {
        Press::Ask(name)
    }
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

    fn known(name: &str, here: bool) -> Known {
        Known {
            name: name.to_owned(),
            here,
        }
    }

    /// The session of the root folder ~/Projects/NAME.
    fn of(name: &str) -> String {
        crate::naming::folder_session(&format!("~/Projects/{name}"), None)
    }

    fn sessions() -> Vec<Known> {
        vec![
            known("api", false),
            known(&of("api"), false),
            known(&of("old"), false), // exited
            known("dotconfigs", true),
        ]
    }

    fn running() -> Vec<String> {
        vec!["api".to_owned(), of("api"), "dotconfigs".to_owned()]
    }

    fn press_on(entry: &Entry, asked: Option<&str>) -> Press {
        let running = running();
        let running: Vec<&str> = running.iter().map(String::as_str).collect();
        press(Some(entry), &sessions(), &running, None, asked)
    }

    #[test]
    fn the_first_press_asks_and_the_second_kills() {
        let api = entry(Source::Open, "api", "~/Projects/api", false);
        assert_eq!(press_on(&api, None), Press::Ask("api".into()));
        assert_eq!(press_on(&api, Some("api")), Press::Kill("api".into()));
        assert_eq!(
            Press::Ask("api".into()).prompt().as_deref(),
            Some(" kill api? ctrl-x again ❯ ")
        );
        assert_eq!(Press::Kill("api".into()).prompt(), None);
    }

    #[test]
    fn a_press_on_another_session_asks_again() {
        let api = entry(Source::Open, "api", "~/Projects/api", false);
        assert_eq!(press_on(&api, Some("web")), Press::Ask("api".into()));
    }

    #[test]
    fn a_folder_kills_its_running_session() {
        let folder = entry(Source::Root, "api", "~/Projects/api", false);
        assert_eq!(press_on(&folder, Some(&of("api"))), Press::Kill(of("api")));
    }

    #[test]
    fn a_folder_without_a_running_session_has_nothing_to_kill() {
        let none = Press::Refuse("no session here".into());
        let new = entry(Source::Root, "web", "~/Projects/web", false);
        assert_eq!(press_on(&new, None), none);
        let exited = entry(Source::Root, "old", "~/Projects/old", false);
        assert_eq!(press_on(&exited, None), none);
        assert_eq!(press(None, &sessions(), &[], None, None), none);
    }

    #[test]
    fn the_session_the_picker_was_opened_from_is_refused() {
        let refused = Press::Refuse("dotconfigs is the session you are in".into());
        let here = entry(Source::Open, "dotconfigs", "~/.dotconfigs", true);
        assert_eq!(press_on(&here, Some("dotconfigs")), refused);
        let folder = entry(Source::Project, "dotconfigs", "~/.dotconfigs", false);
        assert_eq!(press_on(&folder, None), refused);
    }
}
