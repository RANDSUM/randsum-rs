//! The shared claim tests of the spec (`spec/claims/v<version>.json`), replayed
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
    serde_json::from_str(&support::lone_surrogates(&support::read_spec(
        "spec/claims/v{v}.json",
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

/// The fields every claim test may carry. `profiles` names the spelling profiles
/// a test needs (RDN Conformance Section C3.4); this crate claims all four, so
/// every such test is required.
const COMMON: [&str; 7] = [
    "id",
    "kind",
    "claims",
    "conformanceLevel",
    "note",
    "notation",
    "profiles",
];

/// The other fields each kind of test may carry: what this file judges. Any
/// field outside these fails the test, so that a field added to the claim suite
/// is never passed unread.
fn fields_of(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "roll" | "accept" => &[
            "rolls",
            "expectPool",
            "expectTotal",
            "expectResults",
            "expectPoolSize",
            "expectPoolSizeRange",
            "expectTotalRange",
            "expectResultCount",
            "expectFaces",
            "expectDistinct",
            "expectDraws",
            "expectRecord",
        ],
        "reject" => &["rolls", "expectDraws"],
        "same" => &["rolls", "notations", "expectRejected"],
        "distribution" => &[
            "samples",
            "seeds",
            "tally",
            "passSize",
            "expectFaces",
            "expectWeights",
        ],
        "seeded" => &["samples", "seeds"],
        _ => return None,
    })
}

/// A field of `test` that this file does not judge for its kind, if any.
fn unread_field(test: &Json) -> Option<String> {
    let kind = test["kind"].as_str().unwrap_or_default();
    let Some(known) = fields_of(kind) else {
        return Some(format!("unknown kind {:?}", test["kind"]));
    };
    let fields = test.as_object()?;
    if let Some(f) = fields
        .keys()
        .find(|k| !COMMON.contains(&k.as_str()) && !known.contains(&k.as_str()))
    {
        return Some(format!("a {kind} test's field {f:?} is not judged here"));
    }
    let results = test.get("expectResults").and_then(Json::as_array);
    for r in results.into_iter().flatten() {
        let keys = r.as_object()?.keys();
        if let Some(f) = keys
            .into_iter()
            .find(|k| !["pool", "total", "record"].contains(&k.as_str()))
        {
            return Some(format!(
                "an expectResults entry's field {f:?} is not judged here"
            ));
        }
    }
    None
}

/// An inclusive `[min, max]` range from the test, a null bound being none.
/// An inclusive range, a `None` bound being none.
type Range = (Option<i64>, Option<i64>);

fn range(test: &Json, field: &str) -> Result<Option<Range>, String> {
    let Some(value) = test.get(field) else {
        return Ok(None);
    };
    let bound = |b: &Json| match b {
        Json::Null => Ok(None),
        b => b
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("{field} has the bound {b}")),
    };
    match value.as_array().map(Vec::as_slice) {
        Some([min, max]) => Ok(Some((bound(min)?, bound(max)?))),
        _ => Err(format!("{field} is not a [min, max] pair: {value}")),
    }
}

fn within(value: i64, (min, max): Range) -> bool {
    min.is_none_or(|m| value >= m) && max.is_none_or(|m| value <= m)
}

