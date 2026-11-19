//! Moving the pointer through the list, with fzf's keys and fzf/fzfrc's
//! `--cycle`: past either end it wraps around.

use std::ops::Range;

use zellij_tile::prelude::{BareKey, KeyModifier, KeyWithModifier};

/// Which way a key moves the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
}

impl Move {
    /// The move `key` asks for, as fzf binds it by default: Up, Ctrl-k and
    /// Ctrl-p go up; Down, Ctrl-j and Ctrl-n go down.
    pub fn from_key(key: &KeyWithModifier) -> Option<Move> {
        let ctrl = key.key_modifiers.len() == 1 && key.key_modifiers.contains(&KeyModifier::Ctrl);
        let plain = key.key_modifiers.is_empty();
        match key.bare_key {
            BareKey::Up if plain => Some(Move::Up),
            BareKey::Down if plain => Some(Move::Down),
            BareKey::Char('k' | 'p') if ctrl => Some(Move::Up),
            BareKey::Char('j' | 'n') if ctrl => Some(Move::Down),
            _ => None,
        }
    }
}

/// The row the pointer lands on, moving `direction` from `current` in a list
/// of `total` rows, wrapping around at both ends. An empty list keeps it at 0.
pub fn moved(current: usize, total: usize, direction: Move) -> usize {
    if total == 0 {
        return 0;
    }
    match direction {
        Move::Up => (current + total - 1) % total,
        Move::Down => (current + 1) % total,
    }
}

/// The rows to draw in `height` lines so `current` is one of them: from the
/// top while it fits, then scrolled just enough to show it at the bottom.
pub fn visible(current: usize, total: usize, height: usize) -> Range<usize> {
    if height == 0 {
        return 0..0;
    }
    let first = (current + 1).saturating_sub(height);
    first..total.min(first + height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctrl(c: char) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(c)).with_ctrl_modifier()
    }

    #[test]
    fn fzfs_keys_move_the_pointer() {
        let up = [KeyWithModifier::new(BareKey::Up), ctrl('k'), ctrl('p')];
        let down = [KeyWithModifier::new(BareKey::Down), ctrl('j'), ctrl('n')];
        assert!(up.iter().all(|key| Move::from_key(key) == Some(Move::Up)));
        assert!(down
            .iter()
            .all(|key| Move::from_key(key) == Some(Move::Down)));
    }

    #[test]
    fn other_keys_do_not_move_it() {
        let keys = [
            KeyWithModifier::new(BareKey::Char('j')),
            KeyWithModifier::new(BareKey::Char('k')),
            KeyWithModifier::new(BareKey::Up).with_alt_modifier(),
            ctrl('x'),
            KeyWithModifier::new(BareKey::Esc),
        ];
        assert!(keys.iter().all(|key| Move::from_key(key).is_none()));
    }

    #[test]
    fn moving_steps_one_row() {
        assert_eq!(moved(1, 5, Move::Down), 2);
        assert_eq!(moved(1, 5, Move::Up), 0);
    }

    #[test]
    fn moving_past_either_end_wraps_around() {
        assert_eq!(moved(4, 5, Move::Down), 0);
        assert_eq!(moved(0, 5, Move::Up), 4);
    }

    #[test]
    fn an_empty_list_keeps_the_pointer_at_the_top() {
        assert_eq!(moved(0, 0, Move::Down), 0);
        assert_eq!(moved(0, 0, Move::Up), 0);
    }

    #[test]
    fn the_list_shows_from_the_top_while_the_pointer_fits() {
        assert_eq!(visible(0, 10, 4), 0..4);
        assert_eq!(visible(3, 10, 4), 0..4);
    }

    #[test]
    fn the_list_scrolls_to_keep_the_pointer_visible() {
        assert_eq!(visible(4, 10, 4), 1..5);
        assert_eq!(visible(9, 10, 4), 6..10);
    }

    #[test]
    fn a_list_shorter_than_the_space_shows_whole() {
        assert_eq!(visible(2, 3, 10), 0..3);
        assert_eq!(visible(0, 0, 10), 0..0);
        assert_eq!(visible(0, 5, 0), 0..0);
    }
}
