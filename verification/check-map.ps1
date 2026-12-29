# With no evidence files this is a catalog check only. The harness --list
# argument discovers even opt-in test names without starting their bodies.
[CmdletBinding()]
param(
    [string[]]$Evidence = @(),
    [string]$Report
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$paths = @($Evidence | ForEach-Object { (Resolve-Path -LiteralPath $_).Path })
if ($Report) {
    if (!$paths.Count) { throw 'A report requires execution evidence' }
    $Report = [IO.Path]::GetFullPath($Report, (Get-Location).Path)
}
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    $cases = @(Import-Csv -LiteralPath 'testdata/behavior/cases.tsv' -Delimiter ([char]9) -Encoding utf8)
    $links = @(Import-Csv -LiteralPath 'verification/map.tsv' -Delimiter ([char]9) -Encoding utf8)
    if ($links.Count -ne 191 -or $links.Count -ne $cases.Count) { throw 'Incomplete map' }
    $catalog = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $discover = cargo test --locked --workspace --all-features -- --list
    if ($LASTEXITCODE) { throw 'Cannot enumerate Rust tests' }
    foreach ($line in $discover) {
        if ($line -cmatch '^([\w:]+): test$' -and !$catalog.Add($Matches[1])) {
            throw "Ambiguous test name in multiple binaries $line"
        }
    }
    if (!$catalog.Contains('all_original_cases_link_to_windows_evidence')) { throw 'Missing mapping test' }
    $verified = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    foreach ($path in $paths) {
        $name = Split-Path -Leaf $path
        $lines = Get-Content -LiteralPath $path -Encoding utf8
        if ($lines -match '(^test result: FAILED|^test .+ \.\.\. (FAILED|ignored)|^error:|^error\[)') {
            throw "Failed or ignored test encountered in $name"
        }
        $rounds = @{}
        foreach ($line in $lines) {
            if ($line -cmatch '^test ([\w:]+) \.\.\. ok$') {
                $verified[$Matches[1]] = $name
            } elseif ($line -cmatch '^PINPIX,(\w+),([1-5]),[1-9]\d*,') {
                $key = $Matches[1]
                if (!$rounds.ContainsKey($key)) { $rounds[$key] = @{} }
                $rounds[$key][$Matches[2]] = $true
                if ($rounds[$key].Count -eq 5) { $verified["bench:$key"] = $name }
            } elseif ($line -ceq 'PINPIX_BUILD_ISOLATED_OK') {
                $verified['build:isolated'] = $name
            }
        }
    }
    $missing = @()
    $mapped = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $rows = for ($i = 0; $i -lt $cases.Count; $i++) {
        $case = $cases[$i]
        $link = $links[$i]
        if ($link.id -cne ('P{0:D3}' -f ($i+1)) -or $link.go_source -cne $case.go_source -or $link.go_case -cne $case.go_case) {
            throw "Map diverges from case $($i+1)"
        }
        $state = 'passed'
        $sources = foreach ($target in $link.rust_case.Split(',')) {
            if ($target -ceq 'NA' -and $case.go_case -ceq 'TestUnsupported') {
                $state = 'non-Windows only'
                continue
            }
            if ($target -cmatch '^bench:(.+)$' -and $case.go_case -ceq "Benchmark$($Matches[1])") {
                $state = 'measured'
            } elseif ($target -cne 'build:isolated') {
                if (!$catalog.Contains($target)) { throw "Unknown Rust test $target for $($link.id)" }
                [void]$mapped.Add($target)
            }
            if ($paths.Count) {
                if (!$verified.ContainsKey($target)) { $missing += "$($link.id) $target" }
                else { $verified[$target] }
            }
        }
        [pscustomobject][ordered]@{
            id=$link.id; section=$case.section; origin=$case.origin
            go_source=$case.go_source; go_case=$case.go_case; input=$case.input; expected=$case.expected
            go_windows=$case.windows_full; rust_case=$link.rust_case; layer=$link.layer
            observation=$link.observation; result=$state; evidence=(($sources | Sort-Object -Unique) -join ',')
        }
    }
    if ($missing.Count) { throw ("No evidence for " + ($missing -join ', ')) }
    if ($Report) { $rows | Export-Csv -LiteralPath $Report -Encoding utf8 -NoTypeInformation }
    "Linked $($links.Count) Go entries to $($mapped.Count) Rust tests, 8 benchmarks and the isolated build"
    if ($paths.Count) { "Evidence checked in $($paths.Count) logs" }
    else { 'Catalog only, no claims about execution' }
} finally { Pop-Location }
