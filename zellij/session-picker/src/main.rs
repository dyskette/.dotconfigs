//! Session picker: a Zellij plugin that will list the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and open or switch
//! to the one picked.
//!
//! For now it draws a fixed list in its final layout (`view`), and closes on
//! Esc.

mod entry;
mod view;

use std::collections::BTreeMap;

use zellij_tile::prelude::*;

use entry::Entry;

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
        if let Event::Key(key) = event {
            if is_close_key(&key) {
                close_self();
            }
        }
        false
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

        // The rows between the prompt and the header; the rest are cut off
        // until the list scrolls.
        let list_rows = rows.saturating_sub(2);
        for (row, entry) in self.entries.iter().take(list_rows).enumerate() {
            let line = view::entry_line(entry, row == self.current);
            print_text_with_coordinates(line, 0, row + 1, Some(cols), None);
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
