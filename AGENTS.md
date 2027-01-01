# AGENTS.md

For every coding agent. Instructions only: history is in git.

## What this is

RANDSUM Dice Notation (RDN) 1.0.0 in Rust, written from the specification (`spec/v1.0.0.md`), not translated from the TypeScript roller (`@randsum/roller`). Where the spec is unclear or the two disagree, follow the spec text and raise it on the spec repository, RANDSUM/notation-spec.

## Never

- Never edit `spec/`: it is a copy. `scripts/sync-spec.sh` updates it from the published `@randsum/notation-spec` package.
- Never edit `src/lexicon.rs`: it is generated from `spec/lexicon/`. `RDN_REGEN=1 cargo test --test lexicon` regenerates it.
- Never skip, ignore or weaken a vector or a shared claim test to get green. A failing one is a bug here or a question for the spec.
- Never add a dependency to the library; `serde_json` is for the adapter and the tests only.

## Build & validation

```bash
cargo fmt --check
cargo clippy --all-targets --features adapter -- -D warnings
cargo test --features adapter
cargo build --release --features adapter && npx @randsum/notation-spec@0.12.0 --level 4 --require-claims --descriptions --seeded --spellings foundry,roll20,d20,rpg-dice-roller -- target/release/rdn-adapter
```

## Tests

Test first. A change in behavior starts with the shared claim test or vector that pins it, or, for what the shared tests can't reach (limits, the canonical form, the random source, Appendix B's classification), a test in `tests/` whose doc comment cites the claim ids it backs, as `[8.5.1#2]`. `tests/coverage.rs` fails on a claim that nothing backs.

After a spec change: bump the package pin (`NOTATION_SPEC` in `.github/workflows/ci.yml`, and the `npx` command above and in `README.md`) and, for a new spec version, `spec_version!` in `src/lib.rs` and the version named in the docs; run `scripts/sync-spec.sh`, then `RDN_REGEN=1 cargo test --test lexicon` and `cargo test`. `tests/versions.rs` fails on any place left behind.

## Merging

Conventional-commit titles with a scope (`feat(parse):`, `fix(eval):`, `ci:`). One pull request per ask; squash-merge once CI is green.