/// Why one evaluation's pool and total fail the test's pool and total fields, or `None`.
fn pool_failure(test: &Json, pool: &[Json], total: &Json) -> Option<String> {
    if let Some(faces) = test.get("expectFaces") {
        let faces = faces.as_array()?;
        if let Some(v) = pool.iter().find(|v| !faces.contains(v)) {
            return Some(format!("{v} is not one of {faces:?}"));
        }
    }
    if test.get("expectDistinct") == Some(&Json::Bool(true)) {
        for (i, v) in pool.iter().enumerate() {
            if pool[..i].contains(v) {
                return Some(format!("{v} repeats in {pool:?}"));
            }
        }
    }
    if let Some(expected) = test.get("expectPool") {
        if Json::Array(pool.to_vec()) != *expected {
            return Some(format!("expected the pool {expected}, got {pool:?}"));
        }
    }
    if let Some(size) = test.get("expectPoolSize") {
        if size.as_u64() != Some(pool.len() as u64) {
            return Some(format!("expected {size} dice, got {pool:?}"));
        }
    }
    match range(test, "expectPoolSizeRange") {
        Err(why) => return Some(why),
        Ok(Some(sizes)) if !within(i64::try_from(pool.len()).ok()?, sizes) => {
            return Some(format!("expected {sizes:?} dice, got {pool:?}"));
        }
        Ok(_) => {}
    }
    if let Some(expected) = test.get("expectTotal") {
        if total != expected {
            return Some(format!("expected the total {expected}, got {total}"));
        }
    }
    match range(test, "expectTotalRange") {
        Err(why) => return Some(why),
        Ok(Some(bounds)) if !total.as_i64().is_some_and(|t| within(t, bounds)) => {
            return Some(format!("expected a total in {bounds:?}, got {total}"));
        }
        Ok(_) => {}
    }
    None
}

/// Checks a roll against the test's expectations, as the runner does
/// (`resultFailure` in the spec package's `src/claims.ts`); `None` when they hold.
fn expectations(test: &Json, roll: &Roll, repeated: bool, draws: Option<usize>) -> Option<String> {
    let got = evaluations(roll);
    // The Records profile (Section 10.9.1): the record of a single evaluation,
    // or of each evaluation of a repeat.
    let records: Vec<Json> = match roll.evaluations.iter().map(record::record).collect() {
        Ok(records) => records,
        Err(why) => return Some(why),
    };
    if let Some(results) = test.get("expectResults") {
        if !repeated {
            return Some(format!("expected results, got the single answer {got:?}"));
        }
        let results = results.as_array()?;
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
        for (r, got) in results.iter().zip(&records) {
            if let Some(expected) = r.get("record") {
                if !record::holds(got, expected) {
                    return Some(format!("expected the record {expected}, got {got}"));
                }
            }
        }
    } else {
        if let Some(count) = test.get("expectResultCount") {
            if !repeated {
                return Some(format!("expected {count} results, got a single answer"));
            }
            if count.as_u64() != Some(got.len() as u64) {
                return Some(format!("expected {count} results, got {}", got.len()));
            }
        }
        if repeated {
            if test["kind"] != "accept" {
                return Some(format!("expected a single answer, got the results {got:?}"));
            }
            // A repeated notation rolled at random: each evaluation meets the expectations.
            for (i, (pool, total)) in got.iter().enumerate() {
                if let Some(why) = pool_failure(test, pool, total) {
                    return Some(format!("result {}: {why}", i + 1));
                }
            }
        } else {
            let [(pool, total)] = got.as_slice() else {
                return Some(format!("expected one evaluation, got {got:?}"));
            };
            if let Some(why) = pool_failure(test, pool, total) {
                return Some(why);
            }
        }
    }
    if let Some(expected) = test.get("expectRecord") {
        if repeated || records.len() != 1 || !record::holds(&records[0], expected) {
            return Some(format!("expected the record {expected}, got {records:?}"));
        }
    }
    if let (Some(expected), Some(drawn)) = (test.get("expectDraws"), draws) {
        if expected.as_u64() != Some(drawn as u64) {
            return Some(format!("expected {expected} draws, made {drawn}"));
        }
    }
    None
}

