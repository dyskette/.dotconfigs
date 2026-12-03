//! Session picker: a Zellij plugin that lists the open sessions and the
//! project folders of `zellij/projects.jsonc` in one list, and opens or
//! switches to the one picked.
//!
//! It lists the open sessions, zoxide's most frecent folders, then the
//! declared projects and the roots' folders of projects.jsonc; filters them as
//! typed, as fzf does (`filter`); moves the pointer with fzf's keys
//! (`selection`); opens the entry on Enter (`open`); kills its session on
//! Ctrl-x pressed twice (`kill`); previews the folder the pointer is on,
//! right of the list (`preview`); and closes on Esc.
//!
//! It asks for four permissions in one dialog:
//!   - ReadApplicationState, for the sessions. Once granted the picker asks
//!     for the list (`get_session_list`): Zellij only scans for other
//!     sessions when asked, so the `SessionUpdate` events it sends on its own
//!     hold the current session alone until then. It also asks for each
//!     session's folder and last use (`facts`), again whenever a session it
//!     has none for appears.
//!   - FullHdAccess, to point its sandbox (`/host`) at the home folder, where
//!     projects.jsonc and the project folders are (`projects`). Zellij does
//!     not expand `~` in a plugin's `cwd`, so one config.kdl cannot name the
//!     folder for every machine; the plugin finds it in its environment.
//!   - RunCommands, to run `zoxide query -l` (`zoxide`) and eza for the
//!     preview (`preview`). zoxide runs once projects.jsonc is read, so its
//!     list can leave out the folders listed already.
//!   - ChangeApplicationState, to switch to, create or kill a session.

mod entry;
mod facts;
mod filter;
mod kill;
mod naming;
mod open;
mod preview;
mod projects;
mod selection;
mod view;
mod zoxide;

use std::collections::{BTreeMap, HashMap, HashSet};

use nucleo_matcher::Matcher;
use zellij_tile::prelude::*;

use entry::Entry;
use filter::{Edit, Match};
use selection::Move;

/// Shown when the permissions are denied. Zellij remembers the answer, so
/// the way back is through its plugin manager.
const DENIED: &str = "Sessions and folders hidden: the picker may not read or change Zellij's \
                      state, read the disk, or run zoxide";

/// Marks the `run_command` whose result is zoxide's list.
const CONTEXT_SOURCE: &str = "source";
const ZOXIDE: &str = "zoxide";
const PREVIEW: &str = "preview";
/// The folder a preview's `run_command` is for.
const CONTEXT_FOLDER: &str = "folder";

/// The narrowest pane that still gets a preview: below it, the list keeps
/// the whole width.
const MIN_PREVIEW_COLS: usize = 60;

/// What a notice above the list is about; one notice each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Topic {
    Permission,
    Sessions,
    Projects,
    Roots,
    Zoxide,
}

