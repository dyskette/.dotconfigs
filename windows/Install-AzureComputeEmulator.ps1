#Requires -Version 7
<#
.SYNOPSIS
Installs the Azure Compute Emulator 2.9.7, which registers msshrtmi in the GAC.

.DESCRIPTION
.NET Framework apps that call RoleEnvironment (Microsoft.WindowsAzure.ServiceRuntime,
Cloud Services classic) load msshrtmi 2.7.0.0 at runtime. Nothing current ships
it: Visual Studio 2026 has no Cloud Services components, the standalone Azure
Libraries for .NET 2.9 download is gone, and the 2022 'Azure libraries for .NET'
component installs a trimmed MSI without it. The Compute Emulator is what put it
in the GAC when Visual Studio 2022 had the Cloud Services tools; this step
installs that same package without the IDE.

The payload comes from the Visual Studio 2022 channel catalog (package
Microsoft.Azure.Compute.Emulator.Exe). It must match the pinned SHA256 and
carry a valid Microsoft Authenticode signature, and it runs with the catalog's
install parameters (/quiet).

Nothing to do when the emulator's FullVersion (the catalog's detect rule) is
current and msshrtmi is in the GAC. After installing, the GAC is checked again:
exit code 0 alone is not proof.

.PARAMETER Uri
Download URL of MicrosoftAzureComputeEmulator-x64.exe in the VS 2022 catalog.

.PARAMETER Sha256
Expected SHA256 of the download, from the same catalog entry.

.PARAMETER MinimumVersion
Oldest emulator FullVersion that counts as installed (the catalog's detect range).

.PARAMETER RegistryPath
Key holding the emulator's FullVersion value.

.PARAMETER AssemblyRoots
GAC roots searched for msshrtmi (the .NET 4 GAC and the legacy one).

.PARAMETER AssemblyVersion
msshrtmi version the apps bind to.

.OUTPUTS
Dotconfigs.StepResult. Exit code 3010 is a Success with Data.RestartRecommended.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Uri,
    [Parameter(Mandatory)][string]$Sha256,
    [version]$MinimumVersion = '2.9.8999.43',
    [string]$RegistryPath = 'HKLM:\SOFTWARE\Microsoft\Windows Azure Emulator',
    [string[]]$AssemblyRoots = @(
        (Join-Path $env:WINDIR 'Microsoft.NET\assembly'),
        (Join-Path $env:WINDIR 'assembly')
    ),
    [string]$AssemblyVersion = '2.7.0.0'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Common.psm1')

<#
.SYNOPSIS
The installed emulator's FullVersion, or $null.
#>
function Get-EmulatorVersion([string]$KeyPath) {
    $value = Get-ItemProperty -LiteralPath $KeyPath -Name FullVersion -ErrorAction SilentlyContinue
    if (-not $value) { return $null }
    return $value.FullVersion -as [version]
}

<#
.SYNOPSIS
Paths of msshrtmi.dll registered in a GAC at the wanted version.

.DESCRIPTION
GAC folders are named <version>__<token> (legacy GAC) or v4.0_<version>__<token>
(.NET 4 GAC), under GAC_32 / GAC_64 for this mixed-mode assembly.
#>
function Get-GacMsshrtmi([string[]]$Roots, [string]$Version) {
    foreach ($root in $Roots) {
        Get-ChildItem -Path (Join-Path $root 'GAC_*\msshrtmi\*') -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match "(^|_)$([regex]::Escape($Version))__" } |
            ForEach-Object { Join-Path $_.FullName 'msshrtmi.dll' } |
            Where-Object { Test-Path -LiteralPath $_ }
    }
}

$installed = Get-EmulatorVersion $RegistryPath
$gac = @(Get-GacMsshrtmi $AssemblyRoots $AssemblyVersion)
if ($installed -and $installed -ge $MinimumVersion -and $gac.Count -gt 0) {
    return New-StepResult Skipped "Azure Compute Emulator $installed is installed; msshrtmi $AssemblyVersion is in the GAC ($($gac.Count) entries)."
}

$workDir = New-WorkDirectory -Prefix 'dotconfigs-azemu'
try {
    $fileName = Split-Path ([uri]$Uri).AbsolutePath -Leaf
    Write-Action 'Downloading the Azure Compute Emulator 2.9.7 (legacy, for msshrtmi)...'
    try {
        $installer = Invoke-Download -Uri $Uri -OutFile (Join-Path $workDir $fileName) -Sha256 $Sha256.ToUpperInvariant()
    } catch {
        return New-StepResult Failed "Could not download $fileName : $($_.Exception.Message)"
    }

    # The hash pins the bytes; the signature guards against a wrong pin.
    $signature = Get-AuthenticodeSignature -FilePath $installer
    if ($signature.Status -ne 'Valid' -or "$($signature.SignerCertificate.Subject)" -notmatch '^CN=Microsoft Corporation(,|$)') {
        return New-StepResult Failed "$fileName is not validly signed by Microsoft ($($signature.Status)); refusing to run it."
    }

    Write-Action ($installed ? "Reinstalling the Azure Compute Emulator $installed (msshrtmi is missing from the GAC)..." : 'Installing the Azure Compute Emulator...')
    $exitCode = (Start-Process -FilePath $installer -ArgumentList '/quiet' -Wait -PassThru).ExitCode
} finally {
    Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue # safe: private temp dir from New-WorkDirectory
}

if ($exitCode -notin 0, 3010) {
    return New-StepResult Failed "The Azure Compute Emulator installer exited with $exitCode. Logs: $(Join-Path $env:TEMP 'emulator*.log')" -Data @{ ExitCode = $exitCode }
}

$now = Get-EmulatorVersion $RegistryPath
$gac = @(Get-GacMsshrtmi $AssemblyRoots $AssemblyVersion)
if ($gac.Count -eq 0) {
    return New-StepResult Partial "The installer exited with $exitCode, but msshrtmi $AssemblyVersion is not in the GAC." -Data @{ ExitCode = $exitCode }
}
$data = @{ Version = "$now"; Msshrtmi = $gac }
if ($exitCode -eq 3010) { $data.RestartRecommended = $true }
return New-StepResult Success "Installed the Azure Compute Emulator $now; msshrtmi $AssemblyVersion is in the GAC ($($gac.Count) entries)." -Data $data
