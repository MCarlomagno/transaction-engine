use std::io::{self, Read, Write};
use std::iter;
use std::str;

use ::csv::{ByteRecord, Reader, ReaderBuilder, StringRecord};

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
            .from_reader(input);
        Self::check_header(&mut reader)?;
        let mut row = ByteRecord::new();

        Ok(iter::from_fn(move || {
            loop {
                // After blank lines or CRLF the CSV position can point before the row.
                let line = reader.position().line();
                let record = match reader.read_byte_record(&mut row) {
                    Ok(false) => return None,
                    Ok(true) if Self::is_blank(&row) => continue,
                    Ok(true) => Self::parse_record(&row),
                    Err(err) if err.is_io_error() => return Some(Err(FatalError::Read(err))),
                    Err(err) => Err(Malformed::UnreadableCsv(err.to_string())),
                };
                return Some(Ok(InputRow { line, record }));
            }
        }))
    }

    fn check_header(reader: &mut Reader<impl Read>) -> Result<(), FatalError> {
        // Reading a StringRecord validates the entire header, including extra columns.
        let mut row = StringRecord::new();
        loop {
            if !reader.read_record(&mut row).map_err(FatalError::Read)? {
                return Err(FatalError::MissingHeader);
            }
            if !Self::is_blank(row.as_byte_record()) {
                break;
            }
        }
        if row
            .iter()
            .take(Self::HEADER.len())
            .map(str::trim)
            .eq(Self::HEADER)
        {
            Ok(())
        } else {
            Err(FatalError::WrongHeader)
        }
    }

    fn is_blank(row: &ByteRecord) -> bool {
        row.len() == 1 && str::from_utf8(row.as_slice()).is_ok_and(|field| field.trim().is_empty())
    }

    fn parse_record(row: &ByteRecord) -> Result<Record, Malformed> {
        // Decode fields as the record parser consumes them.
        let fields = Self::HEADER.into_iter().zip(row).map(|(name, field)| {
            str::from_utf8(field)
                .map(str::trim)
                .map_err(|err| Malformed::UnreadableCsv(format!("{name}: {err}")))
        });
        Record::from_fields(fields)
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
    fn reads_quoted_fields_whitespace_and_extra_columns() {
        let input = concat!(
            "\n \t \n\"\"\n",
            "type, client, tx, amount, note\n\n   \n\" \"\n",
            "deposit , \u{2003}1\u{2003} , 1 ,\" 1.5 \", first\n",
            "dispute, 1, 1\n",
            "deposit,1,2, \"1.5\"\n",
            "deposit,1,3,\"1.5",
        );
        let records: Vec<_> = Csv::records(input.as_bytes())
            .unwrap()
            .map(|row| row.unwrap().record)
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
        let literal_quotes = Malformed::InvalidField {
            field: "amount",
            value: "\"1.5\"".to_owned(),
        };
        assert_eq!(
            records,
            [
                Ok(deposit),
                Ok(dispute),
                Err(literal_quotes),
                Ok(Record { tx: 3, ..deposit })
            ]
        );
    }

    #[test]
    fn validates_utf8_in_the_fields_each_record_uses() {
        let input = b"type,client,tx,amount\n\
            \xff,1,1,5\n\
            deposit,\xff,1,5\n\
            deposit,1,\xff,5\n\
            deposit,1,1,\xff\n\
            withdrawal,1,2,\xff\n\
            deposit,1,1,5,\xff\n\
            withdrawal,1,2,1,\xff\n\
            dispute,1,1,\xff\n\
            resolve,1,1,\xff\n\
            chargeback,1,1,\xff\n";
        let mut rows = Csv::records(input.as_slice()).unwrap();
        for line in 2..=6 {
            let row = rows.next().unwrap().unwrap();
            assert_eq!(row.line, line);
            assert!(matches!(
                row.record,
                Err(Malformed::UnreadableCsv(reason)) if reason.contains("invalid utf-8")
            ));
        }
        let kinds: Vec<_> = rows.map(|row| row.unwrap().record.unwrap().kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Deposit(Amount::parse("5").unwrap()),
                Kind::Withdrawal(Amount::parse("1").unwrap()),
                Kind::Dispute,
                Kind::Resolve,
                Kind::Chargeback,
            ]
        );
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
            b"type,client,tx,amount,\xff\n",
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
