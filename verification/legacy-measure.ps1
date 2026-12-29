#requires -Version 7.2
# Optional cross-language measurements only. Run in a new pwsh process.
# The Rust app, test suite, benchmarks and packages do not invoke this file.
[CmdletBinding()]
param([switch]$Video,[switch]$Benchmarks)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$base = '1660413859a4368da5fbfd13ae7eb2ddc1cdbdba'
$work = (New-Item -ItemType Directory -Path (Join-Path $root ('target\reference-' + [guid]::NewGuid().ToString('N').Substring(0,10)))).FullName
$archive = Join-Path $work 'source.tar'
git -C $root archive -o $archive $base
if ($LASTEXITCODE) { throw "Missing baseline $base" }
tar -xf $archive -C $work
if ($LASTEXITCODE) { throw 'Could not extract reference tree' }
$env:GOENV = $env:GOWORK = $env:GOPROXY = 'off'
$env:GOPATH = go env GOPATH
$env:GOMODCACHE = go env GOMODCACHE
$env:GOCACHE = Join-Path $root 'target\comparison-go-build'
$env:XDG_RUNTIME_DIR = '.'
$env:MYGO_GENERATE = ''
$env:MYGO_GPU = ''
foreach ($k in 'USERPROFILE','HOME','APPDATA','LOCALAPPDATA','PINPIX_DATA_DIR','TEMP','TMP') {
    $path = Join-Path $work "isolated\$k"
    [void][IO.Directory]::CreateDirectory($path)
    [Environment]::SetEnvironmentVariable($k,$path)
}
Set-Location -LiteralPath $work
$src = @'
package main
import (
    "fmt"
    "hash/crc32"
    "image"
    "image/color"
    "math/rand/v2"
    "os"
    "path/filepath"
    "time"
    "pinpix/internal/winapi"
)
func main() {
    if len(os.Args)==1 {
        for _,f:=range []struct{w,h int; name string; seed byte; crc uint32}{
            {1920,1080,"noise",1,0x859229b4},
            {1280,5520,"page",42,0xe36a838a},
        }{
            b:=make([]byte,4*f.w*f.h)
            _,_=rand.NewChaCha8([32]byte{f.seed}).Read(b)
            for j:=3;j<len(b);j+=4{b[j]=255}
            if crc32.ChecksumIEEE(b)!=f.crc{panic("fixture CRC mismatch")}
            if err:=os.WriteFile(f.name+".rgba",b,0600);err!=nil{panic(err)}
        }
        return
    }
    var img *image.RGBA
    file,err:=filepath.Abs("motion.mp4")
    if err!=nil {panic(err)}
    start:=time.Now()
    err=winapi.EncodeMP4Frames(file,720,15,func(i int)(*image.RGBA,error){
        if i==0{
            img=image.NewRGBA(image.Rect(0,0,1920,1080))
            for y:=0;y<1080;y++{
                for x:=0;x<1920;x++{
                    img.SetRGBA(x,y,color.RGBA{byte(x/16),byte(y/8),160,255})
                }
            }
        }
        for bit:=0;bit<12;bit++{
            var c byte
            if (i|2048)&(1<<bit)!=0{c=255}
            for y:=0;y<32;y++{
                for x:=bit*32;x<(bit+1)*32;x++{img.SetRGBA(x,y,color.RGBA{c,c,c,255})}
            }
        }
        return img,nil
    })
    if err!=nil{panic(err)}
    elapsed:=time.Since(start)
    fi,err:=os.Stat(file)
    if err!=nil{panic(err)}
    fmt.Printf("%d,%d\n",elapsed.Milliseconds(),fi.Size())
    if err:=os.Remove(file);err!=nil{panic(err)}
}
'@
[IO.File]::WriteAllText((Join-Path $work 'reference.go'),$src)
go build -p=4 -buildvcs=false -o reference.exe reference.go
if ($LASTEXITCODE) { throw 'Build of the comparison helper failed' }
& .\reference.exe
if ($LASTEXITCODE) { throw 'Failed to create benchmark fixtures' }
"PINPIX_BENCH_DATA=$work"
if ($Video) {
    foreach ($round in 1..5) {
        $output = Join-Path $work "elapsed-$round.txt"
        $process = Start-Process -FilePath (Join-Path $work 'reference.exe') -ArgumentList 'video' -WindowStyle Hidden -PassThru -RedirectStandardOutput $output
        $peak = 0L
        while (!$process.WaitForExit(10)) {
            $process.Refresh()
            if (!$process.HasExited) { $peak = [Math]::Max($peak,$process.PrivateMemorySize64) }
        }
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw 'Go reference encoder failed' }
        $values = (Get-Content -LiteralPath $output -Raw).Trim()
        "GO_MF,$round,$values,$peak"
        $process.Dispose()
    }
}
if ($Benchmarks) {
    go test -p=1 -run '^$' -count=5 -bench . -benchmem -timeout=12m ./internal/app ./internal/canvas ./internal/record ./internal/stitch ./internal/winapi
    if ($LASTEXITCODE) { throw 'Baseline benchmarks failed' }
}
