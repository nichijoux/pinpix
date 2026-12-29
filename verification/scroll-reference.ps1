#requires -Version 7.2
# Rebuild just the 1660413 stitcher in a disposable tree. No UI or capture.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
$base = '1660413859a4368da5fbfd13ae7eb2ddc1cdbdba'
$work = (New-Item -ItemType Directory -Path (Join-Path $root ('target\scroll-' + [guid]::NewGuid().ToString('N')))).FullName
$archive = Join-Path $work 'source.tar'
git -C $root archive -o $archive $base go.mod go.sum internal/stitch
if ($LASTEXITCODE) { throw 'Need baseline 1660413' }
tar -xf $archive -C $work
if ($LASTEXITCODE) { throw 'Could not unpack reference' }
Set-Location -LiteralPath $work
$env:GOENV = $env:GOWORK = $env:GOPROXY = 'off'
$env:GOCACHE = Join-Path $root 'target\comparison-go-build'
$env:TMP = $env:TEMP = (New-Item -ItemType Directory -Path (Join-Path $work 'tmp')).FullName
[IO.File]::WriteAllText((Join-Path $work 'fixture.go'),@'
package main

import (
    "fmt"
    "hash/crc32"
    "image"
    "image/color"
    "pinpix/internal/stitch"
)

func pixel(x,y uint32, noise bool) color.RGBA {
    if !noise { return color.RGBA{uint8(x),uint8(3*y),uint8(x*y),255} }
    n := (400*y+x)*0x3aa31429
    n = (n^(n>>13))*0x79d6c325
    return color.RGBA{uint8(n),uint8(n>>8),uint8(n>>21),255}
}

func main() {
    fmt.Println("texture,direction,offset,appended,auto_cropped,dx_or_dy,width,height,crc32")
    for _,noise:=range []bool{false,true} {
        for _,axis:=range []stitch.Direction{stitch.Vertical,stitch.Horizontal} {
            s:=stitch.New(axis,true)
            for i,offset:=range []int{0,60,120,120,120,120,120,120,120,120,120,120,120,120,90} {
                frame:=image.NewRGBA(image.Rect(0,0,200,160))
                for y:=range 160 {
                    for x:=range 200 {
                        xx,yy:=x,y
                        if axis==stitch.Horizontal {xx+=offset} else {yy+=offset}
                        frame.SetRGBA(x,y,pixel(uint32(xx),uint32(yy),noise))
                    }
                }
                r:=s.AddFrame(frame)
                result:=s.Result()
                for y:=range r.TotalH {
                    for x:=range r.TotalW {
                        if result.RGBAAt(x,y)!=pixel(uint32(x),uint32(y),noise) {panic("pixel mismatch")}
                    }
                }
                if i<=3 || offset==90 {
                    name,dir:="pattern","vertical"
                    if noise {name="noise"}
                    if axis==stitch.Horizontal {dir="horizontal"}
                    fmt.Printf("%s,%s,%d,%t,%t,%d,%d,%d,%08x\n",name,dir,offset,r.Appended,r.AutoCropped,r.DeltaPx,r.TotalW,r.TotalH,crc32.ChecksumIEEE(result.Pix))
                }
            }
        }
    }
}
'@)
go run -buildvcs=false fixture.go
if ($LASTEXITCODE) { throw 'Reference scroll verification failed' }