#[derive(Default)]
struct State {
    /// Every entry: `sessions`, `zoxide`, then `projects`.
    entries: Vec<Entry>,
    /// What is typed after the prompt.
    query: String,
    /// The entries the query matches, as shown, best first.
    matches: Vec<Match>,
    /// Kept between filterings: it holds the matcher's buffers.
    matcher: Matcher,
    /// The running sessions, as Zellij last listed them.
    infos: Vec<SessionInfo>,
    /// What Zellij knows of each session but the current one (`facts`).
    facts: HashMap<String, facts::Facts>,
    /// Whether the facts may be asked for (the permission is granted).
    asked_facts: bool,
    sessions: Vec<Entry>,
    /// The folders of projects.jsonc: the projects, then the roots' folders.
    projects: Vec<Entry>,
    /// Everything zoxide's list leaves out (`projects::Folders::listed`).
    listed: HashSet<String>,
    /// zoxide's most frecent folders.
    zoxide: Vec<Entry>,
    /// How many of zoxide's folders to list (projects.jsonc).
    zoxide_limit: usize,
    /// The row the pointer is on, in `matches`.
    current: usize,
    /// Whether the pointer was moved since the query last changed. Until it
    /// is, it stays on the first row while the list loads: the most recently
    /// used other session, so `prefix s` Enter goes back to it.
    pointer_moved: bool,
    /// What the prompt says instead of the usual, after a Ctrl-x.
    asking: Option<String>,
    /// The session the last Ctrl-x asked about, while the prompt asks.
    asked: Option<String>,
    /// The folder the pointer is on, as eza takes it; `None` for an entry
    /// without one.
    pointed: Option<String>,
    /// The folders' previews, while the picker is open.
    previews: preview::Previews,
    /// Timers set for the preview and not fired yet: eza runs on the last.
    pending_timers: usize,
    /// Why something is missing from the list, shown above it.
    notices: BTreeMap<Topic, String>,
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::FullHdAccess,
            PermissionType::RunCommands,
            PermissionType::ChangeApplicationState,
        ]);
        subscribe(&[
            EventType::Key,
            EventType::SessionUpdate,
            EventType::PermissionRequestResult,
            EventType::HostFolderChanged,
            EventType::FailedToChangeHostFolder,
            EventType::RunCommandResult,
            EventType::SessionSuggestions,
            EventType::Timer,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        let render = self.handle(event);
        self.follow_pointer();
        render
    }

    fn render(&mut self, rows: usize, cols: usize) {
        // The list on the left, the preview on the right half, as fzf's
        // `right:50%:border-left`; a narrow pane is all list.
        let preview_cols = if cols >= MIN_PREVIEW_COLS {
            cols / 2
        } else {
            0
        };
        let cols = cols - preview_cols;
        let prompt = view::prompt_line(
            self.asking.as_deref(),
            &self.query,
            self.matches.len(),
            self.entries.len(),
            cols,
        );
        print_text_with_coordinates(prompt, 0, 0, Some(cols), None);
        if rows >= 3 {
            print_text_with_coordinates(view::separator_line(cols), 0, 1, Some(cols), None);
        }

        // The notices, then the rows, between the separator and the header,
        // scrolled so the pointer's row is one of them. The notices give way
        // to the list when the pane is short: at most half its lines.
        let mut first_row = if rows >= 3 { 2 } else { 1 };
        let room = rows.saturating_sub(first_row + 1);
        for notice in self.notices.values().take(room / 2) {
            print_text_with_coordinates(view::notice_line(notice), 0, first_row, Some(cols), None);
            first_row += 1;
        }
        let list_rows = rows.saturating_sub(first_row + 1);
        let shown = selection::visible(self.current, self.matches.len(), list_rows);
        for (line_number, row) in shown.enumerate() {
            let found = &self.matches[row];
            let entry = &self.entries[found.index];
            let line = view::entry_line(entry, row == self.current, &found.positions);
            print_text_with_coordinates(line, 0, first_row + line_number, Some(cols), None);
        }

        if rows >= 2 {
            print_text_with_coordinates(view::header_line(), 0, rows - 1, Some(cols), None);
        }

        if preview_cols > 0 {
            self.render_preview(rows, cols, preview_cols);
        }
    }
}

