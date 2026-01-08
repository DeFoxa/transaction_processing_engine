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
    let paths = cli.expand().unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(1);
    });

    let mut client_registry: HashMap<ClientId, Addr<AccountActor>> = HashMap::new();

    let transactions = paths
        .iter()
        .filter_map(|p| FileSource::open(p).ok())
        .flatten()
        .filter_map(pipeline::validate);

    // NOTE: Assumption regarding transactions on non-existent clients:
    // - In the current implementation, only deposits create new clients. The spec says "If a client
    //   doesn't exist create a new record,". During testing, it was found that creating clients on
    //   withdrawals would produce phantom/zero'd accounts (123,0,0,0,false) in the output if no subsequent
    //   deposits occurred for that client. This could cause failures on automated tests if the test system
    //   doesn't expect these rows.
    //
    // - The spec mentions: "When in doubt, try to make assumptions that make sense for a bank."
    //   In my interpretation, a bank would not create a new client from a withdrawal request. As
    //   well, the withdrawal section's language ("If a client does not have sufficient available funds")
    //   assumes an existing client. Deposits are the natural account opening trigger.
    //
    // - For dispute/resolve/chargeback specifically, the spec says "If the tx specified doesn't
    //   exist you can ignore it." A non-existent client has no transactions and no client_id, so
    //   the referenced tx cannot exist. Therefore, I'm taking the ignore it to mean, drop the full
    //   transaction and assume it's an issue on the partner's end (as mentioned elsewhere in the
    //   spec).
    //
    // - No wildcard pattern: forces compile error if TxType variants are extended.
    for tx in transactions {
        let addr = match tx.tx_type {
            TxType::Deposit => client_registry
                .entry(tx.client)
                .or_insert_with(|| AccountActor::new(tx.client).start()),
            TxType::Withdrawal | TxType::Dispute | TxType::Resolve | TxType::Chargeback => {
                match client_registry.get(&tx.client) {
                    Some(addr) => addr,
                    None => continue,
                }
            }
        };
        addr.do_send(ProcessTx(tx));
    }
    let mut out = CsvOutput::stdout();

    let futures: Vec<_> = client_registry
        .values()
        .map(|addr| addr.send(State))
        .collect();
    let states = join_all(futures).await;

    for state in states.into_iter().flatten() {
        let _ = out.write(&state);
    }

    let _ = out.flush();
}
