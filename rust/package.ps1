param([string]$MakeNsis, [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!$SkipBuild) {
        & .\build.cmd
        if ($LASTEXITCODE) { throw 'Rust build failed' }
    }
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+-beta\.\d+)"$').Matches.Groups[1].Value
    if (!$version) { throw 'Expected a beta version in Cargo.toml' }
    if (!$MakeNsis) {
        $MakeNsis = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
        if (!$MakeNsis) { $MakeNsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
        if (!(Test-Path -LiteralPath $MakeNsis)) {
            $MakeNsis = Get-ChildItem "$env:LOCALAPPDATA\electron-builder\Cache\nsis-*\*\makensis.exe" -File |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
        }
    }
    if (!$MakeNsis) {throw 'NSIS 3 required. Pass -MakeNsis with its full path.'}
    if ((Get-Item -LiteralPath 'dist\Inkdown-Rust.exe').VersionInfo.ProductVersion -ne $version) {throw 'Build version does not match Cargo.toml'}
    $out = (New-Item -ItemType Directory -Force -Path "..\release\Inkdown-Rust-$version").FullName
    $bin = "Inkdown-Rust-$version.exe"
    $setup = "Inkdown-Rust-Setup-$version.exe"
    & $MakeNsis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" installer.nsi
    if ($LASTEXITCODE) {throw 'NSIS build failed'}
    Copy-Item -LiteralPath 'dist\Inkdown-Rust.exe' -Destination "$out\$bin" -Force
    $hashes = foreach ($asset in $bin,$setup) {
        $f = Get-Item -LiteralPath "$out\$asset"
        $hash = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-Host "$asset  $($f.Length) bytes"
        "$hash  $asset"
    }
    Set-Content -LiteralPath "$out\SHA256SUMS.txt" -Value $hashes -Encoding ascii
} finally {Pop-Location}
