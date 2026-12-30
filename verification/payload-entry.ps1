#requires -Version 7.2
# Exercise only the two pre-UI paths of a locally built portable executable.
# Run package-check first. Never start the installer or a normal primary.
[CmdletBinding()]
param(
    [string]$PackageDirectory = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$pkg = (Resolve-Path -LiteralPath $PackageDirectory).Path
if (!$pkg.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { throw 'Expected a local workspace package' }
$version = [regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $root 'Cargo.toml')), '(?m)^version = "(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)"').Groups[1].Value
if (!$version) { throw 'Missing version' }
$arch = switch ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
    'X64' { 'amd64' }
    'Arm64' { 'arm64' }
    default { throw 'Requires x64 or ARM64 Windows' }
}
$portable = "PinPix-$version-windows-$arch-portable.exe"
$names = @($portable)
if ($arch -eq 'amd64') { $names += 'PinPix.exe' }
$sums = Get-Content -LiteralPath (Join-Path $pkg 'SHA256SUMS.txt')
$dir = (New-Item -ItemType Directory -Path (Join-Path $root ('target\entry-' + [guid]::NewGuid().ToString('N')))).FullName
$blocked = Join-Path $dir 'blocked'
[IO.File]::WriteAllText($blocked, 'keep')
$dirs = @{}
foreach ($k in 'HOME','USERPROFILE','LOCALAPPDATA','APPDATA','TEMP','TMP') {
    $dirs[$k] = (New-Item -ItemType Directory -Path (Join-Path $dir $k)).FullName
}
$sentinel = Join-Path $dirs.APPDATA 'PinPix\settings.json'
[void][IO.Directory]::CreateDirectory((Split-Path -Parent $sentinel))
[IO.File]::WriteAllText($sentinel, '{"language":"en"}')
function Start-PinPixEntry {
    param([string]$Exe)
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.UseShellExecute = $false
    $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $start.CreateNoWindow = $true
    $start.WorkingDirectory = $dir
    $start.ArgumentList.Add('--test-handoff')
    $start.ArgumentList.Add('中文 空格.png')
    $start.Environment.Clear()
    $start.Environment['SystemRoot'] = $env:SystemRoot
    $start.Environment['WINDIR'] = $env:SystemRoot
    $start.Environment['PATH'] = (Join-Path $env:SystemRoot 'System32')
    foreach ($key in $dirs.Keys) { $start.Environment[$key] = $dirs[$key] }
    $start.Environment['PINPIX_DATA_DIR'] = $blocked
    $start.Environment['XDG_RUNTIME_DIR'] = '.'
    return [Diagnostics.Process]::Start($start)
}
function Close-PinPixEntry {
    param([Diagnostics.Process]$Child)
    if (!$Child.HasExited) {
        $Child.Kill()
        if (!$Child.WaitForExit(5000)) { throw 'Test child did not exit' }
    }
    $Child.Dispose()
}

$cwd = [Environment]::CurrentDirectory
[Environment]::CurrentDirectory = $dir
try {
    $socket = 'mygo--1-b43f66678846.sock'
    $lockName = [IO.Path]::ChangeExtension($socket,'lock')
    foreach ($name in $names) {
        $path = Join-Path $dir $name
        Copy-Item -LiteralPath (Join-Path $pkg $name) -Destination $path
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        if ("$hash  $name" -cnotin $sums) { throw "Unexpected hash for $name" }
        $child = Start-PinPixEntry $path
        try {
            if (!$child.WaitForExit(15000) -or $child.ExitCode -ne 1) {
                throw "Unexpected result for invalid root $name"
            }
        } finally { Close-PinPixEntry $child }
        if (![IO.File]::Exists($lockName) -or [IO.File]::Exists($socket)) {
            throw 'Invalid root did not stop after releasing the instance'
        }
        $lock = [IO.File]::Open($lockName, 'Open', 'ReadWrite','ReadWrite')
        $server = [Net.Sockets.Socket]::new('Unix','Stream','Unspecified')
        try {
            $lock.Lock(0,1)
            $server.Bind([Net.Sockets.UnixDomainSocketEndPoint]::new($socket))
            $server.Listen(4)
            foreach ($round in 1..2) {
                $child = Start-PinPixEntry $path
                try {
                    if (!$server.Poll(15000000,[Net.Sockets.SelectMode]::SelectRead)) { throw 'No local handoff' }
                    $client = $server.Accept()
                    try {
                        $client.ReceiveTimeout = 4000
                        $buf = [byte[]]::new(16384)
                        $len = 0
                        do {
                            $n = $client.Receive($buf,$len,($buf.Length-$len),[Net.Sockets.SocketFlags]::None)
                            $len += $n
                            if ($len -eq $buf.Length) { throw 'Unexpected launch data length' }
                        } while ($n)
                        $packet = [Text.UTF8Encoding]::new($false,$true).GetString($buf,0,$len) | ConvertFrom-Json
                    } finally { $client.Dispose() }
                    if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Secondary did not exit normally' }
                    if ($packet.workingDir -ine $dir -or $packet.args.Count -ne 2 -or
                        $packet.args[0] -cne '--test-handoff' -or $packet.args[1] -cne '中文 空格.png') {
                        throw 'Unexpected launch arguments or working directory'
                    }
                } finally { Close-PinPixEntry $child }
            }
        } finally {
            $server.Dispose()
            $lock.Dispose()
        }
        if ([IO.File]::ReadAllText($blocked) -cne 'keep' -or [IO.File]::ReadAllText($sentinel) -cne '{"language":"en"}' -or
            [IO.Directory]::Exists((Join-Path $dir 'data'))) { throw 'Unexpected storage access' }
        "PINPIX_ENTRY_OK,$name,$hash,blocked-root,2 handoffs"
    }
} finally { [Environment]::CurrentDirectory = $cwd }
