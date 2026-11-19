//! zoxide's most frecent folders (z), listed after projects.jsonc's, as
//! tmux's picker lists them.
//!
//! The plugin runs `zoxide query -l` through Zellij (`run_command`, the
//! RunCommands permission): zoxide keeps its database in its own format, and
//! asking it is the stable way in. The output is most frecent first, and
//! leaves out folders that are gone.

use std::collections::HashSet;
use std::path::Path;

use crate::entry::{Entry, Source};
use crate::projects::{comparable, folder_name};

/// The command, as Zellij runs it (on the PATH of whoever started Zellij).
pub const COMMAND: [&str; 3] = ["zoxide", "query", "-l"];

/// How many folders to list when projects.jsonc does not say (its schema's
/// default).
pub const DEFAULT_LIMIT: usize = 30;

/// zoxide's folders in `output` (`zoxide query -l`), as entries, most
/// frecent first, at most `limit` of them. Paths inside `home` are shown as
/// `~/...`, as projects.jsonc writes them.
///
/// Left out, as tmux's picker leaves them out: the home folder, and every
/// folder in `listed` (paths in `projects::comparable` form): the projects,
/// the roots' folders and the roots themselves. The limit counts what is
/// listed, not what is left out.
pub fn folders(
    output: &str,
    home: Option<&Path>,
    listed: &HashSet<String>,
    limit: usize,
) -> Vec<Entry> {
    let mut seen = listed.clone();
    seen.insert(comparable("~"));
    output
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty())
        .map(|line| {
            home.and_then(|home| from_home(line, home))
                .unwrap_or_else(|| line.to_owned())
        })
        .filter(|path| seen.insert(comparable(path)))
        .take(limit)
        .map(|path| Entry {
            source: Source::Zoxide,
            label: folder_name(&path),
            path,
            here: false,
        })
        .collect()
}

/// `path` as a `~` path, when it is `home` or inside it. Compared ignoring
/// ASCII case and separators, as Windows compares paths.
fn from_home(path: &str, home: &Path) -> Option<String> {
    let path = path.replace('\\', "/");
    let home = home.to_string_lossy().replace('\\', "/");
    let home = home.trim_end_matches('/');
    let rest = path.get(home.len()..)?;
    let same_start = path.get(..home.len())?.eq_ignore_ascii_case(home);
    (same_start && (rest.is_empty() || rest.starts_with('/'))).then(|| format!("~{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS_HOME: &str = "C:\\Users\\eddyca";

    fn listed(paths: &[&str]) -> HashSet<String> {
        paths.iter().map(|path| comparable(path)).collect()
    }

    fn shown(entries: &[Entry]) -> Vec<(&str, &str)> {
        entries
            .iter()
            .map(|e| (e.label.as_str(), e.path.as_str()))
            .collect()
    }

    #[test]
    fn folders_keep_zoxides_order_and_get_the_zoxide_marker() {
        let output = "C:\\s\\ide\r\nC:\\Users\\eddyca\\notes\r\nC:\\s\r\n";
        let entries = folders(output, Some(Path::new(WINDOWS_HOME)), &listed(&[]), 30);
        assert_eq!(
            shown(&entries),
            [("ide", "C:\\s\\ide"), ("notes", "~/notes"), ("s", "C:\\s")]
        );
        assert!(entries
            .iter()
            .all(|e| e.source == Source::Zoxide && e.source.marker() == 'z'));
    }

    #[test]
    fn the_home_folder_and_listed_folders_are_left_out() {
        let output = "C:\\Users\\eddyca\nC:\\Users\\eddyca\\Projects\nC:\\Users\\EDDYCA\\.dotconfigs\nC:\\Users\\eddyca\\Projects\\web\nC:\\s\n";
        let already = listed(&["~/.dotconfigs", "~/Projects", "~/Projects/web"]);
        let entries = folders(output, Some(Path::new(WINDOWS_HOME)), &already, 30);
        assert_eq!(shown(&entries), [("s", "C:\\s")]);
    }

    #[test]
    fn the_limit_counts_only_what_is_listed() {
        let output = "/home/me/a\n/home/me/listed\n/home/me/b\n/home/me/c\n";
        let entries = folders(
            output,
            Some(Path::new("/home/me")),
            &listed(&["~/listed"]),
            2,
        );
        assert_eq!(shown(&entries), [("a", "~/a"), ("b", "~/b")]);
    }

    #[test]
    fn a_limit_of_zero_or_no_output_lists_nothing() {
        assert!(folders("/home/me/a\n", Some(Path::new("/home/me")), &listed(&[]), 0).is_empty());
        assert!(folders("", Some(Path::new("/home/me")), &listed(&[]), 30).is_empty());
    }

    #[test]
    fn a_folder_zoxide_lists_twice_is_listed_once() {
        let output = "C:\\s\\ide\nc:\\S\\IDE\\\n";
        let entries = folders(output, None, &listed(&[]), 30);
        assert_eq!(shown(&entries), [("ide", "C:\\s\\ide")]);
    }

    #[test]
    fn paths_inside_home_become_tilde_paths() {
        let home = Path::new(WINDOWS_HOME);
        assert_eq!(
            from_home("C:\\Users\\eddyca\\Projects\\x", home).as_deref(),
            Some("~/Projects/x")
        );
        assert_eq!(from_home("c:\\users\\EDDYCA", home).as_deref(), Some("~"));
        assert_eq!(from_home("C:\\Users\\eddycabc", home), None);
        assert_eq!(from_home("C:\\s", home), None);
        assert_eq!(
            from_home("/home/me/x", Path::new("/home/me/")).as_deref(),
            Some("~/x")
        );
    }
}
