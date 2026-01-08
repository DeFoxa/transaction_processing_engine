// For unit tests of internal logic, see src/types.rs and src/pipeline.rs.
// These tests run the binary as a black box: CSV in -> stdout out.

use indoc::indoc;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::str::FromStr;
use tempfile::NamedTempFile;

const BIN: &str = env!("CARGO_BIN_EXE_transaction_processing_engine");

#[derive(Debug, PartialEq)]
struct Account {
    available: String,
    held: String,
    total: String,
    locked: bool,
}

fn run(csv: &str) -> HashMap<u16, Account> {
    let mut tmp = NamedTempFile::new().unwrap();
    tmp.write_all(csv.as_bytes()).unwrap();
    run_from_path(tmp.path())
}

fn run_from_path(path: &Path) -> HashMap<u16, Account> {
    let out = Command::new(BIN)
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_csv(&String::from_utf8_lossy(&out.stdout))
}

fn parse_csv(csv: &str) -> HashMap<u16, Account> {
    csv.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<_> = line.split(',').collect();
            if f.len() < 5 {
                return None;
            }
            let id: u16 = f[0].trim().parse().ok()?;
            Some((
                id,
                Account {
                    available: normalize(f[1]),
                    held: normalize(f[2]),
                    total: normalize(f[3]),
                    locked: f[4].trim() == "true",
                },
            ))
        })
        .collect()
}

fn normalize(s: &str) -> String {
    Decimal::from_str(s.trim())
        .map(|d| {
            let n = d.normalize();
            if n.scale() == 0 {
                format!("{:.0}", n)
            } else {
                n.to_string()
            }
        })
        .unwrap_or_else(|_| s.trim().to_string())
}

#[test]
fn empty_input() {
    let out = run("type,client,tx,amount\n");
    assert!(out.is_empty());
}

#[test]
fn multiple_clients() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        deposit,2,2,200.0
        withdrawal,1,3,30.0
        deposit,3,4,50.0
    "});

    assert_eq!(out.len(), 3);
    assert_eq!(out[&1].available, "70");
    assert_eq!(out[&2].available, "200");
    assert_eq!(out[&3].available, "50");
}

#[test]
fn cross_client_dispute_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        deposit,2,2,200.0
        dispute,2,1,
    "});

    assert_eq!(out[&1].available, "100");
    assert_eq!(out[&1].held, "0");
    assert_eq!(out[&2].available, "200");
}

#[test]
fn cross_client_resolve_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        dispute,1,1,
        resolve,2,1,
    "});

    assert_eq!(out[&1].available, "0");
    assert_eq!(out[&1].held, "100");
    assert!(!out.contains_key(&2));
}

#[test]
fn cross_client_chargeback_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        dispute,1,1,
        chargeback,2,1,
    "});

    assert_eq!(out[&1].available, "0");
    assert_eq!(out[&1].held, "100");
    assert!(!out[&1].locked);
    assert!(!out.contains_key(&2));
}

// NOTE: see main.rs for client creation assumptions
#[test]
fn withdrawal_new_client_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount
        withdrawal,1,1,50.0
        deposit,1,2,100.0
    "});
    assert_eq!(out[&1].available, "100");
}

#[test]
fn extra_csv_columns_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount,extra1,extra2
        deposit,1,1,100.0,ignored,also_ignored
        withdrawal,1,2,30.0,x,y
        deposit,1,3,50.0,a,b
    "});
    assert_eq!(out[&1].available, "120");
}

#[test]
fn whitespace_handling() {
    let out = run(indoc! {"
        type,client,tx,amount
          deposit  ,1,1,  100.0
         withdrawal ,1,2, 25.0
    "});
    assert_eq!(out[&1].available, "75");
}

#[test]
fn multi_transaction_scenario() {
    let out = run(indoc! {"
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
    "});

    assert_eq!(out[&1].available, "850");
    assert!(!out[&1].locked);

    assert_eq!(out[&2].available, "900");
    assert!(out[&2].locked);

    assert_eq!(out[&3].available, "300");
    assert!(!out[&3].locked);
}

#[test]
fn invalid_types_ignored() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.0
        invalid_type,1,2,50.0
        ,1,3,50.0
        UNKNOWN,1,4,50.0
        deposit,1,5,25.0
    "});
    assert_eq!(out[&1].available, "125");
}

#[test]
fn decimal_precision() {
    let out = run(indoc! {"
        type,client,tx,amount
        deposit,1,1,100.1234
        withdrawal,1,2,50.0001
    "});
    assert_eq!(out[&1].available, "50.1233");
}

#[test]
fn test_against_input_csv() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let input = root.join("data/test_input.csv");
    let expected_file = root.join("data/test_expected_output.csv");

    assert!(input.exists(), "missing: {}", input.display());
    assert!(
        expected_file.exists(),
        "missing: {}",
        expected_file.display()
    );

    let actual = run_from_path(&input);
    let expected = parse_csv(&std::fs::read_to_string(&expected_file).unwrap());

    assert_eq!(actual.len(), expected.len(), "client count mismatch");

    for (id, exp) in &expected {
        let out = actual
            .get(id)
            .unwrap_or_else(|| panic!("missing client {}", id));
        assert_eq!(out, exp, "client {} mismatch", id);
    }
}
