#Requires -Version 7
<#
.SYNOPSIS
Installs Podman for the current user, then creates and starts its machine.

.DESCRIPTION
Follows the "Podman for Windows" guide (github.com/podman-container-tools/podman,
docs/tutorials/podman-for-windows.md):

1. WSL 2.5.1 or later must be there (the WslFeatures and WslUpdate steps run
   first and are Admin; this step never installs WSL, as the Podman installer
   no longer does).
2. The latest release's MSI (podman-installer-windows-<arch>.msi), verified
   against the SHA256 GitHub publishes for it, is installed per user with
   MSIINSTALLPERUSER=1, so no elevation is needed, and MACHINE_PROVIDER=wsl.
   winget's RedHat.Podman is not used: it runs the older burn installer
   machine-wide and lags the releases.
3. 'podman machine init --provider wsl' creates the default machine (a Fedora
   WSL distribution, rootless) when no machine exists, and 'podman machine
   start' starts it. The start also listens on the Docker API pipe
   (npipe:////./pipe/docker_engine), so Docker clients and the Dev Containers
   extension work.

A Podman that was installed machine-wide (the winget package) is left alone and
used as it is, so there are never two installs.

.PARAMETER Force
Reinstall the MSI even when the installed version is the latest.

.PARAMETER Repository
GitHub owner/name that publishes the Podman releases.

.PARAMETER MinimumWslVersion
Oldest WSL release Podman supports.

.PARAMETER InstallDirectory
Where the per-user MSI installs podman.exe.

.OUTPUTS
Dotconfigs.StepResult
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [string]$Repository = 'podman-container-tools/podman',
    [version]$MinimumWslVersion = '2.5.1',
    [string]$InstallDirectory = (Join-Path $env:LOCALAPPDATA 'Programs\Podman')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Common.psm1')

<#
.SYNOPSIS
First dotted version number in the output lines, or $null.
#>
function Get-VersionFromText([string[]]$Lines) {
    foreach ($line in $Lines) {
        if ("$line" -match '\d+\.\d+\.\d+(\.\d+)?') { return [version]$Matches[0] }
    }
    return $null
}

<#
.SYNOPSIS
The installed WSL release ('wsl --version' prints it on its first line), or $null.
#>
function Get-WslVersion {
    if (-not (Get-Command wsl.exe -CommandType Application -ErrorAction SilentlyContinue)) { return $null }
    $previous = $env:WSL_UTF8
    $env:WSL_UTF8 = '1'
    try {
        $result = Invoke-Native -FilePath wsl.exe -Arguments @('--version') -Quiet -NoThrow
    } finally {
        $env:WSL_UTF8 = $previous
    }
    if (-not $result.Succeeded) { return $null }
    return Get-VersionFromText @($result.Output | ForEach-Object { ($_ -replace "`0", '').Trim() } | Select-Object -First 1)
}

<#
.SYNOPSIS
Version reported by a podman.exe, or $null.
#>
function Get-PodmanVersion([string]$Path) {
    if (-not $Path -or -not (Test-Path -LiteralPath $Path)) { return $null }
    $result = Invoke-Native -FilePath $Path -Arguments @('--version') -Quiet -NoThrow
    return Get-VersionFromText @($result.Output | Select-Object -First 1)
}

$wslVersion = Get-WslVersion
if (-not $wslVersion -or $wslVersion -lt $MinimumWslVersion) {
    $found = if ($wslVersion) { "WSL $wslVersion is too old" } else { 'WSL is not installed' }
    return New-StepResult Failed "$found; Podman needs WSL $MinimumWslVersion or later. Run the WslFeatures and WslUpdate steps (restart Windows if asked), then this step again."
}

try {
    $release = Get-GitHubRelease -Repository $Repository
} catch {
    return New-StepResult Failed "Could not read the latest Podman release: $($_.Exception.Message)"
}
$latest = Get-VersionFromText @($release.tag_name)
if (-not $latest) {
    return New-StepResult Failed "The latest Podman release has no usable version (tag '$($release.tag_name)')."
}

$podman = Join-Path $InstallDirectory 'podman.exe'
$machineWide = $null
if (-not (Test-Path -LiteralPath $podman)) {
    $found = Get-Command podman.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) { $machineWide = $found.Source; $podman = $found.Source }
}
$installed = Get-PodmanVersion $podman
$changes = @()
$notes = @()

