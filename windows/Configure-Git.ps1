#Requires -Version 7
<#
.SYNOPSIS
Applies the repository's git settings to the global git config.

.DESCRIPTION
Two things, both in ~/.gitconfig:

- include.path pointing at git/windows.gitconfig in the repo (the shared
  settings: push, fetch, merge, rerere). The repo file is named directly, not
  through a link, because a failed include fails every git command.
- core.sshCommand set to the Windows OpenSSH client. Git for Windows otherwise
  uses its own bundled ssh, which cannot reach the Windows ssh-agent and asks
  for the key passphrase on every push. A core.sshCommand you already set to
  something else is left alone and reported.

Afterwards each setting in the repo file is read back through git. A value that
does not come back means the include is not working (Failed). A different value
means something later in ~/.gitconfig overrides it, which is reported, not
changed.

.PARAMETER ConfigPath
The tracked git settings file. Defaults to git/windows.gitconfig in the repo.

.PARAMETER SshPath
The OpenSSH client git should use. Defaults to the one in Windows.

.OUTPUTS
Dotconfigs.StepResult
#>
[CmdletBinding()]
param(
    [string]$ConfigPath = (Join-Path (Split-Path $PSScriptRoot -Parent) 'git\windows.gitconfig'),
    [string]$SshPath = (Join-Path $env:WINDIR 'System32\OpenSSH\ssh.exe')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Common.psm1')

<#
.SYNOPSIS
Absolute path with forward slashes, which git accepts everywhere on Windows.
#>
function ConvertTo-GitPath([string]$Path) {
    [IO.Path]::GetFullPath(($Path -replace '^~', $HOME)) -replace '\\', '/'
}

<#
.SYNOPSIS
Runs git without throwing; the result has Output, ExitCode and Succeeded.
#>
function Invoke-Git([string[]]$Arguments) {
    Invoke-Native -FilePath git -Arguments $Arguments -Quiet -NoThrow
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    return New-StepResult Failed 'git is not on PATH (it is installed by the WingetPackages step).'
}
if (-not (Test-Path -LiteralPath $ConfigPath)) {
    return New-StepResult Failed "Git settings not found: $ConfigPath"
}
if (-not (Test-Path -LiteralPath $SshPath)) {
    return New-StepResult Failed "The OpenSSH client is missing: $SshPath. Install it: Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0"
}

$repoFile = ConvertTo-GitPath $ConfigPath
$changes = [Collections.Generic.List[string]]::new()
$notes = [Collections.Generic.List[string]]::new()

# Exit 1 just means no include.path is set yet.
$includes = @((Invoke-Git @('config', '--global', '--get-all', 'include.path')).Output | Where-Object { $_ })
if ($includes | Where-Object { (ConvertTo-GitPath $_) -ieq $repoFile }) {
    # Already included.
} else {
    $added = Invoke-Git @('config', '--global', '--add', 'include.path', $repoFile)
    if (-not $added.Succeeded) {
        return New-StepResult Failed "Could not add include.path to the global git config: $($added.Output -join ' ')"
    }
    $changes.Add('included git/windows.gitconfig')
}

$ssh = ConvertTo-GitPath $SshPath
$sshValue = if ($ssh -match '\s') { "`"$ssh`"" } else { $ssh }
$currentSsh = (Invoke-Git @('config', '--global', '--get', 'core.sshCommand')).Output | Select-Object -First 1
if (-not $currentSsh) {
    $set = Invoke-Git @('config', '--global', 'core.sshCommand', $sshValue)
    if (-not $set.Succeeded) {
        return New-StepResult Failed "Could not set core.sshCommand: $($set.Output -join ' ')"
    }
    $changes.Add('core.sshCommand -> Windows OpenSSH')
} elseif ($currentSsh.Trim('"') -ine $ssh) {
    $notes.Add("core.sshCommand is '$currentSsh', so git does not use $ssh and may not reach the Windows ssh-agent")
}

# Read each shared setting back: "section.key=value", key lowercased by git.
$expected = (Invoke-Git @('config', '--file', $ConfigPath, '--list')).Output | Where-Object { $_ -match '=' }
$missing = [Collections.Generic.List[string]]::new()
$overridden = [Collections.Generic.List[string]]::new()
foreach ($line in $expected) {
    $key, $value = $line -split '=', 2
    $effective = (Invoke-Git @('config', '--global', '--includes', '--get', $key)).Output | Select-Object -First 1
    if (-not $effective) { $missing.Add($key) }
    elseif ($effective -ne $value) { $overridden.Add("$key=$effective") }
}
if ($missing.Count -gt 0) {
    return New-StepResult Failed "The include is not taking effect; git reads no value for: $($missing -join ', ')."
}
if ($overridden.Count -gt 0) {
    $notes.Add("overridden later in ~/.gitconfig: $($overridden -join ', ')")
}

$noteText = if ($notes.Count -gt 0) { " Note: $($notes -join '; ')." } else { '' }
if ($changes.Count -eq 0) {
    return New-StepResult Skipped "Git settings are already applied ($(@($expected).Count) from git/windows.gitconfig).$noteText"
}
return New-StepResult Success "Git: $($changes -join ', ').$noteText"
