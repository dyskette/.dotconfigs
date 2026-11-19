//! The folders of `zellij/projects.jsonc` (format:
//! `zellij/projects.schema.json`): the declared projects (★), then the
//! folders inside each root (▸), as tmux's picker lists them.
//!
//! The plugin sees the disk only through `/host`, which it points at the
//! home folder (`main.rs`), so every `~` path is `/host/...` to it. That is
//! also how it tells which folders exist and what is inside a root: a
//! project outside the home folder is listed as written, unchecked, and a
//! root outside it cannot be listed at all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::entry::{Entry, Source};

/// The projects file, as a `~` path (the dotfiles live in ~/.dotconfigs on
/// every machine).
pub const FILE: &str = "~/.dotconfigs/zellij/projects.jsonc";

/// Where the home folder is mounted in the plugin's sandbox.
const HOST: &str = "/host";

/// The projects file. Unknown keys are an error at every level, as in the
/// schema, so a misspelled `roots` or `name` does not go unnoticed.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectsFile {
    /// For editors; not read.
    #[serde(rename = "$schema")]
    _schema: Option<String>,
    #[serde(default)]
    projects: Vec<Project>,
    #[serde(default)]
    roots: Vec<Root>,
    #[serde(default)]
    zoxide: Zoxide,
}

/// How many of zoxide's folders to list (`zoxide.rs`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zoxide {
    #[serde(default = "Zoxide::default_limit")]
    limit: usize,
}

impl Zoxide {
    fn default_limit() -> usize {
        crate::zoxide::DEFAULT_LIMIT
    }
}

impl Default for Zoxide {
    fn default() -> Self {
        Zoxide {
            limit: Zoxide::default_limit(),
        }
    }
}

/// One declared project. Unknown fields are an error, as in the schema, so
/// a misspelled `name` does not go unnoticed.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    path: String,
    name: Option<String>,
}

/// A folder whose subfolders are listed, `depth` levels down.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Root {
    path: String,
    #[serde(default = "Root::default_depth")]
    depth: usize,
}

impl Root {
    fn default_depth() -> usize {
        1
    }
}

/// What the picker needs from the disk; `Host` in the plugin, a fake in the
/// tests.
pub trait Disk {
    /// Whether the folder `at` (a sandbox path) exists.
    fn exists(&self, at: &Path) -> bool;
    /// The names of the folders directly inside `at`: hidden ones (a leading
    /// dot) left out, as fd leaves them out for tmux's picker. Empty when
    /// `at` cannot be read.
    fn subfolders(&self, at: &Path) -> Vec<String>;
}

/// The real disk, through the plugin's sandbox.
pub struct Host;

impl Disk for Host {
    fn exists(&self, at: &Path) -> bool {
        at.is_dir()
    }

