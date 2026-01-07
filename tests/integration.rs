// For unit tests of internal logic, see src/types.rs and src/pipeline.rs.
// NOTE: These tests run the binary as a black box, testing input (CSV) -> output (stdout).

use indoc::indoc;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::str::FromStr;
use tempfile::NamedTempFile;

fn run_engine(csv_input: &str) -> HashMap<u16, ClientState> {
    let mut input_file = NamedTempFile::new().expect("create temp file");
    input_file
        .write_all(csv_input.as_bytes())
        .expect("write csv");

    let output = Command::new(env!("CARGO_BIN_EXE_transaction_processing_engine"))
        .arg(input_file.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run binary");

    assert!(
        output.status.success(),
        "binary failed: {:?}",
        output.stderr
    );

    parse_output(&String::from_utf8_lossy(&output.stdout))
}

#[derive(Debug, PartialEq)]
struct ClientState {
    available: String,
    held: String,
    total: String,
    locked: bool,
}

fn normalize_decimal(s: &str) -> String {
    let s = s.trim();
    if let Ok(d) = Decimal::from_str(s) {
        let normalized = d.normalize();
        if normalized.scale() == 0 {
            format!("{:.0}", normalized)
        } else {
            normalized.to_string()
        }
    } else {
        s.to_string()
    }
}

fn parse_output(output: &str) -> HashMap<u16, ClientState> {
    let mut result = HashMap::new();
    for line in output.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() >= 5 {
            let client: u16 = fields[0].parse().expect("parse client id");
            result.insert(
                client,
                ClientState {
                    available: normalize_decimal(fields[1]),
                    held: normalize_decimal(fields[2]),
                    total: normalize_decimal(fields[3]),
                    locked: fields[4].trim() == "true",
                },
            );
        }
    }
    result
}

#[test]
fn empty_input() {
    let input = "type,client,tx,amount\n";
    let output = run_engine(input);
    assert!(output.is_empty());
}

#[test]
fn multiple_clients() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        deposit,2,2,200.0
        withdrawal,1,3,30.0
        deposit,3,4,50.0
    "};
    let output = run_engine(input);

    assert_eq!(output.len(), 3);
    assert_eq!(output[&1].available, "70");
    assert_eq!(output[&2].available, "200");
    assert_eq!(output[&3].available, "50");
}

#[test]
fn cross_client_dispute_ignored() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        deposit,2,2,200.0
        dispute,2,1,
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "100");
    assert_eq!(output[&1].held, "0");
    assert_eq!(output[&2].available, "200");
}

#[test]
fn cross_client_resolve_ignored() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        dispute,1,1,
        resolve,2,1,
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "0");
    assert_eq!(output[&1].held, "100");
    assert!(!output.contains_key(&2));
}

#[test]
fn cross_client_chargeback_ignored() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        dispute,1,1,
        chargeback,2,1,
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "0");
    assert_eq!(output[&1].held, "100");
    assert!(!output[&1].locked);
    assert!(!output.contains_key(&2));
}

// NOTE: see comment in main re: new client withdrawal assumptions
#[test]
fn withdrawal_new_client_ignored() {
    let input = indoc! {"
        type,client,tx,amount
        withdrawal,1,1,50.0
        deposit,1,2,100.0
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "100");
}

#[test]
fn extra_csv_columns_ignored() {
    let input = indoc! {"
        type,client,tx,amount,extra1,extra2
        deposit,1,1,100.0,ignored,also_ignored
        withdrawal,1,2,30.0,x,y
        deposit,1,3,50.0,a,b
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "120");
}

#[test]
fn whitespace_handling() {
    let input = indoc! {"
        type,client,tx,amount
          deposit  ,1,1,  100.0
         withdrawal ,1,2, 25.0
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "75");
}

#[test]
fn multi_transaction_scenario() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,1000.0
        deposit,2,2,500.0
        withdrawal,1,3,200.0
        deposit,1,4,50.0
        dispute,1,1,
        withdrawal,2,5,100.0
        resolve,1,1,
        deposit,3,6,300.0
        dispute,2,2,
        chargeback,2,2,
        deposit,2,7,1000.0
        withdrawal,2,8,50.0
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "850");
    assert!(!output[&1].locked);

    assert_eq!(output[&2].available, "900");
    assert!(output[&2].locked);

    assert_eq!(output[&3].available, "300");
    assert!(!output[&3].locked);
}

#[test]
fn invalid_types_ignored() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        invalid_type,1,2,50.0
        ,1,3,50.0
        UNKNOWN,1,4,50.0
        deposit,1,5,25.0
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "125");
}

#[test]
fn decimal_precision() {
    let input = indoc! {"
        type,client,tx,amount
        deposit,1,1,100.1234
        withdrawal,1,2,50.0001
    "};
    let output = run_engine(input);

    assert_eq!(output[&1].available, "50.1233");
}
