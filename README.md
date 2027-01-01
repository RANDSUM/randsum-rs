# randsum-rs

[![RDN 1.0.0 Level 4: Full](https://notation.randsum.dev/badges/v1.0.0/level-4.svg)](https://notation.randsum.dev/v/1.0.0/#11-conformance-levels)

RANDSUM Dice Notation (RDN) 1.0.0 in Rust: a parser and roller for dice notation such as `4d6L`, `(1d8+4)*2` and `{4d6,3d8}kh`, written from the [specification](https://notation.randsum.dev/v/1.0.0/) and checked by its conformance vectors and claim tests. It has no dependencies.

RDN 1.0.0 Level 4 (Full) conformant, with Records, Descriptions, Seeded, Foundry spellings, Roll20 spellings, d20 spellings and rpg-dice-roller spellings.

```rust
use randsum::random::Replay;

// At random
let roll = randsum::roll("4d6L").unwrap();
println!("{:?}", roll.total());

// With fixed die values, as the conformance vectors replay them
let roll = randsum::roll_with("4d6L", &mut Replay::new(vec![3, 5, 2, 6])).unwrap();
assert_eq!(roll.total(), Some(14));

// Parse and validate without rolling; Display gives the canonical form
let notation = randsum::parse("2d20kh1").unwrap();
assert_eq!(notation.to_string(), "2d20K");
```

`roll` returns one evaluation, or one per repeat (`4d6Lx6`), each with its total and every die expression's pool, total and annotation, in written order. Each evaluation also carries its roll record (the Records profile, RDN Conformance Section C3.1): every die expression's steps, from the dice as rolled through each modifier with where each die came from, and the expression tree with each node's value. Each step also says what it did in the sentence the Descriptions profile gives it (RDN Conformance Section C3.2), such as `Drop the lowest die`. `parse` gives the expression tree: die expressions, numbers, parentheses, functions, pool groups and operators. Within `floor`, `ceil` and `round` a node's value can be a fraction, in `Node::fraction`. Every error is a `randsum::Error`, returned with no result.

## Limits

Section 10 of the specification asks implementations to document these. None can be removed. The first five can be changed through `Limits` (`Limits::default().explosions(…)`, `.rerolls(…)`, `.die_rolls(…)`, `.quantity(…)` and `.sides(…)`); the last three are fixed.

| Limit | Default | Set with |
| --- | --- | --- |
| New dice per die for Explode; added rolls per die for Compound, Penetrate and Wild Die; rolls past the sequence for Explode Sequence | 1000 | `Limits::explosions` |
| Reroll attempts per die, for Reroll and Unique | 99 | `Limits::rerolls` |
| Die rolls one notation may cause, across every die expression and repeat | 1,000,000 (at most 10,000,000) | `Limits::die_rolls` |
| Quantity of one die expression | 10,000 | `Limits::quantity` |
| Sides of one die | 1,000,000 | `Limits::sides` |
| Evaluations of a repeated notation | 100,000 | fixed |
| Length of a notation | 1000 characters | fixed |
| Nesting of parentheses and pool groups | 64 | fixed |

Every value is a 64-bit integer; an operand, pool value or total past that range is an error.

## The shared lexicon

`src/lexicon.rs` is generated from the specification's lexicon (`spec/lexicon/v1.0.0.json`), the same file the TypeScript roller's lexer is generated from: every token of the grammar, the operand it takes and the modifier it spells, and each modifier's classification. The parser matches die cores and modifiers against that table, longest token first. After a spec update, `RDN_REGEN=1 cargo test --test lexicon` regenerates it.

## Choices the specification leaves to implementations

- A die with string faces (`d{fire,ice}`) takes no modifier (Section 6.2).
- Notation is the only input: there is no options object, and independent rolls are separate calls (Sections 5.3, 8.2).
- Descriptions are in English only (Section 12).
- The random source is xoshiro256\*\* seeded from the operating system, with rejection sampling for unbiased faces. It is not cryptographically secure: where people rely on rolls they can't see made, pass your own `DieSource` backed by a CSPRNG (Section 13.4).

## Tests

```sh
cargo test                       # vectors, shared claim tests, coverage and this crate's own tests
cargo build --release --features adapter
npx @randsum/notation-spec@0.12.0 --level 4 --require-claims --descriptions --seeded --spellings foundry,roll20,d20,rpg-dice-roller -- target/release/rdn-adapter
```

- `tests/vectors.rs` replays every conformance vector.
- `tests/claims.rs` runs the specification's shared claim tests, the same ones every RDN implementation runs.
- `tests/coverage.rs` fails unless every claim of the specification that bears on an implementation is backed by a shared claim test or a test here.
- `tests/lexicon.rs` fails when `src/lexicon.rs` no longer matches the lexicon.
- `tests/versions.rs` fails when `spec/SOURCE`, the docs or the spec version disagree with the package CI pins (`NOTATION_SPEC` in `.github/workflows/ci.yml`).
- `tests/api.rs` and `tests/classification.rs` cover what the shared tests can't reach from outside: limits, the canonical form, UTF-8 input, the random source and the classification of Appendix B.
- `rdn-adapter` (feature `adapter`) answers the specification's `rdn-conformance` runner, which CI also runs.

`spec/` holds a copy of the specification, its vectors, claim suite and lexicon; `scripts/sync-spec.sh` updates it from the published `@randsum/notation-spec` package that CI pins, and CI fails if the copy differs from it. The package's source is [RANDSUM/notation-spec](https://github.com/RANDSUM/notation-spec).

## Licence

The code is MIT. The copy of the specification in `spec/` is CC BY 4.0: RANDSUM Dice Notation Specification, https://notation.randsum.dev/, licensed under CC BY 4.0 (see `spec/LICENSE.md`).
