//! The shared claim tests of RDN 0.14.0 (`spec/claims/v0.14.0.json`), replayed
//! in-process. CI also runs them through `rdn-conformance --require-claims`.
//!
//! Each test names the spec claims it backs; `tests/coverage.rs` counts a claim
//! as tested when a shared test or a test in this crate cites it.

mod support;

#[path = "../src/bin/rdn-adapter/record.rs"]
mod record;

use randsum::random::{Replay, SystemRandom};
use randsum::{Roll, Value};
use serde_json::Value as Json;

fn file() -> Json {
    serde_json::from_str(&support::lone_surrogates(include_str!(
        "../spec/claims/v0.14.0.json"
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

/// The natural log of the gamma function (Lanczos, g = 7, n = 9).
#[allow(clippy::cast_precision_loss)]
fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_039_169_991_86,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let z = x - 1.0;
    let sum = C[1..]
        .iter()
        .enumerate()
        .fold(C[0], |acc, (i, c)| acc + c / (z + i as f64 + 1.0));
    let t = z + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (z + 0.5) * t.ln() - t + sum.ln()
}

/// The upper and lower tail probabilities of a chi-squared statistic `x` on `df` degrees of freedom.
#[allow(clippy::many_single_char_names)]
fn chi_squared_tails(x: f64, df: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (1.0, 0.0);
    }
    let (a, h) = (df / 2.0, x / 2.0);
    let front = (-h + a * h.ln() - ln_gamma(a)).exp();
    if h < a + 1.0 {
        // The lower regularized gamma function, by its series
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, 1.0);
        while term.abs() > sum.abs() * 1e-16 && n < 10_000.0 {
            term *= h / (a + n);
            sum += term;
            n += 1.0;
        }
        let lower = sum * front;
        return (1.0 - lower, lower);
    }
    // The upper regularized gamma function, by its continued fraction
    let tiny = 1e-300;
    let mut b = h + 1.0 - a;
    let mut c = 1.0 / tiny;
    let mut d = 1.0 / b;
    let mut f = d;
    for i in 1..10_000 {
        let an = -f64::from(i) * (f64::from(i) - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < tiny {
            d = tiny;
        }
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        f *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    let upper = front * f;
    (upper, 1.0 - upper)
}

/// A distribution test fails in either tail below this (spec Section 11.3.3).
const SIGNIFICANCE: f64 = 1e-6;
/// The lower tail is checked only from this many degrees of freedom (Section 11.3.3):
/// with fewer, whole-number counts hit the expected ones exactly too often.
const LOWER_TAIL_DF: usize = 5;

/// The rolls of a `distribution` or `seeded` test. With `seeds`, one per seed
/// from 1 (seed 1 again last on a `seeded` test); otherwise `samples` rolls,
/// each from a seed of the test's own so that this in-process run repeats.
/// CI's runner sends no seed, and so checks the crate's unseeded source too.
fn seeded_rolls(test: &Json) -> Result<Vec<Roll>, String> {
    let notation = test["notation"].as_str().ok_or("no notation")?;
    let seeds: Vec<u64> = match test.get("seeds").and_then(Json::as_u64) {
        Some(n) if test["kind"] == "seeded" => (1..=n).chain([1]).collect(),
        Some(n) => (1..=n).collect(),
        None => {
            let id = test["id"].as_u64().unwrap_or(0);
            let n = test.get("samples").and_then(Json::as_u64).unwrap_or(1);
            (0..n).map(|i| id * 1000 + i).collect()
        }
    };
    seeds
        .into_iter()
        .map(|seed| {
            randsum::roll_with(notation, &mut SystemRandom::seeded(seed))
                .map_err(|e| format!("signalled {e}"))
        })
        .collect()
}

/// Why a `distribution` test's dice do not fit its expected probabilities, or `None`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn distribution(test: &Json) -> Option<String> {
    let rolls = match seeded_rolls(test) {
        Ok(rolls) => rolls,
        Err(why) => return Some(why),
    };
    let faces = test["expectFaces"].as_array()?.clone();
    let weights: Vec<f64> = test
        .get("expectWeights")
        .and_then(Json::as_array)
        .map_or_else(
            || vec![1.0; faces.len()],
            |w| w.iter().filter_map(Json::as_f64).collect(),
        );
    let total: f64 = weights.iter().sum();
    let p: Vec<f64> = weights.iter().map(|w| w / total).collect();
    let pools: Vec<Vec<Json>> = rolls
        .iter()
        .flat_map(|r| evaluations(r).into_iter().map(|(pool, _)| pool))
        .collect();
    let index = |v: &Json| faces.iter().position(|f| f == v);
    if let Some(v) = pools.iter().flatten().find(|v| index(v).is_none()) {
        return Some(format!("{v} is not one of {faces:?}"));
    }
    let k = faces.len();
    // Each outcome as an index into `expected`
    let (outcomes, expected): (Vec<usize>, Vec<f64>) = match test["tally"].as_str() {
        Some("pairs") => {
            let dice: Vec<usize> = pools.iter().flatten().filter_map(index).collect();
            let pairs: Vec<usize> = dice.chunks_exact(2).map(|c| c[0] * k + c[1]).collect();
            let probs = (0..k * k).map(|i| p[i / k] * p[i % k]).collect();
            (pairs, probs)
        }
        Some("passes") => {
            let size = test["passSize"].as_u64().unwrap_or(k as u64) as usize;
            let mut orders: Vec<Vec<usize>> = Vec::new();
            let mut passes = Vec::new();
            for pool in &pools {
                if pool.len() % size != 0 {
                    return Some(format!("a pool of {} is not passes of {size}", pool.len()));
                }
                for chunk in pool.chunks(size) {
                    let pass: Vec<usize> = chunk.iter().filter_map(index).collect();
                    let at = orders.iter().position(|o| *o == pass).unwrap_or_else(|| {
                        orders.push(pass.clone());
                        orders.len() - 1
                    });
                    passes.push(at);
                }
            }
            let count: usize = (0..size).map(|i| k - i).product();
            if orders.iter().any(|o| {
                let mut seen = o.clone();
                seen.sort_unstable();
                seen.dedup();
                seen.len() != size
            }) {
                return Some("a pass repeats a value".into());
            }
            (passes, vec![1.0 / count as f64; count])
        }
        _ => (pools.iter().flatten().filter_map(index).collect(), p),
    };
    let n = outcomes.len() as f64;
    let mut observed = vec![0.0; expected.len()];
    for o in outcomes {
        observed[o] += 1.0;
    }
    let statistic: f64 = observed
        .iter()
        .zip(&expected)
        .map(|(o, e)| (o - e * n).powi(2) / (e * n))
        .sum();
    let df = expected.len() - 1;
    let (upper, lower) = chi_squared_tails(statistic, df as f64);
    (upper < SIGNIFICANCE || (df >= LOWER_TAIL_DF && lower < SIGNIFICANCE)).then(|| {
        format!(
            "chi-squared {statistic:.1} on {} df: tails {upper:e}, {lower:e}",
            expected.len() - 1
        )
    })
}

/// Why a `seeded` test fails Section 10.9.3, or `None`.
fn seeded(test: &Json) -> Option<String> {
    let rolls = match seeded_rolls(test) {
        Ok(rolls) => rolls,
        Err(why) => return Some(why),
    };
    let answers: Vec<(Outcome, Vec<Json>)> = rolls
        .iter()
        .map(|r| {
            (
                evaluations(r),
                r.evaluations.iter().map(record::record).collect(),
            )
        })
        .collect();
    if answers.first() != answers.last() {
        return Some("seed 1 rolled differently the second time".into());
    }
    let per_seed = &answers[..answers.len() - 1];
    for (i, a) in per_seed.iter().enumerate() {
        if let Some(j) = per_seed[..i].iter().position(|b| b == a) {
            return Some(format!("seeds {} and {} rolled the same", j + 1, i + 1));
        }
    }
    None
}

/// The chi-squared tails behind the distribution tests match published critical values.
#[test]
fn chi_squared_tails_match_critical_values() {
    for (x, df, upper) in [
        (3.8415, 1.0, 0.05),
        (11.0705, 5.0, 0.05),
        (49.8018, 35.0, 0.05),
        (148.23, 99.0, 0.001),
    ] {
        let (u, l) = chi_squared_tails(x, df);
        assert!((u - upper).abs() < 1e-5, "{x} on {df}: {u}");
        assert!((u + l - 1.0).abs() < 1e-12);
    }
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
        Some("distribution") => distribution(test),
        Some("seeded") => seeded(test),
        other => Some(format!("unknown kind {other:?}")),
    }
}

/// [1.3#3] [1.3#4] [9.5#1] Every shared claim test passes.
#[test]
fn every_shared_claim_test_passes() {
    let file = file();
    let Some(tests) = file.get("tests").and_then(Json::as_array) else {
        panic!("spec/claims/v0.14.0.json has no tests: run scripts/sync-spec.sh");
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
