use rust_decimal::Decimal;
use serde::Deserialize;
use std::collections::HashMap;

// NOTE:NormalizedTx/ValidatedTx naming chosen to make data flow state explicit at type level. As well,
// the pipeline will accept Iterator<Item = T> where T: Into<NormalizedTx>, allowing different sources (file, TCP, etc)
// to provide their own types that normalize to this format.
#[derive(Debug, Deserialize)]
pub struct NormalizedTx {
    #[serde(rename = "type")]
    pub tx_type: String,
    pub client: u16,
    pub tx: u32,
    pub amount: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TxId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxType {
    Deposit,
    Withdrawal,
    Dispute,
    Resolve,
    Chargeback,
}

#[derive(Debug, Clone)]
pub struct ValidatedTx {
    pub tx_type: TxType,
    pub client: ClientId,
    pub tx: TxId,
    pub amount: Option<Decimal>,
}

// NOTE: per the spec variants of TxState are a closed, such that creating a trait system with
// constrained generics doesn't make sense. Also, we do not have variants of Disputed (e.g.
// different types of disputes), which simplifies control flow and extensibility requirements thus
// minimizing need for polymorphism.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxState {
    Normal,
    Disputed,
    Resolved,
    ChargedBack,
}

#[derive(Debug, Clone)]
pub struct StoredTx {
    pub amount: Decimal,
    pub state: TxState,
}

// NOTE: Placing Account in the types module for now, may move it to account/account_engine later
// but full architecture within the concurrency framework and goals re: modularity is undecided
#[derive(Debug)]
pub struct Account {
    pub available: Decimal,
    pub held: Decimal,
    pub locked: bool,
    pub transactions: HashMap<TxId, StoredTx>,
}

impl Account {
    pub fn new() -> Self {
        Self {
            available: Decimal::ZERO,
            held: Decimal::ZERO,
            locked: false,
            transactions: HashMap::new(),
        }
    }

    pub fn total(&self) -> Decimal {
        self.available + self.held
    }
}
