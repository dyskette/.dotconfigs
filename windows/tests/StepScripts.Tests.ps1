#Requires -Version 7
#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.6' }
<#
.SYNOPSIS
Tests for the rewritten step scripts in windows/.

.NOTES
Every installer call (winget, vswhere, setup.exe, uv/cargo/go) is mocked. The
scripts run from this file's session state, so plain Mocks intercept them.
#>
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSUseDeclaredVarsMoreThanAssignments', '',
    Justification = 'Variables set in BeforeAll/BeforeEach are read in It blocks; the analyzer cannot see Pester scoping.')]
param()

BeforeAll {
    Import-Module (Join-Path $PSScriptRoot '..\lib\Common.psm1') -Force
    $windowsDir = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

    function Invoke-StepScript([string]$Name, [hashtable]$Parameters = @{}) {
        $output = @(& (Join-Path $windowsDir $Name) @Parameters)
        # The contract: exactly one object, and it is a StepResult.
        $output | Should -HaveCount 1 -Because "$Name must return only its StepResult"
        $output[0].PSObject.TypeNames | Should -Contain 'Dotconfigs.StepResult'
        $output[0]
    }
}

Describe 'Install-WingetPackages.ps1' {
    BeforeEach {
        $manifest = Join-Path $TestDrive 'packages.jsonc'
        Set-Content $manifest '{}'
        Mock Get-Command { [pscustomobject]@{ Name = 'winget' } } -ParameterFilter { $Name -eq 'winget' }
    }

    It 'succeeds when winget import exits 0, retrying any failure' {
        Mock Invoke-Winget { 0 }
        (Invoke-StepScript 'Install-WingetPackages.ps1' @{ ManifestPath = $manifest }).Status | Should -Be 'Success'
        Should -Invoke Invoke-Winget -Times 1 -Exactly -ParameterFilter {
            $RetryOnAnyExitCode -and $Arguments[0] -eq 'import' -and $Arguments -contains $manifest
        }
    }

    It 'reports Partial with the exit code when packages failed' {
        Mock Invoke-Winget { -1978335189 }
        $result = Invoke-StepScript 'Install-WingetPackages.ps1' @{ ManifestPath = $manifest }
        $result.Status | Should -Be 'Partial'
        $result.Message | Should -BeLike '*0x8A15002B*'
    }

    It 'reports Partial naming the packages winget skipped despite exit 0' {
        Set-Content $manifest '{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"},{"PackageIdentifier":"astral-sh.uv"}]}]}'
        Mock Invoke-Winget { 0 }
        Mock Invoke-Native {
            $output = $Arguments[$Arguments.IndexOf('--output') + 1]
            Set-Content -LiteralPath $output -Value '{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"}]}]}'
            [pscustomobject]@{ Succeeded = $true; ExitCode = 0; Output = @() }
        } -ParameterFilter { $Arguments[0] -eq 'export' }
        $result = Invoke-StepScript 'Install-WingetPackages.ps1' @{ ManifestPath = $manifest }
        $result.Status | Should -Be 'Partial'
        $result.Message | Should -BeLike '*astral-sh.uv*'
    }

    It 'fails without a manifest or without winget' {
        (Invoke-StepScript 'Install-WingetPackages.ps1' @{ ManifestPath = (Join-Path $TestDrive 'none.jsonc') }).Message |
            Should -BeLike '*not found*'
        Mock Get-Command { $null } -ParameterFilter { $Name -eq 'winget' }
        (Invoke-StepScript 'Install-WingetPackages.ps1' @{ ManifestPath = $manifest }).Message |
            Should -BeLike '*not on PATH*'
    }
}

