# Design: the pieces a simulation needs

A design and validation document, not a decision. It answers one question: what would Pacto need before a project like `hormiguero` (an ant-colony simulation: an economy in decimals, a seeded random generator, a colony held in lists and maps, a step function over all of it) could move more than a sliver of its logic into contracts?

The starting point is the migration analysis written for that project on 2026-12-14, which found that about 5% of the simulation fits today. Six pieces came out of it. Each is examined here the same way: proposed syntax, encoding and its risk, how other verifiers do it, and a prototype that was actually run.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check. References are in `references.md`. Every prototype is in `docs/roadmap/spikes/`. Solver: Z3 5.1.0 on Windows, time limit 60 s.

Nothing in this document is implemented. No syntax here is accepted by `pacto check` unless the text says so.

## Summary

| # | Piece | Works today | Encoding | Risk | Size |
| --- | --- | --- | --- | --- | --- |
| 1 | Fixed-scale decimals | Yes, written as integers | None new | Low | Small: notation only |
| 6 | Several observations | Yes for different hosts; no for one host twice | None new | Low | Small |
| 4 | Calls inside loops | Yes for pure callees | None new | Low | None for pure; a rule for effects |
| 5 | Nested entities | No (`E0214`) | Flattening, as entities already are | Low | Medium: paths of depth two and more |
| 2 | Bit arithmetic | No (`E0101`, `E0802`) | Bit-vectors, in operations of their own | Medium: must stay apart from integers | Medium |
| 3 | Bounded collections | No | Unrolled for small bounds; arrays and quantifiers for large ones | High for the large case | Large |

Recommended order: 1, 6, 5, 2, then 3 in two steps (small lists first). Piece 4 needs nothing. The reasons are at the end.

## 1. Fixed-scale decimals

**What is needed.** `comida`, `puesta`, rates and speeds are `f32`/`f64` in the simulation. Floating point is not provable here and is not proposed. A quantity with a fixed number of decimals is an integer counted in a smaller unit.

**Today. [verified]** This passes `pacto check` and its body is accepted (`spikes/1_fixed_scale.pacto`, 11 obligations, 21 ms):

```
type Milli = u64 where value <= 1_000_000_000_000

op eat(food: Milli, ants: u64 where value <= 10_000_000, ration: Milli where value <= 1_000) -> (left: Milli, fed: u64)
  ensures: fed <= ants
  ensures: left + fed * ration == food
  ensures: fed < ants ==> left < ration
```

So the piece is not missing; what is missing is that nothing says `Milli` is thousandths. `food * rate` of two `Milli` is millionths, and today nothing stops a contract from comparing it with thousandths.

**Proposed syntax.** A scale on a type alias, and decimal literals that are checked against it:

```
type Food = u64 scale 3 where value <= 1_000_000.000
type Rate = u32 scale 3 where value <= 1.000

op tax(food: Food, rate: Rate) -> (kept: Food)
  ensures: kept == food - food * rate      // error: `food * rate` has scale 6, `food` has scale 3
  ensures: kept == food - round_down(food * rate, 3)
```

- `scale N` is part of the type. `1.250` is the integer 1250 at scale 3 and an error at scale 2.
- `+`, `-` and comparisons need equal scales. `*` adds scales, `/` subtracts them. `round_down(x, N)` (and `round_half_even`) bring a value to scale N; they are division by a power of ten.
- The Rust type stays the integer. Nothing changes in the body subset.

**Encoding.** Integers, exactly as now. The scale is a check on the contract's text, done before the solver sees anything. **Risk: low.** The one real risk is not new: a product of two variables is nonlinear arithmetic, which Z3 handles here for the sizes tried and which Verus turns off by default for being unpredictable [R62].

**What it does not give.** `exp()` and `sqrt()`. The simulation uses `exp()` for decay and `sqrt()` for distance. Each needs an integer approximation with a stated error (a table, or a loop like `h07_isqrt`), or stays in the shell as an `extern op` whose `where` bounds the answer.

