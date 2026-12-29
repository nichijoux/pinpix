#requires -Version 7.2
# Optional paired measurements only. Run in a fresh PowerShell process on
# an idle x64 Windows desktop. No benchmark invokes the installed PinPix.
[CmdletBinding()]
param([ValidateRange(1,12)][int]$Jobs = 4)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$cpu = 'x86_64-pc-windows-msvc'
$reference = & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'legacy-measure.ps1')
if ($LASTEXITCODE) { throw 'Failed to prepare baseline 1660413' }
$path = @($reference | Where-Object { $_ -cmatch '^PINPIX_BENCH_DATA=' })
if ($path.Count -ne 1) { throw 'Missing baseline benchmark textures' }
$old = (Resolve-Path -LiteralPath ($path[0] -replace '^PINPIX_BENCH_DATA=','')).Path
if ((Split-Path -Parent $old) -ine (Join-Path $root 'target') -or
    (Split-Path -Leaf $old) -cnotmatch '^reference-[a-f0-9]{10}$') { throw 'Unexpected reference tree' }
$env:PINPIX_BENCH_DATA = $old
$env:PINPIX_BENCH_MS = '1000'
$env:GOENV = $env:GOWORK = $env:GOPROXY = 'off'
$env:GOPATH = go env GOPATH
$env:GOMODCACHE = go env GOMODCACHE
$env:GOCACHE = Join-Path $root 'target\comparison-go-build'
$cases = [ordered]@{
    SnapRectAt='winapi'
    Blur='canvas'
    SmartEraseDiagonal='canvas'
    StitchPreview20='stitch'
    CaptureCache1080='record'
    CaptureCacheNoise1080='record'
    AnimatedWebPIdentical='record'
    HistoryPanel='app'
}
function Invoke-PinPixReferenceMeasure {
    param([string]$Name)
    $keys = 'APPDATA','LOCALAPPDATA','HOME','USERPROFILE','TEMP','TMP','PINPIX_DATA_DIR',
            'XDG_RUNTIME_DIR','MYGO_GPU','MYGO_GENERATE'
    $before = @{}
    foreach ($key in $keys) { $before[$key]=[Environment]::GetEnvironmentVariable($key) }
    Push-Location -LiteralPath $old
    try {
        foreach ($key in $keys[0..6]) {
            $dir = (Resolve-Path -LiteralPath (Join-Path $old "isolated\$key")).Path
            [Environment]::SetEnvironmentVariable($key,$dir)
        }
        $env:XDG_RUNTIME_DIR = '.'
        $env:MYGO_GPU = $env:MYGO_GENERATE = ''
        $package = './internal/' + $cases[$Name]
        $pattern = '^Benchmark' + $Name + '$'
        $lines = go test -p=1 -run '^$' -count=5 -bench $pattern -benchmem -benchtime=1s -timeout=12m $package
        if ($LASTEXITCODE) { $lines; throw "The reference benchmark failed for $Name" }
        $rows = @($lines -cmatch ('^Benchmark' + $Name + '(?:-\d+)?\s+\d+\s+[\d.]+\s+ns/op'))
        if ($rows.Count -ne 5) { throw "Incomplete Go result for $Name" }
        $rows | ForEach-Object { $_.Trim() -replace '\s+',' ' }
    } finally {
        Pop-Location
        foreach ($key in $keys) { [Environment]::SetEnvironmentVariable($key,$before[$key]) }
    }
}
function Invoke-PinPixRustMeasure {
    param([string]$Name)
    if ($Name -eq 'HistoryPanel') {
        $lines = cargo test --locked --release --target $cpu -j $Jobs --bin PinPix --features performance-test -- history_panel_6x4mib --nocapture
    } else {
        $lines = cargo bench --locked --target $cpu -j $Jobs --bench equivalence -- "--case=$Name"
        if ($lines -cnotcontains 'Exact legacy noise and stitch inputs = true') {
            throw 'Unverified texture input'
        }
    }
    if ($LASTEXITCODE) { $lines; throw "Rust measurement failed for $Name" }
    $rows = @($lines -cmatch ('^PINPIX,' + $Name + ',[1-5],\d+,'))
    if ($rows.Count -ne 5) { $lines; throw "Incomplete Rust result for $Name" }
    if ($Name -eq 'HistoryPanel') {
        if (@($lines -cmatch '^PINPIX,HistoryPanelSmall,').Count -ne 5) { throw 'Missing small PNG control' }
        $lines | Where-Object { $_ -cmatch '^PINPIX,HistoryPanelSmall,|^test desktop::performance::history_panel_6x4mib \.\.\. ok$' }
    }
    $rows
}
cargo bench --locked --target $cpu -j $Jobs --bench equivalence --no-run
if ($LASTEXITCODE) { throw 'Could not compile the Rust benchmark' }
cargo test --locked --release --target $cpu -j $Jobs --bin PinPix --features performance-test --no-run
if ($LASTEXITCODE) { throw 'Could not compile the panel benchmark' }
$i=0
foreach ($case in $cases.Keys) {
    $i++
    if ($i % 2) {
        "PINPIX_PAIR,$case,1660413,Rust"
        Invoke-PinPixReferenceMeasure $case
        Invoke-PinPixRustMeasure $case
    } else {
        "PINPIX_PAIR,$case,Rust,1660413"
        Invoke-PinPixRustMeasure $case
        Invoke-PinPixReferenceMeasure $case
    }
}
'PINPIX_PAIRED_OK'
