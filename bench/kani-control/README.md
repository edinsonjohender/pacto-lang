# Bodies that are wrong on purpose

Each body here breaks its contract, and Pacto rejects it. The Kani workflow expects Kani to refute every one of them:
if it ever reports one as verified, the harnesses prove nothing.

- `c01_debit`: subtracts without checking the balance (a panic on underflow).
- `c02_withdraw`: `>=` for `>` on the amount, so a withdrawal that exactly reaches the limit is refused.
- `c03_half`: rounds with 4 where the contract says 5.
