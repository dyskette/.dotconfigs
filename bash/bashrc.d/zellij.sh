# A project's Zellij session from bash, as pwsh's zj
# (powershell/Microsoft.PowerShell_profile.ps1) opens it: both name a
# folder's session as the session picker does (prefix s,
# zellij/session-picker/src/naming.rs), so all three meet at the same session
# for the same folder.
#
#   zj        pick with fzf, in the session picker's order: the open sessions
#             (newest first, this one last), zoxide's folders, then
#             zellij/projects.jsonc's projects and the folders of its roots;
#             the pointer starts on the newest other session, so zj then
#             Enter goes back to it
#   zj DIR    DIR's session (zj . for the current folder)
#
# Outside Zellij it attaches, inside it switches. A folder's session is
# created there, with the default layout, when it does not exist.
command -v zellij &>/dev/null || return 0

if [[ "$OSTYPE" == msys* || "$OSTYPE" == cygwin* ]]; then
  __zj_win=1
  # Folders in Windows form with / separators (C:/Users/...), as zoxide and
  # pwsh know them: cd takes that form, and so do the Windows programs fzf's
  # preview starts through cmd.exe, which an MSYS path (/c/Users/...) would
  # not reach.
  __zj_home="${USERPROFILE//\\//}"

  # As in pwsh's profile: Zellij runs its panes through Windows' built-in
  # ConPTY, which strips Kitty graphics and Sixel, so yazi shows no images.
  # Zellij after 0.46.0 loads noctty's ConPTY instead when the server starts
  # with this set, whichever shell starts it.
  if [[ -f "$PROGRAMFILES\\noctty\\conpty.dll" ]]; then
    export ZELLIJ_CONPTY_DLL="$PROGRAMFILES\\noctty\\conpty.dll"
  fi
else
  __zj_win=0
  __zj_home="$HOME"
fi
__zj_home="${__zj_home%/}"
__zj_projects="$HOME/.dotconfigs/zellij/projects.jsonc"
# What a session name cannot hold: ., :, spaces, / and \ become _.
__zj_unsafe='[.: /\\]'

# REPLY: $1 in the form folders compare in: / separators, no trailing one,
# lower case.
__zj_comparable() {
  REPLY="${1//\\//}"
  while [[ "$REPLY" == */ ]]; do REPLY="${REPLY%/}"; done
  REPLY="${REPLY,,}"
}

# REPLY: the last part of $1, ignoring trailing separators.
__zj_leaf() {
  local trimmed="$1"
  while [[ "$trimmed" == *[/\\] ]]; do trimmed="${trimmed%?}"; done
  REPLY="${trimmed##*[/\\]}"
  [[ -n "$REPLY" ]] || REPLY="$1"
}

# REPLY: $1 with ~ (alone, or before / or \) expanded to the home folder, and
# on Windows with / separators.
__zj_expand() {
  REPLY="$1"
  if [[ "$REPLY" == "~" || "$REPLY" == "~/"* || "$REPLY" == "~\\"* ]]; then
    REPLY="$__zj_home${REPLY:1}"
  fi
  ((__zj_win)) && REPLY="${REPLY//\\//}"
}

# REPLY: folder $1 (a full path) as the picker shows it and names it: a ~
# path with / separators inside the home folder (compared ignoring case),
# otherwise as given; without a trailing separator, except for a root (/, C:\).
__zj_shown() {
  local path="$1" fwd start n="${#__zj_home}"
  while [[ "$path" == *[/\\] ]]; do path="${path%?}"; done
  [[ -z "$path" || "$path" == *: ]] && path="$1"
  fwd="${path//\\//}"
  start="${fwd:0:n}"
  if [[ "${start,,}" == "${__zj_home,,}" && ("${#fwd}" -eq n || "${fwd:n:1}" == /) ]]; then
    REPLY="~${fwd:n}"
  else
    REPLY="$path"
  fi
}