**Others.** SPARK inherits Ada's fixed-point types, and GNATprove's list of limitations draws the line in the same place this proposal does [R68]. It refuses a multiplication or division between different fixed-point types "if the result is not in the “perfect result set”", a conversion between fixed-point types whose smalls are not "compatible", and a conversion to an integer when the small is "neither an integer nor the reciprocal of an integer", besides any mixing with floating point. In other words: the tool proves fixed-point arithmetic where the result is exact at the target scale and stops where rounding would have to be chosen for it. Here every scale is a power of ten, `*` adds scales and `/` subtracts them, so a result is always exact at its own scale, and bringing it to another scale is a rounding the contract has to write (`round_down`, `round_half_even`). **[opinion]** That is the same rule made explicit, not a weaker one. **[not verified]**: Ada RM G.2.3 was not read, and no sentence says that the cases outside the list are proved. Dafny and Verus have no fixed-point type; one writes integers, as above (**[not verified]**, from memory).

## 2. Bit arithmetic

**What is needed.** `Azar` is xorshift64*: `x ^= x >> 12; x ^= x << 25; x ^= x >> 27; x.wrapping_mul(K)`. Overflow there is the point. With the generator written in Pacto, "same seed, same sequence" is no longer trusted to the shell: a pure operation is a function.

**Today. [verified]** Both sides refuse it (`spikes/2_bits.pacto`):

```
error[E0101]: unexpected character → `^` is not part of the language            (contract)
error[E0802]: outside the verifiable subset → `x ^= x >> 12` used as a statement  (body)
```

**Encoding, measured. [verified]**

| Question | Theory | Result |
| --- | --- | --- |
| A non-zero state stays non-zero after the three xor-shifts | bit-vectors only | proved, 90 ms |
| `((r >> 32) * n) >> 32 < n`, the usual way to bring a number into a range | bit-vectors only | proved, 848 ms |
| The same reduction with the result turned into an integer and used in integer arithmetic | bit-vectors and integers | **no answer in 60 s** |

The third row is the design. Z3's own guide says of the combination: "reasoning in the combination has significant overhead" [R63]. Verus draws the same line: bit operations are uninterpreted by default and proved in a separate mode that sees none of the surrounding facts [R60].

**Proposed syntax.** An operation is either arithmetic (as today) or `wrapping`. It is never both.

```
wrapping op next(state: u64 where value != 0) -> (after: u64 where value != 0, number: u64)
  ensures: number == after * 2685821657736338717

wrapping op below(number: u64, n: u32 where value > 0) -> (pick: u32)
  ensures: pick < n
```

- In a `wrapping op`, contract and body are over fixed-width words: `+ - *` wrap at the declared width, and `^ & | << >>` exist. Nothing can overflow, so there is no `E0522` for arithmetic; a shift by the width or more is the error instead.
- The body subset gains `^ & | << >>`, their assignment forms, and `wrapping_add/sub/mul`.
- A caller that is an ordinary operation sees the contract of a `wrapping op` as it sees any other, with one restriction: only the clauses that mean the same in both worlds cross over. Comparisons between values and constants do (`pick < n`, `after != 0`); a clause with `*` or `^` does not, and is proved but not exported. `pacto check` says which clauses a caller will know.
- A `wrapping op` may call only `wrapping` operations.

**Risk: medium.** The proof of each side is in one theory and the prototypes are fast. The risk is in the border: the rule for which clauses cross must be simple enough to state and strict enough to be sound. A multiplication by a large constant in bit-vectors was fast here; one by a variable at 64 bits is the classic slow case (**[verified]** from the other side: Kani, which is bit-precise, took minutes or timed out on `amount * rate` harnesses in phase 11).

**What it does not give.** Statistical quality. That `below` is uniform, or that the sequence has a long period, is not a property of one call and is not provable this way.

**Others.** Dafny has bit-vector types `bvN`, unsigned [R66]. Verus proves bit facts with `by(bit_vector)`, isolated from context [R60]. The proposal is Verus's separation moved from the assertion to the operation.

