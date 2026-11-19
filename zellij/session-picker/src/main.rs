//! Session picker: a Zellij plugin that will list the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and open or switch
//! to the one picked.
//!
//! For now it lists the real open sessions followed by fixed folders, moves
//! the pointer with fzf's keys (`selection`), and closes on Esc.
//!
//! The sessions need the ReadApplicationState permission. Once it is
//! granted the picker asks for the list (`get_session_list`): Zellij only
//! scans for other sessions when asked, so the `SessionUpdate` events it sends
//! on its own hold the current session alone until then.

mod entry;
mod selection;
mod view;

use std::collections::BTreeMap;

use zellij_tile::prelude::*;

use entry::Entry;
use selection::Move;

/// Shown in place of the sessions when the permission is denied. Zellij
/// remembers the answer, so the way back is through its plugin manager.
const DENIED: &str = "Sessions hidden: the picker may not read Zellij's state";

struct State {
    /// What the list shows: the open sessions, then the folders.
    entries: Vec<Entry>,
    /// The folders, kept to rebuild the list when the sessions change.
    folders: Vec<Entry>,
    /// The row the pointer is on.
    current: usize,
    /// Why the sessions are missing, shown above the list: the permission
    /// was denied, or the list could not be read.
    notice: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        let folders = entry::sample_folders();
        State {
            entries: folders.clone(),
            folders,
            current: 0,
            notice: None,
        }
    }
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {
        request_permission(&[PermissionType::ReadApplicationState]);
        subscribe(&[
            EventType::Key,
            EventType::SessionUpdate,
            EventType::PermissionRequestResult,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => self.handle_key(&key),
            Event::SessionUpdate(sessions, _resurrectable) => {
                self.show_sessions(&sessions);
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Granted) => {
                self.notice = None;
                self.read_sessions();
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Denied) => {
                self.notice = Some(DENIED.to_owned());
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

        // The rows between the prompt and the header, after the notice if
        // there is one, scrolled so the pointer's row is one of them.
        let mut first_row = 1;
        if let Some(notice) = self.notice.as_deref().filter(|_| rows > 2) {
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
            Ok(snapshot) => self.show_sessions(&snapshot.live_sessions),
            Err(error) => self.notice = Some(format!("Sessions could not be read: {error}")),
        }
    }

    /// Rebuilds the list with `sessions` before the folders, keeping the
    /// pointer on the entry it was on.
    fn show_sessions(&mut self, sessions: &[SessionInfo]) {
        let mut entries = entry::sessions(sessions);
        entries.extend(self.folders.iter().cloned());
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
    fn before_any_session_update_only_the_folders_are_listed() {
        assert_eq!(labels(&State::default()), ["dotconfigs", "web", "notes"]);
    }

    #[test]
    fn sessions_come_before_the_folders() {
        let mut state = State::default();
        let update = Event::SessionUpdate(
            vec![session("api", 1, false), session("here", 2, true)],
            vec![],
        );
        assert!(state.update(update));
        assert_eq!(
            labels(&state),
            ["api", "here", "dotconfigs", "web", "notes"]
        );
    }

    #[test]
    fn the_pointer_stays_on_its_entry_across_updates() {
        let mut state = State::default();
        state.update(Event::SessionUpdate(vec![session("a", 1, false)], vec![]));
        state.current = 2; // "web"
        state.update(Event::SessionUpdate(
            vec![session("a", 1, false), session("b", 2, false)],
            vec![],
        ));
        assert_eq!(state.entries[state.current].label, "web");
    }

    // A granted permission reads the sessions from Zellij, which only a
    // running Zellij can answer: that path is checked inside Zellij.
    #[test]
    fn a_denied_permission_is_shown_above_the_list() {
        let mut state = State::default();
        assert!(state.update(Event::PermissionRequestResult(PermissionStatus::Denied)));
        assert_eq!(state.notice.as_deref(), Some(DENIED));
        assert_eq!(labels(&state), ["dotconfigs", "web", "notes"]);
    }
}
