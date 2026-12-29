#requires -Version 7.2
# Run in PowerShell 7 on Windows with Rust/MSVC installed. This script never
# starts either installer. The optional test step uses only private fixtures.
[CmdletBinding()]
param(
    [ValidateSet('amd64','arm64')][string[]]$Architecture = @('amd64','arm64'),
    [switch]$Test, [switch]$Package, [switch]$Offline,
    [string]$MakeNsis = 'makensis.exe',
    [ValidateRange(1,64)][int]$Jobs = 5
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'stage.ps1')
if ($Package) { $MakeNsis = (Get-Command $MakeNsis -CommandType Application).Source }
$stage = New-PinPixStage -Purpose build
"PINPIX_STAGE=$stage"
$keys = 'PATH','HOME','USERPROFILE','APPDATA','LOCALAPPDATA','TEMP','TMP','PINPIX_DATA_DIR',
        'CARGO_TARGET_DIR','CARGO_NET_OFFLINE','CARGO_HOME','RUSTUP_HOME','CARGO_BUILD_JOBS'
$before = @{}
foreach ($key in $keys) { $before[$key] = [Environment]::GetEnvironmentVariable($key) }
function Invoke-PinPixCargo {
    & cargo @args
    if ($LASTEXITCODE) { throw "cargo $args failed with $LASTEXITCODE" }
}
Push-Location -LiteralPath $stage
try {
    if (!$env:CARGO_HOME) { $env:CARGO_HOME = Join-Path $HOME '.cargo' }
    if (!$env:RUSTUP_HOME) { $env:RUSTUP_HOME = Join-Path $HOME '.rustup' }
    $env:CARGO_TARGET_DIR = Join-Path $stage 'target'
    $env:CARGO_BUILD_JOBS = $Jobs
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $excluded = @(Get-Command -Name go.exe,mygo.exe -CommandType Application -All -ErrorAction SilentlyContinue |
        ForEach-Object { (Split-Path -Parent $_.Source).TrimEnd('\') })
    $env:PATH = (($env:PATH -split ';') | Where-Object {
        $_ -and $_.Trim('"').TrimEnd('\') -notin $excluded -and $_ -notmatch '\\(mygo|go)\\'
    }) -join ';'
    if (Get-Command -Name go.exe,mygo.exe -CommandType Application -ErrorAction SilentlyContinue) {
        throw 'Go toolchain is still visible'
    }
    foreach ($key in 'HOME','USERPROFILE','APPDATA','LOCALAPPDATA') {
        $dir = (New-Item -ItemType Directory -Path (Join-Path $stage "isolated\$key")).FullName
        [Environment]::SetEnvironmentVariable($key,$dir)
    }
    # Use the *same* private directories via their short path when the
    # repo name plus a per-test tempdir and AF_UNIX name exceed sun_path.
    foreach ($key in 'TEMP','TMP') {
        $long = (New-Item -ItemType Directory -Path (Join-Path $stage "isolated\$key")).FullName
        $limit = [Text.Encoding]::UTF8.GetByteCount('\.tmpXXXXXX\mygo--1-b43f66678846.sock')
        $dir = $long
        if ([Text.Encoding]::UTF8.GetByteCount($dir) + $limit -ge 108) {
            $dir = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($long).ShortPath
            if (!$dir -or [Text.Encoding]::UTF8.GetByteCount($dir) + $limit -ge 108) {
                # Volumes can have 8.3 names disabled. Try a shorter, fresh
                # sibling of the build tree, still inside target.
                $parent = Split-Path -Parent $stage
                $dir = (New-Item -ItemType Directory -Path (Join-Path $parent ($key + '-' + (Split-Path -Leaf $stage).Substring(6,6)))).FullName
            }
        }
        if ($Test -and [Text.Encoding]::UTF8.GetByteCount($dir) + $limit -ge 108) {
            throw 'AF_UNIX path too long. Run the isolated test build from a shorter checkout path.'
        }
        [Environment]::SetEnvironmentVariable($key,$dir)
    }
    $env:PINPIX_DATA_DIR = Join-Path $stage 'isolated\blocked'
    $sentinels = @($env:PINPIX_DATA_DIR, (Join-Path $env:APPDATA 'PinPix\settings.json'),
                    (Join-Path $env:TMP 'PinPix-Updates\old.exe'), (Join-Path $env:TEMP 'PinPix-Updates\old.part'))
    foreach ($path in $sentinels) {
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
        [IO.File]::WriteAllText($path,'untouched')
        [IO.File]::SetLastWriteTimeUtc($path,[DateTime]::UtcNow.AddDays(-10))
    }
    $icon = (Get-FileHash -LiteralPath 'resources/icon.png').Hash
    if (Test-Path -LiteralPath $env:CARGO_TARGET_DIR) { throw 'Expected an empty build directory' }
    Invoke-PinPixCargo --version
    rustc -vV
    if ($LASTEXITCODE) { throw 'Missing pinned toolchain' }
    if ($Test) {
        Invoke-PinPixCargo fmt --all '--' --check
        Invoke-PinPixCargo clippy --workspace --all-targets --locked
        Invoke-PinPixCargo test --workspace --locked
    }
    foreach ($arch in $Architecture) {
        $target = if ($arch -eq 'amd64') { 'x86_64-pc-windows-msvc' } else { 'aarch64-pc-windows-msvc' }
        $deps = Invoke-PinPixCargo tree --locked --target $target --prefix none --edges 'normal,build'
        if ($deps -match '^(mygo|go|golang)( |-)|github\.com/egoist/mygo') { throw "Go dependency $target" }
        if (!($deps -match '^gpui v0\.3\.0') -or !($deps -match '^gpui_platform_windows v0\.3\.0')) {
            throw 'Missing selected Windows GPUI backend'
        }
        Invoke-PinPixCargo build --locked --release --target $target
        $bin = Join-Path $env:CARGO_TARGET_DIR "$target\release"
        $app = Join-Path $bin 'PinPix.exe'
        if (!(Test-Path -LiteralPath $app -PathType Leaf) -or (Test-Path -LiteralPath (Join-Path $bin 'data'))) {
            throw "Missing output or unexpected application storage $target"
        }
        if ($Test -and $arch -eq 'arm64') {
            Invoke-PinPixCargo test --locked --workspace --release --no-run --target $target
        }
    }
    if ($Package) {
        & (Join-Path $stage 'installer\package.ps1') -Architecture $Architecture -PackageOnly -MakeNsis $MakeNsis
    }
    foreach ($path in $sentinels) {
        if ([IO.File]::ReadAllText($path) -cne 'untouched' -or
            [IO.File]::GetLastWriteTimeUtc($path) -gt [DateTime]::UtcNow.AddDays(-9)) {
            throw "Unexpected runtime data change $path"
        }
    }
    if ((Get-FileHash -LiteralPath 'resources/icon.png').Hash -ne $icon) { throw 'Source icon changed' }
    'PINPIX_BUILD_ISOLATED_OK'
} finally {
    Pop-Location
    foreach ($key in $before.Keys) { [Environment]::SetEnvironmentVariable($key,$before[$key]) }
}
