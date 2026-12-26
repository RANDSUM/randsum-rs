//! Helpers for the tests that back the spec's claims.
//!
//! A test cites each claim it checks as `[6.5.2#4]` in its doc comment.
//! `spec/claims/v<version>.json` lists every claim of the spec, and
//! `tests/coverage.rs` fails on any claim that no test cites.
#![allow(dead_code)]

use randsum::random::Replay;
use randsum::{Error, ErrorKind, Notation, Roll, Value};

/// A roll's outcome, for a notation that is not repeated.
#[derive(Debug)]
pub struct Outcome {
    /// The first die expression's pool, as integers.
    pub pool: Vec<i64>,
    /// Every die expression's pool, in written order.
    pub pools: Vec<Vec<Value>>,
    /// The notation's total.
    pub total: Option<i64>,
    /// The whole result.
    pub roll: Roll,
    /// How many values the roll drew.
    pub draws: usize,
}

fn ints(pool: &[Value]) -> Vec<i64> {
    pool.iter()
        .map(|v| match v {
            Value::Int(n) => *n,
            Value::Text(t) => panic!("expected a numeric pool, found the face {t:?}"),
        })
        .collect()
}

fn outcome(roll: Roll, draws: usize) -> Outcome {
    let evaluation = roll
        .evaluations
        .first()
        .expect("a roll has an evaluation")
        .clone();
    let pools: Vec<Vec<Value>> = evaluation
        .expressions
        .iter()
        .map(|e| e.pool.clone())
        .collect();
    let pool = pools
        .first()
        .map(|p| {
            if p.iter().all(|v| matches!(v, Value::Int(_))) {
                ints(p)
            } else {
                Vec::new()
            }
        })
        .unwrap_or_default();
    Outcome {
        pool,
        pools,
        total: evaluation.total,
        roll,
        draws,
    }
}

/// Rolls `notation` with its dice showing `values`, in the order they are drawn:
/// the initial rolls, then every further roll a modifier makes (spec 11.3).
/// A value is a face value, or on a Custom Faces die the face's 1-based position.
pub fn rolled(notation: &str, values: &[i64]) -> Outcome {
    let mut source = Replay::new(values.to_vec());
    let roll = randsum::roll_with(notation, &mut source)
        .unwrap_or_else(|e| panic!("{notation} on {values:?} failed: {e}"));
    let draws = source.calls();
    outcome(roll, draws)
}

/// The total of `notation` rolled on `values`.
pub fn total(notation: &str, values: &[i64]) -> i64 {
    rolled(notation, values).total.expect("a numeric total")
}

/// The first pool of `notation` rolled on `values`.
pub fn pool(notation: &str, values: &[i64]) -> Vec<i64> {
    rolled(notation, values).pool
}

/// The error that rolling `notation` on `values` signals.
pub fn roll_error(notation: &str, values: &[i64]) -> Error {
    let mut source = Replay::new(values.to_vec());
    match randsum::roll_with(notation, &mut source) {
        Ok(roll) => panic!("{notation} on {values:?} rolled {roll:?}, expected an error"),
        Err(e) => e,
    }
}

/// Rolls `notation` at random.
pub fn rolled_at_random(notation: &str) -> Outcome {
    let roll = randsum::roll(notation).unwrap_or_else(|e| panic!("{notation} failed: {e}"));
    outcome(roll, 0)
}

/// Parses `notation`, which must be valid.
pub fn accepted(notation: &str) -> Notation {
    randsum::parse(notation).unwrap_or_else(|e| panic!("{notation:?} should be valid: {e}"))
}

/// `notation` must be rejected, before any die is rolled.
pub fn rejected(notation: &str) -> Error {
    match randsum::parse(notation) {
        Ok(n) => panic!("{notation:?} should be rejected, parsed as {n:?}"),
        Err(e) => {
            assert_ne!(e.kind(), ErrorKind::Source, "{notation:?}: {e}");
            e
        }
    }
}

/// Every notation in `notations` must be rejected.
pub fn all_rejected(notations: &[&str]) {
    for n in notations {
        rejected(n);
    }
}

/// Every notation in `notations` must be valid.
pub fn all_accepted(notations: &[&str]) {
    for n in notations {
        accepted(n);
    }
}

/// `a` and `b` roll the same pools and total on `values`.
pub fn same_roll(a: &str, b: &str, values: &[i64]) {
    let (x, y) = (rolled(a, values), rolled(b, values));
    assert_eq!(x.pools, y.pools, "{a} and {b} on {values:?}");
    assert_eq!(x.total, y.total, "{a} and {b} on {values:?}");
}

/// `a` and `b` parse to the same notation.
pub fn same_notation(a: &str, b: &str) {
    assert_eq!(accepted(a), accepted(b), "{a} and {b}");
}

/// The modifier kinds of the first die expression, in written order.
pub fn kinds(notation: &str) -> Vec<randsum::ModifierKind> {
    accepted(notation).dice()[0]
        .modifiers
        .iter()
        .map(randsum::Modifier::kind)
        .collect()
}

/// A path in `spec/`, with `{v}` standing for [`randsum::SPEC_VERSION`]:
/// `spec/claims/v{v}.json` is the claim registry of the version this crate implements.
pub fn spec_path(template: &str) -> String {
    template.replace("{v}", randsum::SPEC_VERSION)
}

/// The text of a file in `spec/`, named as in [`spec_path`].
pub fn read_spec(template: &str) -> String {
    let path = spec_path(template);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e} (run scripts/sync-spec.sh)"))
}

/// The spec text.
pub fn spec() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| read_spec("spec/v{v}.md"))
}

/// As in the adapter: JSON can escape an unpaired surrogate (`"\ud800"`), which no Rust string holds.
/// Each one becomes U+FFFF, a noncharacter that notation rejects as it must reject
/// the surrogate (Section 8).
pub fn lone_surrogates(line: &str) -> String {
    let hex = |s: &str| u16::from_str_radix(s, 16).ok();
    let escape_at = |b: &[u8], i: usize| -> Option<u16> {
        (b.get(i) == Some(&b'\\') && b.get(i + 1) == Some(&b'u'))
            .then(|| line.get(i + 2..i + 6).and_then(hex))
            .flatten()
    };
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            if let Some(unit) = escape_at(b, i) {
                let pair = (0xD800..0xDC00).contains(&unit)
                    && escape_at(b, i + 6).is_some_and(|low| (0xDC00..0xE000).contains(&low));
                if pair {
                    out.push_str(&line[i..i + 12]);
                    i += 12;
                } else if (0xD800..0xE000).contains(&unit) {
                    out.push_str("\\uFFFF");
                    i += 6;
                } else {
                    out.push_str(&line[i..i + 6]);
                    i += 6;
                }
                continue;
            }
            // Any other escape: copy it whole, so `\\u` is not read as an escape.
            out.push_str(&line[i..(i + 2).min(b.len())]);
            i += 2;
            continue;
        }
        let c = line[i..].chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8().max(1);
    }
    out
}
