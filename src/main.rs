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

    // The csv reader buffers its input, so the file needs no BufReader.
    let input = match File::open(&path) {
        Ok(file) => file,
        Err(err) => {
            let _ = writeln!(stderr, "error: cannot open {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let output = BufWriter::new(io::stdout().lock());

    match transactions_engine::run(input, output, &mut stderr) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(stderr, "error: {err}");
            ExitCode::FAILURE
        }
    }
}
