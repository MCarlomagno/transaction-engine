# AGENTS.md

## The project

A toy payments engine in Rust. It reads a CSV file of records, applies them to one account per client in a single pass, and prints the accounts as CSV.

The command line is fixed: `cargo run -- path/to/input.csv > accounts.csv`. Rejection messages and errors go to standard error.

## Check your work

Run these three commands before you call a change done. All of them must pass.

```bash
cargo test
```

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Tests and backward compatibility

This project is in development. Build for the current spec and skip backward-compatibility code.

Keep tests focused on payment rules, balance invariants, and the CSV and CLI contracts. Skip standalone regression tests for individual bug fixes. If a fix affects a rule that already has a test, update that test.

When we agree to change behavior, update the code and spec together. Revise or remove tests that assert the old behavior.

## Keep the spec in step with the code

The spec describes the engine's behavior, and the code must match it. When a change alters behavior, update the spec in the same change.

1. Before you change behavior, read the spec section that covers it.
2. If the code and the spec disagree, or the change conflicts with an assumption in `spec/assumptions.md`, stop and ask which one is right. Don't pick one quietly.
3. Make the change, then update every document in `spec/` that it affects.
4. In your summary, name the spec documents you changed, or say that none needed a change.

## Rules the code must keep

- **Amounts are exact.** Use `Amount` for every amount, never `f32` or `f64`. Add and subtract with `checked_add` and `checked_sub`, and reject the record if the result is out of range.
- **No `unsafe` code.** Both crates forbid it.
- **Input never causes a panic.** Outside tests, don't use `unwrap`, `expect` or indexing that input can make fail. The code has one `expect`, in `Account::total`, and the range checks keep it valid.
- **Balance, lock and transaction changes are atomic.** Create the account when a well-formed record first names a client. Validate the record and calculate balances before changing funds, the lock or transaction history.
- **A rejected record doesn't stop the run.** Write one diagnostic line to standard error for each rejection. A completed run exits with code 0. Argument, header and input I/O errors exit non-zero before accounts are written. Write failures also exit non-zero and may leave partial account output.
- **One pass, in input order.** Don't sort, buffer or retry records, and don't load the whole file into memory.
- **Every rejection has a named reason.** A new reason is a new variant of `Rejection` or `Malformed`, with its message defined through `thiserror`.
