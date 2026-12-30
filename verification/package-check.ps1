#requires -Version 7.2
# Checks payloads without starting a setup, uninstalling, changing HKCU, or
# running the application. Deletion is modelled using an in-memory file set.
[CmdletBinding()]
param(
    [string]$PackageDirectory = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist'),
    [string]$SevenZip = '7z.exe'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = (Resolve-Path -LiteralPath $PackageDirectory).Path
$extractor = (Get-Command -CommandType Application $SevenZip).Source
$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$version = [regex]::Match($manifest,'(?m)^version = "(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)"').Groups[1].Value
if (!$version) { throw 'Missing package version' }
$work = (New-Item -ItemType Directory -Path (Join-Path $root ('target\payload-' + [guid]::NewGuid().ToString('N')))).FullName
$files = @('PinPix.exe')
foreach ($arch in 'amd64','arm64') {
    $files += "PinPix-$version-windows-$arch-portable.exe"
    $files += "pinpix-setup-$version-$arch.exe"
}
$digests = @{}
foreach ($line in (Get-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt'))) {
    if ($line -cnotmatch '^([0-9a-f]{64})  ([^/\\]+)$') { throw 'Malformed SHA256SUMS.txt' }
    $hash = $Matches[1]
    $name = $Matches[2]
    if ($name -cnotin $files -or $digests.ContainsKey($name)) { throw "Unexpected entry $name" }
    $path = Join-Path $out $name
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $hash) { throw "Checksum mismatch $name" }
    $info = (Get-Item -LiteralPath $path).VersionInfo
    if ($info.ProductName -cne 'PinPix' -or $info.ProductVersion -ne $version -or $info.FileVersion -ne $version) {
        throw "Mismatched PE resources in $name"
    }
    $digests[$name] = $hash
}
if ($digests.Count -ne $files.Count -or $digests['PinPix.exe'] -ne $digests["PinPix-$version-windows-amd64-portable.exe"]) {
    throw 'Missing payload or inconsistent x64 alias'
}
function Test-PinPixExecutable {
    param([string]$Path,[string]$Machine)
    $pe = [Reflection.PortableExecutable.PEReader]::new([IO.File]::OpenRead($Path))
    try {
        $head = $pe.PEHeaders.PEHeader
        if ($pe.PEHeaders.CoffHeader.Machine.ToString() -ne $Machine -or $head.Subsystem.ToString() -ne 'WindowsGui' -or
            $head.Magic.ToString() -ne 'PE32Plus' -or $head.DelayImportTableDirectory.Size) { throw "Wrong PE $Path" }
        $rsrc = $pe.GetSectionData($head.ResourceTableDirectory.RelativeVirtualAddress)
        $r = $rsrc.GetReader()
        $r.Offset = 12
        $types = @{}
        $count = $r.ReadUInt16() + $r.ReadUInt16()
        for ($i = 0; $i -lt $count; $i++) {
            $id = $r.ReadUInt32()
            $dir = $rsrc.GetReader()
            $dir.Offset = ($r.ReadUInt32() -band 0x7fffffff) + 12
            $types["$id"] = $dir.ReadUInt16() + $dir.ReadUInt16()
        }
        if ($types['3'] -ne 9 -or $types['14'] -ne 1 -or $types['16'] -ne 1 -or $types['24'] -ne 1) {
            throw 'Expected 9 icon sizes, group, version and manifest'
        }
        $table = $head.ImportTableDirectory
        $reader = $pe.GetSectionData($table.RelativeVirtualAddress).GetReader(0,$table.Size)
        $imports = while ($reader.RemainingBytes -ge 20) {
            $reader.Offset += 12
            $rva = $reader.ReadInt32()
            $reader.Offset += 4
            if (!$rva) { break }
            $s = $pe.GetSectionData($rva).GetReader()
            $dll = ''
            while ($c = $s.ReadByte()) { $dll += [char]$c }
            if ($dll -notmatch '^[\w.-]+\.dll$' -or $dll -match 'vcruntime|msvcp|go_runtime|mygo|pinpix|webview|onnxruntime|ffmpeg') {
                throw "Unexpected runtime dependency $dll"
            }
            if ($dll -notlike 'api-ms-win-*' -and !(Test-Path -LiteralPath (Join-Path $env:SystemRoot "System32\$dll") -PathType Leaf)) {
                throw "Not a system DLL on this verification host $dll"
            }
            $dll.ToLowerInvariant()
        }
        foreach ($dll in 'user32.dll','d3d11.dll','dxgi.dll','gdi32.dll') {
            if ($dll -notin $imports) { throw "Missing native import $dll" }
        }
        "PE $Machine GUI 9 icons $version imports=" + (($imports | Sort-Object -Unique) -join ',')
    } finally { $pe.Dispose() }
}

foreach ($arch in 'amd64','arm64') {
    $app = "PinPix-$version-windows-$arch-portable.exe"
    $setup = Join-Path $out "pinpix-setup-$version-$arch.exe"
    Test-PinPixExecutable (Join-Path $out $app) $arch
    $to = Join-Path $work $arch
    $listed = & $extractor l -ba $setup
    if ($LASTEXITCODE -or !($listed -match '\sUninstall\.exe$') -or !($listed -match 'LangDLL\.dll$')) {
        throw 'NSIS uninstaller or language plugin missing'
    }
    $extra = $listed | Where-Object { $_ -notmatch '\s(\$PLUGINSDIR\\[\w.-]+|PinPix\.exe|Uninstall\.exe|\[NSIS\]\.nsi)$' }
    if ($extra) { throw "Unexpected content $extra" }
    & $extractor e -y "-o$to" $setup 'PinPix.exe' | Out-Null
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath (Join-Path $to 'PinPix.exe')).Hash -ne $digests[$app]) {
        throw "Unexpected NSIS payload for $arch"
    }
    "NSIS $arch matches $app"
}

