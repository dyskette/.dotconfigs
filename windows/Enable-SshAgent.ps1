#Requires -Version 7
<#
.SYNOPSIS
Starts the Windows OpenSSH agent now and at every boot.

.DESCRIPTION
The ssh-agent service ships disabled. Windows OpenSSH uses it to hold private
keys (ssh-add), and the WSL agent bridge (bash/bashrc.d/ssh-agent-pipe.sh)
relays to its named pipe, so with the service off neither works.

Sets the startup type to Automatic and starts the service. Needs Administrator.
Keys, and the GitHub side of SSH, stay manual: this only makes the agent available.

.PARAMETER ServiceName
Name of the agent service.

.OUTPUTS
Dotconfigs.StepResult
#>
[CmdletBinding()]
param(
    [string]$ServiceName = 'ssh-agent'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Common.psm1')

if (-not (Test-IsAdministrator)) {
    return New-StepResult Failed 'Enabling the ssh-agent service needs Administrator (the SshAgent step is marked Admin in steps.psd1).'
}

$service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
if (-not $service) {
    return New-StepResult Failed "The $ServiceName service does not exist. Install the OpenSSH Client: Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0"
}

# Compared as text: PowerShell reports a delayed automatic start as its own value.
$startsAtBoot = "$($service.StartType)" -in 'Automatic', 'AutomaticDelayedStart'
if ($startsAtBoot -and $service.Status -eq 'Running') {
    return New-StepResult Skipped "$ServiceName already starts automatically and is running."
}

$changes = [Collections.Generic.List[string]]::new()
if (-not $startsAtBoot) {
    Set-Service -Name $ServiceName -StartupType Automatic
    $changes.Add("startup type $($service.StartType) -> Automatic")
}
if ($service.Status -ne 'Running') {
    Start-Service -Name $ServiceName
    $changes.Add('started')
}

$now = Get-Service -Name $ServiceName
if ("$($now.StartType)" -notin 'Automatic', 'AutomaticDelayedStart' -or $now.Status -ne 'Running') {
    return New-StepResult Failed "$ServiceName is $($now.Status) with startup type $($now.StartType) after the change; a policy may be managing it."
}
return New-StepResult Success "ssh-agent: $($changes -join ', ')."