# REPLY: the first 4 hex digits of the FNV-1a hash (32 bits) of $1's UTF-8
# bytes. The C locale makes ${s:i:1} a byte and printf "'c" its value.
__zj_hash() {
  local LC_ALL=C
  local s="$1" i byte hash=2166136261
  for ((i = 0; i < ${#s}; i++)); do
    printf -v byte '%d' "'${s:i:1}"
    hash=$((((hash ^ byte) * 16777619) & 0xFFFFFFFF))
  done
  printf -v REPLY '%08x' "$hash"
  REPLY="${REPLY:0:4}"
}

# Read zellij/projects.jsonc into __zj_ppath/__zj_pname (projects, paths as
# written), __zj_rpath/__zj_rdepth (roots) and __zj_limit (zoxide's). jq
# reads JSON only, so it drops the comments first, leaving strings alone;
# fields are joined with \x1f, which (unlike a tab) keeps empty ones apart.
# Without jq or the file, there are none.
__zj_config() {
  __zj_ppath=() __zj_pname=() __zj_rpath=() __zj_rdepth=() __zj_limit=30
  [[ -r "$__zj_projects" ]] && command -v jq &>/dev/null || return 0
  local kind a b
  while IFS=$'\x1f' read -r kind a b; do
    b="${b%$'\r'}"
    case "$kind" in
      project) __zj_ppath+=("$a") __zj_pname+=("$b") ;;
      root)
        [[ "$b" =~ ^[1-9][0-9]*$ ]] || b=1
        __zj_rpath+=("$a") __zj_rdepth+=("$b")
        ;;
      limit) [[ "$a" =~ ^[0-9]+$ ]] && __zj_limit="$a" ;;
    esac
  done < <(jq -rRs '
    gsub("(?<s>\"(\\\\.|[^\"\\\\])*\")|//[^\n]*|/\\*(.|\n)*?\\*/"; .s // "")
    | (if test("\\S") then fromjson else {} end) as $file
    | (($file.projects // [])[] | ["project", .path, (.name // "")]),
      (($file.roots // [])[] | ["root", .path, ((.depth // 1) | tostring)]),
      ["limit", (($file.zoxide.limit // 30) | tostring)]
    | join("\u001f")' "$__zj_projects" 2>/dev/null)
}

# REPLY: the session name of folder $1 (a full path), as naming.rs and pwsh's
# Get-ZellijSessionName give it; keep the three in step. A project of
# projects.jsonc: its declared name, or its folder's name. Any other folder:
# name-parent-hash, the folder's name, its parent folder's name (the home
# folder's own for one right inside it, root at the top), and __zj_hash of
# its ~ path in compared form.
__zj_session_name() {
  local shown key i parent name parent_re='^(.*)[/\\][^/\\]*$'
  __zj_shown "$1"
  shown="$REPLY"
  __zj_comparable "$shown"
  key="$REPLY"

  __zj_config
  for i in "${!__zj_ppath[@]}"; do
    __zj_comparable "${__zj_ppath[i]}"
    [[ "$REPLY" == "$key" ]] || continue
    REPLY="${__zj_pname[i]}"
    [[ -n "$REPLY" ]] || __zj_leaf "${__zj_ppath[i]}"
    REPLY="${REPLY//$__zj_unsafe/_}"
    return
  done

  parent=""
  [[ "$shown" =~ $parent_re ]] && parent="${BASH_REMATCH[1]}"
  if [[ "$parent" == "~" ]]; then
    __zj_leaf "$__zj_home"
  else
    __zj_leaf "$parent"
  fi
  parent="${REPLY//$__zj_unsafe/_}"
  while [[ "$parent" == _* ]]; do parent="${parent#_}"; done
  while [[ "$parent" == *_ ]]; do parent="${parent%_}"; done
  [[ -n "$parent" ]] || parent=root

  __zj_leaf "$shown"
  name="${REPLY//$__zj_unsafe/_}"
  __zj_hash "$key"
  REPLY="$name-$parent-$REPLY"
}

# Attach to session $1 from outside Zellij, or switch to it from inside,
# creating it in folder $2 (the current one when not given) when it does not
# exist. In a subshell, so the cd stays there.
__zj_enter() {
  (
    if [[ -n "${2:-}" ]]; then
      builtin cd -- "$2" || exit
    fi
    if [[ -z "${ZELLIJ:-}" ]]; then
      exec zellij attach --create "$1"
    fi
    # switch-session moves this client but does not create the session from
    # the command line, so it is created in the background first; when it
    # exists already, Zellij only says so.
    zellij attach --create-background "$1" &>/dev/null
    zellij action switch-session "$1"
  )
}

# One picker row: folder, session, then what fzf shows (--with-nth 3),
# coloured as pwsh's zj: ● magenta, ★ yellow, ▸ blue, z and paths dim.
# $1 source (open, project, root, zoxide), $2 label, $3 folder (empty for a
# session), $4 session (empty for a folder), $5 1 for the session this shell
# runs in.
__zj_row() {
  local mark shown="" here=""
  case "$1" in
    open) mark=$'\e[35m●\e[0m' ;;
    project) mark=$'\e[33m★\e[0m' ;;
    root) mark=$'\e[34m▸\e[0m' ;;
    *) mark=$'\e[2mz\e[0m' ;;
  esac
  if [[ -n "$3" ]]; then
    __zj_shown "$3"
    shown="$REPLY"
  fi
  [[ "${5:-0}" == 1 ]] && here=$'  \e[35m●\e[0m \e[2;3mhere\e[0m'
  printf '%s\t%s\t%s %-24s \e[2m%s\e[0m%s\n' "$3" "$4" "$mark" "$2" "$shown" "$here"
}

# zj's rows, in the session picker's order (pwsh's Get-ZellijPickerEntry):
# the running sessions, zoxide's folders, the projects, then the folders of
# the roots. Sessions come newest first, the current one last: outside a
# plugin, Zellij tells when a session was created but not when it was last
# used. zoxide's folders are its most frecent, up to projects.jsonc's
# zoxide.limit, leaving out the home folder, the roots and every folder listed
# below them. Roots list their folders down to their depth, sorted by path
# ignoring case, leaving out hidden folders (a leading dot) and links.
__zj_rows() {
  local -A listed=() skip=()
  local -a later=()
  local zfd="" line name when rest here age unit folder label i base depth rel n=0
  local session_re='^(.+) \[Created ([^]]*) ago\](.*)$' part_re='([0-9]+)[[:space:]]*([a-z])'

  # zoxide runs while zellij lists the sessions, the slow one (~200 ms).
  if command -v zoxide &>/dev/null; then
    exec {zfd}< <(zoxide query -l 2>/dev/null)
  fi

  while IFS=$'\t' read -r here age name; do
    __zj_row open "$name" "" "$name" "$here"
  done < <(
    zellij list-sessions --no-formatting 2>/dev/null | while IFS= read -r line; do
      line="${line%$'\r'}"
      [[ "$line" =~ $session_re ]] || continue
      name="${BASH_REMATCH[1]}" when="${BASH_REMATCH[2]}" rest="${BASH_REMATCH[3]}"
      [[ "$rest" == *EXITED* ]] && continue
      here=0
      [[ "$rest" == *current* ]] && here=1
      age=0
      while [[ "$when" =~ $part_re ]]; do
        case "${BASH_REMATCH[2]}" in
          d) unit=86400 ;;
          h) unit=3600 ;;
          m) unit=60 ;;
          s) unit=1 ;;
          *) unit=0 ;;
        esac
        age=$((age + 10#${BASH_REMATCH[1]} * unit))
        when="${when#*"${BASH_REMATCH[0]}"}"
      done
      printf '%s\t%s\t%s\n' "$here" "$age" "$name"
    done | sort -t$'\t' -k1,1n -k2,2n
  )

  __zj_config
  __zj_comparable "$__zj_home"
  skip["$REPLY"]=1

  for i in "${!__zj_ppath[@]}"; do
    __zj_expand "${__zj_ppath[i]}"
    folder="$REPLY"
    [[ -d "$folder" ]] || continue
    __zj_comparable "$folder"
    [[ -z "${listed[$REPLY]:-}" ]] || continue
    listed["$REPLY"]=1
    label="${__zj_pname[i]}"
    [[ -n "$label" ]] || { __zj_leaf "$folder" && label="$REPLY"; }
    later+=("project" "$label" "$folder")
  done

  for i in "${!__zj_rpath[@]}"; do
    __zj_expand "${__zj_rpath[i]}"
    base="$REPLY"
    while [[ "$base" == ?*/ ]]; do base="${base%/}"; done
    [[ -d "$base" ]] || continue
    __zj_comparable "$base"
    skip["$REPLY"]=1
    depth="${__zj_rdepth[i]}"
    # Sorted on the relative path in lower case, then \x1f and the path.
    while IFS=$'\x1f' read -r _ rel; do
      folder="$base/$rel"
      __zj_comparable "$folder"
      [[ -z "${listed[$REPLY]:-}" ]] || continue
      listed["$REPLY"]=1
      __zj_leaf "$rel"
      later+=("root" "$REPLY" "$folder")
    done < <(
      find "$base" -mindepth 1 -maxdepth "$depth" -name '.*' -prune -o -type d -printf '%P\n' 2>/dev/null |
        while IFS= read -r rel; do printf '%s\x1f%s\n' "${rel,,}" "$rel"; done |
        LC_ALL=C sort
    )
  done

  if [[ -n "$zfd" ]]; then
    while ((n < __zj_limit)) && IFS= read -r -u "$zfd" folder; do
      folder="${folder%$'\r'}"
      [[ -n "$folder" ]] || continue
      __zj_comparable "$folder"
      [[ -z "${skip[$REPLY]:-}" && -z "${listed[$REPLY]:-}" ]] || continue
      __zj_leaf "$folder"
      __zj_row zoxide "$REPLY" "$folder" ""
      n=$((n + 1))
    done
    exec {zfd}<&-
  fi

  for ((i = 0; i < ${#later[@]}; i += 3)); do
    __zj_row "${later[i]}" "${later[i + 1]}" "${later[i + 2]}" ""
  done
}

zj() {
  local dir="${1:-}" picked rest session preview

  if [[ -z "$dir" ]]; then
    if ! command -v fzf &>/dev/null; then
      echo "zj: fzf is not installed; give a folder (zj DIR)" >&2
      return 1
    fi
    # fzf.sh's folder preview, on the row's folder; a session's empty folder
    # only makes eza fail quietly. Through cmd.exe on Windows, as every fzf
    # here (fzf.sh).
    preview='eza --tree --level=2 --color=always --icons=always --group-directories-first --git-ignore {}'
    [[ -n "${FZF_PREVIEW_DIR:-}" ]] && preview="$FZF_PREVIEW_DIR"
    preview="${preview%'{}'}{1}"
    if ((__zj_win)); then
      preview+=' 2>nul'
    else
      preview+=' 2>/dev/null'
    fi
    picked="$(__zj_rows | fzf --ansi --delimiter '\t' --with-nth 3 --tiebreak index \
      --prompt 'project ❯ ' --header '● open · ★ project · ▸ root · z zoxide' \
      --preview "$preview")" || return 0
    [[ -n "$picked" ]] || return 0
    dir="${picked%%$'\t'*}"
    rest="${picked#*$'\t'}"
    session="${rest%%$'\t'*}"
    if [[ -n "$session" ]]; then
      __zj_enter "$session"
      return
    fi
  fi

  # The full path, as pwsh's Resolve-Path gives it: Windows form on Windows.
  dir="$(builtin cd -- "$dir" && if ((__zj_win)); then pwd -W; else pwd; fi)" || return 1
  __zj_session_name "$dir"
  __zj_enter "$REPLY" "$dir"
}
