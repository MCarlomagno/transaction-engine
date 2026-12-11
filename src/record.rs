//! Parsing one input row into a [`Record`].

use std::str::FromStr;

use crate::amount::Amount;
use crate::errors::Malformed;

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

impl Record {
    /// Consumes the type, IDs and, for a deposit or withdrawal, the amount.
    ///
    /// The CSV reader checks the header width before passing trimmed fields here.
    pub fn from_fields<'a>(
        mut fields: impl Iterator<Item = Result<&'a str, Malformed>>,
    ) -> Result<Self, Malformed> {
        let mut next_field = || fields.next().unwrap_or(Ok(""));
        let record_type = next_field()?;
        let client = Self::parse_id(next_field()?, "client")?;
        let tx = Self::parse_id(next_field()?, "tx")?;
        let kind = match record_type {
            "deposit" => Kind::Deposit(Self::parse_amount(next_field()?)?),
            "withdrawal" => Kind::Withdrawal(Self::parse_amount(next_field()?)?),
            "dispute" => Kind::Dispute,
            "resolve" => Kind::Resolve,
            "chargeback" => Kind::Chargeback,
            other => return Err(Malformed::UnknownType(Malformed::preview(other))),
        };
        Ok(Self { client, tx, kind })
    }

    fn parse_id<T: FromStr>(value: &str, field: &'static str) -> Result<T, Malformed> {
        if value.is_empty() {
            return Err(Malformed::MissingField(field));
        }
        value.parse().map_err(|_| Malformed::InvalidField {
            field,
            value: Malformed::preview(value),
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
                value: Malformed::preview(value),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(fields: &[&str]) -> Result<Record, Malformed> {
        Record::from_fields(fields.iter().copied().map(Ok))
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
    fn reads_only_payment_fields_from_a_row_with_metadata() {
        let fields = ["deposit", "1", "2", "3.0", "extra", "more"];
        assert_eq!(parse(&fields), record(1, 2, Kind::Deposit(amount("3"))));
    }

    #[test]
    fn rejects_unknown_types() {
        for name in ["Deposit", "DEPOSIT", "transfer", ""] {
            let expected = Err(Malformed::UnknownType(name.to_owned()));
            assert_eq!(parse(&[name, "1", "2", "3.0"]), expected);
        }
        let prefix = "é".repeat(64);
        let name = format!("{prefix}tail");
        assert_eq!(
            parse(&[&name, "1", "2"]),
            Err(Malformed::UnknownType(format!("{prefix}…")))
        );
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
        let prefix = "9".repeat(64);
        assert_eq!(
            parse(&["deposit", "1", "2", &format!("{prefix}10")]),
            invalid("amount", &format!("{prefix}…"))
        );
    }
}
