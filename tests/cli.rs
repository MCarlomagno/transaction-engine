//! Runs the compiled binary on the files in `tests/fixtures`.
//!
//! Each fixture folder holds an `input.csv` and, for a successful run, the
//! `expected.csv` that the engine must write to standard output.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn fixture(name: &str, file: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", name, file]
        .iter()
        .collect()
}

fn run_engine(args: &[PathBuf]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_transactions-engine"))
        .args(args)
        .output()
        .expect("the engine binary runs")
}

/// Runs the engine on a fixture and checks that it succeeds, writes the
/// expected output and reports the given number of rejected records.
fn check_fixture(name: &str, rejected: usize) {
    let output = run_engine(&[fixture(name, "input.csv")]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{name} failed: {stderr}");

    let expected = fs::read_to_string(fixture(name, "expected.csv")).unwrap();
    assert_eq!(stdout, expected, "output of {name}");
    assert_eq!(
        stderr.lines().count(),
        rejected,
        "rejections in {name}:\n{stderr}"
    );
}

/// Checks that the engine exits with an error and writes nothing to standard output.
fn assert_fatal(output: Output) {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn quick_example_from_the_spec() {
    check_fixture("quick_example", 0);
}

#[test]
fn dispute_after_withdrawal() {
    check_fixture("dispute_after_withdrawal", 0);
}

#[test]
fn dispute_again_after_resolve() {
    check_fixture("dispute_again_after_resolve", 0);
}

#[test]
fn resolve_before_dispute() {
    check_fixture("resolve_before_dispute", 1);
}

#[test]
fn locked_account() {
    check_fixture("locked_account", 2);
}

/// Whitespace, extra columns, blank lines, four decimal places and
/// unordered clients.
#[test]
fn formatting() {
    check_fixture("formatting", 0);
}

#[test]
fn windows_line_endings() {
    check_fixture("windows_line_endings", 0);
}

/// Every row from line 3 to line 17 is rejected: insufficient funds, unknown
/// type, missing amount, too many decimals, negative amount, zero amount,
/// unreadable client, reused ID, unknown deposit, wrong client, insufficient
/// funds for a new client, resolve without a dispute, too few fields,
/// an undeclared column, and a quoted amount with a thousands separator.
#[test]
fn rejected_records() {
    check_fixture("rejected_records", 15);
}

#[test]
fn header_only() {
    check_fixture("header_only", 0);
}

#[test]
fn wrong_header_is_fatal() {
    assert_fatal(run_engine(&[fixture("wrong_header", "input.csv")]));
}

#[test]
fn missing_file_is_fatal() {
    let output = run_engine(&[fixture("no_such_fixture", "missing\nfile.csv")]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1);
    assert!(stderr.contains("missing\\nfile.csv"));
    assert_fatal(output);
}

#[test]
fn missing_argument_is_fatal() {
    assert_fatal(run_engine(&[]));
}

#[test]
fn extra_argument_is_fatal() {
    let input = fixture("quick_example", "input.csv");
    assert_fatal(run_engine(&[input.clone(), input]));
}
