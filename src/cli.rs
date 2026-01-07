use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "payments")]
#[command(version, about = "Transaction processing engine")]
pub struct Cli {
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
}

impl Cli {
    // TODO: consider whether CLI should own more of the orchestration or just resolve paths
    pub fn resolve(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();

        for p in &self.inputs {
            if p.is_dir() {
                let mut csvs: Vec<PathBuf> = std::fs::read_dir(p)?
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("csv")).unwrap_or(false))
                    .collect();
                csvs.sort();
                out.extend(csvs);
            } else {
                out.push(p.clone());
            }
        }

        Ok(out)
    }
}
