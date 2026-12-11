# Design

## Components

The CLI reads one row at a time. The processing loop sends each parsed record to the payment engine and reports any rejection. At the end of the file, it passes the final accounts to the CSV writer.

```mermaid
flowchart LR
    reader["CSV reader"] -->|Record or parse error| loop["Processing loop"]
    loop -->|Parsed record| engine["Payment engine"]
    engine -->|Applied or rejected| loop
    loop -->|Rejection| diagnostics["Diagnostics"]
    loop -->|Final accounts| writer["CSV writer"]
```

## Ledger state

The payment engine keeps accounts and payment history in memory for the run.

- The engine looks up **accounts** by client ID. Each account stores its available funds, held funds and lock status. Its total is the sum of the two balances.
- The engine looks up **payments** by transaction ID. For deposits it keeps the client, amount and dispute state. For withdrawals it keeps just the ID to detect duplicates.

The engine checks the proposed balances before it updates the account and payment history together.

## Deposit lifecycle

```mermaid
stateDiagram-v2
    state "Charged back" as ChargedBack
    [*] --> Undisputed : deposit
    Undisputed --> Disputed : dispute
    Disputed --> Undisputed : resolve
    Disputed --> ChargedBack : chargeback
    ChargedBack --> [*]
```

Each deposit has its own dispute state. A chargeback is final for that deposit and locks the client's account. Disputes on other deposits can still be opened or settled.