Describe 'Install-LanguageTools.ps1' {
    BeforeEach {
        $manifest = Join-Path $TestDrive 'tools.jsonc'
        Mock Get-Command { [pscustomobject]@{ Name = $Name } } -ParameterFilter { $Name -in 'uv', 'cargo', 'go' }
        Mock Invoke-Native { [pscustomobject]@{ ExitCode = 0; Output = @(); Succeeded = $true } }
    }

    It 'installs every listed tool with the right command' {
        Set-Content $manifest '{ "uv": ["poetry"], "go": ["example.com/tool@latest"] }'
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest }
        $result.Status | Should -Be 'Success'
        $result.Data.Installed | Should -Be @('poetry', 'example.com/tool@latest')
        Should -Invoke Invoke-Native -ParameterFilter { $FilePath -eq 'uv' -and ($Arguments -join ' ') -eq 'tool install --upgrade poetry' }
        Should -Invoke Invoke-Native -ParameterFilter { $FilePath -eq 'go' -and ($Arguments -join ' ') -eq 'install example.com/tool@latest' }
    }

    It 'installs a crate of the repository from its folder' {
        Set-Content $manifest '{ "cargo": ["ripgrep", { "path": "crates/tool" }] }'
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest; RepositoryRoot = 'C:\repo' }
        $result.Status | Should -Be 'Success'
        $result.Data.Installed | Should -Be @('ripgrep', 'crates/tool')
        Should -Invoke Invoke-Native -ParameterFilter { $FilePath -eq 'cargo' -and ($Arguments -join ' ') -eq 'install --locked ripgrep' }
        $crate = Join-Path -Path 'C:\repo' -ChildPath 'crates/tool'
        Should -Invoke Invoke-Native -ParameterFilter { $FilePath -eq 'cargo' -and ($Arguments -join ' ') -eq "install --locked --path $crate" }
    }

    It 'builds a path entry for its target into its root, adding the target first' {
        Mock Get-Command { [pscustomobject]@{ Name = 'rustup' } } -ParameterFilter { $Name -eq 'rustup' }
        Set-Content $manifest '{ "cargo": [{ "path": "crates/plugin", "target": "wasm32-wasip1", "root": "~/.local/share/zellij" }] }'
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest; RepositoryRoot = 'C:\repo' }
        $result.Status | Should -Be 'Success'
        Should -Invoke Invoke-Native -Times 1 -Exactly -ParameterFilter { $FilePath -eq 'rustup' -and ($Arguments -join ' ') -eq 'target add wasm32-wasip1' }
        $crate = Join-Path -Path 'C:\repo' -ChildPath 'crates/plugin'
        $root = Join-Path -Path $HOME -ChildPath '.local/share/zellij'
        Should -Invoke Invoke-Native -ParameterFilter {
            $FilePath -eq 'cargo' -and ($Arguments -join ' ') -eq "install --locked --path $crate --target wasm32-wasip1 --root $root"
        }
    }

    It 'adds a target once for every entry that needs it' {
        Mock Get-Command { [pscustomobject]@{ Name = 'rustup' } } -ParameterFilter { $Name -eq 'rustup' }
        Set-Content $manifest '{ "cargo": [{ "path": "a", "target": "wasm32-wasip1" }, { "path": "b", "target": "wasm32-wasip1" }] }'
        (Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest }).Status | Should -Be 'Success'
        Should -Invoke Invoke-Native -Times 1 -Exactly -ParameterFilter { $FilePath -eq 'rustup' }
    }

    It 'fails an entry whose target cannot be added, without building it' {
        Mock Get-Command { [pscustomobject]@{ Name = 'rustup' } } -ParameterFilter { $Name -eq 'rustup' }
        Mock Invoke-Native { [pscustomobject]@{ ExitCode = 1; Output = @(); Succeeded = $false } } -ParameterFilter { $FilePath -eq 'rustup' }
        Set-Content $manifest '{ "cargo": [{ "path": "crates/plugin", "target": "wasm32-wasip1" }] }'
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest } 3>$null
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*crates/plugin (could not add the wasm32-wasip1 target)*'
        Should -Invoke Invoke-Native -Times 0 -Exactly -ParameterFilter { $FilePath -eq 'cargo' }
    }

    It 'names a failed path entry by its path' {
        Set-Content $manifest '{ "cargo": [{ "path": "crates/tool" }] }'
        Mock Invoke-Native { [pscustomobject]@{ ExitCode = 101; Output = @(); Succeeded = $false } }
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest } 3>$null
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*crates/tool (exit 101)*'
    }

    It 'reports Partial when some tools fail' {
        Set-Content $manifest '{ "uv": ["good", "bad"] }'
        Mock Invoke-Native { [pscustomobject]@{ ExitCode = 2; Output = @(); Succeeded = $false } } -ParameterFilter { $Arguments -contains 'bad' }
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest }
        $result.Status | Should -Be 'Partial'
        $result.Message | Should -BeLike '*bad (exit 2)*'
    }

    It 'fails the tools of a toolchain that is not on PATH' {
        Set-Content $manifest '{ "cargo": ["tree-sitter-cli"] }'
        Mock Get-Command { $null } -ParameterFilter { $Name -eq 'cargo' }
        $result = Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest }
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*cargo not on PATH*'
    }

    It 'restores the environment after cargo' {
        Set-Content $manifest '{ "cargo": ["tree-sitter-cli"] }'
        $before = @{ Path = $env:Path; LIBCLANG_PATH = $env:LIBCLANG_PATH; INCLUDE = $env:INCLUDE }
        Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest } | Out-Null
        $env:Path | Should -Be $before.Path
        $env:LIBCLANG_PATH | Should -Be $before.LIBCLANG_PATH
        $env:INCLUDE | Should -Be $before.INCLUDE
    }

    It 'skips when nothing is listed' {
        Set-Content $manifest '{ "uv": [] }'
        (Invoke-StepScript 'Install-LanguageTools.ps1' @{ ManifestPath = $manifest }).Status | Should -Be 'Skipped'
    }

    It 'reads the real language-tools.jsonc' {
        { Read-Jsonc (Join-Path $windowsDir 'language-tools.jsonc') } | Should -Not -Throw
    }

    It 'points every path entry of the real manifest at a crate in the repository' {
        $repo = Split-Path $windowsDir -Parent
        $paths = @((Read-Jsonc (Join-Path $windowsDir 'language-tools.jsonc')).cargo | Where-Object { $_ -isnot [string] })
        $paths | Should -Not -BeNullOrEmpty
        foreach ($entry in $paths) {
            Join-Path -Path $repo -ChildPath $entry.path -AdditionalChildPath 'Cargo.toml' | Should -Exist
        }
    }
}

