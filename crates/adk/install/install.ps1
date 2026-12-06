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

$operation = if ($Uninstall) { 'uninstall' } else { 'install' }
$directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BinDir)
& $binary $operation --bin-dir $directory
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if (-not $Uninstall) {
    if (($env:Path -split ';') -notcontains $directory) {
        $env:Path = "$directory;$env:Path"
    }
    Write-Host 'Open the demo from this terminal with adk ui --demo'
}
