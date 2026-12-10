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

use std::io::{Read, Write};

use engine::Engine;
use errors::FatalError;

/// Reads every record from `input`, applies it, and writes the final accounts
/// to `output`.
///
/// Reports each rejected record on `rejections` and keeps reading.
/// Writes the accounts once the input has been read successfully.
pub fn run(
    input: impl Read,
    output: impl Write,
    mut rejections: impl Write,
) -> Result<(), FatalError> {
    let mut engine = Engine::default();
    for row in csv::records(input)? {
        let row = row?;
        match row.record {
            Ok(record) => {
                if let Err(rejection) = engine.apply(record) {
                    csv::report_rejection(&mut rejections, row.line, rejection)?;
                }
            }
            Err(malformed) => csv::report_rejection(&mut rejections, row.line, malformed)?,
        }
    }
    csv::write_accounts(engine.accounts(), output).map_err(FatalError::Write)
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
    fn accepts_whitespace_extra_fields_and_blank_lines() {
        let input = "\n \t \ntype, client, tx, amount, note\n\n   \ndeposit , 1 , 1 , 1.5 , first\ndispute, 1, 1\n";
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
    fn missing_header_is_fatal() {
        for input in ["", "\n \t \n"] {
            let (result, output, _) = run_on(input.as_bytes());
            assert!(matches!(result, Err(FatalError::MissingHeader)));
            assert!(output.is_empty());
        }
    }

    #[test]
    fn invalid_header_is_fatal() {
        let headers: &[&[u8]] = &[
            b"kind,client,tx,amount\n",
            b"type,client,tx\n",
            b"deposit,1,1,1.0\n",
            b"type,client,tx,\xff\n",
        ];
        for &header in headers {
            let input = header.chain("type,client,tx,amount\ndeposit,1,1,1.0\n".as_bytes());
            let (result, output, rejections) = run_on(input);
            assert!(result.is_err(), "accepted {header:?}");
            assert!(output.is_empty());
            assert!(rejections.is_empty());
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
        let input = "type,client,tx,amount\ndeposit,1,1,1.0\nwithdrawal,1,2,5\n"
            .as_bytes()
            .chain(FailingReader);
        let (result, output, rejections) = run_on(input);
        assert!(matches!(result, Err(FatalError::Read(_))));
        assert!(output.is_empty());
        assert_eq!(rejections.len(), 1);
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
