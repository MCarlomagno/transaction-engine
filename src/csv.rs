use std::io::{self, Read, Write};
use std::iter;

use ::csv::{Reader, ReaderBuilder, StringRecord, Trim};

use crate::account::Account;
use crate::errors::{FatalError, Malformed};
use crate::record::{ClientId, Record};

pub(crate) struct Csv;

pub(crate) struct InputRow {
    pub(crate) line: u64,
    pub(crate) record: Result<Record, Malformed>,
}

impl Csv {
    pub(crate) const HEADER: [&str; 4] = ["type", "client", "tx", "amount"];

    /// Validates the header and yields each subsequent nonblank row in input order.
    pub(crate) fn records(
        input: impl Read,
    ) -> Result<impl Iterator<Item = Result<InputRow, FatalError>>, FatalError> {
        let mut reader = ReaderBuilder::new()
            .has_headers(false)
            // A dispute action can have three fields, and any row can have extra fields.
            .flexible(true)
            .trim(Trim::All)
            .from_reader(input);
        let mut row = StringRecord::new();
        Self::check_header(&mut reader, &mut row)?;

        Ok(iter::from_fn(move || {
            loop {
                // After blank lines or CRLF the CSV position can point before the row.
                let line = reader.position().line();
                let record = match reader.read_record(&mut row) {
                    Ok(false) => return None,
                    Ok(true) if Self::is_blank(&row) => continue,
                    Ok(true) => Record::from_fields(row.iter()),
                    Err(err) if err.is_io_error() => return Some(Err(FatalError::Read(err))),
                    Err(err) => Err(Malformed::UnreadableCsv(err.to_string())),
                };
                return Some(Ok(InputRow { line, record }));
            }
        }))
    }

    fn check_header(
        reader: &mut Reader<impl Read>,
        row: &mut StringRecord,
    ) -> Result<(), FatalError> {
        loop {
            if !reader.read_record(row).map_err(FatalError::Read)? {
                return Err(FatalError::MissingHeader);
            }
            if !Self::is_blank(row) {
                break;
            }
        }
        if row.iter().take(Self::HEADER.len()).eq(Self::HEADER) {
            Ok(())
        } else {
            Err(FatalError::WrongHeader)
        }
    }

    /// A whitespace-only line arrives as one trimmed, empty field.
    fn is_blank(row: &StringRecord) -> bool {
        row.len() == 1 && row.get(0) == Some("")
    }

    pub(crate) fn write_accounts<'a>(
        accounts: impl Iterator<Item = (ClientId, &'a Account)>,
        mut output: impl Write,
    ) -> io::Result<()> {
        writeln!(output, "client,available,held,total,locked")?;
        for (client, account) in accounts {
            let (available, held, total) = (account.available(), account.held(), account.total());
            writeln!(
                output,
                "{client},{available},{held},{total},{}",
                account.locked()
            )?;
        }
        output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amount::Amount;
    use crate::record::Kind;

    #[test]
    fn accepts_whitespace_extra_fields_and_blank_lines() {
        let input = "\n \t \ntype, client, tx, amount, note\n\n   \ndeposit , 1 , 1 , 1.5 , first\ndispute, 1, 1\n";
        let records: Vec<_> = Csv::records(input.as_bytes())
            .unwrap()
            .map(|row| row.unwrap().record.unwrap())
            .collect();
        let deposit = Record {
            client: 1,
            tx: 1,
            kind: Kind::Deposit(Amount::parse("1.5").unwrap()),
        };
        let dispute = Record {
            kind: Kind::Dispute,
            ..deposit
        };
        assert_eq!(records, [deposit, dispute]);
    }

    #[test]
    fn yields_an_unreadable_row_and_continues() {
        let input = b"type,client,tx,amount\ndeposit,1,\xff,5\ndeposit,1,2,5\n";
        let mut rows = Csv::records(input.as_slice()).unwrap();
        let malformed = rows.next().unwrap().unwrap();
        assert_eq!(malformed.line, 2);
        assert!(matches!(
            malformed.record,
            Err(Malformed::UnreadableCsv(reason)) if reason.contains("invalid utf-8")
        ));
        let valid = rows.next().unwrap().unwrap();
        assert_eq!(valid.line, 3);
        assert_eq!(valid.record.unwrap().tx, 2);
        assert!(rows.next().is_none());
    }

    #[test]
    fn header_only_yields_no_records() {
        let mut rows = Csv::records("type,client,tx,amount\n".as_bytes()).unwrap();
        assert!(rows.next().is_none());
    }

    #[test]
    fn missing_header_is_fatal() {
        for input in ["", "\n \t \n"] {
            assert!(matches!(
                Csv::records(input.as_bytes()),
                Err(FatalError::MissingHeader)
            ));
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
            assert!(Csv::records(input).is_err(), "accepted {header:?}");
        }
    }

    #[test]
    fn writes_account_balances_and_lock_state() {
        let held = Amount::parse("0.5").unwrap();
        let open = Account::default()
            .deposit(Amount::parse("2.5").unwrap())
            .unwrap()
            .hold(held)
            .unwrap();
        let locked = open.charge_back(held).unwrap();
        let mut output = Vec::new();
        Csv::write_accounts([(1, &open), (2, &locked)].into_iter(), &mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            concat!(
                "client,available,held,total,locked\n",
                "1,2.0000,0.5000,2.5000,false\n",
                "2,2.0000,0.0000,2.0000,true\n",
            )
        );
    }
}