## 3. Bounded collections

**What is needed.** This is the large one. Age batches are `Vec<(f64, u32)>`; ants, food items and boxes are `Vec`s; paths use `BTreeMap` and a `BinaryHeap`. A store does not help: it cannot be walked.

**Today. [verified]** A list of four written out by hand as an entity already works (`spikes/3_list_by_hand.pacto`, accepted, 9 obligations, 13 ms): every batch moves one place, the oldest leave, and the total is kept. What a bounded list adds is not proving power for small sizes; it is not having to write `n0 .. n3`, and a loop over them.

**Two encodings, measured. [verified]**

| Question | Encoding | Result |
| --- | --- | --- |
| One turn of a loop keeps "every element seen so far is at most `max`" | array, quantified invariant, length up to 10 000 | proved, 104 ms |
| One turn keeps "`total` is the sum of the first `i` elements" | array, recursive `sum` | proved, 61 ms |
| Writing at position `k` does not change the sum of the first `k` elements | array, recursive `sum` | **no answer in 60 s** |
| Replacing one element changes the sum by the difference | unrolled, 8 elements | proved, 92 ms |
| Aging: shift every batch one place, total kept | unrolled, 64 elements | proved, 90 ms |
| The same | unrolled, 256 and 1024 elements | proved, 83 and 108 ms |

The third row is a fact any caller of an operation over a list needs, and it is false to no one; it needs induction, which the solver does not do on its own. With quantifiers Z3 "is no longer a decision procedure" [R64], and Verus asks the programmer for triggers because the solver cannot expand a `forall` [R61]. The unrolled encoding has no quantifier and no recursion: it is what entities already are.

**Proposed syntax.** In two steps.

Step A, small lists, unrolled:

```
entity Batch
  age: u16 where value <= 400
  count: u32 where value <= 1_000_000

type Brood = list of Batch max 64

op adults(brood: Brood, adult_age: u16) -> (total: u64)
  ensures: total == sum(b in brood where b.age >= adult_age: b.count)

op age(brood: Brood) -> (after: Brood)
  requires: len(brood) < 64
  ensures: len(after) == len(brood)
  ensures: all(i in 0 .. len(brood): after[i].count == brood[i].count && after[i].age == brood[i].age + 1)
```

- `list of T max N`: a length and N slots. `T` is an integer type, `bool` or an entity. `len`, `x[i]` (an obligation that `i < len`), and the bounded forms `all`, `any`, `sum`, `count` over a range or a list. No unbounded quantifier exists in the language.
- In Rust: a fixed-capacity value (`[T; N]` and a length) generated by Pacto, so a list is a value like an entity and "state before, state after" keeps working.
- Bodies: `while` over an index with `invariant`, as today. `for` stays out.
- A limit on N for this step, set by measurement, not chosen here. 1024 was fine for a shift; it will not be for a property with a product per element.

Step B, large lists (10 000 ants), arrays and quantified invariants: only after A, and only with an answer to the frame problem above. The honest options are a fixed library of proved lemmas (`sum` after `store`, `count` after `push`) applied by the tool, or contracts restricted to forms that need no induction. **[opinion]** B is a research risk, not an engineering task.

**Maps and heaps.** A map with a bounded number of keys is a list of pairs with a "no key twice" invariant; lookup is a loop. `BinaryHeap` in path search is an optimisation of "the smallest of a set": its contract is about the answer, not the structure. **[opinion]** Path search (`red.rs`, `terreno.rs`) should stay in the shell behind an `extern op` whose answer is checked (a path is easy to check and hard to find).

**Risk: high for B, medium for A.** A's risk is size: formulas grow with N times the number of loop turns the invariant must cover, and nothing here measured a realistic step over 64 batches with arithmetic in each.

