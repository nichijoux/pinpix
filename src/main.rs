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
        eprintln!("PinPix: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
fn run() -> anyhow::Result<()> {
    match pinpix::update::apply::parse_args(env::args_os()) {
        pinpix::update::Action::Apply { pid, target } => {
            return pinpix::update::apply::run_apply(pid, &target);
        }
        pinpix::update::Action::Cleanup { staged, backup } => {
            pinpix::update::apply::spawn_cleanup(staged, backup);
        }
        pinpix::update::Action::None => {}
    }
    let Some(mut instance) = Instance::acquire(production_path(), Launch::current())? else {
        return Ok(());
    };
    let paths = Paths::discover()?;
    diagnostics::init(&paths.logs())?;
    let result = run_primary(&mut instance, paths);
    if let Err(error) = &result {
        log::error!("application stopped with error: {error}");
    }
    diagnostics::finish();
    result
}
fn run_primary(instance: &mut Instance, paths: Paths) -> anyhow::Result<()> {
    log::info!("starting {} {}", pinpix::VERSION, env::consts::ARCH);
    if let Some(reason) = paths.fallback_reason {
        log::warn!("using roaming data directory, installation data unavailable: {reason:?}")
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
    let (ready, started) = std::sync::mpsc::sync_channel(1);
    desktop::application().run(move |cx| {
        cx.on_app_quit(move |_| {
            stop();
            async {}
        })
        .detach();
        let result = desktop::start_with_jobs(cx, paths, settings, launches, true, active);
        let failed = result.is_err();
        let _ = ready.send(result);
        if failed {
            cx.quit();
        }
    });
    instance.stop_accepting();
    jobs.close();
    jobs.wait();
    started
        .try_recv()
        .map_err(|_| anyhow::anyhow!("native host did not start"))??;
    log::info!("application stopped");
    Ok(())
}
