# Input and output

The engine reads one CSV file and writes one CSV table to standard output.

## Input

The first nonblank row is the header. Each nonblank row after it is one record. Every record uses the type and both IDs. Deposits and withdrawals also use the amount.

| Position | Column | Content |
|---|---|---|
| 1 | `type` | `deposit`, `withdrawal`, `dispute`, `resolve` or `chargeback` |
| 2 | `client` | The client ID, an unsigned 16-bit integer |
| 3 | `tx` | The transaction ID, an unsigned 32-bit integer |
| 4 | `amount` | The amount. Required for a deposit or a withdrawal. Not used for a dispute action. |

Example:

```csv
type, client, tx, amount
deposit, 1, 1, 1.0
withdrawal, 1, 2, 0.5
dispute, 1, 1,
```

### How the engine reads a row

- The entire header must be valid UTF-8, including any extra columns. Its first four fields must be `type`, `client`, `tx` and `amount`, in that order. A missing, unreadable or wrong header is a [fatal error](rules.md#fatal-errors).
- The CSV reader handles quoting before the engine trims surrounding whitespace. An opening quote must be the first byte of the field. For example, `,"1.5"` supplies a valid amount. In `, "1.5"` the quotes are literal and the amount is invalid.
- Quoted fields can contain commas and line breaks. Within a quoted field, two consecutive quotes represent one literal quote. At end of file the reader finishes an open quoted field, so a final amount written as `"5` is accepted as `5`.
- Empty lines and records consisting of one empty or whitespace-only field after trimming are skipped, including `""`. This applies before and after the header.
- On data rows, only the fields used by the record must be valid UTF-8. Invalid bytes in a fifth or later column, or in the amount field of a dispute, resolve or chargeback, are ignored. CSV quoting still determines where fields and records end.
- Type names are lowercase and must match exactly. `Deposit` and `DEPOSIT` are unknown types.
- After the header, a nonblank record with fewer than three fields or invalid UTF-8 in a required field is malformed.

### The amount field

A deposit or a withdrawal must have a valid amount. If the amount is empty or missing, the record is malformed.

A dispute action can leave the amount empty or omit the fourth field. If it has an amount anyway, the engine ignores it and uses the amount of the stored deposit.

## Amounts

The amount of a deposit or a withdrawal is valid when:

- Its text is one or more digits, optionally followed by a decimal point and one to four digits.
- Its value is greater than zero.
- Its value is inside the range the engine can represent.

Signs, exponents and thousands separators aren't allowed.

| Text | Valid | Reason |
|---|---|---|
| `1` | Yes | |
| `1.5` | Yes | |
| `0.0001` | Yes | |
| `007.50` | Yes | Leading zeros are digits |
| `0` and `0.0000` | No | Not greater than zero |
| `-1.0` and `+1.0` | No | Sign |
| `1.23456` and `1.50000` | No | More than four digits after the decimal point |
| `.5` and `5.` | No | Digits are required on both sides of the decimal point |
| `1e2` | No | Exponent |
| `1,000.50` | No | Thousands separator |

The engine rejects a record with an invalid amount. It never rounds an amount.

Rounding is never needed, because the engine only adds and subtracts amounts. Adding or subtracting values with at most four decimal places can't produce a fifth.

## Output

After the engine has processed the whole input, it writes one CSV table to standard output:

| Column | Content |
|---|---|
| `client` | The client ID |
| `available` | The available funds |
| `held` | The held funds |
| `total` | Available plus held |
| `locked` | `true` or `false` |

The input example above produces this output.

```csv
client,available,held,total,locked
1,-0.5000,1.0000,0.5000,false
```

The output follows these rules:

- The first row is the header `client,available,held,total,locked`.
- There is one row per account, including accounts with zero balances.
- Rows are sorted by client ID, from lowest to highest.
- Every amount has exactly four decimal places, as in `1.5000`, `0.0000` and `-80.0000`.
- Available and total can be negative. Held can't.
- If there are no accounts, the output is only the header row.
- Argument, header and input I/O errors leave standard output empty. If writing or flushing the account table fails, the process exits non-zero and part of the table may already have reached standard output.
