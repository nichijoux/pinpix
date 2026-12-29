# Make a new Windows-only source tree without legacy code, models, generated
# files, previous builds or a pre-existing settings directory.
function New-PinPixStage {
    param([Parameter(Mandatory)][ValidateSet('mutations','build')][string]$Purpose)
    $root = Split-Path -Parent $PSScriptRoot
    $stage = Join-Path $root ('target\' + $Purpose + '-' + [guid]::NewGuid().ToString('N').Substring(0,10))
    [void](New-Item -ItemType Directory -Path $stage)
    foreach ($path in 'Cargo.toml','Cargo.lock','rust-toolchain.toml','build.rs','.cargo/config.toml',
                       'resources','installer','src','benches','testdata/behavior','tests','verification/map.tsv') {
        $src = Join-Path $root $path
        $parent = Split-Path -Parent (Join-Path $stage $path)
        [void][IO.Directory]::CreateDirectory($parent)
        Copy-Item -LiteralPath $src -Destination $parent -Recurse -Force
    }
    $unexpected = Get-ChildItem -LiteralPath $stage -Recurse -File -Force |
        Where-Object { $_.Extension -in '.go','.exe','.syso','.onnx','.dll' -or $_.Name -in 'go.mod','go.sum','mygo.json' }
    if ($unexpected) { throw "Unexpected input in stage $unexpected" }
    return $stage
}
