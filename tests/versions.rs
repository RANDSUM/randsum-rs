//! One spec version and one spec package pin, held everywhere they are written.
//!
//! The spec version is `randsum::SPEC_VERSION` (`spec_version!` in `src/lib.rs`); the
//! package pin is `NOTATION_SPEC` in `.github/workflows/ci.yml`. `scripts/sync-spec.sh`
//! reads both, so a bump is one edit each and a sync.

use std::fs;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// `NOTATION_SPEC` in CI: the package version spec/ is synced from.
fn pin() -> String {
    let ci = read(".github/workflows/ci.yml");
    let line = ci
        .lines()
        .find_map(|l| l.strip_prefix("  NOTATION_SPEC:"))
        .expect("ci.yml sets NOTATION_SPEC");
    line.trim().trim_matches(['"', '\'']).to_owned()
}

/// Every version written after `prefix` in `text`: the digits and dots that follow it.
fn versions_after<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    text.match_indices(prefix)
        .map(|(at, _)| {
            let rest = &text[at + prefix.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(rest.len());
            rest[..end].trim_end_matches('.')
        })
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

#[test]
fn spec_source_matches_the_ci_pin() {
    assert_eq!(
        read("spec/SOURCE").trim(),
        format!(
            "@randsum/notation-spec@{} (RDN {})",
            pin(),
            randsum::SPEC_VERSION
        ),
        "run scripts/sync-spec.sh"
    );
}

#[test]
fn the_docs_name_the_pinned_package() {
    let pin = pin();
    for path in ["README.md", "AGENTS.md", "src/bin/rdn-adapter/main.rs"] {
        for v in versions_after(&read(path), "@randsum/notation-spec@") {
            assert_eq!(v, pin, "{path} names @randsum/notation-spec@{v}");
        }
    }
    for path in ["README.md", "AGENTS.md"] {
        assert!(
            read(path).contains(&format!(
                "npx @randsum/notation-spec@{pin} --level 4 --require-claims --descriptions --seeded --spellings foundry,roll20,d20,rpg-dice-roller -- target/release/rdn-adapter"
            )),
            "{path} gives the conformance command CI runs"
        );
    }
}

#[test]
fn the_docs_name_the_spec_version() {
    let version = randsum::SPEC_VERSION;
    for path in [
        "README.md",
        "AGENTS.md",
        "Cargo.toml",
        "src/lib.rs",
        "src/lexicon.rs",
    ] {
        let text = read(path);
        let found: Vec<&str> = ["RDN ", "(RDN) ", "/v", "spec/v", "lexicon/v"]
            .iter()
            .flat_map(|prefix| versions_after(&text, prefix))
            .collect();
        assert!(!found.is_empty(), "{path} names no spec version");
        for v in found {
            assert_eq!(v, version, "{path} names spec version {v}");
        }
    }
}
