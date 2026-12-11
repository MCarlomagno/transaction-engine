# Engine specification

The transactions engine reads a CSV file of payment records, updates one account per client, and prints the final balance of every account.

- [Engine design, payment rules and CSV format](design.md)
- [Assumptions behind the design](assumptions.md)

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
