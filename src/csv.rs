use std::io::{self, Read, Write};
use std::iter;
use std::str;

use ::csv::{ByteRecord, StringRecord};

use crate::account::Account;
use crate::errors::{FatalError, Malformed};
use crate::record::{ClientId, Record};

mod input;
use input::{CsvInput, MAX_FIELDS};

pub(crate) struct Csv;

pub(crate) struct InputRow<T> {
    pub(crate) line: u64,
    pub(crate) record: Result<T, Malformed>,
}

impl Csv {
    pub(crate) const HEADER: [&str; 4] = ["type", "client", "tx", "amount"];

    /// Validates the header and yields each subsequent nonblank row in input order.
    pub(crate) fn records(
        input: impl Read,
    ) -> Result<impl Iterator<Item = Result<InputRow<Record>, FatalError>>, FatalError> {
        let mut reader = CsvInput::new(input);
        let header = reader.next(MAX_FIELDS)?.ok_or(FatalError::MissingHeader)?;
        let width = Self::header_width(header)?;

        Ok(iter::from_fn(move || {
            let row = reader.next(width).transpose()?;
            Some(row.map(|row| InputRow {
                line: row.line,
                record: row.record.and_then(Self::parse_record),
            }))
        }))
    }

    fn header_width(header: InputRow<&ByteRecord>) -> Result<usize, FatalError> {
        let invalid = |reason| FatalError::InvalidHeader {
            line: header.line,
            reason,
        };
        let fields = header.record.map_err(|err| invalid(err.to_string()))?;
        // Validate every header field, including the optional columns.
        let row = StringRecord::from_byte_record(fields.clone())
            .map_err(|err| invalid(err.to_string()))?;
        if row
            .iter()
            .take(Self::HEADER.len())
            .map(str::trim)
            .eq(Self::HEADER)
        {
            Ok(row.len())
        } else {
            Err(FatalError::WrongHeader)
        }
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
            "deposit , \u{2003}1\u{2003} , 1 ,\" 1.5 \",\"first, \"\"deposit\"\"\"\n",
            "dispute, 1, 1\n",
            "deposit,1,2, \"1.5\"\n",
            "deposit,1,2,\"1.5\"0\n",
            "deposit,1,2,1,note,extra\n",
            "\"un\"\"known\",1,2,1\n",
            "deposit,1,4,1,000.50\n",
            "deposit,1,3,\"1.5\n",
            "deposit,1,3,\"1.5\"",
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
        assert_eq!(
            records,
            [
                Ok(deposit),
                Ok(dispute),
                Err(Malformed::UnexpectedQuote),
                Err(Malformed::TextAfterQuote),
                Err(Malformed::TooManyFields(5)),
                Err(Malformed::UnknownType("un\"known".to_owned())),
                Ok(Record {
                    tx: 4,
                    kind: Kind::Deposit(Amount::parse("1").unwrap()),
                    ..deposit
                }),
                Err(Malformed::UnclosedQuote),
                Ok(Record { tx: 3, ..deposit })
            ]
        );
    }

    #[test]
    fn validates_utf8_in_the_fields_each_record_uses() {
        let input = b"type,client,tx,amount,note\n\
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
        let input = b"\xef\xbb\xbf\"type\",client,tx,amount\r\n";
        for split in 0..=input.len() {
            let (first, rest) = input.split_at(split);
            let mut rows = Csv::records(first.chain(rest)).unwrap();
            assert!(rows.next().is_none());
        }
    }

    #[test]
    fn missing_header_is_fatal() {
        for input in ["", "\n \t \n", "\u{feff}"] {
            assert!(matches!(
                Csv::records(input.as_bytes()),
                Err(FatalError::MissingHeader)
            ));
        }
    }

    #[test]
    fn invalid_header_is_fatal() {
        let wide = format!("type,client,tx,amount{}\n", ",note".repeat(MAX_FIELDS - 4));
        assert!(Csv::records(wide.as_bytes()).is_ok());
        let too_wide = format!("{},note\n", wide.trim_end());
        let too_long = format!(
            "type,client,tx,amount,{}\n",
            "a".repeat(input::MAX_RECORD_BYTES)
        );
        let headers: &[&[u8]] = &[
            b"kind,client,tx,amount\n",
            b"type,client,tx\n",
            b"deposit,1,1,1.0\n",
            b"type,client,tx,\xff\n",
            b"type,client,tx,amount,\xff\n",
            b"type,client,tx,amount,\"open\n",
            b"\n\xef\xbb\xbftype,client,tx,amount\n",
            too_wide.as_bytes(),
            too_long.as_bytes(),
        ];
        for &header in headers {
            let input = header.chain("type,client,tx,amount\ndeposit,1,1,1.0\n".as_bytes());
            assert!(Csv::records(input).is_err(), "accepted {header:?}");
        }
    }

    #[test]
    fn enforces_the_record_byte_limit_and_continues() {
        let start = "deposit,1,1,1,";
        let line = format!(
            "{start}{}",
            "a".repeat(input::MAX_RECORD_BYTES - start.len())
        );
        let input = format!("type,client,tx,amount,note\r\n{line}x\r\n{line}\rdispute,1,1");
        let mut rows = Csv::records(input.as_bytes()).unwrap();
        let oversized = rows.next().unwrap().unwrap();
        assert_eq!(oversized.line, 2);
        assert_eq!(
            oversized.record,
            Err(Malformed::RecordTooLong(input::MAX_RECORD_BYTES))
        );
        assert!(matches!(
            rows.next().unwrap().unwrap().record.unwrap().kind,
            Kind::Deposit(_)
        ));
        let last = rows.next().unwrap().unwrap();
        assert_eq!(last.line, 4);
        assert_eq!(last.record.unwrap().kind, Kind::Dispute);
        assert!(rows.next().is_none());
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
