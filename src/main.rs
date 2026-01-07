#![allow(warnings)]
use account::{AccountActor, ProcessTx, State};
use actix::prelude::*;
use clap::Parser;
use futures::future::join_all;
use ingest::FileSource;
use output::CsvOutput;
use std::collections::HashMap;
use types::{ClientId, TxType};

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

    // NOTE: transaction type match block is required to avoid cases where
    // dispute/resolve/chargeback is called on a non-existent client. Below logic ignores such
    // cases (this should match the spec as no account -> no_tx to reference, though t's not mentioned
    // explicitly).
    // No wildcard pattern is used because we want to throw a non-exhaustive compile error if
    // TxType is extended.
    for tx in txs {
        let addr = match tx.tx_type {
            TxType::Deposit | TxType::Withdrawal => registry
                .entry(tx.client)
                .or_insert_with(|| AccountActor::new(tx.client).start()),
            TxType::Dispute | TxType::Resolve | TxType::Chargeback => {
                match registry.get(&tx.client) {
                    Some(addr) => addr,
                    None => continue,
                }
            }
        };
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