if ($machineWide) {
    if ($installed -lt $latest) {
        $notes += "the Podman $installed at $machineWide is older than $latest and was not installed per user; update it where it came from (winget upgrade RedHat.Podman) or uninstall it to get the per-user install"
    }
} elseif ($Force -or -not $installed -or $installed -lt $latest) {
    $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'amd64' }
    $assetName = "podman-installer-windows-$arch.msi"
    $asset = @($release.assets | Where-Object name -eq $assetName) | Select-Object -First 1
    if (-not $asset) {
        return New-StepResult Failed "Podman $latest publishes no $assetName."
    }

    $workDir = New-WorkDirectory -Prefix 'dotconfigs-podman'
    try {
        $hash = Get-ReleaseAssetHash -Release $release -AssetName $assetName -WorkDirectory $workDir
        # Without a hash the download would be installed unverified.
        if (-not $hash) {
            return New-StepResult Failed "Podman $latest publishes no sha256 for $assetName; refusing to install it unverified."
        }
        Write-Action ($installed ? "Upgrading Podman $installed -> $latest..." : "Installing Podman $latest...")
        $msi = Invoke-Download -Uri $asset.browser_download_url -OutFile (Join-Path $workDir $assetName) -Sha256 $hash

        $log = Join-Path ([IO.Path]::GetTempPath()) 'dotconfigs-podman-msi.log'
        # Per-user scope needs no elevation; the provider property writes the
        # installer's containers.conf.d file, as 'podman machine init --provider' below.
        $arguments = '/package {0} /quiet /norestart /l*v {1} MSIINSTALLPERUSER=1 MACHINE_PROVIDER=wsl' -f
            (ConvertTo-CommandLineArgument $msi), (ConvertTo-CommandLineArgument $log)
        $exit = (Start-Process -FilePath msiexec.exe -ArgumentList $arguments -Wait -PassThru -NoNewWindow).ExitCode
        if ($exit -ne 0) {
            return New-StepResult Failed "The Podman installer exited with $exit (log: $log)."
        }
    } catch {
        return New-StepResult Failed "Podman $latest was not installed: $($_.Exception.Message)"
    } finally {
        Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue # safe: private temp dir from New-WorkDirectory
    }

    $now = Get-PodmanVersion $podman
    if (-not $now -or $now -lt $latest) {
        return New-StepResult Failed "Installed Podman reports '$now', expected $latest."
    }
    $changes += $installed ? "upgraded Podman $installed -> $now" : "installed Podman $now"
    $installed = $now
}

# The machine: created once, started whenever it is not running.
$list = Invoke-Native -FilePath $podman -Arguments @('machine', 'list', '--format', 'json') -Quiet -NoThrow
if (-not $list.Succeeded) {
    return New-StepResult Failed "podman machine list exited with $($list.ExitCode): $(($list.Output | Select-Object -Last 3) -join ' / ')"
}
$machines = @(($list.Output -join "`n") | ConvertFrom-Json)

if ($machines.Count -eq 0) {
    # A machine whose WSL distribution was deleted outside Podman leaves its
    # connections behind, and init then refuses to reuse the name. With no
    # machine there is nothing these can point to.
    $stale = @()
    $connections = Invoke-Native -FilePath $podman -Arguments @('system', 'connection', 'list', '--format', 'json') -Quiet -NoThrow
    if ($connections.Succeeded -and "$($connections.Output)".Trim()) {
        $stale = @(($connections.Output -join "`n" | ConvertFrom-Json) | ForEach-Object { $_.Name } |
            Where-Object { $_ -in 'podman-machine-default', 'podman-machine-default-root' })
    }
    foreach ($name in $stale) {
        # One connection per call: 'connection rm' takes a single name.
        $remove = Invoke-Native -FilePath $podman -Arguments @('system', 'connection', 'rm', $name) -Quiet -NoThrow
        if (-not $remove.Succeeded) {
            return New-StepResult Failed "Could not remove the stale connection ${name}: $(($remove.Output | Select-Object -Last 3) -join ' / ')"
        }
    }
    if ($stale.Count -gt 0) {
        $changes += "removed stale connections ($($stale -join ', '))"
    }

    Write-Action 'Creating the Podman machine (downloads a Fedora image; takes a few minutes)...'
    $init = Invoke-Native -FilePath $podman -Arguments @('machine', 'init', '--provider', 'wsl') -NoThrow
    if (-not $init.Succeeded) {
        return New-StepResult Failed "podman machine init exited with $($init.ExitCode): $(($init.Output | Select-Object -Last 3) -join ' / ')"
    }
    $changes += 'created the machine'
    $running = $false
} else {
    $machine = @($machines | Where-Object { $_.PSObject.Properties['Default']?.Value }) | Select-Object -First 1
    $machine ??= $machines[0]
    $running = [bool]$machine.PSObject.Properties['Running']?.Value
}

if (-not $running) {
    Write-Action 'Starting the Podman machine...'
    $start = Invoke-Native -FilePath $podman -Arguments @('machine', 'start') -NoThrow
    if (-not $start.Succeeded) {
        return New-StepResult Failed "podman machine start exited with $($start.ExitCode): $(($start.Output | Select-Object -Last 3) -join ' / ')"
    }
    $changes += 'started the machine'
}

$info = Invoke-Native -FilePath $podman -Arguments @('info') -Quiet -NoThrow
if (-not $info.Succeeded) {
    return New-StepResult Partial "Podman $installed and its machine are set up, but 'podman info' exited with $($info.ExitCode): $(($info.Output | Select-Object -Last 3) -join ' / ')" -Data @{ Version = "$installed" }
}

$data = @{ Version = "$installed"; Changes = $changes; MachineWide = $machineWide }
if ($notes.Count -gt 0) {
    return New-StepResult Partial "$(@($changes + $notes) -join '; ')." -Data $data
}
if ($changes.Count -eq 0) {
    return New-StepResult Skipped "Podman $installed is installed$($machineWide ? " ($machineWide)" : '') and its machine is running." -Data $data
}
return New-StepResult Success "$($changes -join '; ')." -Data $data
