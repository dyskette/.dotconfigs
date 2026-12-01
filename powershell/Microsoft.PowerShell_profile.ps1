#Requires -Version 7
# Interactive profile: no Set-StrictMode or ErrorActionPreference here, both
# would apply to every command typed in the shell.
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidGlobalVars', '',
    Justification = 'Prompt and fnm state must outlive the profile script and be visible to prompt and event handlers.')]
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidUsingInvokeExpression', '',
    Justification = "fnm's documented PowerShell integration is 'fnm env | Invoke-Expression'.")]
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSReviewUnusedParameter', 'wordToComplete',
    Justification = 'Argument completers receive their arguments positionally; the dotnet one does not need the word.')]
param()

# UTF-8 both ways with native programs. The console defaults to the OEM code
# page (437), so a path fzf, fd or rg prints with ñ or á would come back
# garbled when captured into a variable.
[Console]::InputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

# The pwsh shim (windows/pwsh-shim, built by windows/Install-PwshShim.ps1)
# first on PATH, for this shell and everything started from it, psmux
# servers included: psmux 3.4.0 runs every popup command through `pwsh`, and
# the shim starts a plain program call (& 'fzf' ...) directly instead of
# after ~400 ms of PowerShell startup. Anything else it hands to the real
# pwsh, so a `pwsh` typed here still is one.
$pwshShim = Join-Path $HOME '.local\opt\pwsh-shim'
if ((Test-Path -LiteralPath (Join-Path $pwshShim 'pwsh.exe')) -and ($env:PATH -split ';') -notcontains $pwshShim) {
    $env:PATH = "$pwshShim;$env:PATH"
}
Remove-Variable pwshShim

Set-PSReadLineKeyHandler -Key 'Ctrl+p' -Function HistorySearchBackward
Set-PSReadLineKeyHandler -Key 'Ctrl+n' -Function HistorySearchForward
Set-PSReadLineKeyHandler -Key "Ctrl+y" -Function AcceptSuggestion
Set-PSReadLineKeyHandler -Key "Ctrl+d" -Function DeleteCharOrExit

# One PATH scan for every tool the profile wires up, instead of one per tool.
$tools = @{}
Get-Command nvim, yazi, fnm, dotnet -CommandType Application -ErrorAction SilentlyContinue |
    ForEach-Object { $tools[$_.Name -replace '\.exe$', ''] = $_.Source }

# The prompt: [󰣀 ][domain\]user@host dir ❯
#
# Who and where never change within a shell, so that part is built once; each
# prompt only shortens the path and picks the status colour, with no external
# program or module, so it stays instant. Colours are the terminal's own 16,
# so they follow its light/dark theme by themselves.
& {
    $user = [Environment]::UserName
    $isAdmin = if ($IsWindows) {
        [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
            [Security.Principal.WindowsBuiltInRole]::Administrator)
    } else {
        $user -eq 'root'
    }
    $global:PromptChar = if ($isAdmin) {
        '#'
    } else {
        '❯'
    }
    $head = if ($isAdmin) {
        "`e[1;31m$user`e[0m"
    } else {
        "`e[32m$user`e[0m"
    }

    # Domain accounts (AD, Entra ID) are domain\user, as whoami prints
    # them, and that is the name runas, ACLs and shares want. A local
    # account's domain is the machine itself, so it is left out there.
    $domain = if ($IsWindows) {
        [Environment]::UserDomainName
    }
    if ($domain -and $domain -ne [Environment]::MachineName) {
        $head = "`e[2m$($domain.ToLower())\`e[22m$head"
    }

    if ($env:SSH_CONNECTION) {
        $head = "`e[33m󰣀`e[0m $head"
    }

    $global:PromptHead = "$head`e[34m@$([Environment]::MachineName.ToLower())`e[0m "
}

# PSReadLine redraws this part of the prompt in red while the line has a
# syntax error.
Set-PSReadLineOption -PromptText "$global:PromptChar "

