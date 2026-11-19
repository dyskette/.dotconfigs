//! The declared projects of `zellij/projects.jsonc` (format:
//! `zellij/projects.schema.json`).
//!
//! The plugin sees the disk only through `/host`, which it points at the
//! home folder (`main.rs`), so every `~` path is `/host/...` to it. That is
//! also how it tells which folders exist: paths outside the home folder
//! cannot be checked, and are listed as written.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::entry::{Entry, Source};

/// The projects file, as a `~` path (the dotfiles live in ~/.dotconfigs on
/// every machine).
pub const FILE: &str = "~/.dotconfigs/zellij/projects.jsonc";

/// Where the home folder is mounted in the plugin's sandbox.
const HOST: &str = "/host";

/// The projects file. Only `projects` is read for now; `roots` and `zoxide`
/// are left for later, so the top level accepts any key.
#[derive(Debug, Deserialize)]
struct ProjectsFile {
    #[serde(default)]
    projects: Vec<Project>,
}

/// One declared project. Unknown fields are an error, as in the schema, so
/// a misspelled `name` does not go unnoticed.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    path: String,
    name: Option<String>,
}

/// The home folder, from the environment Zellij passes to its plugins.
pub fn home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|var| std::env::var_os(var).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
}

/// Where `path` is inside the plugin's sandbox, when it is a `~` path.
pub fn in_host(path: &str) -> Option<PathBuf> {
    let rest = path.strip_prefix('~')?;
    if !(rest.is_empty() || rest.starts_with(['/', '\\'])) {
        return None; // ~user, which is not the home folder
    }
    let relative = rest.trim_start_matches(['/', '\\']).replace('\\', "/");
    Some(Path::new(HOST).join(relative))
}

/// The declared projects of `text` (the projects file) as list entries, in
/// the file's order. `exists` tells whether a folder is there; a `~` folder
/// that is not is skipped, as the file promises (one file serves several
/// machines). Errors carry the line and column.
pub fn parse(text: &str, exists: impl Fn(&Path) -> bool) -> Result<Vec<Entry>, String> {
    let file: Option<ProjectsFile> =
        jsonc_parser::parse_to_serde_value(text, &Default::default()).map_err(|e| e.to_string())?;
    let projects = file.map(|file| file.projects).unwrap_or_default();
    Ok(projects
        .into_iter()
        .filter(|project| in_host(&project.path).is_none_or(|at| exists(&at)))
        .map(|project| Entry {
            source: Source::Project,
            label: project.name.unwrap_or_else(|| folder_name(&project.path)),
            path: project.path,
            here: false,
        })
        .collect())
}

/// The last part of `path`, ignoring trailing separators.
fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if name.is_empty() { path } else { name }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_exist(_: &Path) -> bool {
        true
    }

    fn labels_and_paths(entries: &[Entry]) -> Vec<(&str, &str)> {
        entries
            .iter()
            .map(|e| (e.label.as_str(), e.path.as_str()))
            .collect()
    }

    #[test]
    fn projects_are_listed_in_order_with_their_names() {
        let text = r#"{
            // comments are allowed
            "$schema": "./projects.schema.json",
            "projects": [
                { "path": "~/.dotconfigs", "name": "dotconfigs" },
                { "path": "~/Projects/api" }
            ],
            "roots": [{ "path": "~/Projects" }],
            "zoxide": { "limit": 30 }
        }"#;
        let entries = parse(text, all_exist).unwrap();
        assert_eq!(
            labels_and_paths(&entries),
            [("dotconfigs", "~/.dotconfigs"), ("api", "~/Projects/api")]
        );
        assert!(entries
            .iter()
            .all(|e| e.source == Source::Project && !e.here));
    }

    #[test]
    fn a_missing_home_folder_is_skipped() {
        let text = r#"{ "projects": [{ "path": "~/here" }, { "path": "~/gone" }] }"#;
        let entries = parse(text, |at| at == Path::new("/host/here")).unwrap();
        assert_eq!(labels_and_paths(&entries), [("here", "~/here")]);
    }

    #[test]
    fn a_folder_outside_the_home_folder_is_listed_unchecked() {
        let text = r#"{ "projects": [{ "path": "D:\\work\\app" }] }"#;
        let entries = parse(text, |_| false).unwrap();
        assert_eq!(labels_and_paths(&entries), [("app", "D:\\work\\app")]);
    }

    #[test]
    fn an_empty_or_projectless_file_lists_nothing() {
        assert!(parse("{}", all_exist).unwrap().is_empty());
        assert!(parse("", all_exist).unwrap().is_empty());
        assert!(parse(r#"{ "projects": [] }"#, all_exist)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_misspelled_field_is_an_error_with_its_place() {
        let error = parse(
            r#"{ "projects": [{ "path": "~/a", "nmae": "x" }] }"#,
            all_exist,
        )
        .unwrap_err();
        assert!(error.contains("nmae"), "{error}");
        assert!(error.contains("line 1"), "{error}");
    }

    #[test]
    fn broken_json_is_an_error() {
        assert!(parse(r#"{ "projects": [ "#, all_exist).is_err());
    }

    #[test]
    fn home_paths_map_into_the_sandbox() {
        assert_eq!(
            in_host("~/.dotconfigs"),
            Some(PathBuf::from("/host/.dotconfigs"))
        );
        assert_eq!(
            in_host("~\\source\\repos"),
            Some(PathBuf::from("/host/source/repos"))
        );
        assert_eq!(in_host("~"), Some(PathBuf::from("/host")));
        assert_eq!(in_host("~bob/x"), None);
        assert_eq!(in_host("/etc"), None);
        assert_eq!(in_host("C:\\x"), None);
    }

    #[test]
    fn the_folder_name_is_the_last_part_of_the_path() {
        assert_eq!(folder_name("~/Projects/api"), "api");
        assert_eq!(folder_name("~/Projects/api/"), "api");
        assert_eq!(folder_name("C:\\work\\app"), "app");
        assert_eq!(folder_name("~"), "~");
    }
}
