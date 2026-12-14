# Core grammar (MVP)

Covers pure functions: refined types, operations and contracts. No effects, entities, capabilities or budgets.

## Lexical structure

- Whitespace and line breaks carry no meaning.
- Comments: `//` to end of line.
- Identifiers: a letter or `_`, followed by letters, digits or `_`. Unicode letters are accepted.
- Integers: decimal digits, with optional `_` separators (`1_000_000`).
- Reserved words: `module type op where value uses requires ensures never error when true false`.
- Base types: `u8 u16 u32 u64 i8 i16 i32 i64 bool`.

## Syntax

```
file       := "module" IDENT item*
item       := type | op

type       := "type" IDENT "=" BASE ("where" expr)?
type_ref   := (BASE | IDENT) ("where" expr)?

op         := "op" IDENT "(" params? ")" "->" "(" params ")" clause*
params     := param ("," param)*
param      := IDENT ":" type_ref

clause     := "uses" ":" IDENT ("," IDENT)*
            | "requires" ":" expr
            | "ensures" ":" expr
            | "never" ":" expr
            | "error" ":" IDENT "when" expr

expr       := implies
implies    := or ("==>" implies)?              // right-associative
or         := and ("||" and)*
and        := cmp ("&&" cmp)*
cmp        := sum (("==" | "!=" | "<" | "<=" | ">" | ">=") sum)?
sum        := prod (("+" | "-") prod)*
prod       := unary (("*" | "/" | "%") unary)*
unary      := ("!" | "-") unary | atom
atom       := INTEGER | "true" | "false" | "value" | IDENT | "(" expr ")"
```

## Canonical form

- Clauses go in this order: `uses`, `requires`, `ensures`, `never`, `error`. Any other order is error `E0103`.
- Every output is named, even a single one: `-> (f: u64)`.
- A refinement always names its subject as `value`: `u64 where value > 0`.

## Semantics

**Contract arithmetic.** Inside a contract, integers are mathematical integers: they do not overflow. `a + b == c` means exactly that. The implementation does use machine integers, and the verifier demands a proof that no operation overflows.

**Division.** `/` and `%` truncate toward zero, as in Rust. A divisor that may be zero in a contract is error `E0502`.

**Refined types.** `type Amount = u64 where value > 0` is `u64` plus a condition. On an input, the condition is an assumption for the implementation and an obligation for the caller. On an output, it is an obligation for the implementation.

**`uses`.** The operations of the module the implementation may call. Calling anything else is error `E0412`. The caller is verified against the contract of the callee and nothing else: it must prove the callee's `requires` and input refinements at every call (`E0524`), and may assume its `ensures`. Recursion, direct or indirect, is error `E0207`.

**`requires`.** A condition on the inputs. Obligation for the caller; assumption for the implementation. It cannot name outputs.

**`error: E when c`.** The operation returns error `E` exactly when `c` holds and no error condition declared before it holds. `c` can only name inputs. If none holds, the operation returns its outputs.

**`ensures`.** A condition on inputs and outputs that holds whenever the operation returns outputs.

**`never`.** A condition on inputs and outputs that holds in no return of outputs. It is equivalent to ensuring its negation; it exists so the intent is written as a prohibition and gets its own error code (`E0521`).

**What is not declared.** Any behaviour the contracts do not fix is freedom for the implementation.

## Loops in generated bodies

A body may use `while` loops. The generator states, in doc comments right above the loop, what the verifier may assume about it:

```rust
let mut side: u64 = 0;
/// invariant: side * side <= area && side <= 1000
/// decreases: area - side * side
while (side + 1) * (side + 1) <= area {
    side += 1;
}
side
```

Annotations are contract expressions (mathematical integers) over the inputs and the local variables in scope. The invariant must hold when the loop is reached (`E0525`) and after every turn (`E0526`). `decreases` must be non-negative while the loop runs and strictly smaller after every turn (`E0527`). After the loop the verifier knows only the invariant and that the condition is false.

## Mapping to Rust

| Pacto | Rust |
| --- | --- |
| `op f(a: u64) -> (r: u64)` | `fn f(a: u64) -> u64` |
| `op f(a: u64) -> (q: u64, r: u64)` | `fn f(a: u64) -> (u64, u64)` |
| operation with `error` clauses | `fn f(..) -> Result<T, FError>`, with a generated `enum FError` |
| `type Amount = u64 where ...` | `u64`; the refinement lives only in the verifier |

The error enum is named after the operation in PascalCase followed by `Error`.

## Stable identifiers

Every node of the specification has an identifier that does not depend on its position in the file:

```
payments                       module
payments.fee                   operation
payments.fee.amount            parameter
payments.fee.amount.where.0    first refinement of the parameter
payments.fee.requires.0        first `requires` clause
payments.fee.ensures.1         second `ensures` clause
payments.debit.error.InsufficientBalance
```
