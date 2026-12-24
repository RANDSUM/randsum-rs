# AGENTS.md

For every coding agent. Instructions only: history is in git.

## What this is

RANDSUM Dice Notation (RDN) 0.10.0 in Rust, written from the specification (`spec/v0.10.0.md`), not translated from the TypeScript roller (`@randsum/roller`). Where the spec is unclear or the two disagree, follow the spec text and raise it on the spec repository, RANDSUM/notation-spec.

## Never

- Never edit `spec/`: it is a copy. `scripts/sync-spec.sh` updates it from RANDSUM/notation-spec.
- Never skip, ignore or weaken a vector or a shared claim test to get green. A failing one is a bug here or a question for the spec.
- Never add a dependency to the library; `serde_json` is for the adapter and the tests only.

## Build & validation

```bash
cargo fmt --check
cargo clippy --all-targets --features adapter -- -D warnings
cargo test --features adapter
cargo build --release --features adapter && npx @randsum/notation-spec --level 4 -- target/release/rdn-adapter
```

## Tests

Test first. A change in behavior starts with the shared claim test or vector that pins it, or, for what the shared tests can't reach (limits, the canonical form, the random source, Section 3's classification), a test in `tests/` whose doc comment cites the claim ids it backs, as `[6.5.2#4]`. `tests/coverage.rs` fails on a claim that nothing backs.

After a spec change: `scripts/sync-spec.sh`, then `cargo test`.

## Merging

Conventional-commit titles with a scope (`feat(parse):`, `fix(eval):`, `ci:`). One pull request per ask; squash-merge once CI is green.
