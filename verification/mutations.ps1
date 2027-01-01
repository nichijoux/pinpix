# Run only against the private copy. In particular, do not alter either
# version of the test suite or the reference images.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'stage.ps1')
$stage = New-PinPixStage -Purpose mutations
$previous = @{}
foreach ($k in 'TEMP','TMP','CARGO_TARGET_DIR','PINPIX_DATA_DIR') {
    $previous[$k] = [Environment]::GetEnvironmentVariable($k)
}
$env:CARGO_TARGET_DIR = Join-Path $stage 'target'
$env:TEMP = $env:TMP = (New-Item -ItemType Directory -Path (Join-Path $stage 'scratch')).FullName
$env:PINPIX_DATA_DIR = Join-Path $stage 'blocked'
[IO.File]::WriteAllText($env:PINPIX_DATA_DIR, 'unchanged')

function Test-PinPixMutation {
    param($Name, $Path, $Before, $After, $Type, $Case, $Witness)
    $file = (Resolve-Path -LiteralPath $Path).Path
    if (!$file.StartsWith((Join-Path $stage 'src\'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid destination' }
    $bytes = [IO.File]::ReadAllBytes($file)
    $original = [Text.Encoding]::UTF8.GetString($bytes).Replace([string][char]13,'')
    # Here-strings follow the script's checkout endings, which need not
    # match the Rust source after rustfmt.
    $Before = $Before.Replace([string][char]13,'')
    $After = $After.Replace([string][char]13,'')
    if ($original.Split([string[]]@($Before),[StringSplitOptions]::None).Count -ne 2) { throw "Injection site changed in $Path" }
    [string[]]$target = if ($Type -eq 'lib') { @('--lib') } else { @('--test',$Type) }
    try {
        [IO.File]::WriteAllText($file, $original.Replace($Before,$After))
        $log = Join-Path $stage "$Name.log"
        cargo test --locked @target -- $Case --exact *> $log
        $status = $LASTEXITCODE
        $lines = [IO.File]::ReadAllText($log)
        if ($status -ne 101 -or !$lines.Contains("test $Case ... FAILED") -or $lines -notmatch $Witness) {
            throw "The intended failure was not observed for $Name. Inspect $log"
        }
        "PINPIX_FAULT_REJECTED,$Name,$Case"
    } finally {
        [IO.File]::WriteAllBytes($file, $bytes)
    }
    cargo test --locked @target -- $Case --exact *> (Join-Path $stage "$Name-restored.log")
    if ($LASTEXITCODE -or (Get-Content -LiteralPath "$Name-restored.log" -Raw) -notmatch 'test result: ok\. 1 passed') {
        throw "Clean control failed for $Name in $stage"
    }
    "PINPIX_CONTROL_PASSED,$Name"
}

Push-Location -LiteralPath $stage
try {
    "Stage $stage"
    $case = 'record::clip::checks::spill_seek_and_independent_trims'
    Test-PinPixMutation 'shift-rect' 'src/canvas/paint.rs' 'Tool::Rect => rectangle(&mut img, a),' @'
Tool::Rect => {
    let mut shifted = a.clone();
    shifted.start.x += 1.;
    shifted.end.x += 1.;
    rectangle(&mut img, &shifted)
},
'@ 'canvas' 'reference_pixels' 'mismatched pixels'
    Test-PinPixMutation 'missing-frame' 'src/record/clip.rs' @'
pub fn finish(self) -> Clip {
        self.clip
    }
'@ 'pub fn finish(mut self) -> Clip { Arc::make_mut(&mut self.clip.blocks).pop(); self.clip }' 'lib' $case 'left: 5\s+right: 6'
    Test-PinPixMutation 'retained-handle' 'src/record/clip.rs' 'let file = Arc::new(tempfile::tempfile_in(dir)?);' @'
let file = Arc::new(tempfile::tempfile_in(dir)?);
        std::mem::forget(file.clone());
'@ 'lib' $case 'left: 1\s+right: 0'
    if ([IO.File]::ReadAllText($env:PINPIX_DATA_DIR) -ne 'unchanged') { throw 'Data root changed' }
} finally {
    Pop-Location
    foreach ($k in $previous.Keys) { [Environment]::SetEnvironmentVariable($k, $previous[$k]) }
}
