#![allow(warnings)]
use account::{AccountActor, ProcessTx, State};
use actix::prelude::*;
use clap::Parser;
use futures::future::join_all;
use ingest::FileSource;
use output::CsvOutput;
use std::collections::HashMap;
use types::ClientId;

mod account;
mod cli;
mod ingest;
mod output;
mod pipeline;
mod types;

#[actix_rt::main]
async fn main() {
    let cli = cli::Cli::parse();
    let paths = cli.resolve().unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });

    let mut registry: HashMap<ClientId, Addr<AccountActor>> = HashMap::new();

    let txs = paths
        .iter()
        .filter_map(|p| FileSource::open(p).ok())
        .flatten()
        .filter_map(pipeline::validate);

    for tx in txs {
        let addr = registry
            .entry(tx.client)
            .or_insert_with(|| AccountActor::new(tx.client).start());
        addr.do_send(ProcessTx(tx));
    }

    let mut out = CsvOutput::stdout();

    let futures: Vec<_> = registry.values().map(|addr| addr.send(State)).collect();
    let states = join_all(futures).await;

    for state in states.into_iter().flatten() {
        let _ = out.write(&state);
    }

    let _ = out.flush();
}