    fn subfolders(&self, at: &Path) -> Vec<String> {
        let Ok(children) = std::fs::read_dir(at) else {
            return Vec::new();
        };
        children
            .flatten()
            // Not followed through links, as fd does not follow them.
            .filter(|child| child.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|child| child.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect()
    }
}

/// The folders of the projects file, and what could not be listed.
#[derive(Debug)]
pub struct Folders {
    /// The projects, then each root's folders, without repeats.
    pub entries: Vec<Entry>,
    /// The roots outside the home folder, which the sandbox cannot reach.
    pub unreachable_roots: Vec<String>,
    /// Every folder zoxide's list must leave out, in `comparable` form: the
    /// entries' folders and the roots themselves.
    pub listed: HashSet<String>,
    /// How many of zoxide's folders to list.
    pub zoxide_limit: usize,
}

impl Default for Folders {
    fn default() -> Self {
        Folders {
            entries: Vec::new(),
            unreachable_roots: Vec::new(),
            listed: HashSet::new(),
            zoxide_limit: crate::zoxide::DEFAULT_LIMIT,
        }
    }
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

/// The folders `text` (the projects file) lists, as entries:
///
/// - the declared projects, in the file's order; a `~` folder that is not on
///   this machine is skipped, as the file promises (one file serves several
///   machines)
/// - then, root by root, the folders inside each root down to its depth,
///   sorted by path, ignoring case (tmux's picker sorts with `sort -f`);
///   missing roots are skipped
///
/// A folder is listed once, under the first source that has it: a declared
/// project inside a root stays a project. Folders compare ignoring case and
/// separators.
///
/// Errors (broken JSON, a misspelled field, a depth below 1) carry the line
/// and column where there is one.
pub fn read(text: &str, disk: &impl Disk) -> Result<Folders, String> {
    // An empty file parses to None.
    let file =
        jsonc_parser::parse_to_serde_value::<Option<ProjectsFile>>(text, &Default::default())
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
    if let Some(root) = file.roots.iter().find(|root| root.depth == 0) {
        return Err(format!("root {}: depth must be 1 or more", root.path));
    }

    let mut folders = Folders {
        zoxide_limit: file.zoxide.limit,
        ..Folders::default()
    };
    let add = |entry: Entry, folders: &mut Folders| {
        if folders.listed.insert(comparable(&entry.path)) {
            folders.entries.push(entry);
        }
    };

    for project in file.projects {
        if in_host(&project.path).is_some_and(|at| !disk.exists(&at)) {
            continue;
        }
        let entry = Entry {
            source: Source::Project,
            label: project.name.unwrap_or_else(|| folder_name(&project.path)),
            path: project.path,
            here: false,
        };
        add(entry, &mut folders);
    }

    // The roots themselves are not entries, but zoxide must not list them.
    let roots: Vec<String> = file
        .roots
        .iter()
        .map(|root| comparable(&root.path))
        .collect();

    for root in file.roots {
        let Some(at) = in_host(&root.path) else {
            folders.unreachable_roots.push(root.path);
            continue;
        };
        let base = root.path.trim_end_matches(['/', '\\']);
        let mut relatives = inside(disk, &at, root.depth);
        relatives.sort_by_key(|relative| relative.to_lowercase());
        for relative in relatives {
            let entry = Entry {
                source: Source::Root,
                label: folder_name(&relative),
                path: format!("{base}/{relative}"),
                here: false,
            };
            add(entry, &mut folders);
        }
    }
    folders.listed.extend(roots);
    Ok(folders)
}

/// The folders inside `at`, `depth` levels down, as paths relative to it
/// (`a`, `a/b`). An unreadable or missing folder has none.
fn inside(disk: &impl Disk, at: &Path, depth: usize) -> Vec<String> {
    let mut found = Vec::new();
    let mut level = vec![String::new()];
    for _ in 0..depth {
        let mut next = Vec::new();
        for relative in &level {
            for name in disk.subfolders(&at.join(relative)) {
                let child = if relative.is_empty() {
                    name
                } else {
                    format!("{relative}/{name}")
                };
                next.push(child);
            }
        }
        found.extend(next.iter().cloned());
        level = next;
    }
    found
}

/// `path` in the form folders compare in: `/` separators, no trailing one,
/// lower case. Ignoring case is right on Windows and macOS; on Linux it would
/// only merge two folders that differ in nothing but case.
pub fn comparable(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Whether folder `path` is folder `base` or inside it (both in any form;
/// compared as `comparable`).
pub fn within(path: &str, base: &str) -> bool {
    let (path, base) = (comparable(path), comparable(base));
    path == base || path.starts_with(&format!("{base}/"))
}

/// An absolute `path` as the list shows folders: a `~` path when it is the
/// home folder or inside it (compared ignoring ASCII case and separators, as
/// Windows compares paths), otherwise as given; without a trailing separator
/// either way, except for a root (`/`, `C:\`).
pub fn display_path(path: &str, home: Option<&Path>) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let trimmed = if trimmed.is_empty() || trimmed.ends_with(':') {
        path
    } else {
        trimmed
    };
    home.and_then(|home| from_home(trimmed, home))
        .unwrap_or_else(|| trimmed.to_owned())
}

/// `path` as a `~` path, when it is `home` or inside it.
fn from_home(path: &str, home: &Path) -> Option<String> {
    let path = path.replace('\\', "/");
    let home = home.to_string_lossy().replace('\\', "/");
    let home = home.trim_end_matches('/');
    let rest = path.get(home.len()..)?;
    let same_start = path.get(..home.len())?.eq_ignore_ascii_case(home);
    (same_start && (rest.is_empty() || rest.starts_with('/'))).then(|| format!("~{rest}"))
}

/// The last part of `path`, ignoring trailing separators.
pub fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if name.is_empty() { path } else { name }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A disk holding the folders given as sandbox paths (`/host/a/b`), and
    /// every folder above them.
    struct FakeDisk(BTreeMap<PathBuf, Vec<String>>);

    impl FakeDisk {
        fn new(folders: &[&str]) -> Self {
            let mut tree: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
            for folder in folders {
                let mut path = PathBuf::from(folder);
                tree.entry(path.clone()).or_default();
                while let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
                    let children = tree.entry(parent.to_path_buf()).or_default();
                    let name = name.to_string_lossy().into_owned();
                    if !children.contains(&name) {
                        children.push(name);
                    }
                    path = parent.to_path_buf();
                }
            }
            FakeDisk(tree)
        }
    }

