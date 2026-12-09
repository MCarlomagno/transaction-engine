//! A toy payments engine. It reads payment records from CSV, applies them to
//! one account per client, and writes the final accounts as CSV.
//!
//! The behavior is described in the `spec/` folder.

#![forbid(unsafe_code)]

mod amount;
mod engine;
mod record;

use std::fmt;
use std::io::{self, Read, Write};

use csv::{ReaderBuilder, StringRecord, Trim};
use thiserror::Error;

use engine::Engine;
use record::Record;

/// The fields the header row must start with.
const HEADER: [&str; 4] = ["type", "client", "tx", "amount"];

/// An error that stops the run before any account is reported.
#[derive(Debug, Error)]
pub enum FatalError {
    #[error("failed to read the input: {0}")]
    Read(#[source] csv::Error),
    #[error("the input has no header row")]
    MissingHeader,
    #[error("the header row must start with {}", HEADER.join(","))]
    WrongHeader,
    #[error("failed to write the output: {0}")]
    Write(#[source] io::Error),
}

/// Reads every record from `input`, applies it, and writes the final accounts
/// to `output`.
///
/// Each rejected record is reported as one line on `rejections`, and
/// processing continues. On a [`FatalError`], nothing is written to `output`.
pub fn run(
    input: impl Read,
    mut output: impl Write,
    mut rejections: impl Write,
) -> Result<(), FatalError> {
    let mut reader = ReaderBuilder::new()
        // The header is checked below: only its first four fields matter.
        .has_headers(false)
        // A dispute action can have three fields, and any row can have more than four.
        .flexible(true)
        .trim(Trim::All)
        .from_reader(input);

    let mut engine = Engine::default();
    let mut header_checked = false;
    let mut row = StringRecord::new();

    loop {
        // The csv crate can report a line too early after a blank line or a
        // Windows line ending, so messages say "near line".
        let line = reader.position().line();
        match reader.read_record(&mut row) {
            Ok(true) => {}
            Ok(false) => break,
            Err(err) if err.is_io_error() => return Err(FatalError::Read(err)),
            Err(err) => {
                report(&mut rejections, line, err)?;
                continue;
            }
        }

        if is_blank(&row) {
            continue;
        }
        if !header_checked {
            check_header(&row)?;
            header_checked = true;
            continue;
        }

        match Record::from_row(&row) {
            Ok(record) => {
                if let Err(rejection) = engine.apply(record) {
                    report(&mut rejections, line, rejection)?;
                }
            }
            Err(malformed) => report(&mut rejections, line, malformed)?,
        }
    }

    if !header_checked {
        return Err(FatalError::MissingHeader);
    }
    write_accounts(&engine, &mut output).map_err(FatalError::Write)
}

/// A line with only whitespace arrives as one empty field. The csv crate skips
/// lines that are completely empty.
fn is_blank(row: &StringRecord) -> bool {
    row.len() == 1 && row[0].is_empty()
}

fn check_header(row: &StringRecord) -> Result<(), FatalError> {
    if row.iter().take(HEADER.len()).eq(HEADER) {
        Ok(())
    } else {
        Err(FatalError::WrongHeader)
    }
}

fn report(
    rejections: &mut impl Write,
    line: u64,
    reason: impl fmt::Display,
) -> Result<(), FatalError> {
    writeln!(rejections, "rejected record near line {line}: {reason}").map_err(FatalError::Write)
}

fn write_accounts(engine: &Engine, output: &mut impl Write) -> io::Result<()> {
    writeln!(output, "client,available,held,total,locked")?;
    for (client, account) in engine.accounts() {
        let (available, held, total) = (account.available(), account.held(), account.total());
        writeln!(
            output,
            "{client},{available},{held},{total},{}",
            account.locked()
        )?;
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Runs the engine on `input` and returns the result, standard output and
    /// the rejection lines.
    fn run_on(input: impl Read) -> (Result<(), FatalError>, String, Vec<String>) {
        let mut output = Vec::new();
        let mut rejections = Vec::new();
        let result = run(input, &mut output, &mut rejections);
        let output = String::from_utf8(output).unwrap();
        let rejections = String::from_utf8(rejections)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        (result, output, rejections)
    }

    #[test]
    fn writes_one_sorted_row_per_account() {
        let input = "type,client,tx,amount\ndeposit,2,1,2.5\ndeposit,1,2,1\nwithdrawal,2,3,0.5\n";
        let (result, output, rejections) = run_on(input.as_bytes());
        assert!(result.is_ok());
        let expected = "client,available,held,total,locked\n1,1.0000,0.0000,1.0000,false\n2,2.0000,0.0000,2.0000,false\n";
        assert_eq!(output, expected);
        assert!(rejections.is_empty());
    }

    #[test]
    fn accepts_whitespace_extra_fields_and_blank_lines() {
        let input =
            "type, client, tx, amount, note\n\n   \ndeposit , 1 , 1 , 1.5 , first\ndispute, 1, 1\n";
        let (result, output, rejections) = run_on(input.as_bytes());
        assert!(result.is_ok());
        assert_eq!(
            output,
            "client,available,held,total,locked\n1,0.0000,1.5000,1.5000,false\n"
        );
        assert!(rejections.is_empty(), "{rejections:?}");
    }

    #[test]
    fn reports_rejected_records_and_continues() {
        let input = "type,client,tx,amount\nwithdrawal,1,1,5\ntransfer,1,2,5\ndeposit,1,3,5\n";
        let (result, output, rejections) = run_on(input.as_bytes());
        assert!(result.is_ok());
        assert_eq!(
            output,
            "client,available,held,total,locked\n1,5.0000,0.0000,5.0000,false\n"
        );
        assert_eq!(
            rejections,
            [
                "rejected record near line 2: insufficient available funds",
                "rejected record near line 3: unknown record type `transfer`",
            ]
        );
    }

    #[test]
    fn reports_an_unreadable_row_and_continues() {
        let input = b"type,client,tx,amount\ndeposit,1,\xff,5\ndeposit,1,2,5\n";
        let (result, output, rejections) = run_on(&input[..]);
        assert!(result.is_ok());
        assert_eq!(
            output,
            "client,available,held,total,locked\n1,5.0000,0.0000,5.0000,false\n"
        );
        assert_eq!(rejections.len(), 1);
        assert!(rejections[0].contains("invalid utf-8"), "{rejections:?}");
    }

    #[test]
    fn header_only_gives_header_only() {
        let (result, output, _) = run_on("type,client,tx,amount\n".as_bytes());
        assert!(result.is_ok());
        assert_eq!(output, "client,available,held,total,locked\n");
    }

    #[test]
    fn empty_input_is_fatal() {
        let (result, output, _) = run_on("".as_bytes());
        assert!(matches!(result, Err(FatalError::MissingHeader)));
        assert!(output.is_empty());
    }

    #[test]
    fn wrong_header_is_fatal() {
        for header in ["kind,client,tx,amount", "type,client,tx", "deposit,1,1,1.0"] {
            let input = format!("{header}\ndeposit,1,1,1.0\n");
            let (result, output, _) = run_on(input.as_bytes());
            assert!(matches!(result, Err(FatalError::WrongHeader)), "{header}");
            assert!(output.is_empty());
        }
    }

    #[test]
    fn read_error_is_fatal() {
        struct FailingReader;
        impl Read for FailingReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("disk failure"))
            }
        }
        let input = "type,client,tx,amount\ndeposit,1,1,1.0\n"
            .as_bytes()
            .chain(FailingReader);
        let (result, output, _) = run_on(input);
        assert!(matches!(result, Err(FatalError::Read(_))));
        assert!(output.is_empty());
    }