/// Whether `notation` is repeated (`xN`): its answer is `results`, one per evaluation.
fn repeated(notation: &str) -> bool {
    randsum::parse(notation).is_ok_and(|n| !n.repeats().is_empty())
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
        None | Some("faces") => (pools.iter().flatten().filter_map(index).collect(), p),
        Some(other) => return Some(format!("unknown tally {other:?}")),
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
                r.evaluations
                    .iter()
                    .map(|e| record::record(e).unwrap_or_else(|why| panic!("{why}")))
                    .collect(),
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
    if let Some(why) = unread_field(test) {
        return Some(why);
    }
    let notation = || test["notation"].as_str().expect("a notation");
    match test["kind"].as_str() {
        Some("roll") => match replayed(notation(), queue(test)) {
            (Ok(roll), draws) => expectations(test, &roll, repeated(notation()), Some(draws)),
            (Err(e), _) => Some(format!("signalled {e}")),
        },
        Some("reject") => match replayed(notation(), queue(test)) {
            (Ok(roll), _) => Some(format!("expected an error, rolled {roll:?}")),
            (Err(_), draws) => match test.get("expectDraws") {
                Some(n) if n.as_u64() != Some(draws as u64) => {
                    Some(format!("rejected after {draws} draws, expected {n}"))
                }
                _ => None,
            },
        },
        Some("accept") => match randsum::roll(notation()) {
            Ok(roll) => expectations(test, &roll, repeated(notation()), None),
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
            let rejected = outcomes.first().is_none_or(Option::is_none);
            let expect_rejected = test.get("expectRejected") == Some(&Json::Bool(true));
            if rejected != expect_rejected {
                return Some(if rejected {
                    format!("{notations:?}: the first is rejected, so the test compares nothing")
                } else {
                    format!(
                        "{notations:?}: expected every notation to be rejected, got {outcomes:?}"
                    )
                });
            }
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

/// [1.3#3] [1.3#4] [10.4#1] Every shared claim test passes.
#[test]
fn every_shared_claim_test_passes() {
    let file = file();
    let Some(tests) = file.get("tests").and_then(Json::as_array) else {
        panic!("the claim registry has no tests: run scripts/sync-spec.sh");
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

/// The judge reads every expectation it is given: a wrong range or count fails, and a
/// field it does not know fails rather than passing unread.
#[test]
fn the_judge_fails_what_it_cannot_confirm() {
    use serde_json::json;
    let fails = |test: Json| assert!(judge(&test).is_some(), "{test} passed");
    let passes = |test: Json| assert_eq!(judge(&test), None, "{test}");
    let accept = |extra: Json| {
        let mut test =
            serde_json::json!({ "id": 1, "kind": "accept", "notation": "4d6", "claims": [] });
        test.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        test
    };
    passes(accept(
        json!({ "expectPoolSizeRange": [4, 4], "expectTotalRange": [4, 24] }),
    ));
    passes(accept(
        json!({ "expectPoolSizeRange": [1, null], "expectTotalRange": [null, 24] }),
    ));
    fails(accept(json!({ "expectPoolSizeRange": [5, null] })));
    fails(accept(json!({ "expectTotalRange": [25, null] })));
    fails(accept(json!({ "expectTotalRange": [4] })));
    fails(accept(json!({ "expectResultCount": 1 })));
    fails(accept(json!({ "expectSomethingNew": true })));
    fails(accept(json!({ "expectWeights": [1] })));
    let repeated = |extra: Json| {
        let mut test = accept(extra);
        test["notation"] = json!("4d6Lx3");
        test
    };
    passes(repeated(
        json!({ "expectResultCount": 3, "expectPoolSize": 3, "expectTotalRange": [3, 18] }),
    ));
    fails(repeated(json!({ "expectResultCount": 2 })));
    fails(repeated(json!({ "expectPoolSize": 9 })));
    fails(repeated(json!({ "expectTotalRange": [19, null] })));
    let text = |total: Json| json!({ "id": 1, "kind": "roll", "notation": "2d{a,b}", "rolls": [1, 2], "claims": [], "expectTotal": total });
    passes(text(Json::Null));
    fails(text(json!(0)));
    fails(json!({ "id": 1, "kind": "same", "notations": ["1d6q", "1d6q"], "claims": [] }));
    passes(
        json!({ "id": 1, "kind": "same", "notations": ["1d6q", "1d6q"], "claims": [], "expectRejected": true }),
    );
    fails(
        json!({ "id": 1, "kind": "same", "notations": ["1d6", "1d6"], "rolls": [1], "claims": [], "expectRejected": true }),
    );
}
