mod cg;
mod cli;
mod ddc;
mod edid;
mod ffi;
mod settings;
mod virtual_display;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = cli::run(&args) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}
