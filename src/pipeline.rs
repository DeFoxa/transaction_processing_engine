use rust_decimal::Decimal;
use std::str::FromStr;

use crate::types::{ClientId, NormalizedTx, TxId, TxType, ValidatedTx};

const DECIMAL_PLACES: u32 = 4;

// NOTE: writing as a pure function right now. May change this later
// TODO: consider Result as alternative output - needs more consideration relative to spec
pub fn validate(tx: NormalizedTx) -> Option<ValidatedTx> {
    let tx_type = match tx.tx_type.to_lowercase().as_str() {
        "deposit" => TxType::Deposit,
        "withdrawal" => TxType::Withdrawal,
        "dispute" => TxType::Dispute,
        "resolve" => TxType::Resolve,
        "chargeback" => TxType::Chargeback,
        _ => return None,
    };

    let amt = match tx_type {
        TxType::Deposit | TxType::Withdrawal => {
            let raw = tx.amount.as_ref()?;
            let mut amt = Decimal::from_str(raw).ok()?;
            if amt <= Decimal::ZERO {
                return None;
            }
            amt = amt.trunc_with_scale(DECIMAL_PLACES);
            Some(amt)
        }
        _ => None,
    };

    Some(ValidatedTx {
        tx_type,
        client: ClientId(tx.client),
        tx: TxId(tx.tx),
        amt,
    })
}
