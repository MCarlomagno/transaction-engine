//! A toy payments engine. It reads payment records from CSV, applies them to
//! one account per client, and writes the final accounts as CSV.
//!
//! The behavior is described in the `spec/` folder.

#![forbid(unsafe_code)]

mod account;
mod amount;
mod csv;
mod engine;
pub mod errors;
mod record;

use std::fmt;
use std::io::{Read, Write};

use csv::Csv;
use engine::Engine;
use errors::FatalError;

/// Reads every record from `input`, applies it, and writes the final accounts
/// to `output`.
///
/// Reports each rejected record on `rejections` and keeps reading.
/// Writes the accounts once the input has been read successfully.
/// A write failure can leave a prefix of the account table in `output`.
pub fn run(
    input: impl Read,
    output: impl Write,
    mut rejections: impl Write,
) -> Result<(), FatalError> {
    let mut engine = Engine::default();
    for row in Csv::records(input)? {
        let row = row?;
        match row.record {
            Ok(record) => {
                if let Err(rejection) = engine.apply(record) {
                    report_rejection(&mut rejections, row.line, rejection)?;
                }
            }
            Err(malformed) => report_rejection(&mut rejections, row.line, malformed)?,
        }
    }
    Csv::write_accounts(engine.accounts(), output).map_err(FatalError::Write)
}

fn report_rejection(
    rejections: &mut impl Write,
    line: u64,
    reason: impl fmt::Display,
) -> Result<(), FatalError> {
    writeln!(rejections, "rejected record near line {line}: {reason}").map_err(FatalError::Write)
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read};

    use proptest::prelude::*;

    use super::run;
    use crate::errors::FatalError;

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
    fn reports_rejected_records_and_continues() {
        let input = concat!(
            "type,client,tx,amount\n",
            "withdrawal,1,1,5\n",
            "transfer,1,2,5\n",
            "\"odd\nname\",1,2,5\n",
            "deposit,1,2,\"bad\r\namount\"\n",
            "deposit,1,3,5\n",
        );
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
                "rejected record near line 4: unknown record type `odd\\nname`",
                "rejected record near line 6: invalid amount `bad\\r\\namount`",
            ]
        );
    }

    #[test]
    fn read_error_is_fatal() {
        struct FailingReader;
        impl Read for FailingReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("disk failure"))
            }
        }
        let input = "type,client,tx,amount\ndeposit,1,1,1.0\nwithdrawal,1,2,5\n"
            .as_bytes()
            .chain(FailingReader);
        let (result, output, rejections) = run_on(input);
        assert!(matches!(result, Err(FatalError::Read(_))));
        assert!(output.is_empty());
        assert_eq!(rejections.len(), 1);
    }

    #[test]
    fn write_errors_are_fatal() {
        let input = "type,client,tx,amount\nwithdrawal,1,1,5\ndeposit,1,2,5\n";
        let header = b"client,available,held,total,locked\n";
        let mut partial = vec![0; header.len()];
        let result = run(input.as_bytes(), partial.as_mut_slice(), io::sink());
        assert!(matches!(result, Err(FatalError::Write(_))));
        assert_eq!(partial, header);

        let mut output = Vec::new();
        let result = run(input.as_bytes(), &mut output, &mut [][..]);
        assert!(matches!(result, Err(FatalError::Write(_))));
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
