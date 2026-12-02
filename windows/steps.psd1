@{
    # Setup steps run by Install-WindowsEnvironment.ps1, in this order.
    #
    # Name         Used by -Skip / -Only and in the summary.
    # Script       Path relative to this folder. Must return one StepResult.
    # Description  Shown as the step header.
    # Admin        Needs elevation. Consecutive Admin steps share one UAC prompt,
    #              so keep them together and list them before the user steps
    #              that do not depend on them.
    # Critical     A failure stops the run (later steps depend on it).
    # OptIn        Skipped unless selected with -Only or an include switch.
    # Tags         Groups for -Skip / -Only, e.g. -Skip packages.
    # Parameters   Passed to the script by name. Machine-specific values live
    #              here rather than in the scripts.
    Steps = @(
        # ── Elevated ───────────────────────────────────────────────────────
        @{
            # Needed by Podman (and any WSL use), so no longer opt-in. On a new
            # machine enabling the features needs a reboot before anything else
            # can use WSL, so this step reports RestartRequired and the run stops
            # there; the same command continues after the restart.
            Name        = 'WslFeatures'
            Script      = 'Install-WSL.ps1'
            Description = 'Enabling the WSL Windows features'
            Admin       = $true
            Tags        = @('wsl', 'podman')
            Parameters  = @{ FeaturesOnly = $true }
        }
        @{
            # Podman needs WSL 2.5.1 or later, newer than the one Windows ships.
            Name        = 'WslUpdate'
            Script      = 'Install-WSL.ps1'
            Description = 'Updating WSL'
            Admin       = $true
            Tags        = @('wsl', 'podman')
            Parameters  = @{ UpdateOnly = $true }
        }
        @{
            Name        = 'WslDistro'
            Script      = 'Install-WSL.ps1'
            Description = 'Installing Ubuntu 24.04 in WSL'
            Admin       = $true
            OptIn       = $true
            Tags        = @('wsl')
        }
        @{
            Name        = 'PackageManagers'
            Script      = 'Setup-PackageManagers.ps1'
            Description = 'Setting up winget'
            Admin       = $true
            Critical    = $true
            Tags        = @('packages')
        }
        @{
            Name        = 'Psql'
            Script      = 'Install-Psql.ps1'
            Description = 'Installing the PostgreSQL command line tools (psql)'
            Admin       = $true
            Tags        = @('packages')
            Parameters  = @{ Version = 18 }
        }
        @{
            Name        = 'VisualStudio'
            Script      = 'Install-VisualStudio.ps1'
            Description = 'Installing or updating Visual Studio from vs/vsconfig.jsonc'
            Admin       = $true
            Tags        = @('packages')
            Parameters  = @{
                Product      = 'Microsoft.VisualStudio.Product.Enterprise'
                WingetId     = 'Microsoft.VisualStudio.Enterprise'
                # vsconfig.jsonc declares .NET 10, which only exists in the 18.x
                # catalog, so an older 17.x install must never be targeted.
                VersionRange = '[18.0,19.0)'
            }
        }
        @{
            # Legacy: puts msshrtmi 2.7.0.0 in the GAC for .NET Framework apps
            # that call RoleEnvironment (Cloud Services classic). Visual Studio
            # 2026 has no component for it; the URL and hash are the VS 2022
            # catalog's Microsoft.Azure.Compute.Emulator.Exe (x64) payload.
            # Opt-in and only tagged legacy: -Only matches tags, so a packages
            # tag would pull it into -Only packages runs.
            Name        = 'AzureComputeEmulator'
            Script      = 'Install-AzureComputeEmulator.ps1'
            Description = 'Installing the Azure Compute Emulator 2.9.7 (msshrtmi for Cloud Services apps)'
            Admin       = $true
            OptIn       = $true
            Tags        = @('legacy')
            Parameters  = @{
                Uri    = 'https://download.visualstudio.microsoft.com/download/pr/1d2b7547-8e25-4bd1-b74a-b64fa58b8d2b/d538ba128fd112d342efac95ba5b11141069b83c4574fde4b1d0db1fb774dbfe/MicrosoftAzureComputeEmulator-x64.exe'
                Sha256 = 'd538ba128fd112d342efac95ba5b11141069b83c4574fde4b1d0db1fb774dbfe'
            }
        }
        @{
            # Windows OpenSSH's agent ships disabled; the WSL bridge needs it.
            Name        = 'SshAgent'
            Script      = 'Enable-SshAgent.ps1'
            Description = 'Enabling the Windows OpenSSH agent service'
            Admin       = $true
            Tags        = @('config')
        }
        # ── Current user ───────────────────────────────────────────────────
        @{
            # Not Admin: winget skips user-scope (portable) packages when elevated.
            # Dotfiles below needs bat and ya from here, so the run asks for
            # elevation twice.
            Name        = 'WingetPackages'
            Script      = 'Install-WingetPackages.ps1'
            Description = 'Installing winget packages from packages.jsonc'
            Tags        = @('packages')
        }

        # ── Elevated ───────────────────────────────────────────────────────
        @{
            # Elevated because file symlinks need Administrator unless Developer
            # Mode is on. Junctions alone would not need it. The elevated child
            # runs as the same user, so links land in this user's profile.
            Name        = 'Dotfiles'
            Script      = 'Configure-Dotfiles.ps1'
            Description = 'Linking dotfiles'
            Admin       = $true
            Tags        = @('config')
        }

        # ── Current user ───────────────────────────────────────────────────
        @{
            Name        = 'SqlPlus'
            Script      = 'Install-SqlPlus.ps1'
            Description = 'Installing Oracle SQL*Plus'
            Tags        = @('packages')
        }
        @{
            Name        = 'LanguageTools'
            Script      = 'Install-LanguageTools.ps1'
            Description = 'Installing uv, cargo and go tools from language-tools.jsonc'
            Tags        = @('packages')
        }
        @{
            # After LanguageTools: it builds with cargo.
            Name        = 'PwshShim'
            Script      = 'Install-PwshShim.ps1'
            Description = 'Building the pwsh shim that starts psmux popups directly'
            Tags        = @('packages')
        }
        @{
            Name        = 'GitHubReleases'
            Script      = 'Install-GitHubReleases.ps1'
            Description = 'Installing GitHub release packages'
            Tags        = @('packages')
        }
        @{
            Name        = 'OpenCode'
            Script      = 'Install-OpenCode.ps1'
            Description = 'Installing the OpenCode CLI'
            Tags        = @('packages')
        }
        @{
            # Needs the WSL steps above; creates and starts the machine, which
            # downloads an image, so it comes after the quick installers.
            Name        = 'Podman'
            Script      = 'Install-Podman.ps1'
            Description = 'Installing Podman and starting its machine'
            Tags        = @('packages', 'podman')
        }
        @{
            Name        = 'Font'
            Script      = 'Install-JetBrainsFont.ps1'
            Description = 'Installing JetBrains Mono Nerd Font'
            Tags        = @('config')
        }
        @{
            Name        = 'WindowsSettings'
            Script      = 'Configure-WindowsSettings.ps1'
            Description = 'Configuring Windows settings'
            Tags        = @('config')
        }
        @{
            # After WingetPackages, which installs git.
            Name        = 'Git'
            Script      = 'Configure-Git.ps1'
            Description = 'Applying git settings and using the Windows OpenSSH client'
            Tags        = @('config')
        }
        @{
            Name        = 'Extensions'
            Script      = 'Install-Extensions.ps1'
            Description = 'Installing VS Code and Visual Studio extensions'
            Tags        = @('config')
        }
        @{
            Name        = 'NodeLTS'
            Script      = 'Setup-NodeLTS.ps1'
            Description = 'Setting up Node.js LTS via fnm'
            Tags        = @('packages')
        }
    )
}
