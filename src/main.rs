mod app;
mod cg;
mod cli;
mod controller;
mod ddc;
mod edid;
mod events;
mod ffi;
mod media_keys;
mod settings;
mod ui;
mod virtual_display;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("-psn_")).collect();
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
