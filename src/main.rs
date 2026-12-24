//! mantel: an always-on dashboard. `cli` has the commands and `modules` what it can show.

#![forbid(unsafe_code)]

mod cli;
mod config;
mod control;
mod dashboard;
mod graphics;
mod hours;
mod layouts;
mod mistakes;
mod modules;
mod night;
mod pages;
mod power;
mod service;
mod stats;
mod sun;
mod update;
mod words;

fn main() {
    if let Err(e) = cli::main(rune::extra_args()) {
        fail(&e);
    }
}

fn fail(message: &str) -> ! {
    eprintln!("mantel: {message}");
    std::process::exit(2);
}
