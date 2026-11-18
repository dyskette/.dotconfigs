//! Session picker: a Zellij plugin that will list the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and open or switch
//! to the one picked.
//!
//! For now an empty plugin: it opens, shows its name, and closes on Esc.

use std::collections::BTreeMap;

use zellij_tile::prelude::*;

#[derive(Default)]
struct State;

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

    fn render(&mut self, _rows: usize, _cols: usize) {
        println!("session picker");
        println!();
        println!("Esc to close");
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
        assert!(!is_close_key(&KeyWithModifier::new(BareKey::Esc).with_ctrl_modifier()));
    }
}
