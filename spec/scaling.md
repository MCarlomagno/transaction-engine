# Scaling a payments server

A server could receive individual payments and dispute actions from thousands of connected clients. Each request would carry one action and follow the existing [payment rules](README.md#payment-rules).

## Queue incoming requests

- API servers behind a load balancer would check each request's size and format. A shared queue that survives restarts would hold requests during bursts. Limit the queue size and ask clients to retry when it fills.
- For CSV over TCP, each connection could validate its header once and enqueue each well-formed row in file order as one action.
- Start with one writer that applies requests in queue order. Record the queue position for replay and the arrival time for audits. Following the order in which events happened across clients would require a shared sequence from the senders.

## Store the ledger in a dedicated database

- Use a SQL database for accounts, payment history and request results. Store amounts in integer ten-thousandths. Enforce a unique `tx` across all applied deposits and withdrawals.
- Clients choose a request ID for each action and reuse it on retries. Store each result under a unique `(client, request_id)` key. Return the saved result for an identical request and reject a reused key with different contents. A dispute gets its own request ID and refers to the deposit's `tx`.
- For a new request, save its contents, queue position and result together with any balance, lock or payment history changes in one database transaction. Save rejections too. Acknowledge the queue message and reply to the client after commit, so redelivery after a crash can return the recorded result.

## Cache balance reads

If clients check their balances often, cache account summaries by client ID. Clear the client's entry after a committed change and give entries a short expiry. Use the database on a cache miss, for reads that need the latest balance, and for every payment decision.

## When to add capacity

Load-test with thousands of clients at the expected peak request rate. Measure time spent in the queue, requests committed per second and database commit time. Add API servers if connections are the bottleneck. If the writer falls behind, try committing small batches in queue order. Parallel writers could handle independent requests as long as actions sharing a client or a `tx` still run in ledger order.
