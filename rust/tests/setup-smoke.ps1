# Extract the real setup into a fresh test directory without registering an app.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(\d+\.\d+\.\d+-beta\.\d+)"$').Matches.Groups[1].Value
if (!$version) {throw 'Expected a beta version'}
$dist = Join-Path $root "..\release\Inkdown-Rust-$version"
$qa = Join-Path $root ("target\qa\setup-" + [guid]::NewGuid().ToString('N'))
$exe = Join-Path $root 'dist\Inkdown-Rust.exe'
$hashes = Get-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt')
if ($hashes.Count -ne 2) {throw 'Unexpected checksum manifest'}
$installer = $null
foreach ($line in $hashes) {
    if ($line -notmatch '^([0-9a-f]{64})  (Inkdown-Rust-(Setup-)?\d+\.\d+\.\d+-beta\.\d+\.exe)$') {throw 'Unexpected artifact name'}
    $asset = Join-Path $dist $Matches[2]
    if ((Get-FileHash -LiteralPath $asset).Hash -ne $Matches[1]) {throw 'Asset checksum mismatch'}
    if ($Matches[3]) {$installer = $asset}
    elseif ((Get-FileHash -LiteralPath $exe).Hash -ne $Matches[1]) {throw 'Portable app mismatch'}
}
if (!$installer) {throw 'Missing setup'}
New-Item -ItemType Directory -Path $qa | Out-Null
$installed = Join-Path $qa 'Inkdown Beta'
$oldTemp, $oldTmp = $env:TEMP, $env:TMP
try {
    $env:TEMP = $env:TMP = $qa
    $result = Start-Process -FilePath $installer -WindowStyle Hidden -Wait -PassThru -ArgumentList "/S /ISOLATED /D=$installed"
    if ($result.ExitCode) {throw "Setup exited with $($result.ExitCode)"}
    $actual = Get-FileHash -LiteralPath (Join-Path $installed 'Inkdown-Rust.exe')
    if ($actual.Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {throw 'Installed binary mismatch'}
    if (Test-Path -LiteralPath (Join-Path $installed 'Uninstall-Inkdown-Rust.exe')) {throw 'Installation was not isolated'}
    Write-Host "Setup extracted the verified executable $($actual.Hash)"
} finally {
    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
}
