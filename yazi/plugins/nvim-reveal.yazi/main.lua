--- @since 26.8.15
-- Reveal, in this yazi, the file the session's nvim is showing: yazi enters
-- its folder and hovers it.
--
-- Pulls rather than being pushed to: the session's nvim already listens on a
-- per-session address (nvim/lua/config/session_editor.lua), so this asks it
-- with `nvim --server <address> --remote-expr`. That needs no fixed yazi
-- client id, and yazi only moves when asked, never while being browsed.
--
-- Usage, in keymap.toml:
--
--   [[mgr.prepend_keymap]]
--   on = ["g", "n"]
--   run = "plugin nvim-reveal"

local M = {}

local is_windows = ya.target_family() == "windows"

-- The current buffer's full path, or "" when it is not a file on disk
-- (a picker, a terminal, a new unsaved buffer).
local EXPR = "filereadable(expand('%:p')) ? expand('%:p') : ''"

--- Where session `session`'s editor listens. Repeats address() in
--- nvim/lua/config/session_editor.lua (and zellij/edit-client/src/editor.rs):
--- keep the three in step.
--- @param session string
--- @return string
local function address(session)
	local name = "nvim-zellij-" .. session:gsub("[\\/]", "_")
	if is_windows then
		return [[\\.\pipe\]] .. name
	end
	local dir = os.getenv("XDG_RUNTIME_DIR") or os.getenv("TMPDIR") or "/tmp"
	return dir .. "/" .. name .. ".sock"
end

local function warn(content)
	ya.notify({ title = "nvim-reveal", content = content, timeout = 3, level = "warn" })
end

function M:entry()
	local session = os.getenv("ZELLIJ_SESSION_NAME")
	if not session or session == "" then
		return warn("Not inside a Zellij session")
	end

	-- --headless: without it the client starts its UI and the terminal setup
	-- sequences land in stdout ahead of the path. --clean: the client only
	-- relays the expression, so loading the config would be wasted startup.
	local output, err = Command("nvim")
		:arg({ "--headless", "--clean", "--server", address(session), "--remote-expr", EXPR })
		:stdout(Command.PIPED)
		:stderr(Command.PIPED)
		:output()

	if not output then
		return warn("Cannot run nvim: " .. tostring(err))
	end
	if not output.status.success then
		return warn("The session's nvim did not answer")
	end

	local path = output.stdout:gsub("%s+$", "")
	if path == "" then
		return warn("nvim's current buffer is not a file")
	end

	ya.emit("reveal", { path })
end

return M
