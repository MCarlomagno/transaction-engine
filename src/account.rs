use crate::amount::Amount;

/// A client's balances and lock state. [`Account::total`] calculates the total on demand.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Account {
    available: Amount,
    held: Amount,
    locked: bool,
}

impl Account {
    pub(crate) fn available(&self) -> Amount {
        self.available
    }

    pub(crate) fn held(&self) -> Amount {
        self.held
    }

    pub(crate) fn total(&self) -> Amount {
        // Only the engine creates accounts, and it rejects any record that
        // would put the total out of range.
        self.available
            .checked_add(self.held)
            .expect("total is always in range")
    }

    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    // Each balance change below returns `None` if available, held or total
    // would go out of range.

    pub(crate) fn deposit(self, amount: Amount) -> Option<Account> {
        self.with_balances(self.available.checked_add(amount)?, self.held)
    }

    pub(crate) fn withdraw(self, amount: Amount) -> Option<Account> {
        self.with_balances(self.available.checked_sub(amount)?, self.held)
    }

    /// Moves `amount` from available to held.
    pub(crate) fn hold(self, amount: Amount) -> Option<Account> {
        let available = self.available.checked_sub(amount)?;
        self.with_balances(available, self.held.checked_add(amount)?)
    }

    /// Moves `amount` from held back to available.
    pub(crate) fn release(self, amount: Amount) -> Option<Account> {
        let available = self.available.checked_add(amount)?;
        self.with_balances(available, self.held.checked_sub(amount)?)
    }

    /// Removes `amount` from held and locks the account.
    pub(crate) fn charge_back(self, amount: Amount) -> Option<Account> {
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
