# Processing rules

This document describes what the engine does with each record. It uses three terms throughout:

- A **record** is one row of the input.
- A **transaction** is a deposit or a withdrawal. It has its own transaction ID and amount.
- A **dispute action** is a dispute, a resolve or a chargeback. It points to one deposit by transaction ID.

## How the engine reads records

The engine reads records one at a time, in the order they appear in the input. Input order is chronological order, so the engine never sorts, buffers or goes back to a record. Transaction IDs only identify transactions. They say nothing about order.

Each record is either applied or rejected:

- An applied record changes the state as described in this document.
- A rejected record is skipped. It changes no balance, lock, stored deposit or used transaction ID. The only thing it can do is [create an empty account](#when-an-account-is-created).

The engine checks a record against the state at the moment the record arrives. A record that would be valid later is rejected now and isn't retried.

## What the engine stores

- One account per client, with its available funds, held funds and locked flag.
- Every applied deposit, by transaction ID, with its client, amount and dispute state.
- The transaction ID of every applied withdrawal.

An applied deposit or withdrawal reserves its ID across all clients. A rejection leaves an unused ID available and preserves any transaction already stored under a used ID.

A stored deposit is in one of three dispute states:

```text
              dispute                 chargeback
Undisputed ───────────►  Disputed  ──────────────►  Charged back (final)
     ▲                      │
     └────── resolve ───────┘
```

## What each record does

| Record | Available | Held | Total | Locked |
|---|---|---|---|---|
| Deposit | Increases | No change | Increases | No change |
| Withdrawal | Decreases | No change | Decreases | No change |
| Dispute | Decreases | Increases | No change | No change |
| Resolve | Increases | Decreases | No change | No change |
| Chargeback | No change | Decreases | Decreases | Becomes true |

A transaction changes the balances by its own amount. A dispute action changes them by the amount of the deposit it points to.

The sections below say when the engine rejects each record. The engine also rejects any record that would move available, held or total outside the range of amounts it can represent.

### Deposit

A deposit adds its amount to available. The engine stores the deposit as Undisputed so that the client can dispute it later.

The engine rejects a deposit when:

- The amount is invalid. See [Amounts](input-output.md#amounts).
- The transaction ID is already used.
- The account is locked.

### Withdrawal

A withdrawal subtracts its amount from available. The engine records its transaction ID as used.

The engine rejects a withdrawal when:

- The amount is invalid.
- The transaction ID is already used.
- The account is locked.
- The amount is greater than available. Held funds don't count.

### Dispute

A dispute moves the deposit's amount from available to held. The deposit becomes Disputed.

The engine rejects a dispute when:

- The transaction ID doesn't belong to a stored deposit. This includes the ID of a withdrawal, because only a deposit can be disputed.
- The deposit belongs to a different client than the one named in the record.
- The deposit is already Disputed or Charged back.

A dispute can make available negative. This happens when the client has already withdrawn the disputed funds.

A deposit can be disputed again after a resolve, but never after a chargeback.

### Resolve

A resolve moves the deposit's amount back from held to available. The deposit becomes Undisputed again.

The engine rejects a resolve when:

- The transaction ID doesn't belong to a stored deposit.
- The deposit belongs to a different client than the one named in the record.
- The deposit isn't Disputed.

### Chargeback

A chargeback removes the deposit's amount from held, locks the account and marks the deposit as Charged back. Available doesn't change, so total drops by the deposit's amount.

The engine rejects a chargeback in the same cases as a resolve.

## When an account is created

The engine creates an account the first time a record that isn't [malformed](#rejected-records) names its client. The new account has zero available, zero held and isn't locked.

The engine creates the account before it checks the record's rules, so a rejected record can leave an empty account behind. For example:

- A withdrawal for a new client, rejected for insufficient funds.
- A dispute action for a new client that names an unknown transaction.
- A dispute action for a new client that names another client's deposit.

A malformed record never creates an account.

An empty account appears in the output with zero balances. This follows the requirement "if a client does not exist, create a new record" literally.

## Locked accounts

A chargeback locks the account, and no record unlocks it.

A locked account rejects every deposit and every withdrawal. It still processes dispute actions on its stored deposits, because the bank must be able to finish open disputes and accept new ones.

## Rejected records

The engine rejects a record for one of three kinds of reason:

| Kind | Examples |
|---|---|
| Malformed | Unknown type, unreadable client ID or transaction ID, invalid or missing amount on a transaction |
| Business rule | Insufficient available funds, locked account, transaction ID already used |
| Bad reference | A dispute action for a deposit that doesn't exist, belongs to another client or is in the wrong dispute state |

A record is malformed when it exceeds the [CSV size or column limits](input-output.md#how-the-engine-reads-a-row), has invalid quoting, contains invalid UTF-8 in a required field, names an unknown type, has an unreadable client or transaction ID, or supplies an invalid or missing amount for a deposit or withdrawal.

The engine skips each rejected record and writes one diagnostic line to standard error. The message gives its physical input line number, counting from 1 and including blank lines, and the reason. A field preview includes up to 64 Unicode characters, escapes control characters and ends in `…` when truncated. Processing continues with the next physical line.

A completed run exits with code 0 even if it rejected records.

## Fatal errors

The CLI exits with a non-zero status on a fatal error and reports it on standard error when that stream is available.

The CLI requires exactly one input path. Missing or extra arguments, a file that cannot be opened, a read failure at any point, or a missing, wrong or unreadable header all stop the run before any accounts are written.

A failure writing or flushing rejection diagnostics is fatal. The engine flushes pending diagnostics before it writes accounts. It also flushes earlier rejections if a later input read fails. A failure writing or flushing the account table is also fatal. If standard output fails partway through the table, the reader may already have received the header and some account data.

## Dispute actions that arrive at the wrong time

The engine never waits for a record that a dispute action depends on. It checks the dispute action against the current state and rejects it if the state doesn't allow it.

| Situation | What happens |
|---|---|
| A dispute arrives before the deposit it names | The dispute is rejected. The later deposit is stored as Undisputed. |
| A resolve or chargeback arrives before the dispute | It's rejected. The later dispute opens normally and stays open. |
| A second dispute arrives while the deposit is Disputed | It's rejected. The funds are held once. |
| A dispute action names a client that doesn't own the deposit | It's rejected. |
| A dispute action names an ID whose only transaction was rejected | The action is rejected because there is no stored deposit with that ID. |
| A duplicate transaction was rejected after a deposit with the same ID was applied | The action still refers to the original deposit and follows its usual ownership and dispute-state rules. |

## Worked examples

Each table shows one account after each record.

### Dispute after the funds were withdrawn

| Record | Available | Held | Total | Locked |
|---|---|---|---|---|
| deposit, client 1, tx 1, 100 | 100 | 0 | 100 | false |
| withdrawal, client 1, tx 2, 80 | 20 | 0 | 20 | false |
| dispute, client 1, tx 1 | -80 | 100 | 20 | false |
| chargeback, client 1, tx 1 | -80 | 0 | -80 | true |

### Resolve, then dispute again

| Record | Available | Held | Total | Locked |
|---|---|---|---|---|
| deposit, client 1, tx 1, 50 | 50 | 0 | 50 | false |
| dispute, client 1, tx 1 | 0 | 50 | 50 | false |
| resolve, client 1, tx 1 | 50 | 0 | 50 | false |
| dispute, client 1, tx 1 | 0 | 50 | 50 | false |

### Resolve before its dispute

| Record | Available | Held | Total | Locked |
|---|---|---|---|---|
| deposit, client 1, tx 1, 50 | 50 | 0 | 50 | false |
| resolve, client 1, tx 1 (rejected) | 50 | 0 | 50 | false |
| dispute, client 1, tx 1 | 0 | 50 | 50 | false |

### Records on a locked account

| Record | Available | Held | Total | Locked |
|---|---|---|---|---|
| deposit, client 1, tx 1, 30 | 30 | 0 | 30 | false |
| deposit, client 1, tx 2, 20 | 50 | 0 | 50 | false |
| dispute, client 1, tx 1 | 20 | 30 | 50 | false |
| chargeback, client 1, tx 1 | 20 | 0 | 20 | true |
| deposit, client 1, tx 3, 10 (rejected) | 20 | 0 | 20 | true |
| withdrawal, client 1, tx 4, 5 (rejected) | 20 | 0 | 20 | true |
| dispute, client 1, tx 2 | 0 | 20 | 20 | true |
