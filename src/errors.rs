use std::io;

use thiserror::Error;

use crate::csv::Csv;

/// An error that stops the run.
#[derive(Debug, Error)]
pub enum FatalError {
    #[error("failed to read the input: {0}")]
    Read(#[source] ::csv::Error),
    #[error("the input has no header row")]
    MissingHeader,
    #[error("the header row must be {}", Csv::HEADER.join(","))]
    WrongHeader,
    #[error("invalid header on line {line}: {reason}")]
    InvalidHeader { line: u64, reason: String },
    #[error("failed to write the output: {0}")]
    Write(#[source] io::Error),
}

/// Why a row can't be read as a record.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum Malformed {
    #[error("record exceeds {0} bytes")]
    RecordTooLong(usize),
    #[error("record has more than {} fields", Csv::HEADER.len())]
    TooManyFields,
    #[error("unexpected quote in an unquoted field")]
    UnexpectedQuote,
    #[error("unexpected text after a closing quote")]
    TextAfterQuote,
    #[error("quoted field is not closed on this line")]
    UnclosedQuote,
    #[error("{0}")]
    UnreadableCsv(String),
    #[error("unknown record type `{}`", .0.escape_debug())]
    UnknownType(String),
    #[error("missing {0}")]
    MissingField(&'static str),
    #[error("invalid {field} `{}`", .value.escape_debug())]
    InvalidField { field: &'static str, value: String },
}

impl Malformed {
    /// Copies at most 64 characters of a field into a rejection diagnostic.
    pub(crate) fn preview(value: &str) -> String {
        match value.char_indices().nth(64) {
            Some((end, _)) => format!("{}…", &value[..end]),
            None => value.to_owned(),
        }
    }
}

/// Why the engine rejected a well-formed record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub(crate) enum Rejection {
    #[error("transaction ID already used")]
    TxIdUsed,
    #[error("account is locked")]
    AccountLocked,
    #[error("insufficient available funds")]
    InsufficientFunds,
    #[error("a balance would go out of range")]
    OutOfRange,
    #[error("no deposit with this transaction ID")]
    UnknownDeposit,
    #[error("the deposit belongs to another client")]
    WrongClient,
    #[error("the deposit isn't under dispute")]
    NotDisputed,
    #[error("the deposit is already under dispute")]
    AlreadyDisputed,
    #[error("the deposit was charged back")]
    AlreadyChargedBack,
}
