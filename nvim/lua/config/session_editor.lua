--- The session's editor under Zellij: one nvim per session, the one in the
--- nvim slot (zellij/layouts/slots.kdl), takes the files opened anywhere in
--- the session (zj-edit, zellij/edit-client).
---
--- The work happens here, in the nvim that is already running, rather than in
--- the client: it only sends its folder and arguments over one RPC call, so
--- it stays a thin transport. On Windows, where starting a process is the
--- expensive part, that is what keeps it cheap.
local M = {}

local is_windows = vim.fn.has("win32") == 1

--- The tab the editor runs in (zellij/layouts/slots.kdl).
local EDITOR_TAB = "nvim"

--- Positions a single argument may carry, longest first: "x:5:3" read as
--- FILE:LINE would be file "x:5".
local POSITION_PATTERNS = { "^(.+):(%d+):%d+$", "^(.+):(%d+)$" }

--- Where session `session`'s editor listens. Only `\` and `/` are replaced:
--- anything else is valid in a pipe or socket name. zj-edit repeats this
--- rule (address in zellij/edit-client/src/editor.rs): keep the two in step.
---@param session string Zellij session name
---@return string address named pipe on Windows, socket path elsewhere
function M.address(session)
  local name = "nvim-zellij-" .. session:gsub("[\\/]", "_")
  if is_windows then
    return [[\\.\pipe\]] .. name
  end
  local dir = vim.env.XDG_RUNTIME_DIR or vim.env.TMPDIR or "/tmp"
  return dir .. "/" .. name .. ".sock"
end

--- Become the session's editor: listen on the session's address. Called
--- from the nvim slot's command line (--cmd), so other nvims in the session
--- stay ordinary. Does nothing outside Zellij, or when another nvim already
--- holds the address.
function M.listen()
  local session = vim.env.ZELLIJ_SESSION_NAME
  if not session or session == "" then
    return
  end
  pcall(vim.fn.serverstart, M.address(session))
end

--- `path` as the caller in `cwd` meant it: relative names are taken from the
--- caller's folder, not from this editor's.
---@param cwd string
---@param path string
---@return string
local function resolve(cwd, path)
  if vim.fn.isabsolutepath(path) == 0 then
    path = vim.fs.joinpath(cwd, path)
  end
  return vim.fs.normalize(path, { win = is_windows })
end

--- Splits `FILE:LINE[:COL]` into FILE and LINE (the column is ignored), but
--- only when FILE exists, so a name that really ends in `:12` stays whole.
---@param path string
---@return string file
---@return integer? line
local function split_position(path)
  for _, pattern in ipairs(POSITION_PATTERNS) do
    local file, line = path:match(pattern)
    if file and vim.uv.fs_stat(file) then
      return file, tonumber(line)
    end
  end
  return path, nil
end

--- `:drop`s `files`; an error shows as a notification. Not E325: run from
--- Lua, `:drop` raises it after the swap-file question has been answered,
--- and the file is then open as the user chose.
---@param files string[]
local function drop(files)
  local ok, err = pcall(vim.cmd.drop, { args = vim.tbl_map(vim.fn.fnameescape, files) })
  if not ok and not tostring(err):find("E325", 1, true) then
    vim.notify(tostring(err), vim.log.levels.ERROR)
  end
end

--- Brings the editor's tab forward. Started and not waited for: the tab
--- switch is a zellij process.
local function focus_editor_tab()
  if vim.env.ZELLIJ then
    vim.system({ "zellij", "action", "go-to-tab-name", EDITOR_TAB })
  end
end

--- Open `args` as a caller in folder `cwd` meant them, and bring this
--- editor's tab forward. A single `FILE:LINE[:COL]` argument opens FILE at
--- LINE, centred. `drop` reuses a window that already shows a file.
---
--- Returns before opening: the files open once the reply has gone, so the
--- client never waits on what opening may bring up (a swap-file question, a
--- "Press ENTER" after an error). Those show in this editor, whose tab is
--- coming forward, and are answered there as usual.
---@param cwd string the caller's folder
---@param args string[] files, or one FILE:LINE[:COL]
function M.open(cwd, args)
  local files = vim.tbl_map(function(arg)
    return resolve(cwd, arg)
  end, args)
  local line
  if #files == 1 then
    files[1], line = split_position(files[1])
  end

  focus_editor_tab()
  vim.schedule(function()
    if #files > 0 then
      drop(files)
    end
    if line then
      vim.cmd("normal! " .. line .. "Gzz")
    end
  end)
end

return M