function prompt {
    $ok = $?
    $loc = $executionContext.SessionState.Path.CurrentLocation

    # Follow the Windows app theme for psmux, which has no theme detection of
    # its own: set-theme.ps1 reads SYSTEM_COLOR_THEME. BAT_THEME is the same
    # answer for bat, which cannot detect it inside an fzf preview (see
    # CliTools.ps1). A direct registry read, as Get-ItemProperty costs a
    # provider round trip on every prompt.
    if ($IsWindows) {
        $light = [Microsoft.Win32.Registry]::GetValue(
            'HKEY_CURRENT_USER\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize', 'AppsUseLightTheme', 0)
        $env:SYSTEM_COLOR_THEME = if ($light) {
            'light'
        } else {
            'dark'
        }
        $env:BAT_THEME = "flexoki-$($env:SYSTEM_COLOR_THEME)"
    }

    # Shell integration (OSC 133): the end of the last command with its exit
    # code (D), then where the prompt starts (A) and where it ends (B); the
    # command start (C) is sent from the history handler below. Windows
    # Terminal draws scrollbar marks from them and jumps between prompts.
    # D only after a C, so the first prompt reports no phantom command.
    $osc = ""
    if ($global:CommandRunning) {
        $code = if ($ok) { 0 } elseif ($global:LASTEXITCODE) { $global:LASTEXITCODE } else { 1 }
        $osc += "`e]133;D;$code`a"
        $global:CommandRunning = $false
    }
    $osc += "`e]133;A`a"

    # Report the working directory so a new pane, split or tab opens where
    # this one is. PowerShell's cd does not change the process's directory,
    # so the terminal cannot find it on its own. OSC 9;9 is ConEmu's, which
    # Windows Terminal honours.
    if ($loc.Provider.Name -eq "FileSystem") {
        $osc += "`e]9;9;`"$($loc.ProviderPath)`"`e\"
    }

    # Title at the prompt: the current folder (~ for home), as bash does,
    # so a tab or psmux window reads as where the shell is. Without it the
    # title is pwsh.exe's full path.
    $folder = if ($loc.ProviderPath -eq $HOME) {
        "~"
    } else {
        Split-Path -Leaf $loc.ProviderPath
    }
    $host.UI.Write("$osc`e]2;$folder`a")

    # ~ for home, and only the last three folders, as bash's
    # PROMPT_DIRTRIM=3: ~\...\a\b\c
    $path = if ($loc.Provider.Name -eq "FileSystem") {
        $loc.ProviderPath
    } else {
        $loc.Path
    }
    $sep = [IO.Path]::DirectorySeparatorChar
    if ($path.StartsWith($HOME, [StringComparison]::OrdinalIgnoreCase) -and
        ($path.Length -eq $HOME.Length -or $path[$HOME.Length] -eq $sep)) {
        $path = "~" + $path.Substring($HOME.Length)
    }
    $parts = $path.Split($sep)
    if ($parts.Count -gt 4) {
        $path = $parts[0] + $sep + "..." + $sep + ($parts[-3..-1] -join $sep)
    }

    $style = if ($ok) {
        "`e[32m"
    } else {
        "`e[31m"
    }
    "$global:PromptHead`e[36m$path`e[0m $style$global:PromptChar`e[0m `e]133;B`a"
}

# Title while a command runs: its first word (npm, dotnet, ...), as bash does.
# PSReadLine calls this on Enter, just before the line executes; returning its
# default decision keeps the usual history filtering (e.g. of secrets).
#
# Also the OSC 133 "command starts" mark (C), the one shell integration mark
# the prompt function cannot send; see prompt.
Set-PSReadLineOption -AddToHistoryHandler {
    param([string]$line)
    $command = ($line.TrimStart() -split '\s+', 2)[0]
    if ($command) {
        [Console]::Write("$([char]27)]2;$command$([char]7)$([char]27)]133;C$([char]7)")
        $global:CommandRunning = $true
    }
    [Microsoft.PowerShell.PSConsoleReadLine]::GetDefaultAddToHistoryOption($line)
}

<#
.SYNOPSIS
    Switch this shell back to PowerShell's stock prompt (PS C:\path>), e.g. for
    screenshots, recordings or pasting a session somewhere.
.DESCRIPTION
    Also undoes what the custom prompt relies on: PSReadLine's error colouring
    goes back to the stock "> ", and the window title stops following the
    folder and the running command. The theme variables (BAT_THEME,
    DELTA_FEATURES, SYSTEM_COLOR_THEME) keep their last values but no longer
    follow the Windows theme. Only this session is affected; a new shell
    starts with the custom prompt again.
