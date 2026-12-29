//! Compiled only as a separate measurement example in a disposable source tree.
#[path = "../src/desktop/mod.rs"]
mod desktop;

use pinpix::{
    diagnostics,
    instance::{Instance, Launch, production_path},
    settings::Settings,
    storage::Paths,
    task::Jobs,
};
use std::{env, io::Write, path::Path, time::Instant};
use windows::{
    Win32::System::StationsAndDesktops::*,
    core::{HSTRING, PCWSTR},
};

fn main() -> anyhow::Result<()> {
    let start = Instant::now();
    let cwd = env::current_dir()?;
    assert_eq!(cwd, Path::new(&env::var_os("PINPIX_MEASURE_DIR").unwrap()));
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
        "HOME",
        "TEMP",
        "TMP",
        "PINPIX_DATA_DIR",
    ] {
        assert_eq!(cwd.join(key), Path::new(&env::var_os(key).unwrap()));
    }
    assert_eq!(env::var("XDG_RUNTIME_DIR")?, ".");
    assert_eq!(production_path(), Path::new("mygo--1-b43f66678846.sock"));
    assert!(!cwd.join("APPDATA/PinPix").exists());
    unsafe {
        let desk = CreateDesktopW(
            &HSTRING::from(format!("PinPix-Ready-{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x1ff,
            None,
        )?;
        SetThreadDesktop(desk)?;
    }
    let mut instance =
        Instance::acquire(production_path(), Launch::current())?.expect("new instance");
    let paths = Paths::discover()?;
    assert_eq!(paths.root, cwd.join("PINPIX_DATA_DIR"));
    diagnostics::init(&paths.logs())?;
    paths.initialize()?;
    let settings = Settings::load(
        &paths.settings(),
        paths.captures(),
        Some(&cwd.join("USERPROFILE")),
    );
    assert!(!settings.auto_check_updates);
    let jobs = Jobs::default();
    let work = jobs.clone();
    let launches = instance.launches.clone();
    let stop = instance.stop_signal();
    let pre_platform = start.elapsed().as_nanos();
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            let platform = start.elapsed().as_nanos();
            cx.on_app_quit(move |_| {
                stop();
                async {}
            })
            .detach();
            desktop::start_with_jobs(cx, paths, settings, launches, false, work).unwrap();
            let desktop = start.elapsed().as_nanos();
            cx.spawn(async move |cx| {
                cx.update(|cx| {
                    assert!(cx.windows().is_empty());
                    println!(
                        "READY,{},{pre_platform},{platform},{desktop}",
                        start.elapsed().as_nanos()
                    );
                    std::io::stdout().flush().unwrap();
                    cx.quit();
                });
            })
            .detach();
        });
    instance.stop_accepting();
    jobs.close();
    jobs.wait();
    diagnostics::finish();
    Ok(())
}
