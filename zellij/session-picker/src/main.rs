//! Session picker: a Zellij plugin that will list the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and open or switch
//! to the one picked.
//!
//! For now it lists the real open sessions, the declared projects and the
//! roots' folders of projects.jsonc, then a fixed sample for zoxide; moves
//! the pointer with fzf's keys (`selection`); and closes on Esc.
//!
//! It asks for two permissions in one dialog:
//!   - ReadApplicationState, for the sessions. Once granted the picker asks
//!     for the list (`get_session_list`): Zellij only scans for other
//!     sessions when asked, so the `SessionUpdate` events it sends on its own
//!     hold the current session alone until then.
//!   - FullHdAccess, to point its sandbox (`/host`) at the home folder, where
//!     projects.jsonc and the project folders are (`projects`). Zellij does
//!     not expand `~` in a plugin's `cwd`, so one config.kdl cannot name the
//!     folder for every machine; the plugin finds it in its environment.

mod entry;
mod projects;
mod selection;
mod view;

use std::collections::BTreeMap;

use zellij_tile::prelude::*;

use entry::Entry;
use selection::Move;

/// Shown when the permissions are denied. Zellij remembers the answer, so
/// the way back is through its plugin manager.
const DENIED: &str =
    "Sessions and projects hidden: the picker may not read Zellij's state or the disk";

/// What a notice above the list is about; one notice each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Topic {
    Permission,
    Sessions,
    Projects,
    Roots,
}

struct State {
    /// What the list shows: `sessions`, `projects`, then `samples`.
    entries: Vec<Entry>,
    sessions: Vec<Entry>,
    /// The folders of projects.jsonc: the projects, then the roots' folders.
    projects: Vec<Entry>,
    /// zoxide's folders, fixed until they are read.
    samples: Vec<Entry>,
    /// The row the pointer is on.
    current: usize,
    /// Why something is missing from the list, shown above it.
    notices: BTreeMap<Topic, String>,
}

impl Default for State {
    fn default() -> Self {
        let samples = entry::sample_folders();
        State {
            entries: samples.clone(),
            sessions: Vec::new(),
            projects: Vec::new(),
            samples,
            current: 0,
            notices: BTreeMap::new(),
        }
    }
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::FullHdAccess,
        ]);
        subscribe(&[
            EventType::Key,
            EventType::SessionUpdate,
            EventType::PermissionRequestResult,
            EventType::HostFolderChanged,
            EventType::FailedToChangeHostFolder,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => self.handle_key(&key),
            Event::SessionUpdate(sessions, _resurrectable) => {
                self.sessions = entry::sessions(&sessions);
                self.rebuild();
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Granted) => {
                self.notices.remove(&Topic::Permission);
                self.read_sessions();
                self.open_home();
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Denied) => {
                self.notices.insert(Topic::Permission, DENIED.to_owned());
                true
            }
            Event::HostFolderChanged(_) => {
                self.read_projects();
                true
            }
            Event::FailedToChangeHostFolder(error) => {
                let reason = error.unwrap_or_else(|| "no reason given".to_owned());
                self.notices.insert(
                    Topic::Projects,
                    format!(
                        "Projects could not be read: the home folder is out of reach ({reason})"
                    ),
                );
                true
            }
            _ => false,
        }
    }

    fn render(&mut self, rows: usize, cols: usize) {
        let total = self.entries.len();
        print_text_with_coordinates(
            view::prompt_line(total, total, cols),
            0,
            0,
            Some(cols),
            None,
        );

        // The notices, then the rows, between the prompt and the header,
        // scrolled so the pointer's row is one of them. The notices give way
        // to the list when the pane is short: at most half its lines.
        let mut first_row = 1;
        let room = rows.saturating_sub(2);
        for notice in self.notices.values().take(room / 2) {
            print_text_with_coordinates(view::notice_line(notice), 0, first_row, Some(cols), None);
            first_row += 1;
        }
        let list_rows = rows.saturating_sub(first_row + 1);
        let shown = selection::visible(self.current, total, list_rows);
        for (line_number, index) in shown.enumerate() {
            let line = view::entry_line(&self.entries[index], index == self.current);
            print_text_with_coordinates(line, 0, first_row + line_number, Some(cols), None);
        }

        if rows >= 2 {
            print_text_with_coordinates(view::header_line(), 0, rows - 1, Some(cols), None);
        }
    }
}

impl State {
    /// Esc closes the picker; fzf's keys move the pointer. Returns whether
    /// to render again.
    fn handle_key(&mut self, key: &KeyWithModifier) -> bool {
        if is_close_key(key) {
            close_self();
            return false;
        }
        match Move::from_key(key) {
            Some(direction) => {
                self.current = selection::moved(self.current, self.entries.len(), direction);
                true
            }
            None => false,
        }
    }

    /// Asks Zellij for every live session and shows them. Also refreshes the
    /// list Zellij's own `SessionUpdate` events carry from then on.
    fn read_sessions(&mut self) {
        match get_session_list() {
            Ok(snapshot) => {
                self.notices.remove(&Topic::Sessions);
                self.sessions = entry::sessions(&snapshot.live_sessions);
                self.rebuild();
            }
            Err(error) => {
                self.notices.insert(
                    Topic::Sessions,
                    format!("Sessions could not be read: {error}"),
                );
            }
        }
    }