#>
function Disable-Prompt {
    function global:prompt {
        "PS $($executionContext.SessionState.Path.CurrentLocation)$('>' * ($nestedPromptLevel + 1)) "
    }

    Set-PSReadLineOption -PromptText '> '
    # Keeps the stock history filtering (e.g. of secrets), only without the title.
    Set-PSReadLineOption -AddToHistoryHandler {
        param([string]$line)
        [Microsoft.PowerShell.PSConsoleReadLine]::GetDefaultAddToHistoryOption($line)
    }
    $host.UI.RawUI.WindowTitle = [Environment]::ProcessPath
}

if (-not $env:SHELL) {
    $env:SHELL = [Environment]::ProcessPath
    # The Store build runs from inside its package folder, which Windows
    # refuses to start directly (only through its app execution alias) and
    # whose name changes with every update; children such as OpenCode that
    # spawn $SHELL would fail. Hand them the alias instead.
    $packaged = Join-Path $env:ProgramFiles 'WindowsApps'
    if ($env:SHELL.StartsWith($packaged, [StringComparison]::OrdinalIgnoreCase)) {
        $env:SHELL = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\pwsh.exe'
    }
}

if ($tools.nvim) {
    $env:EDITOR = "nvim"
}

if ($tools.yazi) {
    $env:YAZI_FILE_ONE = Join-Path $env:ProgramFiles 'Git\usr\bin\file.exe'
}

if ($tools.fnm) {
    # An interactive shell runs it once PowerShell is first idle, i.e. just
    # after the first prompt is drawn, so starting fnm does not delay it.
    # -Command/-File runs never go idle, so they load it right away.
    #
    # The event action runs in a module of its own, and so would every
    # function fnm defines from it, its cd wrapper included. A module keeps
    # its own location history, so `cd -` could not go back past a
    # Set-Location made elsewhere (sd, sdf, y, ...). This script block
    # belongs to the session, being written here, and so does what it
    # defines when the action calls it.
    #
    # fnm puts a junction of its own on PATH for every shell, pointing at the
    # Node version in use. VS Code's server (Remote-SSH, tunnels) turns on
    # Redirection Guard, which the shells in its terminals inherit: they
    # refuse to follow junctions a non-admin made, so `node` is not found.
    # The folder it points to goes first on PATH, at load time and after
    # every `fnm` run, which covers its `fnm use` on cd. The junction stays
    # on PATH as well, since fnm warns on every switch when it is missing.
    $global:FnmExe = $tools.fnm
    $global:FnmInit = {
        & $FnmExe env --use-on-cd | Out-String | Invoke-Expression

        function global:fnm {
            & $FnmExe @args
            Sync-FnmPath
        }

        Sync-FnmPath
    }

    function Sync-FnmPath {
        $dir = $env:FNM_MULTISHELL_PATH

        while ($dir -and ($link = Get-Item -LiteralPath $dir -Force -ErrorAction Ignore).LinkType) {
            $dir = $link.Target
        }

        if (-not $dir -or $dir -eq $global:FnmNodeDir) {
            return
        }

        $rest = $env:PATH -split ';' | Where-Object { $_ -and $_ -ne $global:FnmNodeDir }
        $env:PATH = (@($dir) + $rest) -join ';'
        $global:FnmNodeDir = $dir
    }

    $nonInteractive = [Environment]::GetCommandLineArgs() -match '^-(c|command|f|file|e|ec|encodedcommand)$'

    if ($nonInteractive) {
        & $FnmInit
    } else {
        $null = Register-EngineEvent -SourceIdentifier PowerShell.OnIdle -MaxTriggerCount 1 -Action {
            & $global:FnmInit
        }
    }
}

if ($tools.dotnet) {
    # PowerShell parameter completion shim for the dotnet CLI
    Register-ArgumentCompleter -Native -CommandName dotnet -ScriptBlock {
        param($wordToComplete, $commandAst, $cursorPosition)
        dotnet complete --position $cursorPosition "$commandAst" | ForEach-Object {
            [System.Management.Automation.CompletionResult]::new($_, $_, "ParameterValue", $_)
        }
    }
}

<#
.SYNOPSIS
    psmux session for a project: switch-client from inside, attach from
    outside.
.DESCRIPTION
    With no Directory, picks one the way prefix s does: the bash project
    picker (tmux/scripts/project-picker.sh) lists tmux/projects.conf, its
    roots and zoxide's folders. The picker only creates the session and prints
    its name (--print); attaching happens here, so it goes through
    Invoke-Psmux like any other attach.
