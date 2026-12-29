#requires -Version 7.2
# Optional, offline comparison. Run in a new pwsh process. The two programs
# are independent serializers in disposable source copies. Neither starts UI.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'stage.ps1')
$root = Split-Path -Parent $PSScriptRoot
$rust = New-PinPixStage -Purpose build
$workspace = (New-Item -ItemType Directory -Path (Join-Path $root ('target\exchange-' + [guid]::NewGuid().ToString('N').Substring(0,10)))).FullName
$old = (New-Item -ItemType Directory -Path (Join-Path $workspace 'old')).FullName
$archive = Join-Path $workspace 'old.tar'
git -C $root archive -o $archive 1660413859a4368da5fbfd13ae7eb2ddc1cdbdba
if ($LASTEXITCODE) { throw 'Missing 1660413' }
tar -xf $archive -C $old
if ($LASTEXITCODE) { throw 'Cannot unpack 1660413' }
$env:GOENV = $env:GOWORK = $env:GOPROXY = 'off'
$env:GOPATH = go env GOPATH
$env:GOMODCACHE = go env GOMODCACHE
$env:GOCACHE = Join-Path $root 'target\comparison-go-build'
if (!$env:CARGO_HOME) { $env:CARGO_HOME = Join-Path $HOME '.cargo' }
if (!$env:RUSTUP_HOME) { $env:RUSTUP_HOME = Join-Path $HOME '.rustup' }
$env:CARGO_TARGET_DIR = Join-Path $root 'target\comparison-rust-build'
$env:XDG_RUNTIME_DIR = '.'
foreach ($k in 'PINPIX_DATA_DIR','APPDATA','LOCALAPPDATA','USERPROFILE','HOME','TEMP','TMP') {
    [Environment]::SetEnvironmentVariable($k,(New-Item -ItemType Directory -Path (Join-Path $workspace $k)).FullName)
}
$env:PINPIX_COMPARISON_ROOT = $workspace
$goCode = @'
package main

import (
    "os"
    "path/filepath"
    "pinpix/internal/app"
)

func main() {
    root,err:=os.Getwd()
    if err!=nil || root!=os.Getenv("PINPIX_COMPARISON_ROOT") || len(os.Args)!=3 { panic("bad working directory") }
    for _,name:=range os.Args[1:] {
        if filepath.Base(name)!=name || filepath.Ext(name)!=".json" { panic("bad fixture name") }
    }
    s:=app.LoadSettings(os.Args[1])
    if s.SyncPath!="" && s.SyncPath!=filepath.Join(root,"mirror") && s.SyncPath!=filepath.Join(root,"file.json") { panic("unexpected mirror") }
    if err:=app.SaveSettings(os.Args[2],s);err!=nil {panic(err)}
}
'@
[IO.File]::WriteAllText((Join-Path $old 'codec.go'),$goCode)
$goExe = Join-Path $workspace 'go-settings.exe'
Set-Location -LiteralPath $old
go build -p=2 -buildvcs=false -o $goExe codec.go
if ($LASTEXITCODE) { throw 'Reference serializer build failed' }

$rustCode = @'
use pinpix::settings::Settings;
use std::{env,fs,path::PathBuf};
use serde_json::Value;

