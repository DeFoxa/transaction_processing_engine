#![allow(warnings)]
mod account;
mod cli;
mod ingest;
mod output;
mod pipeline;
mod types;

use clap::Parser;

fn main() {
    let cli = cli::Cli::parse();
    let paths = cli.resolve().unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });

    // TODO: initialize pipeline (consider builder pattern)
    // TODO: process paths through pipeline
    // TODO: collect results and write to stdout

    for p in &paths {
        eprintln!("{}", p.display());
    }
}
