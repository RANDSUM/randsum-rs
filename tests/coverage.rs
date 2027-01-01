//! Every claim of the spec that bears on an implementation is backed by a test.
//!
//! `spec/claims/v<version>.json` is the claim registry and shared claim test suite
//! of the specification; `scripts/sync-spec.sh` copies it here with the spec and
//! the vectors. Each claim's `check` says how it is backed:
//!
//! - `test`: a shared claim test cites it, or a test in this crate does;
//! - `declaration`: the implementation states it, so a test in this crate cites it;
//! - `document`: it is about the specification text itself, and is not checked here.
//!
//! A test in this crate cites a claim as `[6.5.2#4]` in its doc comment.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::Value as Json;

struct Claim {
    id: String,
    text: String,
    check: String,
}

fn file() -> Json {
    let text = support::read_spec("spec/claims/v{v}.json");
    serde_json::from_str(&support::lone_surrogates(&text)).expect("valid JSON")
}

fn claims() -> Vec<Claim> {
    file()["claims"]
        .as_array()
        .expect("a claims array")
        .iter()
        .map(|c| Claim {
            id: c["id"].as_str().unwrap().to_owned(),
            text: c["text"].as_str().unwrap_or_default().to_owned(),
            check: c["check"].as_str().unwrap_or("test").to_owned(),
        })
        .collect()
}

fn retired() -> Vec<String> {
    file()["retired"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

/// The claims the shared tests back.
fn shared() -> BTreeSet<String> {
    file()["tests"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|t| t["claims"].as_array().cloned().unwrap_or_default())
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.display().to_string(),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

/// Every `[id]` this crate's tests cite, with the files that cite it.
fn citations() -> BTreeMap<String, BTreeSet<String>> {
    let mut files = Vec::new();
    sources(Path::new("tests"), &mut files);
    let mut cited: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (file, text) in files {
        if file.ends_with("coverage.rs") {
            continue;
        }
        for (start, _) in text.match_indices('[') {
            let rest = &text[start + 1..];
            let Some(end) = rest.find(']') else { continue };
            let id = &rest[..end];
            let valid = id.split_once('#').is_some_and(|(s, n)| {
                !s.is_empty()
                    && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
                    && !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_digit())
            });
            if valid {
                cited.entry(id.to_owned()).or_default().insert(file.clone());
            }
        }
    }
    cited
}

#[test]
fn the_registry_matches_the_vendored_spec() {
    let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // The claims come from the core and from RDN Conformance.
    let body = normalize(&format!(
        "{}\n{}",
        support::spec(),
        support::read_spec("spec/conformance/v{v}.md")
    ));
    let missing: Vec<String> = claims()
        .into_iter()
        .filter(|c| {
            // A table row or ABNF line is held without its markup; check its words.
            let words = normalize(&c.text.replace('|', " "));
            words
                .split(' ')
                .filter(|w| w.len() > 3)
                .any(|w| !body.contains(w))
        })
        .map(|c| c.id)
        .collect();
    assert!(
        missing.is_empty(),
        "claims not in the spec text (run scripts/sync-spec.sh): {missing:?}"
    );
}

#[test]
fn every_implementation_claim_is_backed() {
    let cited = citations();
    let shared = shared();
    let untested: Vec<String> = claims()
        .iter()
        .filter(|c| match c.check.as_str() {
            "test" => !shared.contains(&c.id) && !cited.contains_key(&c.id),
            "declaration" => !cited.contains_key(&c.id),
            _ => false,
        })
        .map(|c| {
            format!(
                "{} ({})  {}",
                c.id,
                c.check,
                c.text.chars().take(100).collect::<String>()
            )
        })
        .collect();
    assert!(
        untested.is_empty(),
        "{} claims are not backed; cite each id in a test's doc comment:\n{}",
        untested.len(),
        untested.join("\n")
    );
}

#[test]
fn every_cited_claim_exists() {
    let ids: BTreeSet<String> = claims().into_iter().map(|c| c.id).collect();
    let retired = retired();
    let stale: Vec<String> = citations()
        .into_iter()
        .filter(|(id, _)| !ids.contains(id))
        .map(|(id, files)| {
            let note = if retired.contains(&id) {
                " (retired)"
            } else {
                ""
            };
            format!("{id}{note} in {files:?}")
        })
        .collect();
    assert!(
        stale.is_empty(),
        "the spec no longer makes these claims: {stale:?}"
    );
}

#[test]
fn every_claim_says_how_it_is_checked() {
    let unknown: Vec<String> = claims()
        .into_iter()
        .filter(|c| !matches!(c.check.as_str(), "test" | "declaration" | "document"))
        .map(|c| format!("{}: {}", c.id, c.check))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}
