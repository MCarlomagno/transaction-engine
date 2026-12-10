# Design

This document describes how the code is built and tested. For what the engine does, see [rules.md](rules.md).

## How it works

The engine makes one pass over the file. `Csv::records` checks the header, then yields each parsed record or malformed row with its line number. `run` applies each record as it arrives and reports rejections. After the reader reaches the end of the file, `Csv::write_accounts` prints the accounts.

The engine keeps two maps in memory:

- A `BTreeMap` of accounts by client ID, which gives the sorted output for free.
- A `HashMap` of applied transactions by ID. A deposit entry keeps its client, amount and dispute state, so a later dispute can find it. A withdrawal entry only marks its ID as used.

`Engine` checks transaction IDs and dispute states. `Account` calculates each new balance in `account.rs`. The engine applies the new account and transaction state once all checks pass.

### Amounts

An `Amount` is an `i64` that counts ten-thousandths, so `1.5` is stored as `15000`. The engine only adds and subtracts amounts, so integer arithmetic is exact and nothing is ever rounded. The engine uses no floating-point numbers.

The parser accepts plain digits with up to four decimal places, such as `1`, `1.5` or `0.0001`. It rejects signs, exponents and anything longer, so an amount is never silently rounded.

## Safety and error handling

- The crate forbids `unsafe` code.
- Every balance change uses checked arithmetic. If a record would push available, held or total out of range, the engine rejects it.
- Input never causes a panic. The one `expect` in the code calculates an account's total, which the range checks above keep valid.
- A record is applied completely or not at all. The engine checks every rule and calculates the new balances before it changes anything.
- `errors.rs` defines three enums and their messages through `thiserror`. `Malformed` describes a row that cannot be parsed. `Rejection` describes a parsed record that breaks an engine rule. `FatalError` stops the run.

## Efficiency

The engine streams the input: it holds one row at a time and reuses the same buffer for every row. The `csv` crate buffers reads, and the output goes through a `BufWriter`.

Memory grows with the number of applied transactions, because a dispute can point to any earlier deposit. With a release build, a generated file of one million rows took under a second and about 110 MB of memory.

## Tests

Unit tests live in the module that owns the behavior, including the tests for `run` in `src/lib.rs`. `tests/cli.rs` runs the binary against CSV fixtures.
