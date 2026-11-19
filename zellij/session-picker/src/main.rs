//! Session picker: a Zellij plugin that will list the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and open or switch
//! to the one picked.
//!
//! For now it draws a fixed list in its final layout (`view`), moves the
//! pointer through it with fzf's keys (`selection`), and closes on Esc.

mod entry;
mod selection;
mod view;

use std::collections::BTreeMap;

use zellij_tile::prelude::*;

use entry::Entry;
use selection::Move;

struct State {
    entries: Vec<Entry>,
    /// The row the pointer is on.
    current: usize,
}

impl Default for State {
    fn default() -> Self {
        State {
            entries: entry::sample(),
            current: 0,
        }
    }
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {
        subscribe(&[EventType::Key]);
    }

    fn update(&mut self, event: Event) -> bool {
        let Event::Key(key) = event else {
            return false;
        };
        if is_close_key(&key) {
            close_self();
            return false;
        }
        match Move::from_key(&key) {
            Some(direction) => {
                self.current = selection::moved(self.current, self.entries.len(), direction);
                true
            }
            None => false,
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

        // The rows between the prompt and the header, scrolled so the
        // pointer's row is one of them.
        let list_rows = rows.saturating_sub(2);
        let shown = selection::visible(self.current, total, list_rows);
        for (line_number, index) in shown.enumerate() {
            let line = view::entry_line(&self.entries[index], index == self.current);
            print_text_with_coordinates(line, 0, line_number + 1, Some(cols), None);
        }

        if rows >= 2 {
            print_text_with_coordinates(view::header_line(), 0, rows - 1, Some(cols), None);
        }
    }
}

/// Whether `key` closes the picker.
fn is_close_key(key: &KeyWithModifier) -> bool {
    key.bare_key == BareKey::Esc && key.key_modifiers.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
