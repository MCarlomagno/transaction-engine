# Engine specification

The transactions engine reads a CSV file of payment records, updates one account per client, and prints the final balance of every account.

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

## Scope

The engine does these things:

- Reads one input file and processes its records in a single pass.
- Keeps one account per client.
- Applies deposits and withdrawals.
- Applies disputes, resolves and chargebacks on deposits.
- Reports the final state of every account.

The engine doesn't do these things yet:

- Read several inputs at once, process records in parallel, or keep state between runs.
- Unlock an account.
- Dispute a withdrawal.
- Dispute part of a deposit, or track a deadline or a reason for a dispute.
- Handle more than one currency per client.
- Charge fees or interest, or do anything else that multiplies or divides an amount.

The first goal is correct behavior on the base cases. Work on high load comes later and must not change any rule or invariant in this folder.