Describe 'Install-VisualStudio.ps1' {
    BeforeEach {
        $config = Join-Path $TestDrive 'vsconfig.jsonc'
        Set-Content $config '{ // comment
  "version": "1.0", "components": ["A.Component", "B.Component"] }'
        $parameters = @{
            Product = 'Microsoft.VisualStudio.Product.Enterprise'; WingetId = 'Microsoft.VisualStudio.Enterprise'
            VersionRange = '[18.0,19.0)'; ConfigPath = $config
        }
        Mock Test-Path { $true } -ParameterFilter { $LiteralPath -like '*vswhere.exe' }
        Mock Invoke-Winget { 0 }
        Mock Start-Process { [pscustomobject]@{ ExitCode = 0 } }
    }

    It 'skips when the installation already has every component' {
        Mock Invoke-Native { [pscustomobject]@{ Output = @('C:\VS'); Succeeded = $true; ExitCode = 0 } }
        (Invoke-StepScript 'Install-VisualStudio.ps1' $parameters).Status | Should -Be 'Skipped'
        Should -Invoke Invoke-Native -ParameterFilter { $Arguments -contains '-requires' -and $Arguments -contains 'B.Component' }
        Should -Invoke Start-Process -Times 0 -Exactly
        Should -Invoke Invoke-Winget -Times 0 -Exactly
    }

    It 'modifies an incomplete installation and recommends a restart on 3010' {
        Mock Invoke-Native { [pscustomobject]@{ Output = @('C:\Program Files\VS'); Succeeded = $true; ExitCode = 0 } } -ParameterFilter { $Arguments -notcontains '-requires' }
        Mock Invoke-Native { [pscustomobject]@{ Output = @(); Succeeded = $true; ExitCode = 0 } } -ParameterFilter { $Arguments -contains '-requires' }
        Mock Start-Process { [pscustomobject]@{ ExitCode = 3010 } }

        $result = Invoke-StepScript 'Install-VisualStudio.ps1' $parameters
        $result.Status | Should -Be 'Success'
        $result.Data.RestartRecommended | Should -BeTrue
        Should -Invoke Start-Process -Times 1 -Exactly -ParameterFilter {
            $FilePath -like '*\setup.exe' -and $ArgumentList -like 'modify --installPath "C:\Program Files\VS" --config *--passive --norestart'
        }
    }

    It 'installs through winget when Visual Studio is absent, then confirms the components' {
        Mock Invoke-Native { [pscustomobject]@{ Output = @(); Succeeded = $true; ExitCode = 0 } }
        Mock Invoke-Native { [pscustomobject]@{ Output = @('C:\VS'); Succeeded = $true; ExitCode = 0 } } -ParameterFilter { $Arguments -contains '-requires' }
        (Invoke-StepScript 'Install-VisualStudio.ps1' $parameters).Status | Should -Be 'Success'
        Should -Invoke Invoke-Winget -Times 1 -Exactly -ParameterFilter {
            $Arguments -contains 'Microsoft.VisualStudio.Enterprise' -and
            ($Arguments | Where-Object { $_ -like '--wait --passive --norestart --config *' })
        }
    }

    It 'reports Partial when setup exits 0 but vswhere finds a component missing' {
        Mock Invoke-Native { [pscustomobject]@{ Output = @(); Succeeded = $true; ExitCode = 0 } }
        $result = Invoke-StepScript 'Install-VisualStudio.ps1' $parameters
        $result.Status | Should -Be 'Partial'
        $result.Message | Should -BeLike '*does not report every component*'
    }

    It 'fails with the exit code and log location on an installer error' {
        Mock Invoke-Native { [pscustomobject]@{ Output = @(); Succeeded = $true; ExitCode = 0 } }
        Mock Invoke-Winget { 1603 }
        $result = Invoke-StepScript 'Install-VisualStudio.ps1' $parameters
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*1603*dd_installer_*'
    }

    It 'fails when the configuration is missing' {
        $parameters.ConfigPath = Join-Path $TestDrive 'missing.jsonc'
        (Invoke-StepScript 'Install-VisualStudio.ps1' $parameters).Status | Should -Be 'Failed'
    }
}

