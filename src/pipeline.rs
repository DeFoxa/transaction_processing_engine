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

    fn raw_full(ty: &str, client: u16, tx: u32, amt: Option<&str>) -> NormalizedTx {
        NormalizedTx {
            tx_type: ty.to_string(),
            client,
            tx,
            amount: amt.map(String::from),
        }
    }

    // TYPE PARSING

    #[test]
    fn tx_type_case_insensitive() {
        let cases = [
            ("deposit", TxType::Deposit),
            ("DEPOSIT", TxType::Deposit),
            ("Deposit", TxType::Deposit),
            ("withdrawal", TxType::Withdrawal),
            ("WITHDRAWAL", TxType::Withdrawal),
            ("Withdrawal", TxType::Withdrawal),
            ("dispute", TxType::Dispute),
            ("DISPUTE", TxType::Dispute),
            ("resolve", TxType::Resolve),
            ("RESOLVE", TxType::Resolve),
            ("chargeback", TxType::Chargeback),
            ("CHARGEBACK", TxType::Chargeback),
        ];
        for (ty, expected) in cases {
            let result = validate(raw(ty, Some("100")));
            assert_eq!(result.map(|v| v.tx_type), Some(expected), "type: {ty}");
        }
    }

    #[test]
    fn invalid_type_rejected() {
        let cases = ["invalid", "", "UNKNOWN", "depositt", "withdrawall"];

        for ty in cases {
            assert!(
                validate(raw(ty, Some("100"))).is_none(),
                "type {ty} should be rejected"
            );
        }
    }

    // AMOUNT VALIDATION
    //
    #[test]
    fn valid_amounts() {
        let cases = [
            ("100", dec!(100)),
            ("100.0", dec!(100)),
            ("100.1234", dec!(100.1234)),
            ("0.0001", dec!(0.0001)),
            ("999999.9999", dec!(999999.9999)),
        ];
        for (amt, expected) in cases {
            let v = validate(raw("deposit", Some(amt))).expect(&format!("{amt} should pass"));
            assert_eq!(v.amt, Some(expected), "amount: {amt}");
        }
    }

    #[test]
    fn zero_amount_rejected() {
        let cases = ["0", "0.0", "0.0000", "0.00000"];
        for amt in cases {
            assert!(
                validate(raw("deposit", Some(amt))).is_none(),
                "zero {amt} should be rejected"
            );
        }
    }

    #[test]
    fn negative_amount_rejected() {
        let cases = ["-1", "-50.0", "-.5", "-0.0001"];
        for amt in cases {
            assert!(
                validate(raw("deposit", Some(amt))).is_none(),
                "negative {amt} should be rejected"
            );
        }
    }

    #[test]
    fn incorrect_amount_format_rejected() {
        let cases = ["abc", "12.34.56", "", "100,00", "1 00", "NaN", "inf"];
        for amt in cases {
            assert!(
                validate(raw("deposit", Some(amt))).is_none(),
                "malformed {amt} should be rejected"
            );
        }
    }

    #[test]
    fn missing_amount_for_deposit_withdrawal() {
        assert!(validate(raw("deposit", None)).is_none());
        assert!(validate(raw("withdrawal", None)).is_none());
    }
}
