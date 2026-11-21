# session-picker

A Zellij plugin that lists the open sessions and the project folders of
[`zellij/projects.jsonc`](../projects.jsonc) in one list, and opens or
switches to the one picked: tmux's project picker
(`tmux/scripts/project-picker.sh`), running inside Zellij instead of as a
chain of processes.

It lists, in fzf's layout:

- the open sessions, most recently used first, the current one last, each
  with its folder. Both come from what Zellij records about every session
  (its session suggestions); a session it has not recorded yet shows no
  folder and counts as used when it was created.
- zoxide's most frecent folders (`zoxide query -l`, so gone folders are left
  out), up to `projects.jsonc`'s `zoxide.limit`; the projects' and roots'
  folders below, the roots themselves and the home folder are left out, and
  the limit counts only what is listed
- the declared projects of `projects.jsonc`, those whose `~` folder exists
  on this machine
- the folders inside each of its roots, down to the root's depth, sorted
  ignoring case; hidden folders (a leading dot) and links are left out, as
  fd leaves them out for tmux's picker, and a folder that is already a
  project is not listed again. Roots outside the home folder cannot be
  reached from the plugin's sandbox, and are reported above the list.

Typing filters the list as fzf does (`nucleo-matcher`: fzf's algorithm),
against each row's name and path: best match first, equal scores in list
order, matched characters in bold green. Smart case: an all lower case query
ignores case. fzf's query syntax works (`'exact`, `^start`, `end$`, `!not`,
several terms separated by spaces), except `|` for or. Backspace deletes a
character, Ctrl-w a word, Ctrl-u the whole query.

The pointer starts on the first row and stays there while the list loads,
until it is moved: the most recently used other session, or the current one
when it is alone. So `prefix s` then Enter goes back to the session before,
as tmux's last-session key does. It moves through the matches with fzf's
keys (Up/Down, Ctrl-j/k/n/p), back to the top on every new query, and Esc
closes the picker.

Enter opens the entry the pointer is on and closes the picker:

- a session: switches to it (the current one: just closes)
- a folder: switches to its session (resurrecting it if it has exited), or
  creates it there with the default layout (`slots`, so every tool is
  already running)

A folder's session name comes from the folder alone (`src/naming.rs`), so
pwsh's `zj` names the same session without asking Zellij or the picker:

- a project of `projects.jsonc`: its declared name, or its folder's name
- any other folder: `name-parent-hash`, the folder's name, its parent
  folder's name, and 4 hex digits of a hash of its `~` path, so two folders
  with the same name never share a session: `~/Projects/web` is
  `web-Projects-0897` on every machine (the home folder's name is the parent
  of a folder right inside it)

Inside a name, `.`, `:`, spaces, `/` and `\` become `_`. From pwsh or bash,
`zj folder` (`zj .` for the current one) opens the same session, and `zj`
alone picks one with fzf from the same list, in the same order (sessions by
creation there: Zellij does not tell its command line when a session was
last used). Either attaches from outside Zellij and switches from inside.
The rule is written three times, in Rust, pwsh (`Get-ZellijSessionName`)
and bash (`__zj_session_name`, `bash/bashrc.d/zellij.sh`); a test in
`src/naming.rs` pins the names all three must give, so change them together.

Right of the list, in a pane at least 60 columns wide, is a preview of the
folder the pointer is on (a session's: its folder), as tmux's picker showed
it: `eza --tree --git-ignore --level 2` with eza's colors and icons. eza is
a process each time (0.1–0.4 s on Windows), so it runs once the pointer has
rested on a folder for 0.15 s, and once per folder while the picker is
open. eza must be on the `PATH` Zellij was started with.

Ctrl-x kills the session of the entry the pointer is on, asked twice as in
tmux's picker: the first press turns the prompt into `kill NAME? ctrl-x
again`, a second one kills it, and any other key puts the prompt back. On a
folder it kills the running session Enter would switch to. The session you
are in is refused (the picker would go down with it), and so is an entry
with no running session. Sessions created while the picker is open are not
in its list until it is opened again.

The first time it opens, Zellij asks for four permissions in one dialog:

- read the application state, for the sessions, their folders and when they
  were last used
- full disk access, to point the plugin's sandbox at the home folder, where
  `projects.jsonc` and the project folders are (Zellij does not expand `~`
  in a plugin's `cwd`, so the plugin finds the home folder in its
  environment: `HOME`, else `USERPROFILE`)
- run commands, for `zoxide` and `eza`, which must be on the `PATH` Zellij
  was started with
- change the application state, to switch to, create or kill a session

Zellij remembers the answer; if it was no, the picker says so above the
list, and the plugin manager can grant it later. A projects file that cannot
be read, or that has a mistake in it, is reported the same way, with the
line and column, and so is zoxide failing.

## Use

`prefix s` opens it, floating, as `prefix s` opened tmux's picker
(`zellij/config.kdl`; `prefix S` opens Zellij's own session manager, for
exited sessions and renaming). Zellij loads it from
`~/.local/share/zellij/bin/session-picker.wasm`, through the `session-picker`
alias.

## Install

The setup builds and installs it on both platforms:

- Windows: `windows/language-tools.jsonc` (`Install-LanguageTools.ps1`, the
  `LanguageTools` step)
- Linux: `linux/tasks/bin/session-picker.yml` (tag `session-picker`)

Both add the `wasm32-wasip1` target with rustup, then run

```sh
cargo install --locked --path zellij/session-picker --target wasm32-wasip1 --root ~/.local/share/zellij
```

A running Zellij keeps the plugin it loaded: restart Zellij, or reload the
plugin (below), to pick up a new install.

## Develop

From this folder:

```sh
cargo test     # native: zellij-tile's API calls do nothing off wasm
cargo wasm     # the plugin, target/wasm32-wasip1/debug/session-picker.wasm
```

Inside a Zellij session, build and load the debug build in one go (it stays
open, and reloads when run again):

```sh
# PowerShell
cargo wasm; if ($?) { zellij action start-or-reload-plugin "file:$PWD/target/wasm32-wasip1/debug/session-picker.wasm" }
# bash
cargo wasm && zellij action start-or-reload-plugin "file:$PWD/target/wasm32-wasip1/debug/session-picker.wasm"
```

`zellij-tile` follows Zellij's version: upgrade the two together.
