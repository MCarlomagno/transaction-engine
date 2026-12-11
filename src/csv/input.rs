use std::io::{self, BufRead, BufReader, Read};
use std::str;

use ::csv::ByteRecord;

use super::InputRow;
use crate::errors::{FatalError, Malformed};

pub(super) const MAX_RECORD_BYTES: usize = 64 * 1024;
pub(super) const MAX_FIELDS: usize = 128;

#[derive(Clone, Copy)]
enum FieldState {
    Start,
    Unquoted,
    Quoted,
    AfterQuote,
}

pub(super) struct CsvInput<R> {
    input: BufReader<R>,
    line_number: u64,
    after_cr: bool,
    eof: bool,
    bytes: Vec<u8>,
    fields: ByteRecord,
    field: Vec<u8>,
}

impl<R: Read> CsvInput<R> {
    pub(super) fn new(input: R) -> Self {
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

    pub(super) fn next(
        &mut self,
        max_fields: usize,
    ) -> Result<Option<InputRow<&ByteRecord>>, FatalError> {
        while self
            .read_line()
            .map_err(|err| FatalError::Read(err.into()))?
        {
            self.line_number = self.line_number.saturating_add(1);
            let parsed = self.decode(max_fields);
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

    fn decode(&mut self, max_fields: usize) -> Result<(), Malformed> {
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
                    if self.fields.len() == max_fields {
                        return Err(Malformed::TooManyFields(max_fields));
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