.PARAMETER Directory
    Open this folder's session instead of picking one.
#>
function tm {
    param(
        [Parameter(Position = 0)]
        [string]$Directory
    )

    $bash = Join-Path $env:ProgramFiles 'Git\usr\bin\bash.exe'
    $picker = Join-Path $HOME '.dotconfigs\tmux\scripts\project-picker.sh'
    $pickerArgs = @($picker, '--print')
    if ($Directory) {
        $pickerArgs += (Resolve-Path -LiteralPath $Directory -ErrorAction Stop).Path
    }

    $name = & $bash @pickerArgs | Select-Object -Last 1
    if (-not $name) {
        return
    }

    # "=" makes -t match the name exactly
    if ($env:TMUX) {
        psmux switch-client -t "=$name"
    } else {
        psmux attach-session -t "=$name"
    }
}

<#
.SYNOPSIS
    The Zellij session name of a folder, as the session picker names it.
.DESCRIPTION
    Repeats zellij/session-picker/src/naming.rs, so prefix s and zj meet at
    the same session without asking Zellij; keep the two in step, and bash's
    __zj_session_name (bash/bashrc.d/zellij.sh) with them. A project of
    zellij/projects.jsonc is named by its declared name, or its folder's name;
    any other folder name-parent-hash: the folder's name, its parent folder's
    name, and the first 4 hex digits of the FNV-1a hash (32 bits) of its path
    in ~ form, lower case, with / separators and no trailing one. Inside a
    name, ., :, spaces, / and \ become _.
.PARAMETER Folder
    The folder, as a full path.