    impl Disk for FakeDisk {
        fn exists(&self, at: &Path) -> bool {
            self.0.contains_key(at)
        }
        fn subfolders(&self, at: &Path) -> Vec<String> {
            let children = self.0.get(at).cloned().unwrap_or_default();
            children
                .into_iter()
                .filter(|name| !name.starts_with('.'))
                .collect()
        }
    }

    fn listed(folders: &Folders) -> Vec<(char, &str, &str)> {
        folders
            .entries
            .iter()
            .map(|e| (e.source.marker(), e.label.as_str(), e.path.as_str()))
            .collect()
    }

    #[test]
    fn projects_are_listed_in_order_with_their_names() {
        let disk = FakeDisk::new(&["/host/.dotconfigs", "/host/Projects/api"]);
        let text = r#"{
            // comments are allowed
            "$schema": "./projects.schema.json",
            "projects": [
                { "path": "~/.dotconfigs", "name": "dotconfigs" },
                { "path": "~/Projects/api" }
            ],
            "zoxide": { "limit": 30 }
        }"#;
        let folders = read(text, &disk).unwrap();
        assert_eq!(
            listed(&folders),
            [
                ('★', "dotconfigs", "~/.dotconfigs"),
                ('★', "api", "~/Projects/api")
            ]
        );
    }

