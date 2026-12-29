#requires -Version 7.2
# Run from a new PowerShell process with llvm-tools for the pinned rustc.
# Never use an instrumented executable for timings or packaging.
[CmdletBinding()]
param(
    [string]$LlvmBin,
    [string]$Features = '',
    [ValidateRange(1,16)][int]$Jobs = 4
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
if (!$LlvmBin) {
    $hostName = ((rustc -vV) -match '^host: ')[0].Substring(6)
    $LlvmBin = Join-Path (rustc --print sysroot) "lib\rustlib\$hostName\bin"
}
$profdata = (Get-Command (Join-Path $LlvmBin 'llvm-profdata.exe') -CommandType Application).Source
$coverage = (Get-Command (Join-Path $LlvmBin 'llvm-cov.exe') -CommandType Application).Source
$env:CARGO_TARGET_DIR = (New-Item -ItemType Directory -Path (Join-Path $root 'target\coverage') -Force).FullName
$out = (New-Item -ItemType Directory -Path (Join-Path $env:CARGO_TARGET_DIR ([guid]::NewGuid().ToString('N').Substring(0,12)))).FullName
"PINPIX_PROFILES=$out"
$wrapper = Join-Path $env:CARGO_TARGET_DIR 'instrument.exe'
rustc --edition 2024 verification/coverage/instrument.rs -o $wrapper
if ($LASTEXITCODE) { throw 'Could not build instrumentation wrapper' }
$env:RUSTC_WORKSPACE_WRAPPER = $wrapper
$env:LLVM_PROFILE_FILE = Join-Path $out 'run-%p-%m.profraw'
$flags = @('--workspace','--locked','-j',"$Jobs")
if ($Features) { $flags += @('--features',$Features) }
$targets = cargo test @flags --no-run --message-format=json
if ($LASTEXITCODE) {
    foreach ($line in $targets) {
        $msg = $line | ConvertFrom-Json
        if ($msg.reason -eq 'compiler-message') { $msg.message.rendered }
    }
    throw 'Instrumented build failed'
}
$objects = @($targets | ForEach-Object {
    $item = $_ | ConvertFrom-Json
    if ($item.reason -eq 'compiler-artifact' -and $item.executable -and
            ($item.profile.test -or $item.target.kind -contains 'bin')) { $item.executable }
} | Sort-Object -Unique)
if (!$objects.Count) { throw 'No executables in the Cargo build' }
[IO.File]::WriteAllLines((Join-Path $out 'objects.txt'),[string[]]$objects)
cargo test @flags --no-fail-fast -- --test-threads=4
if ($LASTEXITCODE) { throw 'Instrumented suite failed' }
$files = @(Get-ChildItem -LiteralPath $out -Filter '*.profraw' -File)
if (!$files.Count -or ($files | Where-Object Length -EQ 0)) { throw 'Missing or empty LLVM profile' }
$profile = Join-Path $out 'coverage.profdata'
$list = Join-Path $out 'inputs.txt'
[IO.File]::WriteAllLines($list,[string[]]$files.FullName)
& $profdata merge --sparse "--input-files=$list" -o $profile
if ($LASTEXITCODE) { throw 'llvm-profdata merge failed' }
$merged = Join-Path $out 'coverage.lcov'
$params = @('export','--format=lcov','--skip-functions',"--instr-profile=$profile")
foreach ($obj in $objects) { $params += "--object=$obj" }
& $coverage @params > $merged
if ($LASTEXITCODE) { throw 'llvm-cov export failed' }
$env:RUSTC_WORKSPACE_WRAPPER = ''
$env:LLVM_PROFILE_FILE = ''
"PINPIX_MERGED=$merged"
cargo run --quiet --locked --manifest-path verification/coverage/Cargo.toml -- $merged
if ($LASTEXITCODE) { throw 'Coverage summary failed' }