$nsi = Get-Content (Join-Path $root 'installer/pinpix.nsi') -Encoding utf8 -Raw
$language = Get-Content (Join-Path $root 'installer/i18n.nsh') -Encoding utf8 -Raw
foreach ($token in 'RequestExecutionLevel user','InstallDir "$LOCALAPPDATA\Programs\PinPix"',
                     'Uninstall\app.pinpix.capture','InstallDirRegKey HKCU','"InstallLocation"',
                     'MUI_LANGUAGE "English"','MUI_LANGUAGE "SimpChinese"','IfSilent close',
                     'CreateShortCut "$SMPROGRAMS\PinPix.lnk"','CreateShortCut "$DESKTOP\PinPix.lnk"') {
    if (!$nsi.Contains($token)) { throw "Installer contract missing $token" }
}
foreach ($token in 'WriteRegStr HKCU "Software\PinPix" "InstallerLanguageID"',
                     'WriteRegStr HKCU "Software\PinPix" "InstallerLocale" "zh-CN"',
                     'WriteRegStr HKCU "Software\PinPix" "InstallerLocale" "en"','MUI_UNGETLANGUAGE') {
    if (!$language.Contains($token)) { throw "Language contract missing $token" }
}
if ($nsi -match '(?im)^\s*(RMDir\s+/|Delete\s+/|Delete\s+".*[*?]|Delete\s+.*\\data\\)') {
    throw 'Unbounded deletion in NSIS'
}
$sentinel = @('data\settings.json','data\ocr\model.onnx','data\captures\sample.png','other.txt')
$tree = @($sentinel) + @('PinPix.exe','Uninstall.exe')
$uninstall = [regex]::Match($nsi,'(?ms)^Section "Uninstall".*?^SectionEnd').Value
foreach ($m in [regex]::Matches($uninstall,'(?im)^\s*Delete\s+"\$INSTDIR\\([^"]+)"')) {
    $leaf = $m.Groups[1].Value
    if ($leaf -notin 'PinPix.exe','Uninstall.exe') { throw "Unexpected deletion $leaf" }
    $tree = @($tree | Where-Object { $_ -ine $leaf })
}
if (Compare-Object $sentinel $tree) { throw 'Uninstall model failed' }
'PINPIX_PACKAGE_CHECK_OK'