#>
function Get-ZellijSessionName {
    param(
        [Parameter(Mandatory)]
        [string]$Folder
    )

    $safe = { param($text) $text -replace '[.: /\\]', '_' }
    # The compared form: / separators, no trailing one, lower case.
    $comparable = { param($path) ($path -replace '\\', '/').TrimEnd('/').ToLowerInvariant() }
    # The last part of a path, ignoring trailing separators.
    $leaf = {
        param($path)
        $trimmed = $path.TrimEnd('/', '\')
        $name = ($trimmed -split '[/\\]')[-1]
        if ($name) { $name } else { $path }
    }

    # The folder as the picker lists it: ~ form inside the home folder.
    $home_ = $HOME.TrimEnd('/', '\')
    $trimmed = $Folder.TrimEnd('/', '\')
    if (-not $trimmed -or $trimmed.EndsWith(':')) {
        $trimmed = $Folder
    }
    $shown = $trimmed
    if ($trimmed.Length -ge $home_.Length -and
        $trimmed.Substring(0, $home_.Length) -eq $home_ -and
        ($trimmed.Length -eq $home_.Length -or $trimmed[$home_.Length] -in '/', '\')) {
        $shown = '~' + ($trimmed.Substring($home_.Length) -replace '\\', '/')
    }

    $projectsFile = Join-Path $HOME '.dotconfigs\zellij\projects.jsonc'
    $projects = (Get-Content -LiteralPath $projectsFile -Raw -ErrorAction Ignore |
            ConvertFrom-Json -ErrorAction Ignore).projects
    foreach ($project in $projects) {
        if ((& $comparable $project.path) -eq (& $comparable $shown)) {
            $name = if ($project.name) { $project.name } else { & $leaf $project.path }
            return & $safe $name
        }
    }

    $parent = if ($shown -match '^(.*)[/\\][^/\\]*$') { $Matches[1] } else { '' }
    $parentName = if ($parent -eq '~') { Split-Path -Leaf $home_ } else { & $leaf $parent }
    $parentName = (& $safe $parentName).Trim('_')
    if (-not $parentName) {
        $parentName = 'root'
    }

    # FNV-1a, 32 bits. Written in decimal: PowerShell reads 0x811c9dc5 and
    # 0xffffffff as negative Int32s.
    $hash = [uint64]2166136261
    foreach ($byte in [Text.Encoding]::UTF8.GetBytes((& $comparable $shown))) {
        $hash = (($hash -bxor [uint64]$byte) * [uint64]16777619) -band [uint64]4294967295
    }
    '{0}-{1}-{2}' -f (& $safe (& $leaf $shown)), $parentName, $hash.ToString('x8').Substring(0, 4)
}

<#
.SYNOPSIS
    Attach to a Zellij session from outside Zellij, or switch to it from
    inside, creating it when it does not exist.
.PARAMETER Name
    The session.
.PARAMETER Folder
    Where a new session starts; the current folder when not given.
#>
function Enter-ZellijSession {
    param(
        [Parameter(Mandatory)]
        [string]$Name,

        [string]$Folder
    )

    # A new session starts in the folder zellij is run from.
    if ($Folder) {
        Push-Location -LiteralPath $Folder
    }
    try {
        if (-not $env:ZELLIJ) {
            zellij attach --create $Name
            return
        }
        # Inside Zellij: switch-session moves this client (the one that last
        # typed), but does not create the session from the command line, so
        # it is created in the background first; when it exists already,
        # Zellij only says so.
        zellij attach --create-background $Name *> $null
        zellij action switch-session $Name
    } finally {
        if ($Folder) {
            Pop-Location
        }
    }
}

<#
.SYNOPSIS
    What zj's picker lists, in the session picker's order (prefix s,
    zellij/session-picker): the running sessions, zoxide's folders, the
    projects of zellij/projects.jsonc, then the folders of its roots.
.DESCRIPTION
    Each entry has Source (Open, Zoxide, Project, Root), Label, Folder (a full
    path; empty for a session), Session (a session's name; empty for a
    folder) and Here (the session this shell runs in).

    Sessions come newest first, the current one last: outside a plugin,
    Zellij tells when a session was created but not when it was last used.
    zoxide's folders are its most frecent, up to projects.jsonc's
    zoxide.limit, leaving out the home folder, the roots and every folder
    listed below them. Roots list their folders down to their depth, sorted
    ignoring case, leaving out hidden folders (a leading dot), links and
    projects.
#>
function Get-ZellijPickerEntry {
    $comparable = { param($path) ($path -replace '\\', '/').TrimEnd('/').ToLowerInvariant() }
    $expand = { param($path) if ($path -match '^~([/\\]|$)') { $HOME + $path.Substring(1) } else { $path } }
    $entry = {
        param($source, $label, $folder, $session, $here)
        [pscustomobject]@{ Source = $source; Label = $label; Folder = $folder; Session = $session; Here = [bool]$here }
    }

    # zoxide runs while zellij lists the sessions: each is a process, and
    # zellij's (~200 ms) is the slow one.
    $limit = 30
    $zoxide = $null
    if (Get-Command zoxide -CommandType Application -ErrorAction Ignore) {
        $start = [Diagnostics.ProcessStartInfo]::new('zoxide', 'query -l')
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $zoxide = [Diagnostics.Process]::Start($start)
    }

    # Sessions: "NAME [Created 1h 2m 3s ago] (current)", exited ones left out.
    $running = foreach ($line in (zellij list-sessions --no-formatting 2>$null)) {
        if ($line -notmatch '^(.+?) \[Created (.*?) ago\](.*)$' -or $Matches[3] -match 'EXITED') {
            continue
        }
        $age = 0
        foreach ($part in [regex]::Matches($Matches[2], '(\d+)\s*([a-z])')) {
            $unit = @{ d = 86400; h = 3600; m = 60; s = 1 }[$part.Groups[2].Value]
            $age += [int]$part.Groups[1].Value * [int]$unit
        }
        [pscustomobject]@{ Name = $Matches[1]; Age = $age; Here = $Matches[3] -match 'current' }
    }
    foreach ($session in ($running | Sort-Object Here, Age)) {
        & $entry Open $session.Name '' $session.Name $session.Here
    }

    $config = Get-Content -LiteralPath (Join-Path $HOME '.dotconfigs\zellij\projects.jsonc') -Raw -ErrorAction Ignore |
        ConvertFrom-Json -ErrorAction Ignore

    $projects = foreach ($project in $config.projects) {
        $folder = & $expand $project.path
        if (Test-Path -LiteralPath $folder -PathType Container) {
            $label = if ($project.name) { $project.name } else { Split-Path -Leaf $folder }
            & $entry Project $label $folder '' $false
        }
    }
    $listed = [Collections.Generic.HashSet[string]]::new()
    foreach ($project in $projects) {
        [void]$listed.Add((& $comparable $project.Folder))
    }

    $skip = [Collections.Generic.HashSet[string]]::new()
    [void]$skip.Add((& $comparable $HOME))
    $rootFolders = foreach ($root in $config.roots) {
        $base = & $expand $root.path
        if (-not (Test-Path -LiteralPath $base -PathType Container)) {
            continue
        }
        [void]$skip.Add((& $comparable $base))
        $depth = if ($root.depth) { [int]$root.depth } else { 1 }
        $level = @(Get-Item -LiteralPath $base)
        $found = for ($i = 0; $i -lt $depth -and $level; $i++) {
            $level = @($level | Get-ChildItem -Directory -ErrorAction Ignore |
                    Where-Object { -not $_.Name.StartsWith('.') -and -not $_.LinkType })
            $level
        }
        $found | Sort-Object { $_.FullName.Substring($base.Length).ToLowerInvariant() } |
            Where-Object { $listed.Add((& $comparable $_.FullName)) } |
            ForEach-Object { & $entry Root $_.Name $_.FullName '' $false }
    }

    if ($null -ne $config.zoxide.limit) {
        $limit = [int]$config.zoxide.limit
    }
    if ($zoxide) {
        $output = $zoxide.StandardOutput.ReadToEnd()
        $zoxide.WaitForExit()
        $zoxide.Dispose()
    }
    if ($zoxide -and $limit -gt 0) {
        $output -split '\r?\n' |
            Where-Object { $_ -and -not $skip.Contains((& $comparable $_)) -and -not $listed.Contains((& $comparable $_)) } |
            Select-Object -First $limit |
            ForEach-Object { & $entry Zoxide (Split-Path -Leaf $_) $_ '' $false }
    }
    $projects
    $rootFolders
}

<#
.SYNOPSIS
    Zellij session for a project: attach from outside Zellij, switch from
    inside.
.DESCRIPTION
    With no Directory, picks one with fzf, in the session picker's order
    (Get-ZellijPickerEntry): the pointer starts on the first row, the newest
    other session, so zj then Enter goes back to it. A folder's session is the
    one the session picker (prefix s) opens for it (Get-ZellijSessionName).
    Zellij creates it in the folder, with the default layout, when it does
    not exist, and resurrects it when it has exited.
.PARAMETER Directory
    Open this folder's session instead of picking one (. for the current
    folder).
#>
function zj {
    param(
        [Parameter(Position = 0)]
        [string]$Directory
    )

    if (-not $Directory) {
        # Rows: folder, session, then what is shown (--with-nth 3), coloured
        # as tmux's picker: ★ yellow, ▸ blue, z and paths dim, ● magenta.
        $esc = [char]27
        $marks = @{ Open = "$esc[35m●$esc[0m"; Project = "$esc[33m★$esc[0m"; Root = "$esc[34m▸$esc[0m"; Zoxide = "$esc[2mz$esc[0m" }
        $homePath = $HOME.TrimEnd('/', '\')
        # Rows go to fzf as they are made, so it opens before the list is
        # complete.
        $rows = {
            Get-ZellijPickerEntry | ForEach-Object {
                $shown = $_.Folder
                if ($shown -and $shown.StartsWith($homePath, [StringComparison]::OrdinalIgnoreCase) -and
                    ($shown.Length -eq $homePath.Length -or $shown[$homePath.Length] -in '/', '\')) {
                    $shown = '~' + ($shown.Substring($homePath.Length) -replace '\\', '/')
                }
                $here = if ($_.Here) { "  $esc[35m●$esc[0m $esc[2;3mhere$esc[0m" } else { '' }
                "{0}`t{1}`t{2} {3,-24} $esc[2m{4}$esc[0m{5}" -f $_.Folder, $_.Session, $marks[$_.Source], $_.Label, $shown, $here
            }
        }
        # The preview goes through cmd.exe, as every fzf here (CliTools.ps1);
        # a session's empty folder only makes eza fail quietly.
        $preview = ($FzfPreviewDir -replace '\{\}$', '{1}') + ' 2>nul'
        $picked = Invoke-Fzf $rows @(
            '--ansi', '--delimiter=\t', '--with-nth=3', '--tiebreak=index', '--prompt=project ❯ ',
            '--header=● open · ★ project · ▸ root · z zoxide', "--preview=$preview")
        if (-not $picked) {
            return
        }
        $folder, $session = ($picked -split "`t")[0, 1]
        if ($session) {
            Enter-ZellijSession $session
            return
        }
        $Directory = $folder
    }

    $folder = (Resolve-Path -LiteralPath $Directory -ErrorAction Stop).ProviderPath
    Enter-ZellijSession (Get-ZellijSessionName $folder) $folder
}

<#
.SYNOPSIS
    psmux (and its tmux alias) with tmux's detach-on-destroy off: when the
    session the client is on ends because its last pane closed, attach to the
    most recently used session left instead of dropping back to this shell.
.DESCRIPTION
    psmux has no detach-on-destroy, and a hook cannot move the client either:
    the server exits right after running it. What psmux does keep is the
    session a client last entered, switches included, in
    ~/.psmux/last_session. If that session still has a port file once the
    client is gone, the client was detached on purpose and the loop stops.
    Only client commands from outside psmux are looped; everything else runs
    as is.
#>
function Invoke-Psmux {
    $exe = (Get-Command psmux -CommandType Application)[0].Source
    $client = -not $env:TMUX -and (
        $args.Count -eq 0 -or
        $args[0] -in 'attach-session', 'attach', 'a', 'at' -or
        ($args[0] -in 'new-session', 'new' -and $args -notcontains '-d'))

    & $exe @args
    if (-not $client) {
        return
    }

    $data = Join-Path $HOME '.psmux'
    while ($true) {
        $last = Get-Content -LiteralPath (Join-Path $data 'last_session') -ErrorAction Ignore
        if (-not $last -or (Test-Path -LiteralPath (Join-Path $data "$last.port"))) {
            return
        }
        & $exe has-session 2>$null
        if ($LASTEXITCODE -ne 0) {
            return
        }
        & $exe attach-session
    }
}

function psmux {
    Invoke-Psmux @args
}
function tmux {
    Invoke-Psmux @args
}

# The user-mode sshd started from ~/.ssh/sshd/sshd_config. Only processes
# started with that config are touched, never a system OpenSSH service.
$global:SshServerConfig = "$env:USERPROFILE\.ssh\sshd\sshd_config"

<#
.SYNOPSIS
    sshd processes started from $SshServerConfig.
#>
function Get-SshServerProcess {
    Get-CimInstance Win32_Process -Filter "Name = 'sshd.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($global:SshServerConfig, [StringComparison]::OrdinalIgnoreCase) }
}

function Start-SshServer {
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([string])]
    param()

    # The enum, not the 'Administrators' name: group names are localized
    # ('Administradores'), and the string check never matches there.
    $isAdmin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
        [Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($isAdmin) {
        throw 'Elevated window: SSH sessions would run as administrator. Use a normal window.'
    }
    if (Get-NetTCPConnection -LocalPort 22 -State Listen -ErrorAction SilentlyContinue) {
        Write-Warning 'Port 22 is already in use.'; return
    }
    if (-not $PSCmdlet.ShouldProcess($global:SshServerConfig, 'Start sshd')) { return }
    $p = Start-Process "$env:windir\System32\OpenSSH\sshd.exe" -ArgumentList '-f', "`"$global:SshServerConfig`"" -WindowStyle Hidden -PassThru
    Start-Sleep -Milliseconds 500
    if ($p.HasExited) {
        throw "sshd exited (code $($p.ExitCode)). Debug with: sshd -d -f `"$global:SshServerConfig`""
    }
    "sshd started (PID $($p.Id))"
}

function Stop-SshServer {
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([string])]
    param()

    $processes = @(Get-SshServerProcess)
    if ($processes.Count -eq 0) { return 'sshd not running' }
    foreach ($process in $processes) {
        if ($PSCmdlet.ShouldProcess("sshd $($process.ProcessId)", 'Stop')) {
            Stop-Process -Id $process.ProcessId
        }
    }
    "sshd stopped ($($processes.Count) process(es))"
}

function Get-SshServer {
    $processes = @(Get-SshServerProcess)
    if ($processes.Count -gt 0) {
        $processes | Select-Object @{ n = 'Id'; e = { $_.ProcessId } }, @{ n = 'StartTime'; e = { $_.CreationDate } }
    } else {
        'sshd not running'
    }
}

# fzf, fd, ripgrep, bat, eza, yazi, lazygit and zoxide: key bindings (Ctrl+t,
# Alt+c, Ctrl+r, Ctrl+g, Alt+z) and commands (sf, sd, sg, y, lg, ...). Last,
# because zoxide hooks into the prompt defined above.
. (Join-Path $PSScriptRoot 'CliTools.ps1')