impl State {
    /// Answers one event; returns whether to render again.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => self.handle_key(&key),
            Event::SessionUpdate(sessions, _resurrectable) => {
                self.show_sessions(sessions);
                true
            }
            Event::SessionSuggestions(suggestions) => {
                let home = projects::home();
                let here = self.infos.iter().find(|s| s.is_current_session);
                let here = here.map(|s| s.name.as_str());
                self.facts = facts::from_suggestions(&suggestions, here, home.as_deref());
                // Listed again without asking again: a session Zellij has not
                // indexed yet would otherwise ask forever.
                self.sessions = entry::sessions(&self.infos, &self.facts);
                self.rebuild();
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Granted) => {
                self.notices.remove(&Topic::Permission);
                self.asked_facts = true;
                get_session_suggestions(facts::LIMIT);
                self.read_sessions();
                self.open_home();
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Denied) => {
                self.notices.insert(Topic::Permission, DENIED.to_owned());
                true
            }
            Event::HostFolderChanged(_) => {
                self.read_projects();
                true
            }
            Event::FailedToChangeHostFolder(error) => {
                let reason = error.unwrap_or_else(|| "no reason given".to_owned());
                self.notices.insert(
                    Topic::Projects,
                    format!(
                        "Projects could not be read: the home folder is out of reach ({reason})"
                    ),
                );
                self.request_zoxide(zoxide::DEFAULT_LIMIT);
                true
            }
            Event::RunCommandResult(exit, stdout, stderr, context)
                if context.get(CONTEXT_SOURCE).map(String::as_str) == Some(ZOXIDE) =>
            {
                self.show_zoxide(exit, &stdout, &stderr);
                true
            }
            Event::RunCommandResult(exit, stdout, stderr, context)
                if context.get(CONTEXT_SOURCE).map(String::as_str) == Some(PREVIEW) =>
            {
                let Some(folder) = context.get(CONTEXT_FOLDER) else {
                    return false;
                };
                let shown = preview::Preview::from_output(exit, &stdout, &stderr);
                self.previews.store(folder, shown);
                self.pointed.as_ref() == Some(folder)
            }
            Event::Timer(_) => {
                self.pending_timers = self.pending_timers.saturating_sub(1);
                if self.pending_timers == 0 {
                    self.request_preview();
                }
                false
            }
            _ => false,
        }
    }

    /// Draws the preview in the `width` columns from column `left`: a dim
    /// border, a space, then eza's lines. They carry eza's own colors, so they
    /// are printed as they are, placed with cursor moves, rather than as
    /// Zellij `Text`.
    fn render_preview(&self, rows: usize, left: usize, width: usize) {
        let lines = preview::area(
            self.pointed.as_deref(),
            &self.previews,
            rows,
            width.saturating_sub(2),
        );
        for row in 0..rows {
            let line = lines.get(row).map_or("", String::as_str);
            print!("\u{1b}[{};{}H\u{1b}[2m│\u{1b}[0m {line}", row + 1, left + 1);
        }
    }

    /// Notes the folder the pointer is on, and when it changes, waits for
    /// the pointer to rest there (`preview::DELAY`) before eza runs.
    fn follow_pointer(&mut self) {
        let home = projects::home();
        let folder = self
            .selected()
            .filter(|entry| !entry.path.is_empty())
            .and_then(|entry| preview::host_folder(&entry.path, home.as_deref()));
        if folder == self.pointed {
            return;
        }
        self.pointed = folder;
        if self.pointed.is_some() {
            set_timeout(preview::DELAY);
            self.pending_timers += 1;
        }
    }

    /// Runs eza for the folder the pointer is on, unless it ran already.
    fn request_preview(&mut self) {
        let Some(folder) = self.pointed.clone() else {
            return;
        };
        if !self.previews.should_run(&folder) {
            return;
        }
        let command = preview::command(&folder);
        let command: Vec<&str> = command.iter().map(String::as_str).collect();
        let context = BTreeMap::from([
            (CONTEXT_SOURCE.to_owned(), PREVIEW.to_owned()),
            (CONTEXT_FOLDER.to_owned(), folder),
        ]);
        run_command(&command, context);
    }

    /// Esc closes the picker; Enter opens the entry the pointer is on; fzf's
    /// keys move the pointer or edit the query. Returns whether to render
    /// again.
    fn handle_key(&mut self, key: &KeyWithModifier) -> bool {
        if is_close_key(key) {
            close_self();
            return false;
        }
        if is_kill_key(key) {
            self.press_kill();
            return true;
        }
        // Any other key puts the usual prompt back, as moving does in tmux's
        // picker: a second Ctrl-x must follow the first.
        let was_asking = self.asking.take().is_some();
        self.asked = None;
        if is_open_key(key) {
            self.open_selected();
            return false;
        }
        if let Some(direction) = Move::from_key(key) {
            self.current = selection::moved(self.current, self.matches.len(), direction);
            self.pointer_moved = true;
            return true;
        }
        match edit_for(key) {
            Some(edit) if edit.apply(&mut self.query) => {
                self.refilter();
                true
            }
            _ => was_asking,
        }
    }

    /// Switches to the session of the entry the pointer is on, creating it
    /// when needed (`open::action`), and closes the picker. Nothing happens
    /// when nothing matches.
    fn open_selected(&self) {
        let Some(entry) = self.selected() else {
            return;
        };
        let home = projects::home();
        let home_name = home
            .as_deref()
            .map(|home| projects::folder_name(&home.to_string_lossy()));
        match open::action(entry, &self.known(), home_name.as_deref()) {
            open::Action::Stay => {}
            open::Action::Switch(name) => switch_session(Some(&name)),
            open::Action::Create { name, folder } => {
                switch_session_with_cwd(Some(&name), Some(folder))
            }
        }
        // Closed last: the switch is sent first, and the picker is not left
        // floating in the session it switched away from.
        close_self();
    }

    /// Ctrl-x: asks about the session of the entry the pointer is on, or
    /// kills it when it was asked about by the press before (`kill`).
    fn press_kill(&mut self) {
        let home = projects::home();
        let home_name = home
            .as_deref()
            .map(|home| projects::folder_name(&home.to_string_lossy()));
        let running: Vec<&str> = self.sessions.iter().map(|s| s.label.as_str()).collect();
        let press = kill::press(
            self.selected(),
            &self.known(),
            &running,
            home_name.as_deref(),
            self.asked.as_deref(),
        );
        self.asking = press.prompt();
        self.asked = None;
        match press {
            kill::Press::Ask(name) => self.asked = Some(name),
            kill::Press::Refuse(_) => {}
            kill::Press::Kill(name) => match kill_sessions(&[name.as_str()]) {
                Ok(()) => self.read_sessions(),
                Err(error) => {
                    self.asking = Some(format!(" {name} could not be killed: {error} ❯ "));
                }
            },
        }
    }

    /// Every session the picker knows of, most recently used first: the
    /// running ones as listed, then the exited ones Zellij remembers.
    fn known(&self) -> Vec<open::Known> {
        let running = self.sessions.iter().map(|session| open::Known {
            name: session.label.clone(),
            here: session.here,
        });
        let mut exited: Vec<(&String, &facts::Facts)> = self
            .facts
            .iter()
            .filter(|(name, _)| !self.sessions.iter().any(|s| &s.label == *name))
            .collect();
        exited.sort_by_key(|(_, facts)| facts.last_used_secs_ago);
        let exited = exited.into_iter().map(|(name, _)| open::Known {
            name: name.clone(),
            here: false,
        });
        running.chain(exited).collect()
    }

    /// Lists the running `sessions` with what Zellij knows of them. Asks for
    /// that again when one is new to it (`SessionSuggestions` follows).
    fn show_sessions(&mut self, sessions: Vec<SessionInfo>) {
        let unknown = sessions
            .iter()
            .any(|s| !s.is_current_session && !self.facts.contains_key(&s.name));
        if unknown && self.asked_facts {
            get_session_suggestions(facts::LIMIT);
        }
        self.sessions = entry::sessions(&sessions, &self.facts);
        self.infos = sessions;
        self.rebuild();
    }

    /// The entry the pointer is on.
    fn selected(&self) -> Option<&Entry> {
        self.matches
            .get(self.current)
            .map(|found| &self.entries[found.index])
    }

    /// Matches the entries against a new query. The pointer goes to the top,
    /// the best match, as in fzf. (When the list changes instead, `rebuild`
    /// keeps the pointer on its entry.)
    fn refilter(&mut self) {
        self.matches = filter::filter(&self.entries, &self.query, &mut self.matcher);
        self.current = 0;
        self.pointer_moved = false;
    }

    /// Asks Zellij for every live session and shows them. Also refreshes the
    /// list Zellij's own `SessionUpdate` events carry from then on.
    fn read_sessions(&mut self) {
        match get_session_list() {
            Ok(snapshot) => {
                self.notices.remove(&Topic::Sessions);
                self.show_sessions(snapshot.live_sessions);
            }
            Err(error) => {
                self.notices.insert(
                    Topic::Sessions,
                    format!("Sessions could not be read: {error}"),
                );
            }
        }
    }

    /// Points the sandbox at the home folder; `HostFolderChanged` follows,
    /// and the projects are read then.
    fn open_home(&mut self) {
        match projects::home() {
            Some(home) => change_host_folder(home),
            None => {
                self.notices.insert(
                    Topic::Projects,
                    "Projects could not be read: neither HOME nor USERPROFILE is set".to_owned(),
                );
            }
        }
    }

    /// Reads projects.jsonc and lists its projects and roots, now in reach
    /// through `/host`.
    fn read_projects(&mut self) {
        let result = projects::in_host(projects::FILE)
            .ok_or_else(|| "it is not in the home folder".to_owned())
            .and_then(|at| std::fs::read_to_string(&at).map_err(|e| e.to_string()))
            .and_then(|text| projects::read(&text, &projects::Host));
        match result {
            Ok(folders) => {
                self.notices.remove(&Topic::Projects);
                self.projects = folders.entries;
                self.listed = folders.listed;
                self.note_unreachable_roots(&folders.unreachable_roots);
                self.request_zoxide(folders.zoxide_limit);
            }
            Err(error) => {
                self.notices.insert(
                    Topic::Projects,
                    format!("{} could not be read: {error}", projects::FILE),
                );
                self.notices.remove(&Topic::Roots);
                self.projects.clear();
                self.listed.clear();
                self.request_zoxide(zoxide::DEFAULT_LIMIT);
            }
        }
        self.rebuild();
    }

    /// Runs `zoxide query -l` in the background; `show_zoxide` gets the
    /// result. A limit of 0 lists none, without running zoxide.
    fn request_zoxide(&mut self, limit: usize) {
        self.zoxide_limit = limit;
        if limit == 0 {
            self.notices.remove(&Topic::Zoxide);
            self.zoxide.clear();
            self.rebuild();
            return;
        }
        let context = BTreeMap::from([(CONTEXT_SOURCE.to_owned(), ZOXIDE.to_owned())]);
        run_command(&zoxide::COMMAND, context);
    }

    /// Lists zoxide's folders from its output, or says why there are none.
    fn show_zoxide(&mut self, exit: Option<i32>, stdout: &[u8], stderr: &[u8]) {
        if exit == Some(0) {
            self.notices.remove(&Topic::Zoxide);
            let home = projects::home();
            let output = String::from_utf8_lossy(stdout);
            self.zoxide =
                zoxide::folders(&output, home.as_deref(), &self.listed, self.zoxide_limit);
        } else {
            let reason = String::from_utf8_lossy(stderr).trim().to_owned();
            let reason = if reason.is_empty() {
                exit.map_or("it did not start".to_owned(), |code| {
                    format!("exit code {code}")
                })
            } else {
                reason
            };
            self.notices.insert(
                Topic::Zoxide,
                format!("zoxide's folders could not be read: {reason}"),
            );
            self.zoxide.clear();
        }
        self.rebuild();
    }

    /// Notes the roots the sandbox cannot reach (outside the home folder).
    fn note_unreachable_roots(&mut self, roots: &[String]) {
        if roots.is_empty() {
            self.notices.remove(&Topic::Roots);
        } else {
            self.notices.insert(
                Topic::Roots,
                format!(
                    "Roots outside the home folder are not listed: {}",
                    roots.join(", ")
                ),
            );
        }
    }

    /// Lists the sessions, zoxide's folders, then the projects and roots'
    /// folders. The pointer stays on the first row until it is moved, and
    /// on the entry it was on after.
    fn rebuild(&mut self) {
        let entries: Vec<Entry> = self
            .sessions
            .iter()
            .chain(&self.zoxide)
            .chain(&self.projects)
            .cloned()
            .collect();
        // Noted before the list changes: the matches point into the old one.
        let selected = self.selected().cloned();
        self.entries = entries;
        self.matches = filter::filter(&self.entries, &self.query, &mut self.matcher);
        self.current = if self.pointer_moved {
            let shown = self.matches.iter().map(|found| &self.entries[found.index]);
            entry::follow(selected.as_ref(), self.current, shown)
        } else {
            0
        };
    }
}