Describe 'Install-AzureComputeEmulator.ps1' {
    BeforeAll {
        $registryPath = 'HKCU:\Software\DotconfigsTests\AzureEmulator'

        # What the real installer leaves behind: the detect value and a GAC entry.
        function Install-FakeEmulator([string]$Version = '2.9.8999.43', [switch]$WithGac) {
            New-Item -Path $registryPath -Force | Out-Null
            Set-ItemProperty -Path $registryPath -Name FullVersion -Value $Version
            if ($WithGac) {
                $dir = Join-Path $TestDrive 'gac\GAC_64\msshrtmi\2.7.0.0__31bf3856ad364e35'
                New-Item -ItemType Directory -Path $dir -Force | Out-Null
                Set-Content (Join-Path $dir 'msshrtmi.dll') 'x'
            }
        }
    }

    BeforeEach {
        Remove-Item -Path $registryPath -Recurse -Force -ErrorAction SilentlyContinue # safe: HKCU test key
        Remove-Item -Path (Join-Path $TestDrive 'gac') -Recurse -Force -ErrorAction SilentlyContinue # safe: Pester test drive
        $parameters = @{
            Uri           = 'https://download.example/pr/abc/MicrosoftAzureComputeEmulator-x64.exe'
            Sha256        = 'd538ba12'
            RegistryPath  = $registryPath
            AssemblyRoots = @(Join-Path $TestDrive 'gac')
        }
        Mock Invoke-Download { Set-Content $OutFile 'payload'; $OutFile }
        Mock Get-AuthenticodeSignature {
            [pscustomobject]@{ Status = 'Valid'; SignerCertificate = [pscustomobject]@{ Subject = 'CN=Microsoft Corporation, O=Microsoft Corporation' } }
        }
        Mock Start-Process { Install-FakeEmulator -WithGac; [pscustomobject]@{ ExitCode = 0 } }
    }

    AfterAll {
        Remove-Item -Path 'HKCU:\Software\DotconfigsTests' -Recurse -Force -ErrorAction SilentlyContinue # safe: HKCU test key
    }

    It 'skips when the emulator is current and msshrtmi is in the GAC' {
        Install-FakeEmulator -WithGac
        (Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters).Status | Should -Be 'Skipped'
        Should -Invoke Invoke-Download -Times 0 -Exactly
        Should -Invoke Start-Process -Times 0 -Exactly
    }

    It 'downloads with the pinned hash, runs the installer quietly and confirms the GAC entry' {
        $result = Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters
        $result.Status | Should -Be 'Success'
        $result.Data.Version | Should -Be '2.9.8999.43'
        @($result.Data.Msshrtmi) | Should -HaveCount 1
        Should -Invoke Invoke-Download -Times 1 -Exactly -ParameterFilter { $Sha256 -eq 'D538BA12' }
        Should -Invoke Start-Process -Times 1 -Exactly -ParameterFilter {
            $FilePath -like '*MicrosoftAzureComputeEmulator-x64.exe' -and $ArgumentList -eq '/quiet'
        }
    }

    It 'reinstalls when the emulator is registered but msshrtmi is missing from the GAC' {
        Install-FakeEmulator
        (Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters).Status | Should -Be 'Success'
        Should -Invoke Start-Process -Times 1 -Exactly
    }

    It 'refuses to run a download that is not signed by Microsoft' {
        Mock Get-AuthenticodeSignature { [pscustomobject]@{ Status = 'HashMismatch'; SignerCertificate = $null } }
        $result = Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*not validly signed*'
        Should -Invoke Start-Process -Times 0 -Exactly
    }

    It 'fails when the download or its checksum fails' {
        Mock Invoke-Download { throw [IO.InvalidDataException]::new('Checksum mismatch') }
        $result = Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*Checksum mismatch*'
        Should -Invoke Start-Process -Times 0 -Exactly
    }

    It 'fails with the exit code and log location on an installer error' {
        Mock Start-Process { [pscustomobject]@{ ExitCode = 1603 } }
        $result = Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters
        $result.Status | Should -Be 'Failed'
        $result.Message | Should -BeLike '*1603*emulator*.log*'
    }

    It 'reports Partial when the installer succeeds but msshrtmi is not in the GAC' {
        Mock Start-Process { Install-FakeEmulator; [pscustomobject]@{ ExitCode = 0 } }
        (Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters).Status | Should -Be 'Partial'
    }

    It 'recommends a restart on exit code 3010' {
        Mock Start-Process { Install-FakeEmulator -WithGac; [pscustomobject]@{ ExitCode = 3010 } }
        $result = Invoke-StepScript 'Install-AzureComputeEmulator.ps1' $parameters
        $result.Status | Should -Be 'Success'
        $result.Data.RestartRecommended | Should -BeTrue
    }
}
