//! Synoptique (fili-doctor): the window. `fili-doctor` (core/) starts this program when it is called without a command.

mod bridge;
mod context;
mod ctl;
mod gui;
mod i18n;
mod logs;
mod theme;
mod window;

use fili_ui as _;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_none_or(|a| a != "ctl") {
        gui::run();
    }
    match ctl::client(&args[1..]) {
        Ok(answer) => println!("{answer}"),
        Err(e) => {
            eprintln!("fili-doctor ctl: {e}");
            std::process::exit(1);
        }
    }
}