    /// A record type, a small number, a decimal, or arbitrary text.
    fn any_field() -> impl Strategy<Value = String> {
        let types = vec!["deposit", "withdrawal", "dispute", "resolve", "chargeback"];
        prop_oneof![
            prop::sample::select(types).prop_map(str::to_owned),
            (0..4_u32).prop_map(|number| number.to_string()),
            "[0-9]{1,3}(\\.[0-9]{1,5})?",
            any::<String>(),
        ]
    }

    fn any_row() -> impl Strategy<Value = String> {
        prop::collection::vec(any_field(), 0..6).prop_map(|fields| fields.join(","))
    }

    /// Reads an output amount, which has exactly four decimal places, as ten-thousandths.
    fn units(text: &str) -> i128 {
        let (whole, fraction) = text.split_once('.').expect("a decimal point");
        assert_eq!(fraction.len(), 4, "{text}");
        format!("{whole}{fraction}").parse().unwrap()
    }

    proptest! {
        /// After a valid header, any rows give a successful run and a well-formed output.
        #[test]
        fn any_rows_give_well_formed_output(rows in prop::collection::vec(any_row(), 0..40)) {
            let input = format!("type,client,tx,amount\n{}\n", rows.join("\n"));
            let (result, output, _) = run_on(input.as_bytes());
            prop_assert!(result.is_ok());

            let mut lines = output.lines();
            prop_assert_eq!(lines.next(), Some("client,available,held,total,locked"));
            let mut previous_client = None;
            for line in lines {
                let fields: Vec<&str> = line.split(',').collect();
                prop_assert_eq!(fields.len(), 5, "{}", line);
                let client: u16 = fields[0].parse().unwrap();
                prop_assert!(previous_client < Some(client), "clients out of order: {}", line);
                previous_client = Some(client);

                let (available, held, total) = (units(fields[1]), units(fields[2]), units(fields[3]));
                prop_assert!(held >= 0, "{}", line);
                prop_assert_eq!(available + held, total, "{}", line);
                prop_assert!(fields[4] == "true" || fields[4] == "false", "{}", line);
            }
        }
    }
}
