# Decisions

The original requirements don't cover every case. This document lists what we decided for the cases they leave open, and why.

The other documents in this folder describe the resulting rules in full.

## Disputes

| Question | Decision | Reason |
|---|---|---|
| Which transactions can be disputed? | Only deposits. | A dispute holds funds that were added to the account. That doesn't describe a withdrawal. |
| Can a deposit be disputed after its funds were withdrawn? | Yes. Available becomes negative. | Otherwise a client could block a chargeback by withdrawing first. The negative balance is what the client owes. |
| Can a deposit be disputed again after a resolve? | Yes. | A resolve puts the deposit back in its initial state, and nothing limits a deposit to one claim. |
| Can a deposit change after a chargeback? | No. The engine rejects every later dispute action on it. | A chargeback is the final state of a dispute. |
| What if a dispute action names a client that doesn't own the deposit? | The engine rejects it. | One client must not hold or reverse another client's funds. |
| What if a dispute action arrives before the record it depends on? | The engine rejects it, and never buffers or retries it. | Input order is chronological order, so the dispute action is invalid when it arrives. |

## Locked accounts

| Question | Decision | Reason |
|---|---|---|
| What does a locked account reject? | Every deposit and every withdrawal. | No new funds move on a locked account. |
| Does a locked account process dispute actions? | Yes. | The bank must be able to finish open disputes and accept new ones on existing deposits. |
| Can an account be unlocked? | No record unlocks it. | Unlocking needs a manual review, which is out of scope. |

## Transactions and amounts

| Question | Decision | Reason |
|---|---|---|
| What if a transaction ID is reused? | The engine rejects the transaction when an applied transaction already has that ID. | A repeated record must not add or remove funds twice. |
| Does a rejected transaction use its ID? | No. | A rejected record changes no existing state. |
| Is a zero or negative amount valid? | No. | A negative deposit would be a withdrawal with no funds check. A zero amount moves nothing. |
| What if an amount has more than four decimal places? | The engine rejects the record. It never rounds. | Rounding would change the amount without the sender knowing. |
| What if a balance would go out of range? | The engine rejects the record. | A balance that wraps around is a wrong balance. |

## Accounts

| Question | Decision | Reason |
|---|---|---|
| When is an account created? | When the first record that isn't malformed names the client, even if the engine then rejects that record. | The requirements say "if a client does not exist, create a new record". We follow that literally. |

## State storage

| Question | Decision | Reason |
|---|---|---|
| How do we store accounts? | Keep a `BTreeMap<ClientId, Account>` in memory. | The `u16` client ID limits the tree to 65,536 accounts. Iterating it produces the final CSV in client ID order. |
| How do we store applied transactions? | Keep one `HashMap<TxId, StoredTransaction>` entry per applied deposit or withdrawal for the full run. | Lookup takes expected constant time even for sparse IDs. A later row can dispute an old deposit or reuse an ID. |

On Rust 1.95.0 for `aarch64-apple-darwin`, a release run processed one million distinct deposits across all 65,536 clients in 0.69 seconds with 106 MiB of peak resident memory. The input included transaction IDs `0` and `u32::MAX`. We verified every final balance.

On that build, `std::mem::size_of` reported 24 bytes for an `Account` and 24 bytes for a `(TxId, StoredTransaction)` pair. All possible account values together take 1.5 MiB before keys and tree overhead. Using all 4,294,967,296 transaction IDs would require 96 GiB for occupied entries alone, with additional memory for spare buckets, metadata and resizing. Revisit transaction storage if the history a run must retain exceeds its memory budget.

## Errors

| Question | Decision | Reason |
|---|---|---|
| What happens after a rejected record? | The engine skips it, reports it on standard error and continues. The exit code stays 0. | One bad record must not block every other client. |
| What happens after a fatal error? | The engine stops with a non-zero exit code and writes nothing to standard output. | Balances from a partly processed input must not look final. |

## Input and output

| Question | Decision | Reason |
|---|---|---|
| Does the engine sort the input? | No. | Input order is the only order. Transaction IDs don't carry one. |
| What if the first nonblank row contains invalid UTF-8? | The engine stops with a fatal error. | That row must supply the header, even if a valid header appears later. |
| What about fields after the fourth? | The engine ignores them. | Only the four expected columns matter. |
| How strict are type names and amount text? | Type names are lowercase and exact. Amount text is plain decimal digits. | A strict format is predictable and simple to test. |
| How are amounts written? | With exactly four decimal places. | One fixed format is simple to compare. |
| In what order are accounts written? | By client ID, from lowest to highest. | The output is the same on every run. |

## If concurrent CSV streams share one ledger

The CLI processes one file per run. If a server received CSVs over thousands of concurrent TCP connections, we would preserve row order within each upload and use ledger acceptance order across uploads. The server would record `received_at` for auditing. Receipt timestamps can tie, and an event created earlier can arrive later on another connection.

| Question | Decision | Reason |
|---|---|---|
| How would we read the streams? | Use Tokio to read uploads concurrently and send complete records to a bounded queue in each upload's row order. Limit record size and pause reads when the queue fills. | Slow ledger writes should slow down readers before queued records exhaust memory. |
| How would we update the ledger? | One active writer assigns each new record an increasing `ledger_seq` and applies the payment rules in that order. It commits the journal records, row identities, outcomes, and account and transaction changes in one database transaction per batch. | Each record sees earlier changes in the same batch. After a restart, the stored outcomes agree with the balances. |
| How would we handle a reconnect? | Use `(upload_id, row_number)` as the unique row identity for an immutable upload. Acknowledge after commit. If the sender retries a row, return its stored outcome. | A lost acknowledgement can trigger a resend. The CSV `tx` identifies a payment and can also appear on its dispute, resolve, and chargeback rows. |

For example, if a dispute from stream B gets a ledger position before the deposit it references from stream A, the ledger rejects the dispute and then applies the valid deposit. If the ledger must follow the order events occurred at their sources, the producers must supply a shared sequence. [Dispute ordering rules](rules.md#dispute-actions-that-arrive-at-the-wrong-time)

Replaying the journal in `ledger_seq` order through the sequential engine should reproduce the same balances, locks, dispute states, and outcome for each row. Committed rows per second and queue wait time under peak load would show whether one batched writer is sufficient.
