//! What the picker lists: open sessions and folders, each from a source.

/// Where an entry comes from, which decides its marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// An open session.
    Open,
    /// A folder declared as a project in projects.jsonc.
    Project,
    /// A folder inside one of projects.jsonc's roots.
    Root,
    /// One of zoxide's most frecent folders.
    Zoxide,
}

impl Source {
    /// The marker shown before the entry, as in tmux's picker.
    pub fn marker(self) -> char {
        match self {
            Source::Open => '●',
            Source::Project => '★',
            Source::Root => '▸',
            Source::Zoxide => 'z',
        }
    }
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub source: Source,
    /// The session name, or the folder's name.
    pub label: String,
    /// The folder, ~ for the home folder.
    pub path: String,
    /// Whether this is the session the picker was opened from.
    pub here: bool,
}

impl Entry {
    fn new(source: Source, label: &str, path: &str) -> Self {
        Entry {
            source,
            label: label.to_owned(),
            path: path.to_owned(),
            here: false,
        }
    }
}

/// A fixed list, until the real sources are read: one entry of each kind.
pub fn sample() -> Vec<Entry> {
    vec![
        Entry {
            here: true,
            ..Entry::new(Source::Open, "dotconfigs", "~/.dotconfigs")
        },
        Entry::new(Source::Open, "api", "~/Projects/api"),
        Entry::new(Source::Project, "dotconfigs", "~/.dotconfigs"),
        Entry::new(Source::Root, "web", "~/Projects/web"),
        Entry::new(Source::Zoxide, "notes", "~/notes"),
    ]
}
