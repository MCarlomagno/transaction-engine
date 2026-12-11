//! Usage: `transactions-engine transactions.csv > accounts.csv`

#![forbid(unsafe_code)]

use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut stderr = io::stderr().lock();
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        let _ = writeln!(stderr, "usage: transactions-engine <transactions.csv>");
        return ExitCode::FAILURE;
    };
    let path = PathBuf::from(path);

    let input = match File::open(&path) {
        Ok(file) => file,
        Err(err) => {
            let _ = writeln!(stderr, "error: cannot open {path:?}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let output = BufWriter::new(io::stdout().lock());

    match transactions_engine::run(input, output, BufWriter::new(&mut stderr)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(stderr, "error: {err}");
            ExitCode::FAILURE
        }
    }
}