**Others.** Dafny's sequences are immutable values [R66]. Verus has `Seq`, `Set`, `Map` as finite mathematical objects [R59]. SPARK's formal containers are the closest to step A: "Bounded definite formal containers", which "do not use dynamic allocation" [R67], with functional containers as their mathematical model. None of the three unrolls; they use quantifiers and ask the programmer for lemmas and triggers. Unrolling is possible here because the bound is part of the type.

## 4. Calls inside loops

**What is needed.** "For each ant, decide its task" is a loop whose body calls an operation.

**Today. [verified]** It already works for a callee without effects (`spikes/4_call_in_loop.pacto`, accepted, 7 obligations, 17 ms):

```
/// invariant: i <= ants && left <= food && (food >= ants * ration ==> left == food - i * ration)
/// decreases: ants - i
while i < ants {
    left = feed_one(left, ration);
    i += 1;
}
```

Inside the loop the callee is known only by its contract, and its precondition is proved from the invariant. Nothing needs to be added.

**What does not work, by design.** A callee that writes to storage inside a loop is `E0570` unless the contract sets `several_writes` aside; `E0574` does not follow a result out of a loop; an observed host cannot be called in a loop (`E0580`). For a simulation step this is the right default: the step should be pure (colony in, colony and events out) and the shell should do the writing.

**Risk: low.** The real cost is the invariant. In phase 11 the one repair a model made from a counterexample was a loop invariant; models write them, and sometimes need a second attempt.

**Others.** Loop invariants with calls inside are ordinary in Dafny, Verus and SPARK (**[not verified]**, no page read for this).

## 5. Nested entities

**What is needed.** A colony that has ants that have a task; `Lugar` is an enum with data; `Hormiga` has five `Option` fields.

**Today. [verified]** Refused (`spikes/5_nested_entity.pacto`):

```
error[E0214]: invalid use of an entity → field `task` is an entity; fields are integers or booleans
```

and a path of two steps (`after.task.progress`) does not parse (`E0102`).

**Proposed syntax.**

```
entity Task
  kind: u8 where value <= 3
  progress: u32

entity Ant
  age: u32
  task: Task
  invariant: task.kind == 3 ==> age >= 10

op work(ant: Ant) -> (after: Ant)
  ensures: after.task.progress == ant.task.progress + 1
  ensures: after.task.kind == ant.task.kind && after.age == ant.age
```

- A field may be an entity. No entity may contain itself, directly or through others (checked on the declaration graph).
- The inner entity's invariants hold wherever the outer one does.
- Variants with data, as a second step: `variant Place { Box(box: u32, x: u16, y: u16), Tube(from: u32, to: u32, progress: u16) }` is a tag and the union of the fields, with the rule that a field is read only under its tag. An optional value is a variant with two cases.

**Encoding.** Flattening, which is what an entity already is: `ant.task.progress` becomes one variable. The IR's `Var.part` holds one field name today and would hold a path. **Risk: low** for nesting; **medium** for variants, where the checker has to prove a field is read only under its tag, and the Rust side becomes a real `enum` with `match`, which the body subset supports only for results of calls.

**Others.** Records in records and algebraic datatypes are primitive in Dafny and Verus (**[not verified]**, no page read for this).

## 6. Several observations in one operation

**What is needed.** A simulation step reads the clock and draws random numbers in the same operation.

**Today. [verified]** Two different hosts already work (`spikes/6_two_hosts.pacto`, accepted, 5 obligations, 12 ms):

```
observes: at = now()
observes: dice = roll()
ensures: lays == (dice < chance)
```

The same host twice is refused (`spikes/6_same_host_twice.pacto`):

```
error[E0470]: invalid observation → `roll` is observed twice: one call to it can be named, not two
```

**Proposed syntax.** Lift the rule: several `observes` of one host name its calls in the order the body makes them.

```
observes: a = roll()
observes: b = roll()
ensures: both == (a < chance && b < chance)
```

**Encoding.** Today a name is tied to "the call", with an obligation that there is at most one. It becomes "the k-th call on the path": the obligation is that the body makes at most as many calls as the contract names, and the name of the k-th is the answer of the k-th. No new theory. **Risk: low.** The proof that calls happen in a fixed order across branches is the only new part.

