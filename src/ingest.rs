use csv::Trim;
use std::fs::File;
use std::path::Path;

use crate::types::NormalizedTx;

pub struct FileSource {
    reader: csv::Reader<File>,
}

impl FileSource {
    pub fn open<P: AsRef<Path>>(path: P) -> csv::Result<Self> {
        let reader = csv::ReaderBuilder::new()
            .trim(Trim::All)
            .flexible(true)
            .from_path(path)?;
        Ok(Self { reader })
    }
}

impl Iterator for FileSource {
    type Item = NormalizedTx;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.reader.deserialize().next()? {
                Ok(tx) => return Some(tx),
                Err(_) => continue,
            }
        }
    }
}
