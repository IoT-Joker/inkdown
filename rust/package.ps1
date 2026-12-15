param([string]$MakeNsis, [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!$SkipBuild) {
        & .\build.cmd
        if ($LASTEXITCODE) { throw 'Rust build failed' }
    }
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
    if (!$version) { throw 'Expected a stable release version in Cargo.toml' }
    if (!$MakeNsis) {
        $MakeNsis = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
        if (!$MakeNsis) { $MakeNsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
        if (!(Test-Path -LiteralPath $MakeNsis)) {
            $MakeNsis = Get-ChildItem "$env:LOCALAPPDATA\electron-builder\Cache\nsis-*\*\makensis.exe" -File |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
        }
    }
    if (!$MakeNsis) {throw 'NSIS 3 required. Pass -MakeNsis with its full path.'}
    if ((Get-Item -LiteralPath 'dist\Inkdown.exe').VersionInfo.ProductVersion -ne $version) {throw 'Build version does not match Cargo.toml'}
    $out = (New-Item -ItemType Directory -Force -Path "..\release\Inkdown-$version").FullName
    $bin = "Inkdown-$version.exe"
    $setup = "Inkdown-Setup-$version.exe"
    $compat = "Inkdown-Rust-Setup-$version.exe"
    & $MakeNsis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" installer.nsi
    if ($LASTEXITCODE) {throw 'NSIS build failed'}
    Copy-Item -LiteralPath 'dist\Inkdown.exe' -Destination "$out\$bin" -Force
    # beta.1 uses the asset name to identify a native release. Both point to
    # the very same installer. Electron 1.x and native 2.x consume latest.yml.
    Copy-Item -LiteralPath "$out\$setup" -Destination "$out\$compat" -Force
    $size = (Get-Item -LiteralPath "$out\$setup").Length
    $hash256 = (Get-FileHash -Algorithm SHA256 -LiteralPath "$out\$setup").Hash.ToLowerInvariant()
    $sha = [Security.Cryptography.SHA512]::Create()
    try { $hash512 = [Convert]::ToBase64String($sha.ComputeHash([IO.File]::ReadAllBytes("$out\$setup"))) }
    finally { $sha.Dispose() }
    $manifest = [ordered]@{
        version = $version
        files = @([ordered]@{url=$setup;sha512=$hash512;size=$size;sha256=$hash256})
        path = $setup
        sha512 = $hash512
        releaseDate = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
    }
    [IO.File]::WriteAllText("$out\latest.yml", ($manifest | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
    $hashes = foreach ($asset in $bin,$setup,$compat,'latest.yml') {
        $f = Get-Item -LiteralPath "$out\$asset"
        $hash = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-Host "$asset  $($f.Length) bytes"
        "$hash  $asset"
    }
    Set-Content -LiteralPath "$out\SHA256SUMS.txt" -Value $hashes -Encoding ascii
} finally {Pop-Location}
