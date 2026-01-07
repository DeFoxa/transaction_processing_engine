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

    // NOTE:
    // - Dispute/resolve/chargeback on non-existent client is ignored per spec:
    //   "If the tx specified doesn't exist you can ignore it." Non-existent client
    //   has no transactions, so referenced tx cannot exist.
    //
    // - Withdrawal on non-existent client is ambiguous. Spec says "If a client doesn't
    //   exist create a new record". I'm interpreting this literally: create the client,
    //   withdrawal fails (insufficient funds), client appears in output with zero balance.
    //   It was found in testing that this could cause output mismatches depending on whether
    //   the test system expects the failed transaction to be ignored entirely.
    //
    // - No wildcard pattern — forces compile error if TxType variants are extended.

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
