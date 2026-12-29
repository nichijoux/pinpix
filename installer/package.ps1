[CmdletBinding()]
param(
    [ValidateSet('amd64','arm64')][string[]]$Architecture = @('amd64','arm64'),
    [string]$MakeNsis = 'makensis.exe',
    [switch]$PackageOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $meta = cargo metadata --no-deps --format-version=1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed' }
    $version = ($meta.packages | Where-Object name -EQ pinpix).version
    if ($version -cnotmatch '^(\d+\.\d+\.\d+)(?:-[0-9A-Za-z.-]+)?$') { throw "Unexpected PinPix version $version" }
    $numeric = $Matches[1]
    $nsis = (Get-Command $MakeNsis -CommandType Application).Source
    $out = (New-Item -ItemType Directory -Force -Path (Join-Path $root 'dist')).FullName
    $outputs = @()
    foreach ($arch in $Architecture) {
        $cpu = if ($arch -eq 'amd64') { 'x86_64' } else { 'aarch64' }
        $target = "$cpu-pc-windows-msvc"
        if (!$PackageOnly) {
            cargo build --locked --release --target $target
            if ($LASTEXITCODE) { throw "Build failed for $target" }
        }
        $release = Join-Path $meta.target_directory "$target\release"
        $exe = Join-Path $release 'PinPix.exe'
        $icon = Get-ChildItem -Path (Join-Path $release 'build\pinpix*\*\out\pinpix.ico'), (Join-Path $release 'build\pinpix-*\out\pinpix.ico') -File -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (!$icon) { throw "Missing build icon for $target" }
        $info = (Get-Item -LiteralPath $exe).VersionInfo
        if ($info.FileVersion -ne $version -or $info.ProductName -ne 'PinPix') { throw 'Unexpected PE version or product' }
        $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
        try {
            $reader.BaseStream.Position = 0x3c
            $pe = $reader.ReadUInt32()
            $reader.BaseStream.Position = $pe
            $machine = if ($arch -eq 'amd64') { 0x8664 } else { 0xaa64 }
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) { throw "Wrong machine for $arch" }
            $reader.BaseStream.Position = $pe + 24 + 68
            if ($reader.ReadUInt16() -ne 2) { throw 'Not a GUI application' }
        } finally { $reader.Dispose() }
        $portable = Join-Path $out "PinPix-$version-windows-$arch-portable.exe"
        Copy-Item -LiteralPath $exe -Destination $portable -Force
        $outputs += $portable
        if ($arch -eq 'amd64') {
            $copy = Join-Path $out 'PinPix.exe'
            Copy-Item -LiteralPath $exe -Destination $copy -Force
            $outputs += $copy
        }
        $setup = Join-Path $out "pinpix-setup-$version-$arch.exe"
        & $nsis '/V3' '/INPUTCHARSET' 'UTF8' "/DPRODUCT_VERSION=$version" "/DNUMERIC_VERSION=$numeric" "/DBINARY=$exe" "/DICON=$($icon.FullName)" "/DOUTPUT=$setup" (Join-Path $PSScriptRoot 'pinpix.nsi')
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath $setup)) { throw "NSIS failed for $arch" }
        $outputs += $setup
    }
    $sums = foreach ($file in ($outputs | Sort-Object)) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path $file -Leaf)"
    }
    $sums | Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Encoding ascii
    $sums
} finally { Pop-Location }
