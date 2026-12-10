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
    #[error("the header row must start with {}", Csv::HEADER.join(","))]
    WrongHeader,
    #[error("failed to write the output: {0}")]
    Write(#[source] io::Error),
}

/// Why a row can't be read as a record.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum Malformed {
    #[error("{0}")]
    UnreadableCsv(String),
    #[error("unknown record type `{}`", .0.escape_debug())]
    UnknownType(String),
    #[error("missing {0}")]
    MissingField(&'static str),
    #[error("invalid {field} `{}`", .value.escape_debug())]
    InvalidField { field: &'static str, value: String },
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
