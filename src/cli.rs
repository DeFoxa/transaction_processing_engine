use clap::Parser;
use std::path::PathBuf;

// NOTE: Clap is overkill for the actual requirements of our current implemenation (just a Vec<PathBuf>), but it provides:
// - Automatic --help/-h with formatted usage and examples
// - Proper error messages for missing/invalid arguments
// - Derive macro reduces boilerplate in main.rs vs manual arg parsing
//
// If the CLI were extended (e.g., --verbose, --output, filtering options), clap would
// scale naturally without rewriting argument handling logic.

#[derive(Parser, Debug)]
#[command(name = "transaction_processing_engine")]
#[command(version)]
#[command(about = "Toy payments engine that processes transactions from CSV input")]
#[command(after_help = "EXAMPLES:
    transaction_processing_engine transactions.csv > accounts.csv
    transaction_processing_engine batch1.csv batch2.csv > accounts.csv
    transaction_processing_engine ./data/ > accounts.csv

NOTES:
    - Directories are expanded to all .csv files, sorted alphabetically
    - Output is written to stdout; redirect to file as needed")]
pub struct Cli {
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
}

impl Cli {
    pub fn expand(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();

        // NOTE: Added logic for multi-csv, directory based cli input, the sort is alphabetical by
        // file name. For guaranteed ordering during ingestion the file names should be zero padded.
        // e.g. transactions_01.csv, transactions_02.csv, etc.
        for p in &self.inputs {
            if p.is_dir() {
                let mut multi_csv: Vec<PathBuf> = std::fs::read_dir(p)?
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .map(|x| x.eq_ignore_ascii_case("csv"))
                            .unwrap_or(false)
                    })
                    .collect();
                multi_csv.sort();
                out.extend(multi_csv);
            } else {
                out.push(p.clone());
            }
        }

        Ok(out)
    }
}
