//! A folder's session name, worked out from the folder alone, so anything
//! can name the same session without asking Zellij or the picker: the
//! picker's Enter, and the `zj` of pwsh (powershell/Microsoft.PowerShell_profile.ps1)
//! and bash (bash/bashrc.d/zellij.sh), which repeat this rule and must be
//! kept in step with it.
//!
//! - A project of projects.jsonc: its declared name, or its folder's name
//!   (the entry's label already).
//! - Any other folder: `name-parent-hash`: the folder's name, its parent
//!   folder's name, each made session-safe, and the first 4 hex digits of
//!   the FNV-1a hash (32 bits) of its path in `~` form, lower case, with
//!   `/` separators and no trailing one. `~/Projects/web` is
//!   `web-Projects-xxxx` on every machine with that folder.

use crate::projects::{comparable, folder_name};

/// The session name of the folder `path` (as the list shows it: `~/...`
/// inside the home folder). `home_name` is the home folder's own name, the
/// parent's name for a folder right inside it.
pub fn folder_session(path: &str, home_name: Option<&str>) -> String {
    let name = session_name(&folder_name(path));
    let parent = parent_name(path, home_name);
    format!("{name}-{parent}-{}", short_hash(path))
}

/// `label` as a session name: `.`, `:` and spaces become `_`, as tmux's
/// picker made them, and so do `/` and `\`, which Zellij does not allow.
pub fn session_name(label: &str) -> String {
    label
        .chars()
        .map(|c| match c {
            '.' | ':' | ' ' | '/' | '\\' => '_',
            c => c,
        })
        .collect()
}

/// The session-safe name of `path`'s parent folder: the home folder's for
/// `~/x` (`home` when that is unknown), `root` for a top folder (`/x`), the
/// drive for one right in a drive (`C` for `C:\x`).
fn parent_name(path: &str, home_name: Option<&str>) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let parent = trimmed
        .rsplit_once(['/', '\\'])
        .map_or("", |(parent, _)| parent);
    let name = match parent {
        "~" => home_name.unwrap_or("home").to_owned(),
        parent => folder_name(parent),
    };
    let name = session_name(&name);
    match name.trim_matches('_') {
        "" => "root".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

/// The first 4 hex digits of the FNV-1a hash of `path` in compared form.
fn short_hash(path: &str) -> String {
    let hash = comparable(path)
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    format!("{hash:08x}")[..4].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_fnv1a_of_the_compared_path() {
        // FNV-1a 32 of "a" is e40c292c; of "" is the offset basis.
        assert_eq!(short_hash("a"), "e40c");
        assert_eq!(short_hash(""), "811c");
        // Case, separators and a trailing one do not change it.
        assert_eq!(
            short_hash("~/Projects/web/"),
            short_hash("~\\projects\\web")
        );
    }

    #[test]
    fn a_folder_is_named_by_name_parent_and_hash() {
        let web = folder_session("~/Projects/web", Some("eddyca"));
        assert_eq!(
            web,
            format!("web-Projects-{}", short_hash("~/projects/web"))
        );
        let other = folder_session("~/source/repos/web", Some("eddyca"));
        assert!(other.starts_with("web-repos-"), "{other}");
        assert_ne!(web[web.len() - 4..], other[other.len() - 4..]);
    }

    #[test]
    fn parents_at_the_top_have_names_too() {
        let name = |path: &str| {
            let full = folder_session(path, Some("eddyca"));
            full[..full.len() - 5].to_owned()
        };
        assert_eq!(name("~/notes"), "notes-eddyca");
        assert_eq!(
            folder_session("~/notes", None)[..10].to_owned(),
            "notes-home"
        );
        assert_eq!(name("C:\\s\\ide"), "ide-s");
        assert_eq!(name("C:\\ide"), "ide-C");
        assert_eq!(name("/opt"), "opt-root");
        assert_eq!(name("~/Projects/Asp.Net Core"), "Asp_Net_Core-Projects");
    }

    /// Names pwsh's Get-ZellijSessionName gives for the same folders: the two
    /// must agree, or prefix s and zj open different sessions.
    #[test]
    fn names_match_pwshs_zj() {
        let home = Some("eddyca");
        let cases = [
            ("~/Projects/web", "web-Projects-0897"),
            ("~/source/repos/web", "web-repos-b221"),
            ("~/Projects/certs", "certs-Projects-1d7c"),
            ("~/notes", "notes-eddyca-7e4a"),
            ("C:\\s\\ide", "ide-s-74b1"),
            ("C:\\ide", "ide-C-4f87"),
            ("~/Projects/Asp.Net Core/", "Asp_Net_Core-Projects-a1aa"),
        ];
        for (path, name) in cases {
            assert_eq!(folder_session(path, home), name, "{path}");
        }
    }

    #[test]
    fn session_names_are_made_safe() {
        assert_eq!(session_name("a:b/c\\d e.f"), "a_b_c_d_e_f");
    }
}