fn main() {
    let cwd = env::current_dir().unwrap();
    assert_eq!(cwd,PathBuf::from(env::var_os("PINPIX_COMPARISON_ROOT").unwrap()));
    let args:Vec<PathBuf> = env::args_os().skip(1).map(Into::into).collect();
    assert!(args.iter().all(|p| p.components().count()==1 && p.extension().is_some_and(|s|s=="json")));
    if args.len() == 2 {
        let paths = pinpix::storage::Paths::discover().unwrap();
        assert_eq!(paths.root,cwd.join("PINPIX_DATA_DIR"));
        let mut s = Settings::load(&args[0],paths.captures(),Some(&cwd.join("USERPROFILE")));
        assert!(s.sync_path.is_empty() || [cwd.join("mirror"),cwd.join("file.json")].contains(&PathBuf::from(&s.sync_path)));
        s.save(&args[1]).unwrap();
        return;
    }
    assert_eq!(args.len(),6);
    let objects: Vec<Value>=args.iter().map(|p|serde_json::from_slice(&fs::read(p).unwrap()).unwrap()).collect();
    let schema = objects[0].as_object().unwrap();
    assert_eq!(schema.len(),22);
    assert_eq!(schema["hotkeys"].as_object().unwrap().len(),7);
    assert!(schema["ai_profiles"].as_array().unwrap().iter().any(|p| {
        p["id"]==schema["active_ai_profile_id"] &&
        ["base_url","model","api_key"].iter().all(|k|p[*k]==schema["ai"][*k])
    }));
    for (i,item) in objects.iter().enumerate() {
        assert!(item==&objects[0],"different settings at {:?}",args[i]);
    }
}
'@
$examples = (New-Item -ItemType Directory -Path (Join-Path $rust 'examples')).FullName
[IO.File]::WriteAllText((Join-Path $examples 'settings_peer.rs'),$rustCode)
Set-Location -LiteralPath $rust
cargo build --offline --locked -j 3 --example settings_peer
if ($LASTEXITCODE) { throw 'Rust serializer build failed' }
$rustExe = Join-Path $env:CARGO_TARGET_DIR 'debug\examples\settings_peer.exe'
Set-Location -LiteralPath $workspace
$legacy = Get-Content (Join-Path $root 'testdata/behavior/legacy-settings.json') -Raw | ConvertFrom-Json
$legacy.save_dir = Join-Path $workspace '测试 captures'
$legacy.sync_path = Join-Path $workspace 'mirror'
$cases = [ordered]@{
    defaults = '{}'
    legacy = ($legacy | ConvertTo-Json -Depth 10 -Compress)
    mixed = (@{theme='light';language='en-US';save_dir=(Join-Path $env:USERPROFILE 'Pictures\PinPix');
        hotkeys=@{capture='F12';pin_clipboard='';scroll='Alt+S';restore_pin='Ctrl+3'};
        ai_profiles=@(@{id='first';name='演示';model='a'},@{id='second';name='演示';model='b';base_url='http://127.0.0.1:1/v1'});
        active_ai_profile_id='second';target_lang='English';watermark_text='PinPix <&>🚀';sync_path=(Join-Path $workspace 'file.json')
    } | ConvertTo-Json -Depth 10 -Compress)
    bounds = '{"record_fps":30,"jpeg_quality":100,"delay_seconds":15,"ocr_engine":"future","default_format":"pdf","corner_radius":0,"shadow_size":0}'
    invalid = '{"record_fps":4,"jpeg_quality":101,"delay_seconds":16,"default_format":"  ","language":"system","hotkeys":{"capture":"","scroll":"F9"}}'
    sparse = '{"THEME":"dark","AI_PROFILES":[null,{"ID":"v","NAME":"","MODEL":"q","API_KEY":null}],"ACTIVE_AI_PROFILE_ID":"v","new_field":null}'
    corrupt = '{"watermark_text":"test", "hotkeys":'
}
function Invoke-SettingsCodec {
    param([string]$Codec,[string]$Source,[string]$Target,[string]$Sync)
    & $Codec $Source $Target
    if ($LASTEXITCODE) { throw "Could not serialize $Target" }
    if ($Sync -and (Get-FileHash -LiteralPath $Sync).Hash -ne (Get-FileHash -LiteralPath $Target).Hash) {
        throw "Different local and sync files for $Target"
    }
}
foreach ($name in $cases.Keys) {
    [IO.File]::WriteAllText((Join-Path $workspace 'source.json'),$cases[$name])
    $sync = switch ($name) {
        'legacy' { Join-Path $workspace 'mirror\pinpix-settings.json' }
        'mixed' { Join-Path $workspace 'file.json' }
        default { '' }
    }
    Invoke-SettingsCodec $goExe source.json g.json $sync
    Invoke-SettingsCodec $rustExe g.json gr.json $sync
    Invoke-SettingsCodec $goExe gr.json grg.json $sync
    Invoke-SettingsCodec $rustExe source.json r.json $sync
    Invoke-SettingsCodec $goExe r.json rg.json $sync
    Invoke-SettingsCodec $rustExe rg.json rgr.json $sync
    & $rustExe g.json gr.json grg.json r.json rg.json rgr.json
    if ($LASTEXITCODE) { throw "Round trip mismatch in $name" }
    "PINPIX_SETTINGS_OK,$name,Go-Rust-Go,Rust-Go-Rust"
}
