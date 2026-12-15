# Validate the public installer against a private copy of the actual 1.x executable.
# The second pass builds the same script with a throw-away HKCU prefix, without
# touching shell defaults, real install keys or desktop links.
param([string]$MakeNsis,[switch]$CheckRegistry,[string]$LegacyDir)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
if (!$version) {throw 'Expected stable version'}
$dist = (Resolve-Path -LiteralPath "$root\..\release\Inkdown-$version").Path
$stamp = [guid]::NewGuid().ToString('N')
$qa = Join-Path $root "target\qa\upgrade-$stamp"
$exe = Join-Path $root 'dist\Inkdown.exe'
$setup = Join-Path $dist "Inkdown-Setup-$version.exe"
$manifest = Get-Content -LiteralPath "$dist\latest.yml" -Raw |ConvertFrom-Json
$expected = (Get-FileHash -LiteralPath $exe).Hash
if ($manifest.version -ne $version -or $manifest.path -ne "Inkdown-Setup-$version.exe" -or
    $manifest.files.Count -ne 1 -or $manifest.files[0].url -ne $manifest.path -or
    $manifest.files[0].size -ne (Get-Item -LiteralPath $setup).Length -or
    $manifest.files[0].sha256 -ne (Get-FileHash -LiteralPath $setup).Hash -or
    $manifest.files[0].sha256 -ne (Get-FileHash -LiteralPath "$dist\Inkdown-Rust-Setup-$version.exe").Hash -or
    (Get-FileHash -LiteralPath "$dist\Inkdown-$version.exe").Hash -ne $expected) {throw 'Invalid stable assets'}
