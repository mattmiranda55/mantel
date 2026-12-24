//! mantel: an always-on dashboard. `cli` has the commands and `modules` what it can show.

#![forbid(unsafe_code)]

mod cli;
mod config;
mod dashboard;
#[allow(dead_code)]
mod hours;
mod layouts;
mod modules;
mod service;
mod stats;
mod update;

fn main() {
    if let Err(e) = cli::main(rune::extra_args()) {
        fail(&e);
    }
}

fn fail(message: &str) -> ! {
    eprintln!("mantel: {message}");
    std::process::exit(2);
}
