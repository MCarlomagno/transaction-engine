# Assumptions

For the payment rules, see the [engine specification](README.md#payment-rules).

## Accounts and payments

- Each file starts with an empty ledger. Its accounts and payment history must fit in memory for the whole run.
- A client's first well-formed row opens an empty, unlocked account, even if the payment fails. A malformed row creates no account.
- Only a successful deposit belonging to the named client can be disputed. The hold covers the full deposit even after a withdrawal. If the hold makes available funds negative, that balance shows the shortfall while the claim is open.
- Each dispute action applies to the deposit's current state. If a resolved deposit is disputed again, another resolve for the same `tx` closes the new dispute.
- The system can open and settle disputes on a locked account. Unlocking it would require manual review, outside the scope of this project.

## Input and output

Run `cargo run -- path/to/input.csv > accounts.csv`.

- The first nonblank line must be the UTF-8 header `type,client,tx,amount`. An extra column in the header stops the run. An extra field in a data row rejects that row, even if the field is empty.
- Each record fits on one physical line of up to 64 KiB, excluding its line ending. The reader trims fields and checks UTF-8 in the fields it uses.
- Every record needs a lowercase type, a `u16` client ID and a `u32` transaction ID. Deposit and withdrawal amounts must be positive. Use digits with an optional decimal fraction of one to four digits. Dispute actions ignore `amount` and may omit it.
- Standard output starts with `client,available,held,total,locked`, followed by one row per account in ascending client ID order. Amounts have four decimal places and `locked` is `true` or `false`.
- Each rejected record produces one line on standard error with the physical line number and reason. Processing continues and a completed run exits with status 0.
- Argument, header and file read errors leave standard output empty, as does a failure to write or flush rejection messages. A failure to write or flush the account CSV can leave partial output. These errors return a nonzero exit code.