**A better answer for random numbers. [opinion]** With piece 2, the generator is a pure `wrapping op` and its state is part of the colony. Then a step draws as many numbers as it likes with no host at all, and the same seed gives the same colony by construction. Piece 6 is still needed for the clock, but not for chance.

## Order and dependencies

```
1 decimals ──────────────┐
6 observations           ├──▶ economy and work rules migrate (reserva, trabajo, reglas)
5 nested entities ───────┤
2 bits (wrapping ops) ───┴──▶ generator inside the proof; determinism by construction
3A small lists ──needs 5──▶ brood (age batches) migrates
3B large lists ──needs 3A─▶ the ants themselves; open research
4 calls in loops: nothing to do
```

1. **Decimals first.** The cheapest, and it unblocks the most code in this project: everything in `f64` that is really money-like. It changes no encoding.
2. **Several observations.** Small, and it closes a limit already listed in the phase 10 report.
3. **Nested entities.** Needed before lists of entities are worth having.
4. **Bits.** Self-contained; worth doing before lists because it removes the random host from every later contract.
5. **Small lists (3A).** The first piece with a real risk, taken once everything it rests on is in place.
6. **Large lists (3B).** Not scheduled. Decide after 3A shows what a step over 64 batches costs.

`hormiguero` as the test of each stage: 1 → `reserva` and `Reglas::revisar`; 5 → `Hormiga` and `Lugar` as contracts; 2 → `Azar`; 3A → `criar` and the batches.

## The earlier sketch, reviewed

A sketch of syntax for these pieces reached this session after the sections above were written. It was never checked against the grammar. Line by line:

| Sketch | Verdict | Why |
| --- | --- | --- |
| `type Comida = Fixed<2>` | Same idea as `scale`, other spelling | Pacto has no `<>` and the sketch gives no width; `u64 scale 2` keeps the integer type visible, which the range proofs need |
| `type Semilla = Bits<64>` | Not as a type | A type lets a bit value sit next to integer arithmetic in one operation, which is the combination that timed out. The border belongs to the operation (`wrapping op`) |
| `store hormigas: List<Hormiga, max 512>` | Not as a `store` | A store is storage the shell holds, reached by key under a capability, one fixed set of entries per atomic operation. A list is a value. Mixing the words would give one name to two things |
| `store nidos: Map<Id, Nido, max 64>` | A bounded map is fine; not as a `store` | Same reason. As a value it is a list of pairs with no key twice |
| `ensures: forall h in hormigas: h.energia >= 0` | Yes, as a bounded form | It is `all(h in hormigas: ..)`. The word `forall` suggests the unbounded quantifier, which the language should not have. This particular fact is better as the entity's own `where` |
| `for h in hormigas invariant: ... decreases: ...` | Partly | Bodies are Rust and annotations are doc comments on a `while`. A `for` over a bounded list is a reasonable addition and needs no `decreases`: the list ends |
| `entity Colonia { reina: Hormiga, obreras: List<Hormiga, max 512> }` | Yes in content, no in form | Entities have no braces. A nested entity and a list field are pieces 5 and 3A. 512 entities unrolled is larger than anything measured here |
| `observes: at = now(), r = rand(semilla)` | Half | One `observes` per line today; a comma list is harmless sugar. `rand(semilla)` is not an observation: a call that takes its seed is a function, and belongs in the proof as a `wrapping op` |

## What this does not settle

- **The simulation itself has to change first.** Moving `sim` from floating point to fixed point is a change in that project's Rust, with its own behaviour differences. Nothing here measures it.
- **Movement and geometry** (`sqrt`, unit vectors) stay in the shell under every option above.
- **No syntax above has been through the parser.** The names (`scale`, `wrapping op`, `list of T max N`, `variant`) are proposals.
- **Every measurement is one small formula**, on one machine. They show which encodings are hopeless (two timed out) more reliably than which are fine.