    /// Points the sandbox at the home folder; `HostFolderChanged` follows,
    /// and the projects are read then.
    fn open_home(&mut self) {
        match projects::home() {
            Some(home) => change_host_folder(home),
            None => {
                self.notices.insert(
                    Topic::Projects,
                    "Projects could not be read: neither HOME nor USERPROFILE is set".to_owned(),
                );
            }
        }
    }

    /// Reads projects.jsonc and lists its projects and roots, now in reach
    /// through `/host`.
    fn read_projects(&mut self) {
        let result = projects::in_host(projects::FILE)
            .ok_or_else(|| "it is not in the home folder".to_owned())
            .and_then(|at| std::fs::read_to_string(&at).map_err(|e| e.to_string()))
            .and_then(|text| projects::read(&text, &projects::Host));
        match result {
            Ok(folders) => {
                self.notices.remove(&Topic::Projects);
                self.projects = folders.entries;
                self.note_unreachable_roots(&folders.unreachable_roots);
            }
            Err(error) => {
                self.notices.insert(
                    Topic::Projects,
                    format!("{} could not be read: {error}", projects::FILE),
                );
                self.notices.remove(&Topic::Roots);
                self.projects.clear();
            }
        }
        self.rebuild();
    }

    /// Notes the roots the sandbox cannot reach (outside the home folder).
    fn note_unreachable_roots(&mut self, roots: &[String]) {
        if roots.is_empty() {
            self.notices.remove(&Topic::Roots);
        } else {
            self.notices.insert(
                Topic::Roots,
                format!(
                    "Roots outside the home folder are not listed: {}",
                    roots.join(", ")
                ),
            );
        }
    }

    /// Lists the sessions, the projects, then the samples, keeping the
    /// pointer on the entry it was on.
    fn rebuild(&mut self) {
        let entries: Vec<Entry> = self
            .sessions
            .iter()
            .chain(&self.projects)
            .chain(&self.samples)
            .cloned()
            .collect();
        self.current = entry::follow(&self.entries, self.current, &entries);
        self.entries = entries;
    }
}

/// Whether `key` closes the picker.
fn is_close_key(key: &KeyWithModifier) -> bool {
    key.bare_key == BareKey::Esc && key.key_modifiers.is_empty()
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

    fn labels(state: &State) -> Vec<&str> {
        state.entries.iter().map(|e| e.label.as_str()).collect()
    }

    fn project(label: &str) -> Entry {
        Entry {
            source: entry::Source::Project,
            label: label.to_owned(),
            path: format!("~/{label}"),
            here: false,
        }
    }

    #[test]
    fn esc_closes_the_picker() {
        assert!(is_close_key(&KeyWithModifier::new(BareKey::Esc)));
    }

    #[test]
    fn other_keys_do_not() {
        assert!(!is_close_key(&KeyWithModifier::new(BareKey::Char('q'))));
        assert!(!is_close_key(
            &KeyWithModifier::new(BareKey::Esc).with_ctrl_modifier()
        ));
    }

    #[test]
    fn before_anything_is_read_only_the_samples_are_listed() {
        assert_eq!(labels(&State::default()), ["notes"]);
    }

    #[test]
    fn sessions_then_projects_then_samples() {
        let mut state = State {
            projects: vec![project("dotconfigs")],
            ..State::default()
        };
        let update = Event::SessionUpdate(
            vec![session("api", 1, false), session("here", 2, true)],
            vec![],
        );
        assert!(state.update(update));
        assert_eq!(labels(&state), ["api", "here", "dotconfigs", "notes"]);
    }

    #[test]
    fn the_pointer_stays_on_its_entry_across_updates() {
        let mut state = State::default();
        state.update(Event::SessionUpdate(vec![session("a", 1, false)], vec![]));
        state.current = 1; // "notes"
        state.update(Event::SessionUpdate(
            vec![session("a", 1, false), session("b", 2, false)],
            vec![],
        ));
        assert_eq!(state.entries[state.current].label, "notes");
    }

    // A granted permission reads the sessions and the projects, which only a
    // running Zellij can answer: that path is checked inside Zellij.
    #[test]
    fn a_denied_permission_is_shown_above_the_list() {
        let mut state = State::default();
        assert!(state.update(Event::PermissionRequestResult(PermissionStatus::Denied)));
        assert_eq!(
            state.notices.get(&Topic::Permission).map(String::as_str),
            Some(DENIED)
        );
        assert_eq!(labels(&state), ["notes"]);
    }

    #[test]
    fn roots_outside_the_home_folder_are_noted_and_cleared() {
        let mut state = State::default();
        state.note_unreachable_roots(&["D:\\src".to_owned()]);
        let notice = state.notices.get(&Topic::Roots).unwrap();
        assert!(notice.contains("D:\\src"), "{notice}");
        state.note_unreachable_roots(&[]);
        assert!(!state.notices.contains_key(&Topic::Roots));
    }

    #[test]
    fn an_unreachable_home_folder_is_shown_above_the_list() {
        let mut state = State::default();
        assert!(state.update(Event::FailedToChangeHostFolder(Some("denied".to_owned()))));
        let notice = state.notices.get(&Topic::Projects).unwrap();
        assert!(notice.contains("denied"), "{notice}");
    }
}
