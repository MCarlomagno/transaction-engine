# Engine specification

The transactions engine reads a CSV file of payment records, updates one account per client, and prints the final balance of every account.

- [Engine components and deposit lifecycle](design.md)
- [Account assumptions and CSV format](assumptions.md)
- [Scaling a payments server](scaling.md)

## A quick example

Input:

```csv
type,client,tx,amount
deposit,1,1,100.0
withdrawal,1,2,30.0
deposit,2,3,50.0
dispute,2,3,
```

Output:

```csv
client,available,held,total,locked
1,70.0000,0.0000,70.0000,false
2,0.0000,50.0000,50.0000,false
```

Client 1 deposited 100 and withdrew 30. Client 2 deposited 50 and then disputed that deposit, so the 50 is held until the dispute ends.

## Payment rules

The engine processes records in file order and skips rejected records without retrying them.

A deposit or withdrawal requires an unlocked account and an ID unused by any client. Only an applied deposit or withdrawal reserves its ID. Dispute actions use the original amount of an earlier deposit owned by the same client. They can still apply on a locked account.

| Record | Effect |
|---|---|
| `deposit` | Add the amount to available funds and store the deposit as undisputed. |
| `withdrawal` | Subtract the amount from available funds if they cover it. |
| `dispute` | Move an undisputed deposit's amount from available to held. Available can become negative. |
| `resolve` | Move a disputed deposit's amount back to available. The deposit can be disputed again. |
| `chargeback` | Remove a disputed deposit's amount from held and permanently lock the account. The chargeback is final. |

Held funds equal the sum of the client's deposits under dispute. Total equals available plus held. All three balances must fit in a signed 64-bit count of ten-thousandths. The engine rejects an out-of-range result before changing balances, the lock or payment history.
