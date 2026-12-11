# Assumptions

These assumptions answer questions the requirements leave open. For the full behavior, see the [processing rules](rules.md) and the [CSV contract](input-output.md).

## Disputes

| Open question | Assumption | Reason |
|---|---|---|
| Which transactions can be disputed? | Only a deposit can be disputed. | A dispute places a hold on funds previously credited to the account. |
| Can a deposit be disputed after its funds were withdrawn? | The deposit is still eligible. Placing the hold can make the available balance negative. | Withdrawing the funds cannot prevent a later chargeback. A negative balance represents what the client owes. |
| Can a deposit be disputed again after a resolve? | A resolved deposit is eligible for another dispute. | Resolving the first claim returns the deposit to its undisputed state. |
| Can a deposit change after a chargeback? | The engine rejects all further dispute actions on that deposit. | A chargeback has already reversed the deposit and is final. |
| What if a dispute action names a client that doesn't own the deposit? | The engine rejects the action. | Only the account that received the deposit can have those funds held, released or reversed. |
| What if a dispute action arrives before the record it depends on? | The engine rejects it when it arrives and proceeds to the next row. | File order is chronological. A later record cannot make the earlier action valid retroactively. |

## Locked accounts

| Open question | Assumption | Reason |
|---|---|---|
| What does a locked account reject? | The lock blocks every new deposit and withdrawal. | A chargeback freezes ordinary payments on the account. |
| Does a locked account process dispute actions? | Disputes, resolves and chargebacks on earlier deposits still follow their usual rules. | The bank needs to settle open claims and accept new claims on those deposits. |
| Can an account be unlocked? | A locked account stays locked for the rest of the run. | Unlocking would require a manual review outside the CSV workflow. |

## Transactions and amounts

| Open question | Assumption | Reason |
|---|---|---|
| What if a transaction ID is reused? | An applied deposit or withdrawal reserves its ID across all clients. A later deposit or withdrawal using that ID is rejected. | Applying a transaction twice could move the same funds twice. |
| Does a rejected transaction use its ID? | An ID that was unused before the rejection remains available. | Only applied deposits and withdrawals enter the transaction history. |
| Is a zero or negative amount valid? | Deposits and withdrawals require a positive amount. | A zero amount moves nothing. A negative deposit could bypass the withdrawal funds check. |
| What if an amount has more than four decimal places? | The engine rejects the record. | Rounding would change the amount the sender supplied. |
| What if a balance would go out of range? | The engine rejects the record before updating balances. | Available, held and total must each remain representable after every record. |

## Accounts

| Open question | Assumption | Reason |
|---|---|---|
| When is an account created? | The first well-formed record for a client creates the account, even if a payment rule then rejects the record. | We interpret the requirement to create a missing client account as applying as soon as a record has been parsed successfully. |

## State storage

The in-memory design assumes the accounts and applied transaction history for one input file fit in the process's memory budget. The [CSV reader limits](input-output.md#how-the-engine-reads-a-row) bound the input memory needed for each record.

| Open question | Assumption | Reason |
|---|---|---|
| How do we store accounts? | One `BTreeMap<ClientId, Account>` holds the accounts for the run. | A `u16` client ID allows at most 65,536 accounts. Tree iteration yields them in client ID order for output. |
| How do we store applied transactions? | A `HashMap<TxId, StoredTransaction>` retains one entry per applied deposit or withdrawal until the run ends. | A later row can dispute an old deposit or reuse an ID. Hash lookup takes expected constant time even when IDs are sparse. |

On Rust 1.95.0 for `aarch64-apple-darwin`, a release run processed one million distinct deposits across all 65,536 clients in 0.69 seconds with 106 MiB of peak resident memory. The input included transaction IDs `0` and `u32::MAX`. We verified every final balance.

On that build, `std::mem::size_of` reported 24 bytes for an `Account` and 24 bytes for a `(TxId, StoredTransaction)` pair. All possible account values together take 1.5 MiB before keys and tree overhead. Using all 4,294,967,296 transaction IDs would require 96 GiB for occupied entries alone, with additional memory for spare buckets, metadata and resizing. A workload whose retained history exceeds the memory budget would require us to revisit the storage assumption.

## Errors

| Open question | Assumption | Reason |
|---|---|---|
| What happens after a rejected record? | The engine reports the rejection on standard error, skips the record and continues. A completed run with rejections exits with status 0. | Other records can still be processed. |
| What happens after a fatal error? | The run exits non-zero. Argument, header, input I/O and diagnostic write or flush errors leave standard output empty. A failure writing the account table can leave partial output. | Account output starts after the input has been read and rejection diagnostics have been flushed. |

## Input and output

| Open question | Assumption | Reason |
|---|---|---|
| Does the engine sort the input? | Records are processed in file order. | Row position gives the chronology. A transaction ID identifies a payment. |
| Can a quoted field span physical lines? | Each record occupies one physical line. Malformed quoting rejects that line. | The following payment can still be processed after a quoting error. |
| Which extra fields are allowed? | The header declares the maximum number of fields in each row. Declared extra columns may be omitted. | An undeclared comma can split an amount and otherwise change the value booked. |
| What if the first nonblank row contains invalid UTF-8? | An unreadable first nonblank row is a fatal header error. | That row must supply the header, even if a valid header appears later. |
| Which fields must be valid UTF-8? | The whole header must be readable. On data rows only the fields used by the record require UTF-8. | An unreadable note or unused dispute amount has no bearing on the payment. |
| How strict are type names and amount text? | Type names must match their lowercase spelling exactly. Amount text uses digits with an optional decimal fraction. | A single parsing rule makes the accepted input predictable. |
| How are amounts written? | Output amounts always have four decimal places. | A fixed precision makes balances easy to compare. |
| In what order are accounts written? | Accounts appear in ascending client ID order. | This gives the same output order on every run. |

## If concurrent CSV streams share one ledger

The CLI processes one file per run. For a hypothetical server receiving CSVs over thousands of concurrent TCP connections, we assume rows keep their order within each upload and ledger acceptance defines chronology across uploads. The server would record `received_at` for auditing. Receipt timestamps can tie, and an event created earlier can arrive later on another connection.

| Open question | Assumption | Reason |
|---|---|---|
| How would we read the streams? | Tokio would read uploads concurrently and feed complete records to a bounded queue in each upload's row order. Readers would limit record size and pause when the queue fills. | Readers must be able to slow down when the ledger writer falls behind. |
| How would we update the ledger? | One active writer would assign each new record an increasing `ledger_seq` and apply the payment rules in that order. Each batch would commit the journal records, row identities, outcomes, and account and transaction changes in one database transaction. | Each record sees earlier changes in its batch. A committed outcome and its balance changes survive a restart together. |
| How would we handle a reconnect? | Each upload would be immutable, so `(upload_id, row_number)` would identify the same row across retries. The server would acknowledge after commit and return the stored outcome on a resend. | A lost acknowledgement can trigger a resend. The CSV `tx` identifies a payment and can also appear on its dispute, resolve, and chargeback rows. |

Under this ordering assumption, if a dispute from stream B gets a ledger position before the deposit it references from stream A, the ledger rejects the dispute and then applies the valid deposit. If the ledger must follow the order events occurred at their sources, the producers must supply a shared sequence. [Dispute ordering rules](rules.md#dispute-actions-that-arrive-at-the-wrong-time)

Replaying the journal in `ledger_seq` order through the sequential engine should reproduce the same balances, locks, dispute states, and outcome for each row. Committed rows per second and queue wait time under peak load would show whether one batched writer is sufficient.
