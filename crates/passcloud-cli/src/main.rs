//! `passcloud`: passwords made from one master password.

mod actions;
#[cfg(unix)]
mod agent;
mod args;
mod attach;
mod commands;
mod grants;
mod master;
mod mcp;
mod organize;
mod pass;
mod records;
mod refs;
mod sequence;
mod sync;
mod transfer;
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
