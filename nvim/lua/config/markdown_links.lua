-- `gf` on a markdown link opens its target: relative or absolute paths, with
-- an optional GitHub line anchor (`notes.md#L42`). URLs go to the browser.
-- Off a link, `gf` keeps its built-in behaviour.
--
-- The link is read from the markdown_inline treesitter tree rather than with
-- patterns, so titles, nested brackets and parentheses in paths need no
-- special casing. Both parsers are installed by plugins/treesitter.lua.
local M = {}

--- Return the destination of the markdown link or image under the cursor.
---@return string?
local function link_under_cursor()
  local ok, parser = pcall(vim.treesitter.get_parser, 0)
  if not ok or not parser then
    return
  end
  -- Injected trees (markdown_inline) are parsed lazily; parse them now.
  parser:parse(true)

  local node = vim.treesitter.get_node({ ignore_injections = false })
  while node and node:type() ~= "inline_link" and node:type() ~= "image" do
    node = node:parent()
  end
  if not node then
    return
  end

  for child in node:iter_children() do
    if child:type() == "link_destination" then
      -- `[x](<a b.md>)`: the brackets only delimit the destination.
      return (vim.treesitter.get_node_text(child, 0):gsub("^<(.*)>$", "%1"))
    end
  end
end

local function follow_link()
  local target = link_under_cursor()
  if not target then
    local ok, err = pcall(vim.cmd, "normal! gf")
    if not ok then
      vim.notify((tostring(err):gsub("^.-:E", "E")), vim.log.levels.WARN)
    end
    return
  end

  -- A scheme has two or more characters, so `C:\...` is not taken for one.
  if target:match("^%a[%w+.-]+:") then
    vim.ui.open(target)
    return
  end

  local file, frag = target:match("^([^#]*)#?(.*)$")
  vim.cmd("normal! m'") -- add to the jumplist so <C-o> returns here

  if file ~= "" then
    file = vim.fs.normalize(vim.uri_decode(file))
    if vim.fn.isabsolutepath(file) == 0 then
      file = vim.fs.joinpath(vim.fn.expand("%:p:h"), file)
    end
    vim.cmd.edit(vim.fn.fnameescape(file))
  end

  local lnum = tonumber(frag:match("^L(%d+)"))
  if lnum then
    vim.api.nvim_win_set_cursor(0, { math.min(lnum, vim.api.nvim_buf_line_count(0)), 0 })
  end
end

function M.setup()
  vim.api.nvim_create_autocmd("FileType", {
    group = vim.api.nvim_create_augroup("config_markdown_links", { clear = true }),
    pattern = "markdown",
    callback = function(ev)
      vim.keymap.set("n", "gf", follow_link, { buffer = ev.buf, desc = "Follow markdown link" })
    end,
  })
end

return M
