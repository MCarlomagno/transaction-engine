# Design

This document describes how the code is built and tested. For what the engine does, see [rules.md](rules.md).

## How it works

The engine makes one pass over the file. `CsvInput` reads physical lines, tracks their line numbers and validates quoting. `Csv::records` validates the whole header as UTF-8 and uses its width to check each data row. `Record` decodes only the fields it needs. `run` applies each parsed record and reports rejections. At the end of the input it flushes the rejection writer before `Csv::write_accounts` prints the accounts.

The engine keeps two maps in memory:

- A `BTreeMap` of accounts by client ID, which gives the sorted output for free.
- A `HashMap` of applied transactions by ID. A deposit entry keeps its client, amount and dispute state, so a later dispute can find it. A withdrawal entry only marks its ID as used.

`Engine` creates an empty account when a well-formed record first names a client. It then checks transaction IDs and dispute states. `Account` calculates each new balance in `account.rs`.

### Amounts

An `Amount` is an `i64` that counts ten-thousandths, so `1.5` is stored as `15000`. The engine only adds and subtracts amounts, so integer arithmetic is exact and nothing is ever rounded. The engine uses no floating-point numbers.

The parser accepts plain digits with up to four decimal places, such as `1`, `1.5` or `0.0001`. It rejects signs, exponents and anything longer, so an amount is never silently rounded.

## Safety and error handling

- The crate forbids `unsafe` code.
- Every balance change uses checked arithmetic. If a record would push available, held or total out of range, the engine rejects it.
- Input never causes a panic. The one `expect` in the code calculates an account's total, which the range checks above keep valid.
- Balance, lock and stored-transaction changes take effect together after all checks pass. A rejected, well-formed record for a new client can leave the empty account created before those checks.
- `errors.rs` defines three enums and their messages through `thiserror`. `Malformed` describes a row that cannot be parsed. `Rejection` describes a parsed record that breaks an engine rule. `FatalError` stops the run.

## Efficiency

The reader reuses buffers for the physical line, the field being decoded and the fields of the current record. It reads from a `BufReader` and retains up to one byte beyond the [line limit](input-output.md#how-the-engine-reads-a-row) to detect overflow. It consumes the rest of an oversized line in chunks. The CLI buffers both account output and rejection diagnostics. An input filename in a file-open error is escaped so the diagnostic stays on one line.

Memory grows with the number of applied transactions, because a dispute can point to any earlier deposit. With a release build, a generated file of one million rows took under a second and about 110 MB of memory.

## Tests

Unit tests live in the module that owns the behavior, including the tests for `run` in `src/lib.rs`. `tests/cli.rs` runs the binary against CSV fixtures.
