mod app;
mod cg;
mod cli;
mod controller;
mod ddc;
mod edid;
mod events;
mod ffi;
mod live;
mod media_keys;
mod settings;
mod ui;
mod updates;
#[cfg(feature = "verify-ui")]
mod verify;
mod virtual_display;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("-psn_")).collect();
    #[cfg(feature = "verify-ui")]
    if args.first().is_some_and(|arg| arg == "--verify-ui") {
        if let Err(error) = verify::run(&args[1..]) {
            eprintln!("Verification failed: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    if args == ["--verify-live"] {
        live::run();
        return;
    }
    if args == [media_keys::CHECK_ARGUMENT] {
        std::process::exit(if ffi::accessibility_trusted(false) { media_keys::GRANTED } else { media_keys::DENIED });
    }
    if args.is_empty() {
        app::run();
        return;
    }
    if let Err(err) = cli::run(&args) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}
