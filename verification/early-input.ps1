#requires -Version 7.2
# Observe the production startup sequence in private test processes. No
# RegisterHotKey or Shell_NotifyIcon call. No screen, input or clipboard read.
[CmdletBinding()]
param(
    [ValidateRange(1,100)][int]$Samples = 30,
    [ValidateRange(1,16)][int]$Jobs = 4
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$cpu = 'x86_64-pc-windows-msvc'
$test = 'desktop::intake::native_events_during_gpu_startup_reach_a_drawable_panel'
$build = cargo test --locked --target $cpu --release -j $Jobs --bin PinPix --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Failed to build the isolated GPUI regression' }
$program = @($build | ForEach-Object {
    $item = $_ | ConvertFrom-Json
    if ($item.reason -eq 'compiler-artifact' -and $item.profile.test -and $item.target.name -ceq 'PinPix') {
        $item.executable
    }
})
if ($program.Count -ne 1) { throw 'Expected one test executable' }
if ($env:PINPIX_PRIVATE_INTAKE) { throw 'The private child environment must be unset' }
$start = [Diagnostics.ProcessStartInfo]::new($program[0])
$start.UseShellExecute = $false
$start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
foreach ($arg in '--exact',$test,'--nocapture') { $start.ArgumentList.Add($arg) }
foreach ($round in 0..5) {
    $count = if ($round) { $Samples } else { 1 }
    foreach ($i in 1..$count) {
        $child = [Diagnostics.Process]::Start($start)
        try {
            $stdout = $child.StandardOutput.ReadToEndAsync()
            $stderr = $child.StandardError.ReadToEndAsync()
            if (!$child.WaitForExit(60000)) { throw 'Startup timed out' }
            $out = @($stdout.Result -split '\r?\n')
            $errors = $stderr.Result
            $status = $child.ExitCode
        } finally {
            if (!$child.HasExited) { $child.Kill($true) }
            $child.Dispose()
        }
        if ($status -or !($out -match '^test result: ok\. 1 passed; 0 failed; 0 ignored;')) {
            $errors
            $out
            throw "Startup regression failed in round $round sample $i"
        }
        $mark = @($out -cmatch '^PINPIX_EARLY,')
        if ($mark.Count -ne 1 -or $mark[0] -cnotmatch '^PINPIX_EARLY,(\d+),(\d+),(\d+)$' -or
            [long]$Matches[1] -ge [long]$Matches[2] -or [long]$Matches[2] -gt [long]$Matches[3]) {
            throw "Missing startup timestamps in round $round sample $i"
        }
        "PINPIX_EARLY,$round,$i,$($Matches[1]),$($Matches[2]),$($Matches[3])"
    }
}
