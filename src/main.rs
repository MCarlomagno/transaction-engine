//! Usage: `transactions-engine transactions.csv > accounts.csv`

#![forbid(unsafe_code)]

use std::env;
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("usage: transactions-engine <transactions.csv>");
        return ExitCode::FAILURE;
    };
    let path = PathBuf::from(path);

    // The csv reader buffers its input, so the file needs no BufReader.
    let input = match File::open(&path) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("error: cannot open {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let output = BufWriter::new(io::stdout().lock());

    match transactions_engine::run(input, output, io::stderr().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
