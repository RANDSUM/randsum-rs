//! An adapter for the `rdn-conformance` runner (spec Section 11.3.1).
//!
//! ```sh
//! cargo build --release --features adapter
//! npx @randsum/notation-spec@0.10.0 --level 4 --require-claims --descriptions --seeded -- target/release/rdn-adapter
//! ```
//!
//! It reads one JSON request per line and answers each with one JSON line:
//! the pool, total and roll record (the Records profile, Section 10.9.1), each
//! evaluation of a repeat, or an error. The request's
//! roll fields, joined in order, are replayed as the die values; a request
//! with `"random": true` is rolled with the crate's random source instead,
//! started from its `seed` when it has one (the Seeded profile, Section 10.9.3).

use std::io::{self, BufRead, Write};

use randsum::Roll;
use randsum::random::{Replay, SystemRandom};
use serde_json::{Map, Value as Json, json};

mod record;

use record::{pool, record};

/// The roll fields, in the order they join into one queue.
const FIELDS: [&str; 6] = [
    "seedRolls",
    "rerollRolls",
    "explodeRolls",
    "compoundRolls",
    "penetrateRolls",
    "sequenceRolls",
];

fn queue(request: &Json) -> Vec<i64> {
    FIELDS
        .iter()
        .filter_map(|f| request.get(*f).and_then(Json::as_array))
        .flatten()
        .filter_map(|v| match v {
            // A [value, sides] pair carries the die size for adapters that need it.
            Json::Array(pair) => pair.first().and_then(Json::as_i64),
            other => other.as_i64(),
        })
        .collect()
}

fn answer(roll: &Roll, repeated: bool, out: &mut Map<String, Json>) {
    let evaluation = |e: &randsum::Evaluation| {
        json!({
            "pool": pool(e.expressions.iter().flat_map(|x| x.pool.iter())),
            "total": e.total,
            "record": record(e),
        })
    };
    if repeated {
        out.insert(
            "results".into(),
            roll.evaluations.iter().map(evaluation).collect(),
        );
    } else if let Some(Json::Object(one)) = roll.evaluations.first().map(evaluation) {
        out.extend(one);
    }
}

fn respond(request: &Json) -> Json {
    let mut out = Map::new();
    out.insert(
        "id".into(),
        request.get("id").cloned().unwrap_or(Json::Null),
    );
    let Some(notation) = request.get("notation").and_then(Json::as_str) else {
        out.insert("error".into(), json!("the request has no notation"));
        return Json::Object(out);
    };
    let parsed = match randsum::parse(notation) {
        Ok(p) => p,
        Err(e) => {
            out.insert("error".into(), json!(e.message()));
            out.insert("draws".into(), json!(0));
            return Json::Object(out);
        }
    };
    let repeated = !parsed.repeats().is_empty();
    let limits = randsum::Limits::default();
    let random = request.get("random").and_then(Json::as_bool) == Some(true);
    let seed = match request.get("seed") {
        None | Some(Json::Null) => None,
        Some(value) => {
            let Some(seed) = value.as_u64() else {
                out.insert(
                    "error".into(),
                    json!(format!(
                        "the seed {value} is not an integer from 0 to 2^64 - 1"
                    )),
                );
                return Json::Object(out);
            };
            Some(seed)
        }
    };
    let (result, draws) = if random {
        let mut source = seed.map_or_else(SystemRandom::new, SystemRandom::seeded);
        (parsed.roll_with(&mut source, limits), None)
    } else {
        let mut replay = Replay::new(queue(request));
        let result = parsed.roll_with(&mut replay, limits);
        (result, Some(replay.calls()))
    };
    match result {
        Ok(roll) => {
            answer(&roll, repeated, &mut out);
            if random {
                out.insert("seeded".into(), json!(false));
            }
        }
        Err(e) => {
            out.insert("error".into(), json!(e.message()));
        }
    }
    if let Some(n) = draws {
        out.insert("draws".into(), json!(n));
    }
    Json::Object(out)
}

/// JSON can escape an unpaired surrogate (`"\ud800"`), which no Rust string holds.
/// Each one becomes U+FFFF, a noncharacter that notation rejects as it must reject
/// the surrogate (Section 8).
fn lone_surrogates(line: &str) -> String {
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

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Json>(&lone_surrogates(&line)) {
            Ok(request) => respond(&request),
            Err(e) => json!({ "id": null, "error": format!("the request is not JSON: {e}") }),
        };
        // U+2028 and U+2029 end a line for some readers, so they go out escaped (11.3.1).
        let text = response
            .to_string()
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        writeln!(stdout, "{text}")?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::respond;
    use serde_json::json;

    /// [10.9.3#4] [10.9.3#7] A seed the adapter cannot read is an error, never an unseeded roll.
    #[test]
    fn a_bad_seed_is_an_error() {
        for seed in [json!(-1), json!(1.5), json!("7"), json!(true)] {
            let out = respond(&json!({ "id": 1, "notation": "1d6", "random": true, "seed": seed }));
            assert!(out.get("error").is_some(), "{seed}: {out}");
            assert!(out.get("total").is_none(), "{seed}: {out}");
        }
        let out = respond(&json!({ "id": 1, "notation": "1d6", "random": true, "seed": 7 }));
        assert!(out.get("total").is_some(), "{out}");
    }
}
