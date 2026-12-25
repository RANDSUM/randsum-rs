//! The shared claim tests of RDN 0.13.0 (`spec/claims/v0.13.0.json`), replayed
//! in-process. CI also runs them through `rdn-conformance --require-claims`.
//!
//! Each test names the spec claims it backs; `tests/coverage.rs` counts a claim
//! as tested when a shared test or a test in this crate cites it.

mod support;

#[path = "../src/bin/rdn-adapter/record.rs"]
mod record;

use randsum::random::Replay;
use randsum::{Roll, Value};
use serde_json::Value as Json;

fn file() -> Json {
    serde_json::from_str(&support::lone_surrogates(include_str!(
        "../spec/claims/v0.13.0.json"
    )))
    .expect("the claims file is JSON")
}

/// The rolls, one queue in draw order; a `[value, sides]` pair gives its value.
fn queue(test: &Json) -> Vec<i64> {
    test.get("rolls")
        .and_then(Json::as_array)
        .map(|rolls| {
            rolls
                .iter()
                .map(|r| match r {
                    Json::Array(pair) => pair[0].as_i64().expect("a value"),
                    v => v.as_i64().expect("an integer roll"),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn json(v: &Value) -> Json {
    match v {
        Value::Int(n) => Json::from(*n),
        Value::Text(t) => Json::from(t.as_str()),
    }
}

/// Each evaluation's pools, joined, and its total.
type Outcome = Vec<(Vec<Json>, Json)>;

/// Each evaluation's pools, joined, and its total.
fn evaluations(roll: &Roll) -> Outcome {
    roll.evaluations
        .iter()
        .map(|e| {
            let pool = e
                .expressions
                .iter()
                .flat_map(|x| x.pool.iter().map(json))
                .collect();
            (pool, e.total.map_or(Json::Null, Json::from))
        })
        .collect()
}

/// Checks a roll against the test's expectations; `None` when they hold.
fn expectations(test: &Json, roll: &Roll, draws: Option<usize>) -> Option<String> {
    let got = evaluations(roll);
    let one = || got.first().cloned().unwrap_or_default();
    if let Some(pool) = test.get("expectPool") {
        if got.len() != 1 || Json::Array(one().0) != *pool {
            return Some(format!("expected the pool {pool}, got {got:?}"));
        }
    }
    if let Some(total) = test.get("expectTotal") {
        if got.len() != 1 || one().1 != *total {
            return Some(format!("expected the total {total}, got {got:?}"));
        }
    }
    if let Some(results) = test.get("expectResults").and_then(Json::as_array) {
        let expected: Vec<(Vec<Json>, Json)> = results
            .iter()
            .map(|r| {
                (
                    r["pool"].as_array().cloned().unwrap_or_default(),
                    r["total"].clone(),
                )
            })
            .collect();
        if got != expected {
            return Some(format!("expected the results {expected:?}, got {got:?}"));
        }
    }
    // The Records profile (Section 10.9.1): the record of a single evaluation,
    // or of each evaluation of a repeat.
    let records: Vec<Json> = roll.evaluations.iter().map(record::record).collect();
    if let Some(expected) = test.get("expectRecord") {
        if records.len() != 1 || !record::holds(&records[0], expected) {
            return Some(format!("expected the record {expected}, got {records:?}"));
        }
    }
    if let Some(results) = test.get("expectResults").and_then(Json::as_array) {
        for (r, got) in results.iter().zip(&records) {
            if let Some(expected) = r.get("record") {
                if !record::holds(got, expected) {
                    return Some(format!("expected the record {expected}, got {got}"));
                }
            }
        }
    }
    let all: Vec<Json> = got.iter().flat_map(|(p, _)| p.clone()).collect();
    if let Some(size) = test.get("expectPoolSize").and_then(Json::as_u64) {
        if all.len() as u64 != size {
            return Some(format!("expected {size} dice, got {all:?}"));
        }
    }
    if let Some(faces) = test.get("expectFaces").and_then(Json::as_array) {
        if let Some(v) = all.iter().find(|v| !faces.contains(v)) {
            return Some(format!("{v} is not one of {faces:?}"));
        }
    }
    if test.get("expectDistinct") == Some(&Json::Bool(true)) {
        let mut seen = Vec::new();
        for v in &all {
            if seen.contains(v) {
                return Some(format!("{v} repeats in {all:?}"));
            }
            seen.push(v.clone());
        }
    }
    if let (Some(expected), Some(drawn)) = (test.get("expectDraws").and_then(Json::as_u64), draws) {
        if drawn as u64 != expected {
            return Some(format!("expected {expected} draws, made {drawn}"));
        }
    }
    None
}

fn replayed(notation: &str, rolls: Vec<i64>) -> (Result<Roll, randsum::Error>, usize) {
    let mut replay = Replay::new(rolls);
    let result = randsum::roll_with(notation, &mut replay);
    (result, replay.calls())
}

/// Why `test` fails, or `None` when it passes.
fn judge(test: &Json) -> Option<String> {
    let notation = || test["notation"].as_str().expect("a notation");
    match test["kind"].as_str() {
        Some("roll") => match replayed(notation(), queue(test)) {
            (Ok(roll), draws) => expectations(test, &roll, Some(draws)),
            (Err(e), _) => Some(format!("signalled {e}")),
        },
        Some("reject") => match replayed(notation(), queue(test)) {
            (Ok(roll), _) => Some(format!("expected an error, rolled {roll:?}")),
            (Err(_), draws) => test
                .get("expectDraws")
                .and_then(Json::as_u64)
                .filter(|&n| n != draws as u64)
                .map(|n| format!("rejected after {draws} draws, expected {n}")),
        },
        Some("accept") => match randsum::roll(notation()) {
            Ok(roll) => expectations(test, &roll, None),
            Err(e) => Some(format!("signalled {e}")),
        },
        Some("same") => {
            let notations: Vec<&str> = test["notations"]
                .as_array()?
                .iter()
                .filter_map(Json::as_str)
                .collect();
            let outcomes: Vec<Option<Outcome>> = notations
                .iter()
                .map(|n| replayed(n, queue(test)).0.ok().map(|r| evaluations(&r)))
                .collect();
            outcomes
                .windows(2)
                .any(|w| w[0] != w[1])
                .then(|| format!("{notations:?} differ: {outcomes:?}"))
        }
        other => Some(format!("unknown kind {other:?}")),
    }
}

/// [1.3#3] [1.3#4] [9.5#1] Every shared claim test passes.
#[test]
fn every_shared_claim_test_passes() {
    let file = file();
    let Some(tests) = file.get("tests").and_then(Json::as_array) else {
        panic!("spec/claims/v0.13.0.json has no tests: run scripts/sync-spec.sh");
    };
    let failures: Vec<String> = tests
        .iter()
        .filter_map(|t| {
            judge(t).map(|why| {
                format!(
                    "test {} `{}` {}: {why}",
                    t["id"], t["notation"], t["claims"]
                )
            })
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} claim tests fail:\n{}",
        failures.len(),
        tests.len(),
        failures.join("\n")
    );
}
