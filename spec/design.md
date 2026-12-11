# Design

The engine processes one CSV file in a single pass. Each record sees the effects of earlier records in file order. The engine never retries a rejected record.

## Input and output

Run `cargo run -- path/to/input.csv > accounts.csv`.

- The first nonblank line is a UTF-8 header starting with `type,client,tx,amount`. Extra columns are optional and must be declared in the header (128 columns maximum). Each record occupies one physical line of up to 64 KiB, excluding its line ending.
- Every record needs a lowercase type, a `u16` client ID and a `u32` transaction ID. The reader trims fields and checks UTF-8 in the fields the record uses. Deposits and withdrawals require a positive amount written in digits with an optional decimal fraction of one to four digits. Dispute actions ignore `amount` and may omit it.
- Output starts with `client,available,held,total,locked`, followed by one row per account in ascending client ID order. Amounts have four decimal places and `locked` is `true` or `false`.

## Payment rules

A deposit or withdrawal requires an unlocked account and an ID unused by any client. Only an applied deposit or withdrawal reserves its ID. Dispute actions use the original amount of an earlier deposit owned by the same client. They can still apply on a locked account.

| Record | Effect |
|---|---|
| `deposit` | Add the amount to available funds and store the deposit as undisputed. |
| `withdrawal` | Subtract the amount from available funds if they cover it. |
| `dispute` | Move an undisputed deposit's amount from available to held. Available can become negative. |
| `resolve` | Move a disputed deposit's amount back to available. The deposit can be disputed again. |
| `chargeback` | Remove a disputed deposit's amount from held and permanently lock the account. The chargeback is final. |

Held funds equal the sum of the client's deposits under dispute. Total equals available plus held.

## Accounts and transactions

The first well-formed record for a client creates an empty, unlocked account before payment checks. A rejected withdrawal can therefore leave an empty account. A malformed row creates none.

`Amount` counts ten-thousandths in an `i64`. The engine uses checked addition and subtraction and rejects a record if available, held or total would go out of range. Balances, the lock and transaction history change together after all checks pass.

A `BTreeMap` keeps accounts in client ID order. A `HashMap` stores each applied deposit's client, amount and dispute state by transaction ID. For withdrawals it only records that the ID is used.

## Errors

For each rejected record, the engine writes one line to standard error with the physical line number and reason, then continues. A completed run exits with status 0 even with rejections.

Argument, header and input I/O errors stop the run before any accounts are written. The engine flushes rejection diagnostics before writing accounts, so a diagnostic write or flush failure also leaves standard output empty. A failure writing or flushing the account table can leave partial output. All of these errors exit non-zero.
