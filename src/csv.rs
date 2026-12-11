use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter;
use std::str;

use ::csv::{ByteRecord, StringRecord};

use crate::account::Account;
use crate::errors::{FatalError, Malformed};
use crate::record::{ClientId, Record};

const MAX_RECORD_BYTES: usize = 64 * 1024;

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
        let header = reader.next()?.ok_or(FatalError::MissingHeader)?;
        Self::validate_header(header)?;

        Ok(iter::from_fn(move || {
            let row = reader.next().transpose()?;
            Some(row.map(|row| InputRow {
                line: row.line,
                record: row.record.and_then(Self::parse_record),
            }))
        }))
    }

    fn validate_header(header: InputRow<&ByteRecord>) -> Result<(), FatalError> {
        let invalid = |reason| FatalError::InvalidHeader {
            line: header.line,
            reason,
        };
        let fields = header.record.map_err(|err| invalid(err.to_string()))?;
        let row = StringRecord::from_byte_record(fields.clone())
            .map_err(|err| invalid(err.to_string()))?;
        if row.iter().map(str::trim).eq(Self::HEADER) {
            Ok(())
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

#[derive(Clone, Copy)]
enum FieldState {
    Start,
    Unquoted,
    Quoted,
    AfterQuote,
}

struct CsvInput<R> {
    input: BufReader<R>,
    line_number: u64,
    after_cr: bool,
    eof: bool,
    bytes: Vec<u8>,
    fields: ByteRecord,
    field: Vec<u8>,
}

impl<R: Read> CsvInput<R> {
    fn new(input: R) -> Self {
        Self {
            input: BufReader::new(input),
            line_number: 0,
            after_cr: false,
            eof: false,
            bytes: Vec::new(),
            fields: ByteRecord::new(),
            field: Vec::new(),
        }
    }

    fn next(&mut self) -> Result<Option<InputRow<&ByteRecord>>, FatalError> {
        while self
            .read_line()
            .map_err(|err| FatalError::Read(err.into()))?
        {
            self.line_number = self.line_number.saturating_add(1);
            let parsed = self.decode();
            if parsed.is_ok()
                && self.fields.len() == 1
                && str::from_utf8(self.fields.as_slice()).is_ok_and(|field| field.trim().is_empty())
            {
                continue;
            }
            return Ok(Some(InputRow {
                line: self.line_number,
                record: parsed.map(|()| &self.fields),
            }));
        }
        Ok(None)
    }

    /// Consumes one physical line, retaining one byte beyond the limit to
    /// distinguish an oversized record from one exactly at the limit.
    fn read_line(&mut self) -> io::Result<bool> {
        self.bytes.clear();
        while !self.eof {
            let chunk = self.input.fill_buf()?;
            if chunk.is_empty() {
                self.eof = true;
                return Ok(!self.bytes.is_empty());
            }
            if std::mem::take(&mut self.after_cr) && chunk.starts_with(b"\n") {
                self.input.consume(1);
                continue;
            }
            let end = chunk
                .iter()
                .position(|b| matches!(b, b'\r' | b'\n'))
                .unwrap_or(chunk.len());
            let keep = end.min(MAX_RECORD_BYTES + 1 - self.bytes.len());
            self.bytes.extend_from_slice(&chunk[..keep]);
            let ending = chunk.get(end).copied();
            self.input.consume(end + usize::from(ending.is_some()));
            if let Some(ending) = ending {
                self.after_cr = ending == b'\r';
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn decode(&mut self) -> Result<(), Malformed> {
        if self.bytes.len() > MAX_RECORD_BYTES {
            return Err(Malformed::RecordTooLong(MAX_RECORD_BYTES));
        }
        let mut bytes = self.bytes.as_slice();
        if self.line_number == 1 {
            bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        }
        self.fields.clear();
        self.field.clear();

        use FieldState::*;
        let mut state = Start;
        for &byte in bytes {
            match (state, byte) {
                (Start, b'"') => state = Quoted,
                (Quoted, b'"') => state = AfterQuote,
                (AfterQuote, b'"') => {
                    self.field.push(b'"');
                    state = Quoted;
                }
                (Quoted, _) => self.field.push(byte),
                (_, b',') => {
                    self.fields.push_field(&self.field);
                    if self.fields.len() == Csv::HEADER.len() {
                        return Err(Malformed::TooManyFields);
                    }
                    self.field.clear();
                    state = Start;
                }
                (Unquoted, b'"') => return Err(Malformed::UnexpectedQuote),
                (AfterQuote, _) => return Err(Malformed::TextAfterQuote),
                (_, _) => {
                    self.field.push(byte);
                    state = Unquoted;
                }
            }
        }
        if matches!(state, Quoted) {
            return Err(Malformed::UnclosedQuote);
        }
        self.fields.push_field(&self.field);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amount::Amount;
    use crate::record::Kind;

    #[test]
    fn reads_quoted_fields_and_rejects_extra_columns() {
        let input = concat!(
            "\n \t \n\"\"\n",
            "type, client, tx, amount\n\n   \n\" \"\n",
            "deposit , \u{2003}1\u{2003} , 1 ,\" 1.5 \"\n",
            "dispute, 1, 1\n",
            "dispute,1,1,\"a comma, inside quotes\"\n",
            "deposit,1,2, \"1.5\"\n",
            "deposit,1,2,\"1.5\"0\n",
            "deposit,1,2,1,note\n",
            "dispute,1,1,,\n",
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
                Ok(dispute),
                Err(Malformed::UnexpectedQuote),
                Err(Malformed::TextAfterQuote),
                Err(Malformed::TooManyFields),
                Err(Malformed::TooManyFields),
                Err(Malformed::UnknownType("un\"known".to_owned())),
                Err(Malformed::TooManyFields),
                Err(Malformed::UnclosedQuote),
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
            deposit,1,1,5\n\
            withdrawal,1,2,1\n\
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
        let too_long = format!("type,client,tx,amount{}\n", " ".repeat(MAX_RECORD_BYTES));
        let headers: &[&[u8]] = &[
            b"kind,client,tx,amount\n",
            b"type,client,tx\n",
            b"deposit,1,1,1.0\n",
            b"type,client,tx,\xff\n",
            b"type,client,tx,\"open\n",
            b"type,client,tx,amount,note\n",
            b"type,client,tx,amount,\n",
            b"\n\xef\xbb\xbftype,client,tx,amount\n",
            too_long.as_bytes(),
        ];
        for &header in headers {
            let input = header.chain("type,client,tx,amount\ndeposit,1,1,1.0\n".as_bytes());
            assert!(Csv::records(input).is_err(), "accepted {header:?}");
        }
    }

    #[test]
    fn enforces_the_record_byte_limit_and_continues() {
        let start = "deposit,1,1,1";
        let line = format!("{start}{}", " ".repeat(MAX_RECORD_BYTES - start.len()));
        let input = format!("type,client,tx,amount\r\n{line} \r\n{line}\rdispute,1,1");
        let mut rows = Csv::records(input.as_bytes()).unwrap();
        let oversized = rows.next().unwrap().unwrap();
        assert_eq!(oversized.line, 2);
        assert_eq!(
            oversized.record,
            Err(Malformed::RecordTooLong(MAX_RECORD_BYTES))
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
