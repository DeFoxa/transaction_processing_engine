#![allow(warnings)]
mod account;
mod cli;
mod ingest;
mod output;
mod pipeline;
mod types;

use account::{AccountActor, ProcessTx};
use actix::prelude::*;
use clap::Parser;
use ingest::FileSource;
use std::collections::HashMap;
use types::ClientId;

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
}
