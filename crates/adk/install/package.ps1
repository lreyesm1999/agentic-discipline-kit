<#
.SYNOPSIS
Packages a release executable of the Observer with its checksum and installer.

.DESCRIPTION
Writes adk-TARGET.zip and its .sha256. The other systems' packages are made by package.sh.
#>
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidateSet('windows-x64', 'windows-arm64')][string]$Target,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = 'Stop'
$repository = Resolve-Path (Join-Path $PSScriptRoot '../../..')
New-Item -ItemType Directory -Path $Out -Force | Out-Null
$archive = Join-Path (Resolve-Path $Out) "adk-$Target.zip"
if (Test-Path -LiteralPath $archive) { throw "$archive exists already" }

function Write-Checksum([string]$File, [string]$To) {
    $hash = (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($To, "$hash`n")
}

$work = Join-Path ([IO.Path]::GetTempPath()) "adk-package-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $work | Out-Null
try {
    Copy-Item -LiteralPath $Binary -Destination (Join-Path $work 'adk.exe')
    # The executable contains the skills that NOTICE belongs to.
    foreach ($file in "$PSScriptRoot/install.ps1", "$PSScriptRoot/../README.md", "$repository/LICENSE", "$repository/registry/NOTICE") {
        Copy-Item -LiteralPath $file -Destination $work
    }
    Write-Checksum (Join-Path $work 'adk.exe') (Join-Path $work 'adk.sha256')
    Compress-Archive -Path (Join-Path $work '*') -DestinationPath $archive
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
Write-Checksum $archive "$archive.sha256"
$archive
