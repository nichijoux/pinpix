#requires -Version 7.2
# Compile a unit-test harness from verification/close-host.nsi. It creates
# and checks its own invisible window only. Never run either setup package.
[CmdletBinding()]
param([string]$MakeNsis='makensis.exe')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$compiler = (Get-Command -CommandType Application $MakeNsis).Source
$root = Split-Path -Parent $PSScriptRoot
$dir = (New-Item -ItemType Directory -Path (Join-Path $root ('target\host-check-' + [guid]::NewGuid().ToString('N')))).FullName
$probe = Join-Path $dir 'Window Test 窗口.exe'
$test = Join-Path $PSScriptRoot 'close-host.nsi'
& $compiler /V2 /INPUTCHARSET UTF8 "/DTEST_OUTPUT=$probe" $test
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $probe)) { throw 'Could not build NSIS test harness' }
$start = [Diagnostics.ProcessStartInfo]::new($probe)
$start.UseShellExecute = $false
$start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
$start.CreateNoWindow = $true
$start.WorkingDirectory = $dir
$start.Environment.Clear()
$start.Environment['SystemRoot'] = $env:SystemRoot
$start.Environment['WINDIR'] = $env:SystemRoot
$start.Environment['PATH'] = (Join-Path $env:SystemRoot 'System32')
foreach ($key in 'PINPIX_DATA_DIR','APPDATA','LOCALAPPDATA','TEMP','TMP','USERPROFILE','HOME') {
    $start.Environment[$key]=(New-Item -ItemType Directory -Path (Join-Path $dir $key)).FullName
}
$child=[Diagnostics.Process]::Start($start)
try {
    if (!$child.WaitForExit(15000)) { throw 'Hidden window test timed out' }
    if ($child.ExitCode) { throw "Window test failed at assertion $($child.ExitCode)" }
} finally {
    if (!$child.HasExited) { $child.Kill() }
    $child.Dispose()
}
"PINPIX_PRIVATE_HOST_OK"
