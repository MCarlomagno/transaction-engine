//! Parsing one input row into a [`Record`].

use std::str::FromStr;

use csv::StringRecord;
use thiserror::Error;

use crate::amount::Amount;

pub type ClientId = u16;
pub type TxId = u32;

/// One parsed row of the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub client: ClientId,
    pub tx: TxId,
    pub kind: Kind,
}

/// What a record does.
///
/// Only a deposit and a withdrawal carry an amount. A dispute action uses the
/// amount of the deposit it points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Deposit(Amount),
    Withdrawal(Amount),
    Dispute,
    Resolve,
    Chargeback,
}

/// Why a row can't be read as a record.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Malformed {
    #[error("unknown record type `{0}`")]
    UnknownType(String),
    #[error("missing {0}")]
    MissingField(&'static str),
    #[error("invalid {field} `{value}`")]
    InvalidField { field: &'static str, value: String },
}

impl Record {
    /// Reads a record from the first four fields of a row and ignores the rest.
    ///
    /// The fields must already be trimmed.
    pub fn from_row(row: &StringRecord) -> Result<Record, Malformed> {
        let field = |index| row.get(index).unwrap_or("");
        let client = parse_id(field(1), "client")?;
        let tx = parse_id(field(2), "tx")?;
        let kind = match field(0) {
            "deposit" => Kind::Deposit(parse_amount(field(3))?),
            "withdrawal" => Kind::Withdrawal(parse_amount(field(3))?),
            "dispute" => Kind::Dispute,
            "resolve" => Kind::Resolve,
            "chargeback" => Kind::Chargeback,
            other => return Err(Malformed::UnknownType(other.to_owned())),
        };
        Ok(Record { client, tx, kind })
    }
}

fn parse_id<T: FromStr>(value: &str, field: &'static str) -> Result<T, Malformed> {
    if value.is_empty() {
        return Err(Malformed::MissingField(field));
    }
    value.parse().map_err(|_| Malformed::InvalidField {
        field,
        value: value.to_owned(),
    })
}

/// Parses the amount of a deposit or a withdrawal, which must be greater than zero.
fn parse_amount(value: &str) -> Result<Amount, Malformed> {
    if value.is_empty() {
        return Err(Malformed::MissingField("amount"));
    }
    Amount::parse(value)
        .filter(|amount| *amount > Amount::ZERO)
        .ok_or_else(|| Malformed::InvalidField {
            field: "amount",
            value: value.to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(fields: &[&str]) -> Result<Record, Malformed> {
        Record::from_row(&StringRecord::from(fields.to_vec()))
    }

    fn record(client: ClientId, tx: TxId, kind: Kind) -> Result<Record, Malformed> {
        Ok(Record { client, tx, kind })
    }

    fn amount(text: &str) -> Amount {
        Amount::parse(text).unwrap()
    }

    fn invalid(field: &'static str, value: &str) -> Result<Record, Malformed> {
        Err(Malformed::InvalidField {
            field,
            value: value.to_owned(),
        })
    }

    #[test]
    fn parses_each_record_type() {
        let deposit = Kind::Deposit(amount("1.5"));
        let withdrawal = Kind::Withdrawal(amount("2"));
        assert_eq!(
            parse(&["deposit", "1", "10", "1.5"]),
            record(1, 10, deposit)
        );
        assert_eq!(
            parse(&["withdrawal", "2", "11", "2"]),
            record(2, 11, withdrawal)
        );
        assert_eq!(
            parse(&["dispute", "3", "12", ""]),
            record(3, 12, Kind::Dispute)
        );
        assert_eq!(
            parse(&["resolve", "3", "12", ""]),
            record(3, 12, Kind::Resolve)
        );
        assert_eq!(
            parse(&["chargeback", "3", "12", ""]),
            record(3, 12, Kind::Chargeback)
        );
    }

    #[test]
    fn dispute_action_needs_no_amount_and_ignores_one() {
        assert_eq!(parse(&["dispute", "1", "2"]), record(1, 2, Kind::Dispute));
        assert_eq!(
            parse(&["dispute", "1", "2", "5.0"]),
            record(1, 2, Kind::Dispute)
        );
        assert_eq!(
            parse(&["dispute", "1", "2", "junk"]),
            record(1, 2, Kind::Dispute)
        );
    }

    #[test]
    fn ignores_fields_after_the_fourth() {
        let fields = ["deposit", "1", "2", "3.0", "extra", "more"];
        assert_eq!(parse(&fields), record(1, 2, Kind::Deposit(amount("3"))));
    }

    #[test]
    fn rejects_unknown_types() {
        for name in ["Deposit", "DEPOSIT", "transfer", ""] {
            let expected = Err(Malformed::UnknownType(name.to_owned()));
            assert_eq!(parse(&[name, "1", "2", "3.0"]), expected);
        }
    }

    #[test]
    fn rejects_missing_or_unreadable_ids() {
        assert_eq!(parse(&["deposit"]), Err(Malformed::MissingField("client")));
        assert_eq!(parse(&["deposit", "1"]), Err(Malformed::MissingField("tx")));
        assert_eq!(
            parse(&["deposit", "abc", "2", "1"]),
            invalid("client", "abc")
        );
        assert_eq!(parse(&["deposit", "-1", "2", "1"]), invalid("client", "-1"));
        assert_eq!(
            parse(&["deposit", "65536", "2", "1"]),
            invalid("client", "65536")
        );
        assert_eq!(
            parse(&["deposit", "1", "4294967296", "1"]),
            invalid("tx", "4294967296")
        );
    }

    #[test]
    fn rejects_missing_amount_on_a_transaction() {
        let missing = Err(Malformed::MissingField("amount"));
        assert_eq!(parse(&["deposit", "1", "2"]), missing);
        assert_eq!(parse(&["withdrawal", "1", "2", ""]), missing);
    }

    #[test]
    fn rejects_invalid_amount_on_a_transaction() {
        for value in ["0", "0.0000", "-1.0", "1.23456", "abc"] {
            assert_eq!(
                parse(&["deposit", "1", "2", value]),
                invalid("amount", value)
            );
            assert_eq!(
                parse(&["withdrawal", "1", "2", value]),
                invalid("amount", value)
            );
        }
    }
}