/// Whether `key` closes the picker.
fn is_close_key(key: &KeyWithModifier) -> bool {
    key.bare_key == BareKey::Esc && key.key_modifiers.is_empty()
}

/// Whether `key` kills the session of the entry the pointer is on.
fn is_kill_key(key: &KeyWithModifier) -> bool {
    key.bare_key == BareKey::Char('x')
        && key.key_modifiers.len() == 1
        && key.key_modifiers.contains(&KeyModifier::Ctrl)
}

/// Whether `key` opens the entry the pointer is on.
fn is_open_key(key: &KeyWithModifier) -> bool {
    key.bare_key == BareKey::Enter && key.key_modifiers.is_empty()
}

/// The query edit `key` asks for, with fzf's keys: a typed character
/// (alone, or with Shift for capitals), Backspace, Ctrl-w (the last word)
/// and Ctrl-u (everything). Other keys with Ctrl or Alt are not text.
fn edit_for(key: &KeyWithModifier) -> Option<Edit> {
    let mods = &key.key_modifiers;
    let ctrl = mods.len() == 1 && mods.contains(&KeyModifier::Ctrl);
    let plain = mods.is_empty();
    let shift_only = mods.len() == 1 && mods.contains(&KeyModifier::Shift);
    match key.bare_key {
        BareKey::Backspace if plain => Some(Edit::DeleteChar),
        BareKey::Char('w') if ctrl => Some(Edit::DeleteWord),
        BareKey::Char('u') if ctrl => Some(Edit::Clear),
        BareKey::Char(c) if plain && !c.is_control() => Some(Edit::Insert(c)),
        BareKey::Char(c) if shift_only && !c.is_control() => {
            Some(Edit::Insert(c.to_uppercase().next().unwrap_or(c)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A session `age` seconds old (Zellij's `creation_time` is an age).
    fn session(name: &str, age: u64, current: bool) -> SessionInfo {
        SessionInfo {
            name: name.to_owned(),
            is_current_session: current,
            creation_time: Duration::from_secs(age),
            ..SessionInfo::default()
        }
    }

    fn labels(state: &State) -> Vec<&str> {
        state.entries.iter().map(|e| e.label.as_str()).collect()
    }

    fn project(label: &str) -> Entry {
        Entry {
            source: entry::Source::Project,
            label: label.to_owned(),
            path: format!("~/{label}"),
            here: false,
        }
    }

    #[test]
    fn esc_closes_the_picker() {
        assert!(is_close_key(&KeyWithModifier::new(BareKey::Esc)));
    }

    #[test]
    fn enter_opens_and_does_not_edit_the_query() {
        assert!(is_open_key(&KeyWithModifier::new(BareKey::Enter)));
        assert!(!is_open_key(
            &KeyWithModifier::new(BareKey::Enter).with_alt_modifier()
        ));
        let mut state = with_project();
        // open_selected's Zellij calls do nothing natively.
        assert!(!state.update(Event::Key(KeyWithModifier::new(BareKey::Enter))));
        assert_eq!(state.query, "");
    }

    #[test]
    fn ctrl_x_asks_in_the_prompt_and_another_key_puts_it_back() {
        let mut state = with_everything();
        state.current = 0; // web
        let ctrl_x = Event::Key(KeyWithModifier::new(BareKey::Char('x')).with_ctrl_modifier());
        assert!(state.update(ctrl_x));
        assert_eq!(state.asking.as_deref(), Some(" kill web? ctrl-x again ❯ "));
        assert_eq!(state.asked.as_deref(), Some("web"));
        assert_eq!(state.query, "");
        assert!(state.update(Event::Key(KeyWithModifier::new(BareKey::Down))));
        assert_eq!(
            (state.asking.as_deref(), state.asked.as_deref()),
            (None, None)
        );
    }

    #[test]
    fn ctrl_x_on_a_folder_without_a_session_says_so() {
        let mut state = with_project();
        let ctrl_x = Event::Key(KeyWithModifier::new(BareKey::Char('x')).with_ctrl_modifier());
        state.update(ctrl_x);
        assert_eq!(state.asking.as_deref(), Some(" no session here ❯ "));
        assert_eq!(state.asked, None);
    }

    fn preview_result(folder: &str, stdout: &str) -> Event {
        let context = BTreeMap::from([
            (CONTEXT_SOURCE.to_owned(), PREVIEW.to_owned()),
            (CONTEXT_FOLDER.to_owned(), folder.to_owned()),
        ]);
        Event::RunCommandResult(Some(0), stdout.as_bytes().to_vec(), Vec::new(), context)
    }

    #[test]
    fn eza_runs_once_the_pointer_rests_on_a_folder() {
        let mut state = with_project();
        state.update(zoxide_result("/opt/notes\n")); // pointer on notes
        let home = projects::home().unwrap();
        let dotconfigs = preview::host_folder("~/dotconfigs", Some(&home)).unwrap();
        assert_eq!(state.pointed.as_deref(), Some("/opt/notes"));
        assert_eq!(state.pending_timers, 1);
        // Moving on before the timer fires: only the last timer runs eza.
        state.update(Event::Key(KeyWithModifier::new(BareKey::Down)));
        assert_eq!(state.pointed.as_deref(), Some(dotconfigs.as_str()));
        assert!(!state.update(Event::Timer(preview::DELAY)));
        assert!(state.previews.should_run("/opt/notes"), "not run for it");
        state.update(Event::Timer(preview::DELAY));
        assert!(!state.previews.should_run(&dotconfigs), "run for it");
        // Its result is shown; another folder's is kept for later.
        assert!(state.update(preview_result(&dotconfigs, "dotconfigs\n")));
        assert!(!state.update(preview_result("/opt/notes", "x\n")));
        assert_eq!(
            state.previews.get(&dotconfigs),
            Some(&preview::Preview::Lines(vec!["dotconfigs".into()]))
        );
    }

    #[test]
    fn an_entry_without_a_folder_has_no_preview() {
        let mut state = with_everything();
        state.current = 0; // web, a session whose folder is unknown
        state.update(Event::Key(KeyWithModifier::new(BareKey::Char('w'))));
        assert_eq!(state.selected().unwrap().label, "web");
        assert_eq!(state.pointed, None);
    }

    #[test]
    fn other_keys_do_not() {
        assert!(!is_close_key(&KeyWithModifier::new(BareKey::Char('q'))));
        assert!(!is_close_key(
            &KeyWithModifier::new(BareKey::Esc).with_ctrl_modifier()
        ));
    }

    /// A state with `dotconfigs` as its project, ready for zoxide's list.
    fn with_project() -> State {
        let mut state = State {
            projects: vec![project("dotconfigs")],
            listed: HashSet::from([projects::comparable("~/dotconfigs")]),
            zoxide_limit: 30,
            ..State::default()
        };
        state.rebuild();
        state
    }

    fn zoxide_result(stdout: &str) -> Event {
        let context = BTreeMap::from([(CONTEXT_SOURCE.to_owned(), ZOXIDE.to_owned())]);
        Event::RunCommandResult(Some(0), stdout.as_bytes().to_vec(), Vec::new(), context)
    }

    #[test]
    fn before_anything_is_read_the_list_is_empty() {
        assert!(labels(&State::default()).is_empty());
    }

    #[test]
    fn sessions_then_zoxide_then_projects() {
        let mut state = with_project();
        state.update(zoxide_result("/opt/notes\n"));
        let update = Event::SessionUpdate(
            vec![session("api", 1, false), session("here", 2, true)],
            vec![],
        );
        assert!(state.update(update));
        assert_eq!(labels(&state), ["api", "here", "notes", "dotconfigs"]);
    }

    #[test]
    fn zoxide_leaves_out_what_is_listed_already() {
        let mut state = with_project();
        let home = projects::home().unwrap();
        let output = format!("{}/dotconfigs\n/opt/notes\n", home.display());
        assert!(state.update(zoxide_result(&output)));
        assert_eq!(labels(&state), ["notes", "dotconfigs"]);
    }

    #[test]
    fn zoxide_failing_is_shown_above_the_list() {
        let mut state = with_project();
        let context = BTreeMap::from([(CONTEXT_SOURCE.to_owned(), ZOXIDE.to_owned())]);
        let failed =
            Event::RunCommandResult(Some(1), Vec::new(), b"no database\n".to_vec(), context);
        assert!(state.update(failed));
        let notice = state.notices.get(&Topic::Zoxide).unwrap();
        assert!(notice.contains("no database"), "{notice}");
        let context = BTreeMap::from([(CONTEXT_SOURCE.to_owned(), ZOXIDE.to_owned())]);
        state.update(Event::RunCommandResult(
            None,
            Vec::new(),
            Vec::new(),
            context,
        ));
        let notice = state.notices.get(&Topic::Zoxide).unwrap();
        assert!(notice.contains("did not start"), "{notice}");
    }

    #[test]
    fn other_commands_results_are_not_zoxides() {
        let mut state = with_project();
        let other =
            Event::RunCommandResult(Some(0), b"/opt/x\n".to_vec(), Vec::new(), BTreeMap::new());
        assert!(!state.update(other));
        assert_eq!(labels(&state), ["dotconfigs"]);
    }

    #[test]
    fn a_zoxide_limit_of_zero_lists_none() {
        let mut state = with_project();
        state.update(zoxide_result("/opt/notes\n"));
        state.request_zoxide(0);
        assert_eq!(labels(&state), ["dotconfigs"]);
    }

    #[test]
    fn a_moved_pointer_stays_on_its_entry_across_updates() {
        let mut state = with_project();
        state.update(zoxide_result("/opt/notes\n"));
        state.update(Event::SessionUpdate(vec![session("a", 1, false)], vec![]));
        let down = Event::Key(KeyWithModifier::new(BareKey::Down));
        state.update(down.clone());
        state.update(down); // a, notes, dotconfigs
        state.update(Event::SessionUpdate(
            vec![session("a", 1, false), session("b", 2, false)],
            vec![],
        ));
        assert_eq!(state.selected().unwrap().label, "dotconfigs");
    }

    #[test]
    fn until_moved_the_pointer_stays_on_the_most_recent_session() {
        let mut state = with_project();
        // Only the current session at first: it is the first row.
        state.update(Event::SessionUpdate(vec![session("here", 9, true)], vec![]));
        assert_eq!(state.selected().unwrap().label, "here");
        // The others arrive: the most recent goes on top, the pointer with it.
        state.update(Event::SessionUpdate(
            vec![
                session("here", 9, true),
                session("old", 5, false),
                session("new", 1, false),
            ],
            vec![],
        ));
        assert_eq!(labels(&state)[..3], ["new", "old", "here"]);
        assert_eq!(state.selected().unwrap().label, "new");
        // Zellij's facts reorder them by last use: still the first row.
        state.update(Event::SessionSuggestions(SessionSuggestions {
            suggestions: vec![
                suggestion("old", "/opt/old", 3, true),
                suggestion("new", "/opt/new", 60, true),
            ],
            ..SessionSuggestions::default()
        }));
        assert_eq!(state.selected().unwrap().label, "old");
    }

    /// The labels of the rows shown, best first.
    fn shown(state: &State) -> Vec<&str> {
        state
            .matches
            .iter()
            .map(|found| state.entries[found.index].label.as_str())
            .collect()
    }

    fn typed(state: &mut State, text: &str) {
        for c in text.chars() {
            state.update(Event::Key(KeyWithModifier::new(BareKey::Char(c))));
        }
    }

    /// Sessions `api` and `web`, the project `dotconfigs`, zoxide's `notes`.
    fn with_everything() -> State {
        let mut state = with_project();
        state.update(zoxide_result("/opt/notes\n"));
        state.update(Event::SessionUpdate(
            vec![session("api", 2, false), session("web", 1, false)],
            vec![],
        ));
        state
    }

    fn suggestion(name: &str, folder: &str, last_used: u64, running: bool) -> SessionSuggestion {
        SessionSuggestion {
            name: name.to_owned(),
            folder: Some(folder.to_owned()),
            last_used_secs_ago: last_used,
            is_running: running,
            ..SessionSuggestion::default()
        }
    }

    #[test]
    fn zellijs_facts_order_the_sessions_and_give_their_folders() {
        let mut state = with_everything(); // web (newer), api
        let facts = Event::SessionSuggestions(SessionSuggestions {
            suggestions: vec![
                suggestion("api", "/opt/api/", 1, true),
                suggestion("web", "/opt/web", 50, true),
                suggestion("old", "/opt/old", 900, false),
            ],
            ..SessionSuggestions::default()
        });
        assert!(state.update(facts));
        assert_eq!(shown(&state), ["api", "web", "notes", "dotconfigs"]);
        assert_eq!(state.entries[0].path, "/opt/api");
        let known: Vec<String> = state.known().into_iter().map(|k| k.name).collect();
        assert_eq!(known, ["api", "web", "old"]);
    }

    #[test]
    fn typing_narrows_the_list_and_puts_the_pointer_on_the_best_match() {
        let mut state = with_everything();
        assert_eq!(shown(&state), ["web", "api", "notes", "dotconfigs"]);
        state.current = 3;
        typed(&mut state, "ap");
        assert_eq!(shown(&state), ["api"]);
        assert_eq!(state.current, 0);
        assert_eq!(state.query, "ap");
    }

    #[test]
    fn deleting_widens_the_list_again() {
        let mut state = with_everything();
        typed(&mut state, "ap");
        state.update(Event::Key(KeyWithModifier::new(BareKey::Backspace)));
        state.update(Event::Key(KeyWithModifier::new(BareKey::Backspace)));
        assert_eq!(shown(&state).len(), 4);
        typed(&mut state, "zzz");
        assert!(shown(&state).is_empty());
        state.update(Event::Key(
            KeyWithModifier::new(BareKey::Char('u')).with_ctrl_modifier(),
        ));
        assert_eq!(state.query, "");
        assert_eq!(shown(&state).len(), 4);
    }

    #[test]
    fn the_pointer_moves_through_the_matches_only() {
        let mut state = with_everything();
        typed(&mut state, "o"); // dotconfigs, notes
        assert_eq!(shown(&state).len(), 2);
        let down = Event::Key(KeyWithModifier::new(BareKey::Down));
        state.update(down.clone());
        state.update(down);
        assert_eq!(state.current, 0, "wraps around within the matches");
    }

    #[test]
    fn the_list_changing_keeps_the_query_and_the_pointer_on_its_entry() {
        let mut state = with_everything();
        typed(&mut state, "o");
        state.update(Event::Key(KeyWithModifier::new(BareKey::Down)));
        let pointed = state.selected().unwrap().label.clone();
        state.update(Event::SessionUpdate(vec![session("new", 0, false)], vec![]));
        assert_eq!(state.query, "o");
        assert_eq!(state.selected().unwrap().label, pointed);
    }

    #[test]
    fn keys_become_query_edits_as_in_fzf() {
        let key = |bare| KeyWithModifier::new(bare);
        assert_eq!(edit_for(&key(BareKey::Char('a'))), Some(Edit::Insert('a')));
        assert_eq!(edit_for(&key(BareKey::Char(' '))), Some(Edit::Insert(' ')));
        assert_eq!(
            edit_for(&key(BareKey::Char('a')).with_shift_modifier()),
            Some(Edit::Insert('A'))
        );
        assert_eq!(edit_for(&key(BareKey::Backspace)), Some(Edit::DeleteChar));
        assert_eq!(
            edit_for(&key(BareKey::Char('w')).with_ctrl_modifier()),
            Some(Edit::DeleteWord)
        );
        assert_eq!(
            edit_for(&key(BareKey::Char('u')).with_ctrl_modifier()),
            Some(Edit::Clear)
        );
        assert_eq!(
            edit_for(&key(BareKey::Char('x')).with_ctrl_modifier()),
            None
        );
        assert_eq!(edit_for(&key(BareKey::Char('a')).with_alt_modifier()), None);
        assert_eq!(edit_for(&key(BareKey::Enter)), None);
    }

    // A granted permission reads the sessions and the projects, which only a
    // running Zellij can answer: that path is checked inside Zellij.
    #[test]
    fn a_denied_permission_is_shown_above_the_list() {
        let mut state = State::default();
        assert!(state.update(Event::PermissionRequestResult(PermissionStatus::Denied)));
        assert_eq!(
            state.notices.get(&Topic::Permission).map(String::as_str),
            Some(DENIED)
        );
        assert!(labels(&state).is_empty());
    }

    #[test]
    fn roots_outside_the_home_folder_are_noted_and_cleared() {
        let mut state = State::default();
        state.note_unreachable_roots(&["D:\\src".to_owned()]);
        let notice = state.notices.get(&Topic::Roots).unwrap();
        assert!(notice.contains("D:\\src"), "{notice}");
        state.note_unreachable_roots(&[]);
        assert!(!state.notices.contains_key(&Topic::Roots));
    }

    #[test]
    fn an_unreachable_home_folder_is_shown_above_the_list() {
        let mut state = State::default();
        assert!(state.update(Event::FailedToChangeHostFolder(Some("denied".to_owned()))));
        let notice = state.notices.get(&Topic::Projects).unwrap();
        assert!(notice.contains("denied"), "{notice}");
    }
}
