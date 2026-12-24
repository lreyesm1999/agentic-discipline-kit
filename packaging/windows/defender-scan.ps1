<#
.SYNOPSIS
Fails unless Microsoft Defender, with current definitions, finds every given file clean.

.DESCRIPTION
A scanner that is switched off also reports nothing, so it first has to recognise the
EICAR test file, the harmless string antivirus vendors agreed to detect.
#>
param([Parameter(Mandatory)][string[]]$Path)

$ErrorActionPreference = 'Stop'

$platform = Join-Path $env:ProgramData 'Microsoft/Windows Defender/Platform'
$candidates = @(Get-ChildItem $platform -Directory -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        ForEach-Object { Join-Path $_.FullName 'MpCmdRun.exe' }) +
    (Join-Path $env:ProgramFiles 'Windows Defender/MpCmdRun.exe')
$defender = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $defender) { throw 'Microsoft Defender is not installed here.' }

function Test-Clean([string]$File) {
    # -DisableRemediation also makes the scan ignore the exclusions of the machine.
    $report = & $defender -Scan -ScanType 3 -File $File -DisableRemediation | Out-String
    Write-Host $report
    switch ($LASTEXITCODE) {
        0 { return $true }
        2 { return $false }
        default { throw "Defender could not scan $File (exit $LASTEXITCODE)." }
    }
}

& $defender -SignatureUpdate | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'The Defender definitions could not be updated.' }
$status = Get-MpComputerStatus
Write-Host "Definitions $($status.AntivirusSignatureVersion), engine $($status.AMEngineVersion)"

$probe = Join-Path ([IO.Path]::GetTempPath()) "defender-probe-$PID.txt"
# In two halves, so that this script is not itself detected.
$eicar = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-' + 'STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'
try {
    [IO.File]::WriteAllText($probe, $eicar)
    if (Test-Clean $probe) { throw 'Defender missed the EICAR test file, so its scans prove nothing.' }
} finally {
    Remove-Item -LiteralPath $probe -Force -ErrorAction SilentlyContinue
}

$flagged = @()
foreach ($file in $Path) {
    $file = (Resolve-Path -LiteralPath $file).ProviderPath
    if (-not (Test-Clean $file)) { $flagged += $file }
}
if ($flagged) {
    throw "Defender flagged: $($flagged -join ', '). Report it at https://www.microsoft.com/wdsi/filesubmission before releasing."
}
Write-Host "Clean: $($Path -join ', ')"
