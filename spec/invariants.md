# Invariants

An invariant is a property that is true after every record, whether the engine applied the record or rejected it.

Use this list as a test checklist. Each invariant should have at least one test.

The dispute states named here (Undisputed, Disputed and Charged back) are described in [What the engine stores](rules.md#what-the-engine-stores).

## Accounts

1. Total equals available plus held. The engine stores available and held, and calculates total.
2. Held equals the sum of the client's deposits that are Disputed. This means that held is never negative.
3. Total equals the client's applied deposits, minus the applied withdrawals, minus the deposits that are Charged back.
4. A withdrawal never makes available negative. Only a dispute can.
5. A locked account stays locked.
6. An account is locked if, and only if, at least one of its deposits is Charged back.
7. An account is never removed. Once it exists, it appears in the output.

## Deposits

8. A stored deposit never changes its client or its amount. Only its dispute state changes.
9. A deposit that is Charged back never changes state again.
10. A deposit changes state in only three ways: from Undisputed to Disputed, from Disputed to Undisputed, and from Disputed to Charged back.

## Processing

11. No two applied transactions share an ID, whatever their type or client.
12. A rejected record changes no balance, lock, stored deposit or used transaction ID. The only thing it can do is create an empty account.
13. A record's changes to balances, the account lock and transaction history take effect together after validation.
14. The same header and the same records in the same order always produce the same accounts.

## Amounts

15. Every stored and reported amount is an exact decimal with at most four decimal places. The engine uses no floating-point arithmetic.
16. Arithmetic never wraps around. The engine rejects a record that would move available, held or total outside the range of amounts it can represent.
