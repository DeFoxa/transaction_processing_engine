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

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn raw(ty: &str, amt: Option<&str>) -> NormalizedTx {
        NormalizedTx {
            tx_type: ty.to_string(),
            client: 1,
            tx: 1,
            amount: amt.map(String::from),
        }
    }

    #[test]
    fn tx_type_parsing() {
        let cases = [
            ("deposit", Some(TxType::Deposit)),
            ("DEPOSIT", Some(TxType::Deposit)),
            ("Withdrawal", Some(TxType::Withdrawal)),
            ("dispute", Some(TxType::Dispute)),
            ("resolve", Some(TxType::Resolve)),
            ("chargeback", Some(TxType::Chargeback)),
            ("invalid", None),
            ("", None),
        ];
        for (ty, expected) in cases {
            let result = validate(raw(ty, Some("100")));
            assert_eq!(result.map(|v| v.tx_type), expected, "type: {ty}");
        }
    }

    #[test]
    fn amount_handling() {
        // (tx_type, amount_str, should_pass, expected_amt)
        let pass_cases = [
            ("deposit", "123.45", Some(dec!(123.45))),
            ("deposit", "100.123456", Some(dec!(100.1234))), // truncated
            ("dispute", "", None),                           // no amount needed
        ];
        for (ty, amt, exp_amt) in pass_cases {
            let input = if amt.is_empty() { None } else { Some(amt) };
            let v = validate(raw(ty, input)).expect(&format!("{ty} should pass"));
            assert_eq!(v.amt, exp_amt, "{ty}");
        }

        let fail_cases = [
            ("deposit", Some("0")),   // zero
            ("deposit", Some("-50")), // negative
            ("deposit", None),        // missing
            ("withdrawal", None),     // missing
            ("deposit", Some("abc")), // invalid
        ];
        for (ty, amt) in fail_cases {
            assert!(validate(raw(ty, amt)).is_none(), "{ty} {amt:?} should fail");
        }
    }
}
