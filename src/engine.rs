//! Applies records to accounts. The rules are described in `spec/rules.md`.

use std::collections::{BTreeMap, HashMap};

use thiserror::Error;

use crate::amount::Amount;
use crate::record::{ClientId, Kind, Record, TxId};

/// The state of every account and every applied transaction.
#[derive(Debug, Default, Clone)]
pub struct Engine {
    /// Sorted by client ID, so the accounts are reported in that order.
    accounts: BTreeMap<ClientId, Account>,
    transactions: HashMap<TxId, StoredTx>,
}

/// A client's balances. Total isn't stored: [`Account::total`] calculates it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Account {
    available: Amount,
    held: Amount,
    locked: bool,
}

/// What the engine remembers about an applied transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
enum StoredTx {
    /// Kept so that a later dispute action can find the deposit's client and amount.
    Deposit {
        client: ClientId,
        amount: Amount,
        state: DisputeState,
    },
    /// Kept only to mark the transaction ID as used.
    Withdrawal,
}

/// Where a stored deposit is in the dispute lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisputeState {
    Undisputed,
    Disputed,
    ChargedBack,
}

/// Why the engine rejected a well-formed record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Rejection {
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

impl Engine {
    /// Applies a record, or rejects it and leaves every balance, lock and
    /// stored transaction unchanged.
    ///
    /// The record's account is created first, so a rejected record can still
    /// leave an empty account behind.
    pub fn apply(&mut self, record: Record) -> Result<(), Rejection> {
        let Record { client, tx, kind } = record;
        let account = self.accounts.entry(client).or_default();

        // Both transactions need an unused ID and an unlocked account.
        if let Kind::Deposit(_) | Kind::Withdrawal(_) = kind {
            if self.transactions.contains_key(&tx) {
                return Err(Rejection::TxIdUsed);
            }
            if account.locked {
                return Err(Rejection::AccountLocked);
            }
        }

        match kind {
            Kind::Deposit(amount) => {
                *account = account.deposit(amount).ok_or(Rejection::OutOfRange)?;
                let state = DisputeState::Undisputed;
                let stored = StoredTx::Deposit {
                    client,
                    amount,
                    state,
                };
                self.transactions.insert(tx, stored);
            }
            Kind::Withdrawal(amount) => {
                if account.available < amount {
                    return Err(Rejection::InsufficientFunds);
                }
                *account = account.withdraw(amount).ok_or(Rejection::OutOfRange)?;
                self.transactions.insert(tx, StoredTx::Withdrawal);
            }
            Kind::Dispute | Kind::Resolve | Kind::Chargeback => {
                let Some(StoredTx::Deposit {
                    client: owner,
                    amount,
                    state,
                }) = self.transactions.get_mut(&tx)
                else {
                    return Err(Rejection::UnknownDeposit);
                };
                if *owner != client {
                    return Err(Rejection::WrongClient);
                }
                let (next_account, next_state) = match (kind, *state) {
                    (Kind::Dispute, DisputeState::Undisputed) => {
                        (account.hold(*amount), DisputeState::Disputed)
                    }
                    (Kind::Resolve, DisputeState::Disputed) => {
                        (account.release(*amount), DisputeState::Undisputed)
                    }
                    (Kind::Chargeback, DisputeState::Disputed) => {
                        (account.charge_back(*amount), DisputeState::ChargedBack)
                    }
                    (_, DisputeState::Undisputed) => return Err(Rejection::NotDisputed),
                    (_, DisputeState::Disputed) => return Err(Rejection::AlreadyDisputed),
                    (_, DisputeState::ChargedBack) => return Err(Rejection::AlreadyChargedBack),
                };
                *account = next_account.ok_or(Rejection::OutOfRange)?;
                *state = next_state;
            }
        }
        Ok(())
    }

    /// Every account, sorted by client ID.
    pub fn accounts(&self) -> impl Iterator<Item = (ClientId, &Account)> {
        self.accounts
            .iter()
            .map(|(client, account)| (*client, account))
    }
}

impl Account {
    pub fn available(&self) -> Amount {
        self.available
    }

    pub fn held(&self) -> Amount {
        self.held
    }

