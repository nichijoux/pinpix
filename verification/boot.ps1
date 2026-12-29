#requires -Version 7.2
# Separate comparison hosts, using synthetic storage and private desktops.
# Start in a fresh pwsh process. Neither the product nor CI calls this script.
[CmdletBinding()]
param(
    [switch]$BuildOnly,
    [switch]$MeasureOnly,
    [ValidateRange(1,100)][int]$Samples = 30
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'stage.ps1')
$root = Split-Path -Parent $PSScriptRoot
$work = (New-Item -ItemType Directory -Force -Path (Join-Path $root 'target\boot-check')).FullName
$goExe = Join-Path $work 'reference.exe'
$cpu = 'x86_64-pc-windows-msvc'
$rustExe = Join-Path $work "rust\$cpu\release\examples\ready.exe"
if (!$MeasureOnly) {
    $rust = New-PinPixStage -Purpose build
    $dir = (New-Item -ItemType Directory -Path (Join-Path $rust 'examples')).FullName
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'boot\ready.rs') -Destination $dir
    $old = (New-Item -ItemType Directory -Path (Join-Path $work ('old-' + [guid]::NewGuid().ToString('N').Substring(0,8)))).FullName
    $tar = Join-Path $old 'baseline.tar'
    git -C $root archive -o $tar 1660413859a4368da5fbfd13ae7eb2ddc1cdbdba
    if ($LASTEXITCODE) { throw 'Need commit 1660413' }
    tar -xf $tar -C $old
    if ($LASTEXITCODE) { throw 'Could not unpack baseline' }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'boot\reference.go.txt') -Destination (Join-Path $old 'reference.go')
    $env:GOWORK = $env:GOENV = $env:GOPROXY = 'off'
    $env:GOCACHE = Join-Path $root 'target\comparison-go-build'
    Set-Location -LiteralPath $old
    go build -p=2 -buildvcs=false -ldflags '-s -w' -o $goExe reference.go
    if ($LASTEXITCODE) { throw 'Could not compile the baseline host' }
    Set-Location -LiteralPath $rust
    $env:CARGO_TARGET_DIR = Join-Path $work 'rust'
    cargo build --offline --locked --target $cpu --release -j 3 --example ready
    if ($LASTEXITCODE) { throw 'Could not compile the GPUI host' }
    $stamp = foreach ($exe in $goExe,$rustExe) { (Get-FileHash -LiteralPath $exe).Hash }
    $stamp | Set-Content -LiteralPath (Join-Path $work 'built.txt') -Encoding ascii
}
if ($BuildOnly) { return }
$proof = @(Get-Content -LiteralPath (Join-Path $work 'built.txt'))
foreach ($exe in $goExe,$rustExe) {
    if ((Get-FileHash -LiteralPath $exe).Hash -notin $proof) { throw 'Build the two measurement hosts before use' }
}
Set-Location -LiteralPath $work
function Measure-PinPixReady {
    param([string]$Exe,[string]$Label,[int]$Round,[int]$Sample)
    $dir = (New-Item -ItemType Directory -Path (Join-Path $work ([guid]::NewGuid().ToString('N')))).FullName
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $start.CreateNoWindow = $true
    $start.WorkingDirectory = $dir
    $start.Environment.Clear()
    $start.Environment['SystemRoot'] = $env:SystemRoot
    $start.Environment['WINDIR'] = $env:SystemRoot
    $start.Environment['PATH'] = (Join-Path $env:SystemRoot 'System32')
    foreach ($k in 'PINPIX_DATA_DIR','APPDATA','LOCALAPPDATA','USERPROFILE','HOME','TEMP','TMP') {
        $start.Environment[$k] = (New-Item -ItemType Directory -Path (Join-Path $dir $k)).FullName
    }
    $start.Environment['PINPIX_MEASURE_DIR'] = $dir
    $start.Environment['XDG_RUNTIME_DIR'] = '.'
    $start.Environment['MYGO_GPU'] = '1'
    $config = Join-Path $dir 'PINPIX_DATA_DIR\settings.json'
    $body = '{"language":"en","theme":"light","auto_check_updates":false,"launch_at_startup":false}'
    [IO.File]::WriteAllText($config,$body)
    $elapsed = [Diagnostics.Stopwatch]::StartNew()
    $child = [Diagnostics.Process]::Start($start)
    try {
        $line = $child.StandardOutput.ReadLineAsync()
        if (!$line.Wait(20000)) { throw "$Label ready timed out" }
        $wallNs = [long]($elapsed.Elapsed.TotalMilliseconds * 1000000)
        if (!$child.WaitForExit(10000) -or $child.ExitCode -or $line.Result -notmatch '^READY,([1-9]\d*),(\d+),(\d+),(\d+)$') {
            throw "No valid readiness marker from $Label"
        }
        if ([long]$Matches[2] -gt [long]$Matches[3] -or [long]$Matches[3] -gt [long]$Matches[4] -or
            [long]$Matches[4] -gt [long]$Matches[1] -or [long]$Matches[1] -gt $wallNs) {
            throw "Invalid time series from $Label"
        }
        if ([IO.File]::ReadAllText($config) -cne $body -or !(Test-Path (Join-Path $dir 'PINPIX_DATA_DIR\logs\pinpix.log'))) {
            throw "Unexpected isolated startup side effect in $Label"
        }
        "PINPIX_READY,$Label,$Round,$Sample,$($Matches[1]),$wallNs,$($Matches[2]),$($Matches[3]),$($Matches[4])"
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
}
# Warm both executable images before alternating the first implementation.
Measure-PinPixReady $goExe '1660413' 0 0
Measure-PinPixReady $rustExe 'Rust' 0 0
foreach ($round in 1..5) {
    foreach ($sample in 1..$Samples) {
        if (($round + $sample) % 2) {
            Measure-PinPixReady $goExe '1660413' $round $sample
            Measure-PinPixReady $rustExe 'Rust' $round $sample
        } else {
            Measure-PinPixReady $rustExe 'Rust' $round $sample
            Measure-PinPixReady $goExe '1660413' $round $sample
        }
    }
}