$hash = [Security.Cryptography.SHA512]::Create()
try { $actual = [Convert]::ToBase64String($hash.ComputeHash([IO.File]::ReadAllBytes($setup))) }
finally { $hash.Dispose() }
if ($manifest.sha512 -cne $actual -or $manifest.files[0].sha512 -cne $actual) {throw 'Invalid legacy checksum'}
if (!$LegacyDir) {$LegacyDir = Join-Path $root '..\release\win-unpacked'}
if (!(Test-Path -LiteralPath "$LegacyDir\Inkdown.exe") -or (Get-Item -LiteralPath "$LegacyDir\Inkdown.exe").VersionInfo.ProductVersion -notlike '1.*') {throw 'Supply a 1.x --dir build via -LegacyDir'}
$oldTemp, $oldTmp = $env:TEMP, $env:TMP
$env:TEMP = $env:TMP = (New-Item -ItemType Directory -Path $qa).FullName
function New-InkdownFixture([string]$path) {
    New-Item -ItemType Directory -Path "$path\resources" -Force | Out-Null
    Copy-Item -LiteralPath "$LegacyDir\Inkdown.exe" -Destination "$path\Inkdown.exe"
    Copy-Item -LiteralPath "$LegacyDir\resources\app.asar" -Destination "$path\resources\app.asar"
    Set-Content -LiteralPath "$path\Uninstall Inkdown.exe" -Value 'old-uninstaller-stub'
    Set-Content -LiteralPath "$path\keep.md" -Value 'preserve-this'
}
function Invoke-InkdownSetup([string]$program,[string]$arguments,[string]$path) {
    $p = Start-Process -FilePath $program -WindowStyle Hidden -Wait -PassThru -ArgumentList $arguments
    if ($p.ExitCode) {throw "Setup failed $($p.ExitCode)"}
    if ((Get-FileHash -LiteralPath "$path\Inkdown.exe").Hash -ne $expected) {throw 'Installed executable mismatch'}
    if ((Get-Item -LiteralPath "$path\Uninstall Inkdown.exe").Length -lt 1024) {throw 'Uninstaller not installed'}
    if ((Get-Content -LiteralPath "$path\keep.md") -ne 'preserve-this') {throw 'User document changed'}
}
try {
    $installed = Join-Path $qa 'old Inkdown'
    New-InkdownFixture $installed
    Invoke-InkdownSetup $setup "/S --updated /ISOLATED /D=$installed" $installed
    "PASS isolated $((Get-Item -LiteralPath "$LegacyDir\Inkdown.exe").VersionInfo.ProductVersion) -> $version, retained user file, sha256 $expected"
    if ($CheckRegistry) {
        if (!$MakeNsis) { $MakeNsis = Get-ChildItem "$env:LOCALAPPDATA\electron-builder\Cache\nsis-*\*\makensis.exe" -File | Select-Object -First 1 -ExpandProperty FullName }
        $base = "HKCU:\Software\InkdownUpgradeTests\$stamp"
        $id = '84f533c5-0ea7-5053-b9c8-1d7a8b528103'
        $path = Join-Path $qa 'registered Inkdown'
        $qaSetup = Join-Path $dist "qa-$stamp.exe"
        $un = "$base\Microsoft\Windows\CurrentVersion\Uninstall\$id"
        $cls = "$base\Classes"
        if ((Test-Path -LiteralPath $base) -or (Test-Path -LiteralPath $qaSetup)) {throw 'QA name collision'}
        New-InkdownFixture $path
        try {
            & $MakeNsis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DQA_ID=$stamp" "$root\installer.nsi"
            if ($LASTEXITCODE) {throw 'NSIS test build failed'}
            foreach ($k in "$base\$id",$un,"$cls\.md\ShellNew","$cls\.txt","$cls\.mdx","$cls\Markdown Document\shell\open\command","$cls\Text Document\shell\open\command") {New-Item -Path $k -Force | Out-Null}
            Set-ItemProperty -LiteralPath "$base\$id" -Name InstallLocation -Value $path
            Set-ItemProperty -LiteralPath $un -Name DisplayVersion -Value '1.6.0'
            Set-Item -LiteralPath "$cls\.md" -Value 'Markdown Document'
            Set-Item -LiteralPath "$cls\.txt" -Value 'User.TextEditor'
            Set-Item -LiteralPath "$cls\.mdx" -Value 'User.OtherEditor'
            Set-ItemProperty -LiteralPath "$cls\.md\ShellNew" -Name FileName -Value 'CustomTemplate.md'
            Set-Item -LiteralPath "$cls\Markdown Document\shell\open\command" -Value "$path\Inkdown.exe `"%1`""
            Set-Item -LiteralPath "$cls\Text Document\shell\open\command" -Value 'other.exe "%1"'
            Invoke-InkdownSetup $qaSetup '/S --updated' $path
            if ((Get-ItemProperty -LiteralPath $un).DisplayVersion -ne $version -or
                (Get-ItemProperty -LiteralPath "$base\$id").InstallLocation -ne $path -or
                (Get-Item -LiteralPath "$cls\.md").GetValue('') -ne 'Markdown Document' -or
                (Get-Item -LiteralPath "$cls\.txt").GetValue('') -ne 'User.TextEditor' -or
                (Get-Item -LiteralPath "$cls\.mdx").GetValue('') -ne 'User.OtherEditor' -or
                (Get-ItemProperty -LiteralPath "$cls\.md\ShellNew").FileName -ne 'CustomTemplate.md' -or
                (Get-Item -LiteralPath "$cls\Markdown Document\shell\open\command").GetValue('') -ne "`"$path\Inkdown.exe`" `"%1`"" -or
                (Get-Item -LiteralPath "$cls\Text Document\shell\open\command").GetValue('') -ne 'other.exe "%1"') {throw 'Registry preservation failed'}
            "PASS original install path, update identity, .md/.txt/.mdx defaults, existing command and ShellNew template"
        } finally {
            if ($stamp -match '^[0-9a-f]{32}$' -and $base -ceq "HKCU:\Software\InkdownUpgradeTests\$stamp" -and (Test-Path -LiteralPath $base)) {
                Remove-Item -LiteralPath $base -Recurse -Force
            }
            if (Test-Path -LiteralPath $qaSetup) {Remove-Item -LiteralPath $qaSetup -Force}
        }
    }
} finally { $env:TEMP=$oldTemp; $env:TMP=$oldTmp }
