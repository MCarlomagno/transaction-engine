use std::fmt;
use std::io::{self, Read, Write};
use std::iter;

use ::csv::{Reader, ReaderBuilder, StringRecord, Trim};

use crate::account::Account;
use crate::errors::{FatalError, Malformed};
use crate::record::{ClientId, Record};

pub(crate) const HEADER: [&str; 4] = ["type", "client", "tx", "amount"];

pub(crate) struct InputRow {
    pub(crate) line: u64,
    pub(crate) record: Result<Record, Malformed>,
}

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
    check_header(&mut reader, &mut row)?;

    Ok(iter::from_fn(move || {
        loop {
            // After blank lines or CRLF the CSV position can point before the row.
            let line = reader.position().line();
            let record = match reader.read_record(&mut row) {
                Ok(false) => return None,
                Ok(true) if is_blank(&row) => continue,
                Ok(true) => Record::from_fields(row.iter()),
                Err(err) if err.is_io_error() => return Some(Err(FatalError::Read(err))),
                Err(err) => Err(Malformed::UnreadableCsv(err.to_string())),
            };
            return Some(Ok(InputRow { line, record }));
        }
    }))
}

fn check_header(reader: &mut Reader<impl Read>, row: &mut StringRecord) -> Result<(), FatalError> {
    loop {
        if !reader.read_record(row).map_err(FatalError::Read)? {
            return Err(FatalError::MissingHeader);
        }
        if !is_blank(row) {
            break;
        }
    }
    if row.iter().take(HEADER.len()).eq(HEADER) {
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

pub(crate) fn report_rejection(
    rejections: &mut impl Write,
    line: u64,
    reason: impl fmt::Display,
) -> Result<(), FatalError> {
    writeln!(rejections, "rejected record near line {line}: {reason}").map_err(FatalError::Write)
}
