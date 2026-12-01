--- @since 26.8.15
-- Folder previewer: the folder as an eza tree, two levels deep, gitignored
-- entries left out, folders first.
--
-- Runs eza directly rather than through piper.yazi, which wraps every command
-- in `sh -c`. The command needs no shell (one program, fixed flags, the path
-- as an argument), and on Windows `sh` is Git's MSYS sh.exe: not on PATH with
-- Git's default install, and about 20-40 ms of extra startup per preview when
-- it is. eza's colours are ANSI, so they follow the light/dark theme.
--
-- Usage, in yazi.toml:
--
--   [[plugin.prepend_previewers]]
--   url = "*/"
--   run = "eza-tree"

local M = {}

local ARGS = {
	"--tree",
	"--level=2",
	"--color=always",
	"--icons=always",
	"--group-directories-first",
	"--git-ignore",
	"--no-quotes",
}

local function show(job, s) ya.preview_widget(job, ui.Text.parse(s):area(job.area):wrap(ui.Wrap.YES)) end

function M:peek(job)
	local child, err = Command("eza")
		:arg(ARGS)
		:arg(tostring(job.file.path))
		:stdout(Command.PIPED)
		:stderr(Command.PIPED)
		:spawn()

	if not child then
		return show(job, "eza: " .. tostring(err))
	end

	-- Read only as far as the visible window (skip + height); the rest of a
	-- large tree is never needed, and the child is killed below.
	local limit = job.area.h
	local i, outs, errs = 0, {}, {}
	repeat
		local line, event = child:read_line()
		if event == 1 then
			errs[#errs + 1] = line
		elseif event ~= 0 then
			break
		else
			i = i + 1
			if i > job.skip then
				outs[#outs + 1] = line
			end
		end
	until i >= job.skip + limit

	child:start_kill()

	-- eza reports unreadable subfolders on stderr but still prints the rest
	-- of the tree, so its errors replace the preview only when there is no
	-- tree at all.
	if i == 0 and #errs > 0 then
		show(job, table.concat(errs, ""))
	elseif job.skip > 0 and i < job.skip + limit then
		-- Scrolled past the end: step back so the last page stays full.
		ya.emit("peek", { math.max(0, i - limit), only_if = job.file.url, upper_bound = true })
	else
		ya.preview_widget(job, ui.Text.parse(table.concat(outs, "")):area(job.area))
	end
end

-- Scrolling works as in the text previewer: it re-peeks with a new skip.
function M:seek(job) require("code"):seek(job) end

return M