    #[test]
    fn a_missing_home_project_is_skipped() {
        let disk = FakeDisk::new(&["/host/here"]);
        let text = r#"{ "projects": [{ "path": "~/here" }, { "path": "~/gone" }] }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [('★', "here", "~/here")]
        );
    }

    #[test]
    fn a_project_outside_the_home_folder_is_listed_unchecked() {
        let text = r#"{ "projects": [{ "path": "D:\\work\\app" }] }"#;
        let folders = read(text, &FakeDisk::new(&[])).unwrap();
        assert_eq!(listed(&folders), [('★', "app", "D:\\work\\app")]);
    }

    #[test]
    fn a_root_lists_its_folders_sorted_ignoring_case() {
        let disk = FakeDisk::new(&[
            "/host/Projects/web",
            "/host/Projects/Api",
            "/host/Projects/cli",
        ]);
        let text = r#"{ "roots": [{ "path": "~/Projects" }] }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [
                ('▸', "Api", "~/Projects/Api"),
                ('▸', "cli", "~/Projects/cli"),
                ('▸', "web", "~/Projects/web"),
            ]
        );
    }

    #[test]
    fn a_root_goes_down_to_its_depth() {
        let disk = FakeDisk::new(&[
            "/host/src/org/app",
            "/host/src/org/lib/deep",
            "/host/src/tool",
        ]);
        let one = read(r#"{ "roots": [{ "path": "~/src" }] }"#, &disk).unwrap();
        assert_eq!(
            listed(&one),
            [('▸', "org", "~/src/org"), ('▸', "tool", "~/src/tool")]
        );

        let two = read(r#"{ "roots": [{ "path": "~/src", "depth": 2 }] }"#, &disk).unwrap();
        assert_eq!(
            listed(&two),
            [
                ('▸', "org", "~/src/org"),
                ('▸', "app", "~/src/org/app"),
                ('▸', "lib", "~/src/org/lib"),
                ('▸', "tool", "~/src/tool"),
            ]
        );
    }

    #[test]
    fn hidden_folders_are_left_out() {
        let disk = FakeDisk::new(&["/host/Projects/.cache", "/host/Projects/web"]);
        let text = r#"{ "roots": [{ "path": "~/Projects" }] }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [('▸', "web", "~/Projects/web")]
        );
    }

    #[test]
    fn a_missing_root_lists_nothing() {
        let disk = FakeDisk::new(&["/host/Projects/web"]);
        let text = r#"{ "roots": [{ "path": "~/Proyectos" }, { "path": "~/Projects" }] }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [('▸', "web", "~/Projects/web")]
        );
    }

    #[test]
    fn a_root_outside_the_home_folder_is_reported() {
        let text = r#"{ "roots": [{ "path": "D:\\src" }] }"#;
        let folders = read(text, &FakeDisk::new(&[])).unwrap();
        assert!(folders.entries.is_empty());
        assert_eq!(folders.unreachable_roots, ["D:\\src"]);
    }

    #[test]
    fn a_project_inside_a_root_is_listed_once_as_a_project() {
        let disk = FakeDisk::new(&["/host/Projects/api", "/host/Projects/web"]);
        let text = r#"{
            "projects": [{ "path": "~\\Projects\\api\\", "name": "the-api" }],
            "roots": [{ "path": "~/Projects" }]
        }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [
                ('★', "the-api", "~\\Projects\\api\\"),
                ('▸', "web", "~/Projects/web")
            ]
        );
    }

    #[test]
    fn folders_compare_ignoring_case_separators_and_a_trailing_one() {
        assert_eq!(
            comparable("~\\Projects\\API\\"),
            comparable("~/projects/api")
        );
        assert_ne!(comparable("~/Projects/api"), comparable("~/Projects/app"));
    }

    #[test]
    fn a_root_written_with_a_trailing_separator_joins_cleanly() {
        let disk = FakeDisk::new(&["/host/Projects/web"]);
        let text = r#"{ "roots": [{ "path": "~/Projects/" }] }"#;
        assert_eq!(
            listed(&read(text, &disk).unwrap()),
            [('▸', "web", "~/Projects/web")]
        );
    }

    #[test]
    fn an_empty_file_lists_nothing() {
        let disk = FakeDisk::new(&[]);
        assert!(read("{}", &disk).unwrap().entries.is_empty());
        assert!(read("", &disk).unwrap().entries.is_empty());
    }

    #[test]
    fn mistakes_are_errors_with_their_place() {
        let disk = FakeDisk::new(&[]);
        let error = read(r#"{ "projects": [{ "path": "~/a", "nmae": "x" }] }"#, &disk).unwrap_err();
        assert!(
            error.contains("nmae") && error.contains("line 1"),
            "{error}"
        );
        let error = read(r#"{ "roots": [{ "path": "~/a", "dept": 2 }] }"#, &disk).unwrap_err();
        assert!(error.contains("dept"), "{error}");
        let error = read(r#"{ "roots": [{ "path": "~/a", "depth": 0 }] }"#, &disk).unwrap_err();
        assert!(error.contains("depth must be 1 or more"), "{error}");
        assert!(read(r#"{ "projects": [ "#, &disk).is_err());
        let error = read(r#"{ "root": [] }"#, &disk).unwrap_err();
        assert!(error.contains("root"), "{error}");
        let error = read(r#"{ "zoxide": { "limt": 5 } }"#, &disk).unwrap_err();
        assert!(error.contains("limt"), "{error}");
    }

    #[test]
    fn the_zoxide_limit_is_read_with_its_default() {
        let disk = FakeDisk::new(&[]);
        assert_eq!(read("{}", &disk).unwrap().zoxide_limit, 30);
        assert_eq!(read(r#"{ "zoxide": {} }"#, &disk).unwrap().zoxide_limit, 30);
        let file = r#"{ "zoxide": { "limit": 5 } }"#;
        assert_eq!(read(file, &disk).unwrap().zoxide_limit, 5);
    }

    #[test]
    fn zoxide_must_leave_out_the_listed_folders_and_the_roots() {
        let disk = FakeDisk::new(&["/host/.dotconfigs", "/host/Projects/web"]);
        let text = r#"{
            "projects": [{ "path": "~/.dotconfigs" }],
            "roots": [{ "path": "~/Projects" }, { "path": "D:\\src" }]
        }"#;
        let folders = read(text, &disk).unwrap();
        for path in ["~/.dotconfigs", "~/Projects/web", "~/Projects", "D:\\src"] {
            assert!(folders.listed.contains(&comparable(path)), "{path}");
        }
        assert_eq!(folders.listed.len(), 4);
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
    fn absolute_paths_display_as_tilde_paths_inside_home() {
        let home = Some(Path::new("C:\\Users\\eddyca"));
        assert_eq!(
            display_path("C:\\Users\\eddyca\\Projects\\x", home),
            "~/Projects/x"
        );
        assert_eq!(
            display_path("C:\\Users\\eddyca\\Projects/", home),
            "~/Projects"
        );
        assert_eq!(display_path("c:\\users\\EDDYCA", home), "~");
        assert_eq!(
            display_path("C:\\Users\\eddycabc", home),
            "C:\\Users\\eddycabc"
        );
        assert_eq!(display_path("C:\\s/", home), "C:\\s");
        assert_eq!(display_path("C:\\", home), "C:\\");
        assert_eq!(display_path("/", None), "/");
        assert_eq!(
            display_path("/home/me/x", Some(Path::new("/home/me/"))),
            "~/x"
        );
        assert_eq!(display_path("/opt/x", None), "/opt/x");
    }

    #[test]
    fn a_folder_is_within_itself_and_its_parents_only() {
        assert!(within("~/Projects/web", "~/projects/web/"));
        assert!(within("~\\Projects\\web\\src", "~/Projects/web"));
        assert!(!within("~/Projects/webapp", "~/Projects/web"));
        assert!(!within("~/Projects", "~/Projects/web"));
    }

    #[test]
    fn the_folder_name_is_the_last_part_of_the_path() {
        assert_eq!(folder_name("~/Projects/api"), "api");
        assert_eq!(folder_name("~/Projects/api/"), "api");
        assert_eq!(folder_name("C:\\work\\app"), "app");
        assert_eq!(folder_name("~"), "~");
    }
}
