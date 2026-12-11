# Assumptions

These assumptions explain choices the requirements leave open. The engine's behavior is described in the [design](design.md).

## Payment decisions

- File order gives the chronology. A dispute that arrives before its deposit is rejected because the deposit does not exist yet.
- A well-formed record identifies the client even if the payment fails. That is when the requirement to create a missing account applies.
- Transaction IDs are shared across clients. Recording an ID only when a payment succeeds prevents duplicate payments and leaves a rejected payment's unused ID available.
- A dispute concerns funds previously credited to the client. Withdrawing those funds cannot prevent a later chargeback. A negative available balance represents what the client owes.
- Resolving a claim releases the hold, so another claim is possible. A chargeback reverses the deposit permanently.
- A lock freezes ordinary payments. The bank still needs to open and settle claims on earlier deposits. Unlocking would require a manual review outside the CSV workflow.

## State storage

The in-memory design assumes the accounts and applied transaction history for one input file fit in the process's memory budget.

| Open question | Assumption | Reason |
|---|---|---|
| How do we store accounts? | One `BTreeMap<ClientId, Account>` holds the accounts for the run. | A `u16` client ID allows at most 65,536 accounts. Tree iteration yields them in client ID order for output. |
| How do we store applied transactions? | A `HashMap<TxId, StoredTransaction>` retains one entry per applied deposit or withdrawal until the run ends. | A later row can dispute an old deposit or reuse an ID. Hash lookup takes expected constant time even when IDs are sparse. |

On Rust 1.95.0 for `aarch64-apple-darwin`, a release run processed one million distinct deposits across all 65,536 clients in 0.69 seconds with 106 MiB of peak resident memory. The input included transaction IDs `0` and `u32::MAX`. We verified every final balance.

On that build, `std::mem::size_of` reported 24 bytes for an `Account` and 24 bytes for a `(TxId, StoredTransaction)` pair. All possible account values together take 1.5 MiB before keys and tree overhead. Using all 4,294,967,296 transaction IDs would require 96 GiB for occupied entries alone, with additional memory for spare buckets, metadata and resizing. A workload whose retained history exceeds the memory budget would require us to revisit the storage assumption.

## If concurrent CSV streams share one ledger

The CLI processes one file per run. For a hypothetical server receiving CSVs over thousands of concurrent TCP connections, we assume rows keep their order within each upload and ledger acceptance defines chronology across uploads. The server would record `received_at` for auditing. Receipt timestamps can tie, and an event created earlier can arrive later on another connection.

| Open question | Assumption | Reason |
|---|---|---|
| How would we read the streams? | Tokio would read uploads concurrently and feed complete records to a bounded queue in each upload's row order. Readers would limit record size and pause when the queue fills. | Readers must be able to slow down when the ledger writer falls behind. |
| How would we update the ledger? | One active writer would assign each new record an increasing `ledger_seq` and apply the payment rules in that order. Each batch would commit the journal records, row identities, outcomes, and account and transaction changes in one database transaction. | Each record sees earlier changes in its batch. A committed outcome and its balance changes survive a restart together. |
| How would we handle a reconnect? | Each upload would be immutable, so `(upload_id, row_number)` would identify the same row across retries. The server would acknowledge after commit and return the stored outcome on a resend. | A lost acknowledgement can trigger a resend. The CSV `tx` identifies a payment and can also appear on its dispute, resolve, and chargeback rows. |

Under this ordering assumption, if a dispute from stream B gets a ledger position before the deposit it references from stream A, the ledger rejects the dispute and then applies the valid deposit. If the ledger must follow the order events occurred at their sources, the producers must supply a shared sequence.

Replaying the journal in `ledger_seq` order through the sequential engine should reproduce the same balances, locks, dispute states, and outcome for each row. Committed rows per second and queue wait time under peak load would show whether one batched writer is sufficient.
