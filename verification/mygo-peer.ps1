# Optional migration check only. No Go binary or source is used by the product.
$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$probe = Join-Path $workspace 'target\mygo-peer'
$entry = Join-Path $probe 'peer.exe'
New-Item -ItemType Directory -Path $probe -Force | Out-Null
Push-Location -LiteralPath $workspace
try {
    git archive -o "$probe\module.tar" e90ea57f87fa6526f4582095bc6b39a228070564 go.mod go.sum
    if ($LASTEXITCODE) { throw 'Missing legacy comparison commit' }
    tar -xf "$probe\module.tar" -C $probe
    if ($LASTEXITCODE) { throw 'Could not extract the module files' }
    # Only the linked MyGo instance API is exercised. No App.Run, installation,
    # settings, environment credential, shell or network access is required.
    $source = @'
package main
import (
    "fmt"
    "os"
    "time"
    "github.com/egoist/mygo"
)
func main() {
    if os.Getenv("XDG_RUNTIME_DIR") != "." { os.Exit(10) }
    mygo.App.SetName("PinPix")
    owner := mygo.App.RequestSingleInstanceLock()
    if os.Args[1]=="hold" {
        if !owner { os.Exit(11) }
        if _,err:=os.Stat("mygo--1-b43f66678846.sock");err!=nil{os.Exit(12)}
        fmt.Println("ready")
        quit:=make(chan struct{})
        go func() {
            var msg string
            fmt.Scanln(&msg)
            if msg=="done" { close(quit) }
        }()
        select { case <-quit: return; case <-time.After(20*time.Second):os.Exit(13) }
    }
    if owner { os.Exit(14) }
}
'@
    [IO.File]::WriteAllText((Join-Path $probe 'main.go'), $source, [Text.UTF8Encoding]::new($false))
    $env:GOENV = 'off'
    $env:GOWORK = 'off'
    $env:GOPROXY = 'off'
    $env:GOCACHE = Join-Path $workspace 'scratch\go-build'
    Push-Location -LiteralPath $probe
    try {
        go build -p=4 -buildvcs=false -o $entry -ldflags '-X github.com/egoist/mygo.packageIdentifier=app.pinpix.capture' .
        if ($LASTEXITCODE) { throw 'Compile the test peer with the pinned modules cached' }
    } finally { Pop-Location }
    $env:PINPIX_COMPARE_MYGO = '1'
    cargo test --workspace --locked --test instance_wire -- --nocapture
    if ($LASTEXITCODE) { throw 'Instance interoperability failed' }
} finally { Pop-Location }
