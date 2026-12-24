//! `passcloud`: passwords made from one master password.

mod args;
mod clipboard;
mod commands;
mod master;
mod tui;

use std::process::ExitCode;

use clap::Parser;

/// Problems are told to the user as one sentence.
type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    match commands::run(args::Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