    pub fn total(&self) -> Amount {
        // Only the engine creates accounts, and it rejects any record that
        // would put the total out of range.
        self.available
            .checked_add(self.held)
            .expect("total is always in range")
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    // Each balance change below returns `None` if available, held or total
    // would go out of range.

    fn deposit(self, amount: Amount) -> Option<Account> {
        self.with_balances(self.available.checked_add(amount)?, self.held)
    }

    fn withdraw(self, amount: Amount) -> Option<Account> {
        self.with_balances(self.available.checked_sub(amount)?, self.held)
    }

    /// Moves `amount` from available to held.
    fn hold(self, amount: Amount) -> Option<Account> {
        let available = self.available.checked_sub(amount)?;
        self.with_balances(available, self.held.checked_add(amount)?)
    }

    /// Moves `amount` from held back to available.
    fn release(self, amount: Amount) -> Option<Account> {
        let available = self.available.checked_add(amount)?;
        self.with_balances(available, self.held.checked_sub(amount)?)
    }

    /// Removes `amount` from held and locks the account.
    fn charge_back(self, amount: Amount) -> Option<Account> {
        let account = self.with_balances(self.available, self.held.checked_sub(amount)?)?;
        Some(Account {
            locked: true,
            ..account
        })
    }

    fn with_balances(self, available: Amount, held: Amount) -> Option<Account> {
        available.checked_add(held)?; // The total must stay in range too.
        Some(Account {
            available,
            held,
            ..self
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use Rejection::*;

    const OK: Result<(), Rejection> = Ok(());
    const MAX: &str = "922337203685477.5807";

    fn amount(text: &str) -> Amount {
        Amount::parse(text).unwrap()
    }

    fn deposit(client: ClientId, tx: TxId, value: &str) -> Record {
        let kind = Kind::Deposit(amount(value));
        Record { client, tx, kind }
    }

    fn withdrawal(client: ClientId, tx: TxId, value: &str) -> Record {
        let kind = Kind::Withdrawal(amount(value));
        Record { client, tx, kind }
    }

    fn dispute(client: ClientId, tx: TxId) -> Record {
        let kind = Kind::Dispute;
        Record { client, tx, kind }
    }

    fn resolve(client: ClientId, tx: TxId) -> Record {
        let kind = Kind::Resolve;
        Record { client, tx, kind }
    }

    fn chargeback(client: ClientId, tx: TxId) -> Record {
        let kind = Kind::Chargeback;
        Record { client, tx, kind }
    }

    /// Returns "available held total locked" for one account.
    fn balances(engine: &Engine, client: ClientId) -> String {
        let account = engine.accounts[&client];
        let (available, held, total) = (account.available, account.held, account.total());
        format!("{available} {held} {total} {}", account.locked)
    }

    /// Checks the invariants in `spec/invariants.md` that depend on stored deposits.
    fn assert_invariants(engine: &Engine) {
        for (&client, account) in &engine.accounts {
            let mut disputed = Amount::ZERO;
            let mut charged_back = false;
            for stored in engine.transactions.values() {
                if let StoredTx::Deposit {
                    client: owner,
                    amount,
                    state,
                } = stored
                    && *owner == client
                {
                    match state {
                        DisputeState::Undisputed => {}
                        DisputeState::Disputed => {
                            disputed = disputed.checked_add(*amount).unwrap();
                        }
                        DisputeState::ChargedBack => charged_back = true,
                    }
                }
            }
            assert_eq!(account.held, disputed, "held of client {client}");
            assert_eq!(account.locked, charged_back, "locked of client {client}");
            assert!(account.available.checked_add(account.held).is_some());
        }
    }

    /// One record, its expected outcome, and the expected balances of its
    /// client afterwards, written as "available held total locked".
    type Step<'a> = (Record, Result<(), Rejection>, &'a str);

    /// Applies each record to a new engine and checks the outcome, the
    /// balances and the invariants after every record.
    fn check_steps(steps: &[Step]) -> Engine {
        let mut engine = Engine::default();
        for (index, (record, outcome, expected)) in steps.iter().enumerate() {
            let step = index + 1;
            assert_eq!(engine.apply(*record), *outcome, "outcome of step {step}");
            assert_eq!(
                balances(&engine, record.client),
                *expected,
                "balances after step {step}"
            );
            assert_invariants(&engine);
        }
        engine
    }

    #[test]
    fn deposit_and_withdrawal_change_available_and_total() {
        check_steps(&[
            (deposit(1, 1, "10.5"), OK, "10.5000 0.0000 10.5000 false"),
            (withdrawal(1, 2, "0.5001"), OK, "9.9999 0.0000 9.9999 false"),
        ]);
    }

    #[test]
    fn withdrawal_needs_enough_available_funds() {
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (
                withdrawal(1, 2, "10.0001"),
                Err(InsufficientFunds),
                "10.0000 0.0000 10.0000 false",
            ),
            (withdrawal(1, 3, "10"), OK, "0.0000 0.0000 0.0000 false"),
        ]);
    }

    #[test]
    fn held_funds_dont_count_towards_a_withdrawal() {
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (dispute(1, 1), OK, "0.0000 10.0000 10.0000 false"),
            (
                withdrawal(1, 2, "5"),
                Err(InsufficientFunds),
                "0.0000 10.0000 10.0000 false",
            ),
        ]);
    }

    #[test]
    fn rejected_records_for_a_new_client_leave_an_empty_account() {
        let empty = "0.0000 0.0000 0.0000 false";
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (withdrawal(2, 2, "1"), Err(InsufficientFunds), empty),
            (dispute(3, 99), Err(UnknownDeposit), empty),
            (dispute(4, 1), Err(WrongClient), empty),
        ]);
    }

    #[test]
    fn a_transaction_id_can_be_applied_only_once() {
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (
                deposit(1, 1, "10"),
                Err(TxIdUsed),
                "10.0000 0.0000 10.0000 false",
            ),
            (
                deposit(2, 1, "10"),
                Err(TxIdUsed),
                "0.0000 0.0000 0.0000 false",
            ),
            (
                withdrawal(1, 1, "1"),
                Err(TxIdUsed),
                "10.0000 0.0000 10.0000 false",
            ),
            (withdrawal(1, 2, "1"), OK, "9.0000 0.0000 9.0000 false"),
            (
                deposit(1, 2, "1"),
                Err(TxIdUsed),
                "9.0000 0.0000 9.0000 false",
            ),
        ]);
    }

    #[test]
    fn a_rejected_transaction_does_not_use_its_id() {
        check_steps(&[
            (
                withdrawal(1, 1, "5"),
                Err(InsufficientFunds),
                "0.0000 0.0000 0.0000 false",
            ),
            (deposit(1, 1, "5"), OK, "5.0000 0.0000 5.0000 false"),
        ]);
    }

    // The four worked examples in spec/rules.md.

    #[test]
    fn dispute_after_the_funds_were_withdrawn() {
        check_steps(&[
            (deposit(1, 1, "100"), OK, "100.0000 0.0000 100.0000 false"),
            (withdrawal(1, 2, "80"), OK, "20.0000 0.0000 20.0000 false"),
            (dispute(1, 1), OK, "-80.0000 100.0000 20.0000 false"),
            (chargeback(1, 1), OK, "-80.0000 0.0000 -80.0000 true"),
        ]);
    }

    #[test]
    fn resolve_then_dispute_again() {
        check_steps(&[
            (deposit(1, 1, "50"), OK, "50.0000 0.0000 50.0000 false"),
            (dispute(1, 1), OK, "0.0000 50.0000 50.0000 false"),
            (resolve(1, 1), OK, "50.0000 0.0000 50.0000 false"),
            (dispute(1, 1), OK, "0.0000 50.0000 50.0000 false"),
        ]);
    }

    #[test]
    fn resolve_before_its_dispute() {
        check_steps(&[
            (deposit(1, 1, "50"), OK, "50.0000 0.0000 50.0000 false"),
            (
                resolve(1, 1),
                Err(NotDisputed),
                "50.0000 0.0000 50.0000 false",
            ),
            (dispute(1, 1), OK, "0.0000 50.0000 50.0000 false"),
        ]);
    }

    #[test]
    fn records_on_a_locked_account() {
        check_steps(&[
            (deposit(1, 1, "30"), OK, "30.0000 0.0000 30.0000 false"),
            (deposit(1, 2, "20"), OK, "50.0000 0.0000 50.0000 false"),
            (dispute(1, 1), OK, "20.0000 30.0000 50.0000 false"),
            (chargeback(1, 1), OK, "20.0000 0.0000 20.0000 true"),
            (
                deposit(1, 3, "10"),
                Err(AccountLocked),
                "20.0000 0.0000 20.0000 true",
            ),
            (
                withdrawal(1, 4, "5"),
                Err(AccountLocked),
                "20.0000 0.0000 20.0000 true",
            ),
            (dispute(1, 2), OK, "0.0000 20.0000 20.0000 true"),
            (resolve(1, 2), OK, "20.0000 0.0000 20.0000 true"),
        ]);
    }

    // The "wrong time" table in spec/rules.md.

    #[test]
    fn dispute_before_its_deposit() {
        check_steps(&[
            (
                dispute(1, 1),
                Err(UnknownDeposit),
                "0.0000 0.0000 0.0000 false",
            ),
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
        ]);
    }

    #[test]
    fn resolve_or_chargeback_before_the_dispute() {
        let not_disputed = Err(NotDisputed);
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (
                chargeback(1, 1),
                not_disputed,
                "10.0000 0.0000 10.0000 false",
            ),
            (resolve(1, 1), not_disputed, "10.0000 0.0000 10.0000 false"),
            (dispute(1, 1), OK, "0.0000 10.0000 10.0000 false"),
        ]);
    }

    #[test]
    fn second_dispute_while_disputed() {
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (dispute(1, 1), OK, "0.0000 10.0000 10.0000 false"),
            (
                dispute(1, 1),
                Err(AlreadyDisputed),
                "0.0000 10.0000 10.0000 false",
            ),
        ]);
    }

    #[test]
    fn dispute_action_from_another_client() {
        let engine = check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (dispute(1, 1), OK, "0.0000 10.0000 10.0000 false"),
            (
                resolve(2, 1),
                Err(WrongClient),
                "0.0000 0.0000 0.0000 false",
            ),
            (
                chargeback(2, 1),
                Err(WrongClient),
                "0.0000 0.0000 0.0000 false",
            ),
        ]);
        assert_eq!(balances(&engine, 1), "0.0000 10.0000 10.0000 false");
    }

    #[test]
    fn dispute_on_a_rejected_transaction() {
        check_steps(&[
            (
                withdrawal(1, 1, "10"),
                Err(InsufficientFunds),
                "0.0000 0.0000 0.0000 false",
            ),
            (
                dispute(1, 1),
                Err(UnknownDeposit),
                "0.0000 0.0000 0.0000 false",
            ),
        ]);
    }

    #[test]
    fn only_deposits_can_be_disputed() {
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (withdrawal(1, 2, "4"), OK, "6.0000 0.0000 6.0000 false"),
            (
                dispute(1, 2),
                Err(UnknownDeposit),
                "6.0000 0.0000 6.0000 false",
            ),
        ]);
    }

    #[test]
    fn charged_back_deposit_never_changes_again() {
        let charged_back = Err(AlreadyChargedBack);
        let after = "0.0000 0.0000 0.0000 true";
        check_steps(&[
            (deposit(1, 1, "10"), OK, "10.0000 0.0000 10.0000 false"),
            (dispute(1, 1), OK, "0.0000 10.0000 10.0000 false"),
            (chargeback(1, 1), OK, after),
            (dispute(1, 1), charged_back, after),
            (resolve(1, 1), charged_back, after),
            (chargeback(1, 1), charged_back, after),
        ]);
    }

    // Balances that would go out of range.

    #[test]
    fn deposit_that_overflows_available_is_rejected_and_keeps_its_id_free() {
        let full = format!("{MAX} 0.0000 {MAX} false");
        check_steps(&[
            (deposit(1, 1, MAX), OK, &full),
            (deposit(1, 2, "0.0001"), Err(OutOfRange), &full),
            (
                withdrawal(1, 2, "0.0001"),
                OK,
                "922337203685477.5806 0.0000 922337203685477.5806 false",
            ),
        ]);
    }

    #[test]
    fn record_that_overflows_total_is_rejected() {
        let held = format!("0.0000 {MAX} {MAX} false");
        check_steps(&[
            (deposit(1, 1, MAX), OK, &format!("{MAX} 0.0000 {MAX} false")),
            (dispute(1, 1), OK, &held),
            (deposit(1, 2, "0.0001"), Err(OutOfRange), &held),
        ]);
    }

    #[test]
    fn dispute_that_overflows_held_is_rejected() {
        let before = format!("-922337203685477.5806 {MAX} 0.0001 false");
        check_steps(&[
            (deposit(1, 1, MAX), OK, &format!("{MAX} 0.0000 {MAX} false")),
            (withdrawal(1, 2, MAX), OK, "0.0000 0.0000 0.0000 false"),
            (deposit(1, 3, "0.0001"), OK, "0.0001 0.0000 0.0001 false"),
            (dispute(1, 1), OK, &before),
            (dispute(1, 3), Err(OutOfRange), &before),
        ]);
    }

    // Property tests: random sequences of records, checked after every record.

    /// Amounts up to 100, plus the occasional largest amount to reach the range checks.
    fn any_amount() -> impl Strategy<Value = Amount> {
        prop_oneof![
            9 => (1..=1_000_000_i64).prop_map(Amount::from_units),
            1 => Just(Amount::from_units(i64::MAX)),
        ]
    }

    /// Few clients and transaction IDs, so that records often collide.
    fn any_record() -> impl Strategy<Value = Record> {
        let kind = prop_oneof![
            3 => any_amount().prop_map(Kind::Deposit),
            2 => any_amount().prop_map(Kind::Withdrawal),
            2 => Just(Kind::Dispute),
            1 => Just(Kind::Resolve),
            1 => Just(Kind::Chargeback),
        ];
        (1..=3_u16, 1..=8_u32, kind).prop_map(|(client, tx, kind)| Record { client, tx, kind })
    }

    /// Checks what one record may change, given the engine before and after it.
    fn assert_valid_step(
        before: &Engine,
        after: &Engine,
        record: Record,
        outcome: Result<(), Rejection>,
    ) {
        for client in before.accounts.keys() {
            assert!(
                after.accounts.contains_key(client),
                "client {client} was removed"
            );
        }
        for (client, new) in &after.accounts {
            match before.accounts.get(client) {
                Some(old) => {
                    assert!(new.locked || !old.locked, "client {client} was unlocked");
                    if outcome.is_err() {
                        assert_eq!(old, new, "a rejected record changed client {client}");
                    }
                }
                None => {
                    assert_eq!(*client, record.client, "another client's account appeared");
                    if outcome.is_err() {
                        assert_eq!(*new, Account::default(), "a rejected record left balances");
                    }
                }
            }
        }

        if outcome.is_err() {
            assert_eq!(
                before.transactions, after.transactions,
                "a rejected record changed a transaction"
            );
        }
        if let (Ok(()), Kind::Deposit(_) | Kind::Withdrawal(_)) = (outcome, record.kind) {
            assert!(
                !before.transactions.contains_key(&record.tx),
                "ID {} applied twice",
                record.tx
            );
            assert_eq!(after.transactions.len(), before.transactions.len() + 1);
        } else {
            assert_eq!(after.transactions.len(), before.transactions.len());
        }
        if let (Ok(()), Kind::Withdrawal(_)) = (outcome, record.kind) {
            assert!(after.accounts[&record.client].available >= Amount::ZERO);
        }
        let was_locked = before
            .accounts
            .get(&record.client)
            .is_some_and(|account| account.locked);
        if was_locked && matches!(record.kind, Kind::Deposit(_) | Kind::Withdrawal(_)) {
            assert!(outcome.is_err(), "a locked account accepted a transaction");
        }

        // A stored deposit keeps its client and amount, and its state moves
        // only along the lifecycle.
        for (tx, old) in &before.transactions {
            let new = &after.transactions[tx];
            if let (
                StoredTx::Deposit {
                    client: old_client,
                    amount: old_amount,
                    state: old_state,
                },
                StoredTx::Deposit {
                    client: new_client,
                    amount: new_amount,
                    state: new_state,
                },
            ) = (old, new)
            {
                assert_eq!((old_client, old_amount), (new_client, new_amount));
                let allowed = old_state == new_state
                    || matches!(
                        (old_state, new_state),
                        (DisputeState::Undisputed, DisputeState::Disputed)
                            | (DisputeState::Disputed, DisputeState::Undisputed)
                            | (DisputeState::Disputed, DisputeState::ChargedBack)
                    );
                assert!(
                    allowed,
                    "deposit {tx} moved from {old_state:?} to {new_state:?}"
                );
            } else {
                assert_eq!(old, new, "transaction {tx} changed type");
            }
        }
    }

    proptest! {
        #[test]
        fn random_records_keep_every_invariant(records in prop::collection::vec(any_record(), 1..80)) {
            let mut engine = Engine::default();
            // Per client: applied deposits, minus applied withdrawals, minus
            // charged-back deposits.
            let mut expected_totals: BTreeMap<ClientId, Amount> = BTreeMap::new();

            for &record in &records {
                let before = engine.clone();
                let outcome = engine.apply(record);
                assert_invariants(&engine);
                assert_valid_step(&before, &engine, record, outcome);

                let total = expected_totals.entry(record.client).or_default();
                *total = match (outcome, record.kind) {
                    (Ok(()), Kind::Deposit(amount)) => total.checked_add(amount).unwrap(),
                    (Ok(()), Kind::Withdrawal(amount)) => total.checked_sub(amount).unwrap(),
                    (Ok(()), Kind::Chargeback) => {
                        let Some(StoredTx::Deposit { amount, .. }) = before.transactions.get(&record.tx)
                        else {
                            panic!("a chargeback was applied to something other than a deposit");
                        };
                        total.checked_sub(*amount).unwrap()
                    }
                    _ => *total,
                };
                let totals: BTreeMap<ClientId, Amount> = engine
                    .accounts()
                    .map(|(client, account)| (client, account.total()))
                    .collect();
                prop_assert_eq!(&totals, &expected_totals);
            }

            // The same records in the same order give the same accounts.
            let mut replay = Engine::default();
            for &record in &records {
                let _ = replay.apply(record);
            }
            prop_assert_eq!(replay.accounts, engine.accounts);
        }
    }
}
