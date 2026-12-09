# Transactions engine

A toy payments engine. It reads a CSV file of deposits, withdrawals and disputes, applies them to one account per client, and prints the final state of every account as CSV.

The [spec/](spec/README.md) folder describes how the engine behaves, and [spec/design.md](spec/design.md) explains how the code is built, kept safe and tested.

## Run this project

Run the engine on one of the test inputs in `tests/fixtures/`:

```bash
cargo run -- tests/fixtures/quick_example/input.csv
```

It prints the accounts to standard output, sorted by client ID, with four decimal places:

```csv
client,available,held,total,locked
1,70.0000,0.0000,70.0000,false
2,0.0000,50.0000,50.0000,false
```

To save the accounts to a file, redirect standard output. Rejection messages and Cargo's build messages go to standard error, so they stay out of the file:

```bash
cargo run -- tests/fixtures/quick_example/input.csv > accounts.csv
```

For a large file, build in release mode once and then run the binary directly:

```bash
cargo build --release
```

```bash
./target/release/transactions-engine tests/fixtures/quick_example/input.csv > accounts.csv
```

## Test it

To run every test, run:

```bash
cargo test
```

Each property test tries 256 random cases by default. To try more, set `PROPTEST_CASES`:

```bash
PROPTEST_CASES=10000 cargo test --lib
```
