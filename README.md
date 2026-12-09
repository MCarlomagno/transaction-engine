# Transactions engine

A toy payments engine. It reads a CSV file of deposits, withdrawals and disputes, applies them to one account per client, and prints the final state of every account as CSV.

The full behavior is described in [spec/](spec/README.md). This README covers how to run the engine and how the code is built.

## Run it

```bash
cargo run -- transactions.csv > accounts.csv
```

The input file is the only argument. The accounts go to standard output, sorted by client ID, with four decimal places:

```csv
client,available,held,total,locked
1,70.0000,0.0000,70.0000,false
2,0.0000,50.0000,50.0000,false
```

If a record breaks a rule, the engine skips it, writes one line to standard error and carries on:

```text
rejected record near line 3: insufficient available funds
```

The engine stops with a non-zero exit code, and writes nothing to standard output, only when it can't read the input: a missing argument or file, an I/O error, or a missing or wrong header row.

## Test it

```bash
cargo test
```

The tests cover four levels:

- **Unit tests** in each module check amount parsing and formatting, row parsing, and every engine rule.
- **Engine tests** replay the worked examples in [spec/rules.md](spec/rules.md#worked-examples) one record at a time. After each record they check the outcome, the balances and the [invariants](spec/invariants.md), such as "held equals the sum of disputed deposits".
- **Property tests** use `proptest` to generate random sequences of records with few clients and transaction IDs, so records often collide. After every record they check the invariants, that a rejected record changes nothing, that a locked account accepts no transactions, and that each total matches the applied history. Other property tests check that amount parsing never panics and that any rows after a valid header produce well-formed output.
- **End-to-end tests** in `tests/cli.rs` run the compiled binary on the files in `tests/fixtures/` and compare its output with the expected file.

## How it works

The engine makes one pass over the file. For each row it parses a record, applies it or rejects it, and moves on. After the last row it prints the accounts.

| File | What it does |
|---|---|
| `src/main.rs` | Reads the argument, opens the file and sets the exit code |
| `src/lib.rs` | Reads rows, checks the header, reports rejections and writes the output |
| `src/record.rs` | Turns one CSV row into a `Record`, or explains why it's malformed |
| `src/engine.rs` | Holds the accounts and the applied transactions, and applies the rules |
| `src/amount.rs` | `Amount`, an exact decimal with four places |

The engine keeps two maps in memory:

- A `BTreeMap` of accounts by client ID, which gives the sorted output for free.
- A `HashMap` of applied transactions by ID. A deposit entry keeps its client, amount and dispute state, so a later dispute can find it. A withdrawal entry only marks its ID as used.

### Amounts

An `Amount` is an `i64` that counts ten-thousandths, so `1.5` is stored as `15000`. The engine only adds and subtracts amounts, so integer arithmetic is exact and nothing is ever rounded. The engine uses no floating-point numbers.

The parser accepts plain digits with up to four decimal places, such as `1`, `1.5` or `0.0001`. It rejects signs, exponents and anything longer, so an amount is never silently rounded.

### Using the types

- A record's kind is an enum. Only `Deposit` and `Withdrawal` carry an amount, so a deposit without one can't reach the engine.
- An account's balances are private to the engine. Total isn't stored: it's always calculated as available plus held.
- A deposit's dispute state is an enum with three values, and the engine changes it only along the lifecycle in [spec/rules.md](spec/rules.md#what-the-engine-stores).

## Safety and error handling

- The crate forbids `unsafe` code.
- Every balance change uses checked arithmetic. If a record would push available, held or total out of range, the engine rejects it.
- Input never causes a panic. The one `expect` in the code calculates an account's total, which the range checks above keep valid.
- A record is applied completely or not at all. The engine checks every rule and calculates the new balances before it changes anything.
- Errors are three enums, with messages defined through `thiserror`: `Malformed` for rows that can't be parsed, `Rejection` for rows that break a rule, and `FatalError` for input that can't be read.

## Efficiency

The engine streams the input: it holds one row at a time and reuses the same buffer for every row. The `csv` crate buffers reads, and the output goes through a `BufWriter`.

Memory grows with the number of applied transactions, because a dispute can point to any earlier deposit. With a release build, a generated file of one million rows took under a second and about 110 MB of memory.

## Assumptions

The requirements leave some cases open. The main decisions are:

- Only deposits can be disputed.
- A dispute can make available funds negative, when the client already withdrew the disputed funds.
- A deposit can be disputed again after a resolve, but never after a chargeback.
- A locked account rejects deposits and withdrawals, but still processes disputes, resolves and chargebacks.
- A dispute action is rejected if it arrives before the record it depends on, or names a different client than the deposit's owner.
- A reused transaction ID is rejected.
- Any record that isn't malformed creates the client's account, even if the engine then rejects the record.

[spec/decisions.md](spec/decisions.md) lists every decision with its reason.

## Left for later

- **Memory.** The map of applied transactions is the first thing to look at for very large inputs.
- **Concurrency.** The engine reads one input on one thread. Serving many input streams at once is the next step.
- **Rejection output.** Standard error isn't buffered, so an input where most rows are rejected spends time writing messages.

## Dependencies

- [`csv`](https://crates.io/crates/csv) reads the input.
- [`thiserror`](https://crates.io/crates/thiserror) defines the error messages.
- [`proptest`](https://crates.io/crates/proptest) generates the inputs for the property tests. It's a test-only dependency.
