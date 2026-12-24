param(
    [string]$BinDir = (Join-Path $env:LOCALAPPDATA 'Programs/AgenticDiscipline/bin'),
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$binary = Join-Path $PSScriptRoot 'adk.exe'
$digest = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'adk.sha256') -Raw).Trim()
if ($digest -notmatch '^[a-f0-9]{64}$' -or (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -ne $digest) {
    throw 'The packaged ADK executable did not match its SHA-256 checksum.'
}

$directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BinDir)
$destination = Join-Path $directory 'adk.exe'
$existing = Get-Item -LiteralPath $destination -Force -ErrorAction SilentlyContinue
if ($existing) {
    # Only the exact executable of this package is ever kept or removed.
    if ($existing.PSIsContainer -or
        ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash -ne $digest) {
        throw 'The destination belongs to another installation; choose a different directory or use its original package.'
    }
    if ($Uninstall) {
        Remove-Item -LiteralPath $destination
        Write-Host "Removed $destination"
    } else {
        Write-Host "Already installed at $destination"
    }
} elseif ($Uninstall) {
    Write-Host "No installation at $destination"
} else {
    [void][IO.Directory]::CreateDirectory($directory)
    $staged = Join-Path $directory ('.adk-' + [Guid]::NewGuid().ToString('N') + '.tmp')
    try {
        [IO.File]::Copy($binary, $staged)
        if ((Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash -ne $digest) {
            throw 'The copy of the ADK executable was incomplete.'
        }
        # A move never leaves half a file, and fails if something took the name meanwhile.
        [IO.File]::Move($staged, $destination)
    } finally {
        [IO.File]::Delete($staged)
    }
    Write-Host "Installed $destination"
}

if (-not $Uninstall) {
    if (($env:Path -split ';') -notcontains $directory) {
        $env:Path = "$directory;$env:Path"
    }
    Write-Host 'Open the demo from this terminal with adk ui --demo'
}
