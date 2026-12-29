//! Cargo passes the real compiler as argv[1]. Only workspace targets use this
//! wrapper. In particular the toolchain and dependency cache are unchanged.
use std::{env, process::Command};

fn main() {
    let mut args = env::args_os().skip(1);
    let mut compiler = Command::new(args.next().expect("rustc path"));
    let mut build_script = false;
    for arg in args {
        build_script |= arg == "build_script_build" || arg == "build.rs";
        compiler.arg(arg);
    }
    if !build_script {
        compiler.arg("-Cinstrument-coverage");
    }
    let status = compiler.status().expect("rustc");
    std::process::exit(status.code().unwrap_or(1));
}
