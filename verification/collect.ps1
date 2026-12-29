#requires -Version 7.2
# Recheck the original logs first, then export only names and numerical data.
# No raw logs are copied into the checkout or a release package.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Isolated,
    [Parameter(Mandatory)][string]$Extended,
    [Parameter(Mandatory)][string]$Coverage,
    [Parameter(Mandatory)][string]$Assets,
    [Parameter(Mandatory)][string]$Paired
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$logs = [ordered]@{
    'default' = (Resolve-Path -LiteralPath $Isolated).Path
    'extended' = (Resolve-Path -LiteralPath $Extended).Path
    'coverage' = (Resolve-Path -LiteralPath $Coverage).Path
    'ppocr-assets' = (Resolve-Path -LiteralPath $Assets).Path
    'benchmarks' = (Resolve-Path -LiteralPath $Paired).Path
}
if (@($logs.Values | Sort-Object -Unique).Count -ne $logs.Count) { throw 'Supply one log per run' }
$out = (New-Item -ItemType Directory -Path (Join-Path $root ('target\evidence-' + [guid]::NewGuid().ToString('N').Substring(0,12)))).FullName
$events = (New-Item -ItemType Directory -Path (Join-Path $out 'events')).FullName
$rawReport = Join-Path $out 'from-original-logs.csv'
$report = Join-Path $out 'equivalence.csv'
$checker = Join-Path $PSScriptRoot 'check-map.ps1'
& $checker -Evidence @($logs.Values) -Report $rawReport
function Write-PinPixRecords {
    param([string]$File,[string[]]$Rows)
    if (!$Rows.Count) { throw "Missing records for $File" }
    [IO.File]::WriteAllText($File,($Rows -join [char]10) + [char]10,[Text.UTF8Encoding]::new($false))
}

foreach ($key in $logs.Keys) {
    $lines = @(Get-Content -LiteralPath $logs[$key] -Encoding utf8)
    if ($lines -cmatch '(^test result: FAILED|^test .+ \.\.\. (FAILED|ignored)|^error:|^error\[|panicked at|; [1-9]\d* (failed|ignored);)') {
        throw "Failed or ignored check in $key"
    }
    $ok = @($lines -cmatch '^test [\w:]+ \.\.\. ok$' | Sort-Object -CaseSensitive -Unique)
    if ($key -ne 'benchmarks' -and (!$ok.Count -or !($lines -cmatch '^test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;'))) {
        throw "No successful tests for $key"
    }
    if ($key -eq 'default') {
        if ($lines[-1] -cne 'PINPIX_BUILD_ISOLATED_OK') { throw 'Unverified standalone build' }
        $ok += $lines[-1]
    }
    if ($key -eq 'coverage' -and !($lines -cmatch '^PINPIX_COVERAGE,\d+,\d+,[0-9.]+$')) {
        throw 'Missing production coverage summary'
    }
    if ($key -eq 'benchmarks') {
        if ($lines[-1] -cne 'PINPIX_PAIRED_OK') { throw 'Incomplete paired measurements' }
        $rust = @($lines -cmatch '^PINPIX,\w+,[1-5],[1-9]\d*(?:,[0-9]+(?:\.\d+)?){8}$')
        $go = @($lines -cmatch '^Benchmark\w+-\d+ [1-9]\d* [\d.]+ ns/op [\w. /-]+ allocs/op$')
        if ($rust.Count -ne 45 -or $go.Count -ne 40) { throw 'Unexpected number of benchmark rows' }
        $keys = @($lines -cmatch '^PINPIX_PAIR,\w+,(?:Rust,1660413|1660413,Rust)$' | ForEach-Object { $_.Split(',')[1] })
        if (@($keys | Sort-Object -Unique).Count -ne 8) { throw 'Expected all eight reference workloads' }
        foreach ($case in $keys) {
            if (@($go -cmatch "^Benchmark$case-\d+ ").Count -ne 5) { throw "Missing reference rounds for $case" }
        }
        foreach ($case in ($keys + @('HistoryPanelSmall'))) {
            foreach ($i in 1..5) {
                if (@($rust -cmatch "^PINPIX,$case,$i,").Count -ne 1) { throw "Missing or duplicate $case round $i" }
            }
        }
        $header = 'prefix,case,round,n,mean_ns,p95_ns,max_ns,bytes_per_op,allocs_per_op,cached_bytes,disk_bytes,output_bytes'
        Write-PinPixRecords (Join-Path $out 'rust-windows.csv') (@($header) + $rust)
        Write-PinPixRecords (Join-Path $out 'paired-reference.txt') $go
        $ok += $rust
    }
    Write-PinPixRecords (Join-Path $events "$key.txt") $ok
    "$key $($ok.Count) records"
}
$files = (Get-ChildItem -LiteralPath $events -File -Filter '*.txt' | Sort-Object Name).FullName
& $checker -Evidence $files -Report $report
$before = @(Import-Csv -LiteralPath $rawReport)
$after = @(Import-Csv -LiteralPath $report)
if (Compare-Object $before $after -Property id,go_source,go_case,rust_case,result -CaseSensitive) {
    throw 'Event extracts changed the equivalence result'
}
"PINPIX_EVIDENCE=$out"
