#Requires -Version 7
<#
.SYNOPSIS
Installs the winget packages listed in packages.jsonc.

.DESCRIPTION
Runs 'winget import'. Its exit code only says that something failed, not what,
so the whole import is retried (already-installed packages are skipped on each
attempt). Per-package installer logs are in winget's DiagOutputDir.

'--ignore-unavailable' makes winget exit 0 even when it skips packages, so the
result is checked against 'winget export': every listed package must be
installed, or the step is Partial and names the missing ones.

.PARAMETER ManifestPath
winget export/import manifest. Defaults to packages.jsonc next to this script.

.OUTPUTS
Dotconfigs.StepResult
#>
[CmdletBinding()]
param(
    [string]$ManifestPath = (Join-Path $PSScriptRoot 'packages.jsonc')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Common.psm1')

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    return New-StepResult Failed "Manifest not found: $ManifestPath"
}
if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    return New-StepResult Failed 'winget is not on PATH.'
}

$exitCode = Invoke-Winget -RetryOnAnyExitCode -Arguments @(
    'import', '--import-file', $ManifestPath,
    '--accept-package-agreements', '--accept-source-agreements', '--ignore-unavailable'
)

$diagnostics = Join-Path $env:LOCALAPPDATA 'Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState\DiagOutputDir'
$exitNote = if ($exitCode -ne 0) { 'winget import exited with {0} (0x{0:X8}). ' -f $exitCode } else { '' }

<#
.SYNOPSIS
PackageIdentifier values in winget's Sources[].Packages[] layout, skipping missing properties.
#>
function Get-WingetPackageId($Document) {
    foreach ($source in @($Document.PSObject.Properties['Sources']?.Value | Where-Object { $_ })) {
        foreach ($package in @($source.PSObject.Properties['Packages']?.Value | Where-Object { $_ })) {
            $package.PSObject.Properties['PackageIdentifier']?.Value
        }
    }
}

$manifest = Read-Jsonc $ManifestPath
$wanted = @(Get-WingetPackageId $manifest | Where-Object { $_ } | Sort-Object -Unique)

$missing = @()
if ($wanted.Count -gt 0) {
    $workDir = New-WorkDirectory -Prefix 'dotconfigs-winget-verify'
    try {
        $exported = Join-Path $workDir 'installed.json'
        $export = Invoke-Native -FilePath winget -Quiet -NoThrow -Arguments @(
            'export', '--output', $exported, '--source', 'winget', '--accept-source-agreements')
        if (-not $export.Succeeded -or -not (Test-Path -LiteralPath $exported)) {
            return New-StepResult Partial ("{0}Could not list the installed packages (winget export exited with {1}), so the {2} listed packages are unverified. Logs: {3}" -f
                $exitNote, $export.ExitCode, $wanted.Count, $diagnostics) -Data @{ ExitCode = $exitCode; Missing = $wanted }
        }
        $installed = @(Get-WingetPackageId (Get-Content -LiteralPath $exported -Raw | ConvertFrom-Json))
        $missing = @($wanted | Where-Object { $_ -notin $installed })
    } finally {
        Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue # safe: private temp dir from New-WorkDirectory
    }
}

if ($exitCode -eq 0 -and $missing.Count -eq 0) {
    return New-StepResult Success $(if ($wanted.Count -gt 0) { "All $($wanted.Count) packages are installed." } else { 'All packages are installed.' })
}

$missingNote = if ($missing.Count -gt 0) { "Not installed: $($missing -join ', '). " } else { '' }
$reason = if ($exitCode -ne 0) { 'one or more packages failed.' } else { 'winget skipped packages it could not install.' }
if (Test-IsAdministrator) {
    $reason += ' This step is running as Administrator, where winget skips user-scope (portable) packages; run it from a normal, non-elevated shell.'
}
return New-StepResult Partial ("{0}{1}{2} Logs: {3}" -f $exitNote, $missingNote, $reason, $diagnostics) `
    -Data @{ ExitCode = $exitCode; Missing = $missing }
