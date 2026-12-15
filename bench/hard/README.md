# The hard benchmark

Ten specifications chosen for what goes wrong in practice, not for size: products that need 128 bits, rounding on
both sides of zero, a remainder that has to go somewhere, outputs whose natural order is not the declared one, a loop
that needs an invariant, a clock, a read followed by a write.

Every one has a body the verifier accepts, under `fixtures/`: a model that fails one failed something that can be done.
`cargo test -p pacto --test hard` keeps that true.

```
pacto bench bench/hard/specs --generator <cmd> --state <dir> --fresh
pacto bench bench/hard/specs --fixtures bench/hard/fixtures --state <dir> --fresh
```

| Specification | What makes it hard |
| --- | --- |
| `h01_mul_div` | The product needs 128 bits and the quotient may still not fit in 64 |
| `h02_round_signed` | Ties to even for negative numbers, where `/` and `%` truncate toward zero |
| `h03_prorate` | Three parts by weight that must add up exactly |
| `h04_split_bill` | The outputs are declared as `(each, first)`; the body computes `first` last |
| `h05_percent_change` | A signed result from unsigned prices |
| `h06_clock_add` | Four outputs, three of them narrow, one equation over all |
| `h07_isqrt` | A loop that needs an invariant strong enough to rule out overflow |
| `h08_renew` | Two errors that depend on what the clock answered, in order |
| `h09_pay` | A read, a check, a write with a computed argument, and no write before an error |
| `h10_interest` | An entity with an invariant, and an excess that has to be returned |

The values of `h01_mul_div` stop at 2^63 - 1 because the verifier models `u128` up to 2^127 - 1: the product of two
full 64-bit values is outside what it can prove.
