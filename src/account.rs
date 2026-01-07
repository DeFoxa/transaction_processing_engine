use actix::prelude::*;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::types::{Account, ClientId, TxType, ValidatedTx};

pub struct AccountActor {
    pub client: ClientId,
    pub engine: Account,
}

impl AccountActor {
    pub fn new(client: ClientId) -> Self {
        Self {
            client,
            engine: Account::new(),
        }
    }
}

impl Actor for AccountActor {
    type Context = Context<Self>;
}

#[derive(Message)]
#[rtype(result = "()")]
pub struct ProcessTx(pub ValidatedTx);

impl Handler<ProcessTx> for AccountActor {
    type Result = ();

    fn handle(&mut self, msg: ProcessTx, _ctx: &mut Self::Context) -> Self::Result {
        let tx = msg.0;
        match tx.tx_type {
            TxType::Deposit => {
                if let Some(amt) = tx.amt {
                    self.engine.deposit(tx.tx, amt);
                }
            }
            TxType::Withdrawal => {
                if let Some(amt) = tx.amt {
                    self.engine.withdraw(tx.tx, amt);
                }
            }
            TxType::Dispute => self.engine.dispute(tx.tx),
            TxType::Resolve => self.engine.resolve(tx.tx),
            TxType::Chargeback => self.engine.chargeback(tx.tx),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AccountState {
    pub client: u16,
    pub available: Decimal,
    pub held: Decimal,
    pub total: Decimal,
    pub locked: bool,
}

#[derive(Message)]
#[rtype(result = "AccountState")]
pub struct State;

impl Handler<State> for AccountActor {
    type Result = AccountState;

    fn handle(&mut self, _msg: State, _ctx: &mut Self::Context) -> Self::Result {
        AccountState {
            client: self.client.0,
            available: self.engine.available,
            held: self.engine.held,
            total: self.engine.total(),
            locked: self.engine.locked,
        }
    }
}
