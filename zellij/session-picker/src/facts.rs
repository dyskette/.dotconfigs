//! What Zellij knows about each session beyond `SessionInfo`: its folder
//! and when it was last used, from Zellij's session index
//! (`get_session_suggestions`, the ReadApplicationState permission).
//!
//! The folder is where the session started, then the folder of its focused
//! pane whenever that changes: a shell that `cd`s moves it. Zellij lists
//! every other session, exited ones too; the one asking comes apart, as the
//! folder the suggestions are for.

use std::collections::HashMap;
use std::path::Path;

use zellij_tile::prelude::SessionSuggestions;

use crate::projects::display_path;

/// How many sessions to ask for (what Zellij hands a ranking script).
pub const LIMIT: usize = 100;

/// One session's facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The session's folder, as the list shows folders (`~/...` inside the
    /// home folder), when Zellij knows it.
    pub folder: Option<String>,
    /// Seconds since the session was last used.
    pub last_used_secs_ago: u64,
    /// Whether it is running; an exited one can be resurrected.
    pub running: bool,
}

/// Facts by session name, from Zellij's suggestions; `here` names the
/// session asking, whose folder comes apart from the others'.
pub fn from_suggestions(
    suggestions: &SessionSuggestions,
    here: Option<&str>,
    home: Option<&Path>,
) -> HashMap<String, Facts> {
    let here = here.map(|name| {
        let facts = Facts {
            folder: suggestions
                .folder
                .as_deref()
                .map(|folder| display_path(folder, home)),
            last_used_secs_ago: 0,
            running: true,
        };
        (name.to_owned(), facts)
    });
    suggestions
        .suggestions
        .iter()
        .map(|suggestion| {
            let facts = Facts {
                folder: suggestion
                    .folder
                    .as_deref()
                    .map(|folder| display_path(folder, home)),
                last_used_secs_ago: suggestion.last_used_secs_ago,
                running: suggestion.is_running,
            };
            (suggestion.name.clone(), facts)
        })
        .chain(here)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zellij_tile::prelude::SessionSuggestion;

    fn suggestion(
        name: &str,
        folder: Option<&str>,
        last_used: u64,
        running: bool,
    ) -> SessionSuggestion {
        SessionSuggestion {
            name: name.to_owned(),
            folder: folder.map(str::to_owned),
            last_used_secs_ago: last_used,
            is_running: running,
            ..SessionSuggestion::default()
        }
    }

    #[test]
    fn folders_are_shown_as_the_list_shows_them() {
        let home = Path::new("C:\\Users\\eddyca");
        let suggestions = SessionSuggestions {
            folder: Some("C:\\Users\\eddyca\\.dotconfigs/".to_owned()),
            suggestions: vec![
                suggestion("web", Some("C:\\Users\\eddyca\\Projects\\web/"), 5, true),
                suggestion("ide", Some("C:\\s\\ide/"), 60, false),
                suggestion("new", None, 0, true),
            ],
            ..SessionSuggestions::default()
        };
        let facts = from_suggestions(&suggestions, Some("here"), Some(home));
        assert_eq!(facts["here"].folder.as_deref(), Some("~/.dotconfigs"));
        assert_eq!(facts["web"].folder.as_deref(), Some("~/Projects/web"));
        assert_eq!(facts["web"].last_used_secs_ago, 5);
        assert!(facts["web"].running);
        assert_eq!(facts["ide"].folder.as_deref(), Some("C:\\s\\ide"));
        assert!(!facts["ide"].running);
        assert_eq!(facts["new"].folder, None);
    }
}
