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
    pub amt: Option<Decimal>,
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

    pub fn deposit(&mut self, tx: TxId, amt: Decimal) {
        if self.transactions.contains_key(&tx) {
            return;
        }
        self.available += amt;
        self.transactions.insert(
            tx,
            StoredTx {
                amount: amt,
                state: TxState::Normal,
            },
        );
    }

    // NOTE: withdrawals not stored - only deposits can be disputed, and spec guarantees
    // globally unique tx IDs so no need for cross-type duplicate detection
    pub fn withdraw(&mut self, amt: Decimal) {
        if self.locked || self.available < amt {
            return;
        }
        self.available -= amt;
    }

    // NOTE: get_mut needed because StoredTx.state changes through dispute lifecycle,
    // even though amount is conceptually immutable. Alternative would be separate maps
    // for amounts vs states, but single lookup is simpler here.
    pub fn dispute(&mut self, tx: TxId) {
        if self.locked {
            return;
        }
        if let Some(stored) = self.transactions.get_mut(&tx) {
            if stored.state != TxState::Normal {
                return;
            }
            self.available -= stored.amount;
            self.held += stored.amount;
            stored.state = TxState::Disputed;
        }
    }

    pub fn resolve(&mut self, tx: TxId) {
        if let Some(stored) = self.transactions.get_mut(&tx) {
            if stored.state != TxState::Disputed {
                return;
            }
            self.held -= stored.amount;
            self.available += stored.amount;
            stored.state = TxState::Resolved;
        }
    }

    pub fn chargeback(&mut self, tx: TxId) {
        if let Some(stored) = self.transactions.get_mut(&tx) {
            if stored.state != TxState::Disputed {
                return;
            }
            self.held -= stored.amount;
            stored.state = TxState::ChargedBack;
            self.locked = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn funded(amt: i64) -> Account {
        let mut acc = Account::new();
        acc.deposit(TxId(1), Decimal::from(amt));
        acc
    }

    // edge cases

    #[test]
    fn dispute_after_partial_withdraw() {
        // NOTE: negative available after dispute on partially withdrawn deposit. This is an
        // assumption made, which should be represented in documentation
        let mut acc = funded(100);

        acc.withdraw(dec!(60));
        acc.dispute(TxId(1));

        assert_eq!(acc.available, dec!(-60));
        assert_eq!(acc.held, dec!(100));
    }

    #[test]
    fn locked_allows_deposit() {
        // NOTE: Also an assumption that should be noted in documentation. Assumption: deposits are
        // allowed to locked accounts.
        // TODO: re-read and reconsider this later
        let mut acc = funded(100);
        acc.dispute(TxId(1));
        acc.chargeback(TxId(1));
        acc.deposit(TxId(2), dec!(50));

        assert_eq!(acc.available, dec!(50));
        assert!(acc.locked);
    }

    #[test]
    fn locked_blocks_withdraw() {
        let mut acc = funded(100);
        acc.dispute(TxId(1));
        acc.chargeback(TxId(1));
        acc.deposit(TxId(2), dec!(50));
        acc.withdraw(dec!(25));

        assert_eq!(acc.available, dec!(50)); //unchanged
    }

    #[test]
    fn locked_blocks_dispute() {
        let mut acc = Account::new();

        acc.deposit(TxId(1), dec!(100));
        acc.deposit(TxId(2), dec!(50));
        acc.dispute(TxId(1));
        acc.chargeback(TxId(1));
        acc.dispute(TxId(2)); // should be ignored

        assert_eq!(acc.held, dec!(0)); // tx2 not held
    }

    #[test]
    fn duplicate_tx_ignored() {
        let mut acc = Account::new();

        acc.deposit(TxId(1), dec!(100));
        acc.deposit(TxId(1), dec!(999));

        assert_eq!(acc.available, dec!(100));
    }

    // NOTE: state transitions

    #[test]
    fn state_transitions() {
        let cases = [
            (TxState::Normal, "dispute", Some(TxState::Disputed)),
            (TxState::Disputed, "resolve", Some(TxState::Resolved)),
            (TxState::Disputed, "chargeback", Some(TxState::ChargedBack)),
            (TxState::Normal, "resolve", None),      // ignored
            (TxState::Normal, "chargeback", None),   // ignored
            (TxState::Resolved, "dispute", None),    // terminal
            (TxState::ChargedBack, "dispute", None), // terminal
        ];

        for (initial, action, expected) in cases {
            let mut acc = Account::new();
            acc.deposit(TxId(1), dec!(100));
            acc.transactions.get_mut(&TxId(1)).unwrap().state = initial;
            if initial == TxState::Disputed {
                acc.available = dec!(0);
                acc.held = dec!(100);
            }

            match action {
                "dispute" => acc.dispute(TxId(1)),
                "resolve" => acc.resolve(TxId(1)),
                "chargeback" => acc.chargeback(TxId(1)),
                _ => panic!(),
            }

            let new_state = acc.transactions[&TxId(1)].state;
            match expected {
                Some(exp) => assert_eq!(new_state, exp, "{initial:?} + {action}"),
                None => assert_eq!(
                    new_state, initial,
                    "{initial:?} + {action} should be ignored"
                ),
            }
        }
    }
}
