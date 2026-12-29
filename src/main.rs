#![windows_subsystem = "windows"]

mod desktop;
use pinpix::{
    diagnostics,
    instance::{Instance, Launch, production_path},
    settings::Settings,
    storage::Paths,
};
use std::{env, process::ExitCode};
fn main() -> ExitCode {
    let result = run();
    if let Err(e) = result {
        log::error!("fatal initialization error: {}", e);
        eprintln!("PinPix: {e}");
        log::logger().flush();
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
fn run() -> anyhow::Result<()> {
    let Some(mut instance) = Instance::acquire(production_path(), Launch::current())? else {
        return Ok(());
    };
    let paths = Paths::discover()?;
    diagnostics::init(&paths.logs())?;
    log::info!("starting {} {}", pinpix::VERSION, env::consts::ARCH);
    if paths.fallback {
        log::warn!("using roaming data directory")
    }
    paths.initialize()?;
    let settings = Settings::load(
        &paths.settings(),
        paths.captures(),
        env::home_dir().as_deref(),
    );
    let launches = instance.launches.clone();
    let stop = instance.stop_signal();
    let jobs = pinpix::task::Jobs::default();
    let active = jobs.clone();
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            cx.on_app_quit(move |_| {
                stop();
                async {}
            })
            .detach();
            if let Err(error) =
                desktop::start_with_jobs(cx, paths, settings, launches, true, active)
            {
                log::error!("native host failed: {error}");
                cx.quit();
            }
        });
    instance.stop_accepting();
    jobs.close();
    jobs.wait();
    log::info!("application stopped");
    log::logger().flush();
    Ok(())
}
