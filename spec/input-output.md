# Input and output

The engine reads one CSV file and writes one CSV table to standard output.

## Input

The first nonblank line is the header. Each nonblank physical line after it is one record. LF, CRLF and CR are all line endings. The last line may end at EOF. The file may start with a UTF-8 byte-order mark. Every record uses the type and both IDs. Deposits and withdrawals also use the amount.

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

- A physical line may contain up to 65,536 bytes (64 KiB), counting quotes, commas and any initial byte-order mark. The line ending is excluded. This limit applies before blank lines are skipped. An oversized line before the header is fatal. After the header it produces one rejection, and processing resumes on the next line.
- The entire header must be valid UTF-8. It has 4 to 128 fields, starting with `type`, `client`, `tx` and `amount` in that order. The remaining header fields declare optional columns. A missing, unreadable or malformed header is a [fatal error](rules.md#fatal-errors).
- A data row may omit optional fields. A row with more fields than the header is malformed. A trailing comma contributes one empty field.
- A quoted field starts with a quote at its first byte and closes on the same physical line. Inside it, commas are data and two consecutive quotes represent one quote. The closing quote must be followed immediately by a comma or the end of the line. A quote inside an unquoted field, text after a closing quote, or an unclosed quote makes the line malformed.
- After decoding a field, the engine trims surrounding whitespace. For example, `," 1.5 "` supplies a valid amount. A space before the opening quote in `, "1.5"` makes the line malformed.
- Empty lines and records consisting of one empty or whitespace-only field after trimming are skipped, including `""`. This applies before and after the header.
- On data rows, only the fields used by the record must be valid UTF-8. Invalid bytes in a declared extra column or in the amount field of a dispute action are ignored. The quoting and column-count rules apply to the whole row.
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

For example, export the amount as `1000.50`. With the four-column header, an unquoted `1,000.50` creates a fifth field and the row is rejected. Quoting `"1,000.50"` produces one field with an invalid amount. If the header declares a fifth column, unquoted `1,000.50` supplies an amount of `1` and a fifth-column value of `000.50`.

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
- Argument, header and input I/O errors leave standard output empty. The engine flushes rejection diagnostics before writing accounts. A diagnostic write or flush failure also leaves standard output empty. If writing or flushing the account table fails, the process exits non-zero and part of the table may already have reached standard output.
