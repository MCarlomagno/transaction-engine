# Transactions Engine

A toy payments engine. It reads payment records in chronological order, keeps one account per client, and reports the final state of every account.

## Language

### Input

**Record**:
One row of the input. It is either a transaction or a dispute action.
_Avoid_: Event, line, entry

**Transaction**:
A deposit or a withdrawal. It moves funds and has its own transaction ID and amount.
_Avoid_: Calling a dispute, resolve or chargeback record a transaction

**Deposit**:
A transaction that adds funds to a client's account.

**Withdrawal**:
A transaction that takes funds out of a client's account.

**Dispute action**:
A dispute, resolve or chargeback record. It has no ID or amount of its own and points to one deposit by transaction ID.

### Accounts

**Client**:
The owner of exactly one account, identified by a client ID.
_Avoid_: Customer, user

**Account**:
A client's balance record, made of available funds, held funds and a locked flag.

**Available**:
Funds the client can withdraw. Can be negative.

**Held**:
Funds set aside while the deposits they came from are under dispute. Never negative.

**Total**:
Available plus held. Always calculated from those two.

**Locked**:
The permanent state of an account after a chargeback.
_Avoid_: Frozen

### Disputes

**Dispute**:
An open claim that a deposit was a mistake. A deposit has at most one open dispute at a time, and can be disputed again after a resolve.

**Resolve**:
One of the two ways a dispute ends. The claim is dropped and the held funds become available again.

**Chargeback**:
The other way a dispute ends. The deposit is reversed, so the held funds leave the account and the account becomes locked.

### Outcomes

**Applied**:
The outcome of a record that met every rule and changed the state.
_Avoid_: Processed, accepted, succeeded

**Rejected**:
The outcome of a record that broke a rule and was skipped. The record can be malformed, break a business rule, or point to a deposit that can't take that dispute action.
_Avoid_: Ignored, failed, dropped

## Relationships

- Every **record** is either **applied** or **rejected**.
- A **client** has exactly one **account**.
- A **transaction** belongs to exactly one **client**.
- A **dispute action** points to exactly one **deposit**, and must name the **client** that owns it.
- A **deposit** has zero or one open **dispute**. A **withdrawal** never has one.
- A **dispute** ends in exactly one of two ways: a **resolve** or a **chargeback**.

## Example dialogue

> **Dev:** A dispute record arrives for transaction 7, but 7 is a withdrawal. Do we hold funds?
>
> **Domain expert:** No. Only a deposit can be under dispute, so that record is rejected.
>
> **Dev:** And if 7 is a deposit of 100, but the client already withdrew 80 of it?
>
> **Domain expert:** The dispute still opens. Held becomes 100 and available becomes -80. Total stays at 20.
>
> **Dev:** Then a chargeback arrives.
>
> **Domain expert:** The 100 leaves the account. Held is 0, total is -80, and the account is locked.
>
> **Dev:** Could a resolve still arrive for 7 after that?
>
> **Domain expert:** It would be rejected. A chargeback is final for that deposit.

## Flagged ambiguities

- "Transaction" is often used for every row of the input. Here it means only a deposit or a withdrawal. A row of any kind is a record.
- "Dispute" can mean the input row or the open claim. Here a dispute is the open claim, and the row is a "dispute record".
- "Frozen" and "locked" describe the same account state. Use "locked".
