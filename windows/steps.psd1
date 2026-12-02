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
            # A minimal Visual Studio 2022 side by side with 2026, for components
            # the 2026 catalog dropped (the Azure Compute Emulator, for msshrtmi).
            # Not Build Tools 2022: its product graph has no Cloud Services
            # components. After VisualStudio, so the 2026 bootstrapper sets up the
            # newer shared installer first; both steps use that installer, and
            # they run one after the other. The [17.0,18.0) range keeps it from
            # ever touching the 2026 (18.x) instance.
            Name        = 'VS2022'
            Script      = 'Install-VisualStudio.ps1'
            Description = 'Installing or updating Visual Studio 2022 from vs/vs2022.vsconfig.jsonc'
            Admin       = $true
            OptIn       = $true
            # Not 'packages': -Only matches tags, so -Only packages would pull in
            # this opt-in step while a full run leaves it out.
            Tags        = @('legacy')
            Parameters  = @{
                Product      = 'Microsoft.VisualStudio.Product.Enterprise'
                WingetId     = 'Microsoft.VisualStudio.2022.Enterprise'
                VersionRange = '[17.0,18.0)'
                ConfigPath   = 'vs\vs2022.vsconfig.jsonc'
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
