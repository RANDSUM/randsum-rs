//! An adapter for the `rdn-conformance` runner (RDN Conformance Section C5).
//!
//! ```sh
//! cargo build --release --features adapter
//! npx @randsum/notation-spec@0.12.0 --level 4 --require-claims --descriptions --seeded --spellings foundry,roll20,d20,rpg-dice-roller -- target/release/rdn-adapter
//! ```
//!
//! It reads one JSON request per line and answers each with one JSON line:
//! the pool, total and roll record (the Records profile, RDN Conformance Section C3.1), each
//! evaluation of a repeat, or an error. The request's
//! roll fields, joined in order, are replayed as the die values; a request
//! with `"random": true` is rolled with the crate's random source instead,
//! started from its `seed` when it has one (the Seeded profile, RDN Conformance Section C3.3).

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

/// Every field a request may carry (RDN Conformance Section C5). Any other is an error,
/// so that a protocol change shows up here instead of being ignored.
const KNOWN: [&str; 11] = [
    "id",
    "notation",
    "seedRolls",
    "rerollRolls",
    "explodeRolls",
    "compoundRolls",
    "penetrateRolls",
    "sequenceRolls",
    "seedSides",
    "random",
    "seed",
];

/// An array of integers, or why the field is not one.
fn integers(request: &Json, field: &str) -> Result<Option<Vec<i64>>, String> {
    let Some(value) = request.get(field) else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(format!("{field} is not an array: {value}"));
    };
    items
        .iter()
        .map(|v| {
            v.as_i64()
                .ok_or_else(|| format!("{field} holds {v}, which is not an integer"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// The values to replay, in the order they are drawn: the roll fields, joined.
fn queue(request: &Json) -> Result<Vec<i64>, String> {
    let mut values = Vec::new();
    for field in FIELDS {
        values.extend(integers(request, field)?.unwrap_or_default());
    }
    Ok(values)
}

/// How the request asks to be rolled.
enum Source {
    /// Replay these values, in order.
    Replay(Vec<i64>),
    /// Roll with the crate's random source, from this seed when there is one.
    Random(Option<u64>),
}

/// The notation and source a request asks for, or why the request is malformed.
fn read_request(request: &Json) -> Result<(&str, Source), String> {
    let Some(fields) = request.as_object() else {
        return Err("the request is not a JSON object".into());
    };
    if let Some(field) = fields.keys().find(|k| !KNOWN.contains(&k.as_str())) {
        return Err(format!("the request has the unknown field {field:?}"));
    }
    if !request.get("id").is_some_and(Json::is_u64) {
        return Err("the request has no integer id".into());
    }
    let notation = match request.get("notation") {
        Some(Json::String(n)) => n.as_str(),
        Some(other) => return Err(format!("the notation {other} is not a string")),
        None => return Err("the request has no notation".into()),
    };
    // Die sizes, for adapters that need them: this crate replays values alone.
    integers(request, "seedSides")?;
    let random = match request.get("random") {
        None => false,
        Some(Json::Bool(b)) => *b,
        Some(other) => return Err(format!("random is {other}, not a boolean")),
    };
    let seed = match request.get("seed") {
        None => None,
        Some(value) => Some(
            value
                .as_u64()
                .ok_or_else(|| format!("the seed {value} is not an integer from 0 to 2^64 - 1"))?,
        ),
    };
    let values = queue(request)?;
    if random {
        if !values.is_empty() || request.get("seedSides").is_some() {
            return Err("a random request replays no rolls".into());
        }
        Ok((notation, Source::Random(seed)))
    } else {
        if seed.is_some() {
            return Err("a seed is only for a random request".into());
        }
        Ok((notation, Source::Replay(values)))
    }
}

/// One evaluation as the runner reads it: its pool, the crate's own total
/// (`null` exactly when the crate has none) and its record.
fn evaluation(e: &randsum::Evaluation) -> Result<Json, String> {
    Ok(json!({
        "pool": pool(e.expressions.iter().flat_map(|x| x.pool.iter())),
        "total": e.total,
        "record": record(e)?,
    }))
}

/// The answer for a roll: `results` for a repeated notation, otherwise the one
/// evaluation's fields. A roll whose shape does not match is an error.
fn answer(roll: &Roll, repeated: bool, out: &mut Map<String, Json>) -> Result<(), String> {
    if repeated {
        let results = roll
            .evaluations
            .iter()
            .map(evaluation)
            .collect::<Result<Vec<_>, _>>()?;
        out.insert("results".into(), Json::Array(results));
        return Ok(());
    }
    match roll.evaluations.as_slice() {
        [only] => {
            let Json::Object(one) = evaluation(only)? else {
                unreachable!("json! of an object literal is an object")
            };
            out.extend(one);
            Ok(())
        }
        many => Err(format!(
            "a notation with no repeat gave {} evaluations",
            many.len()
        )),
    }
}

fn respond(request: &Json) -> Json {
    let mut out = Map::new();
    out.insert(
        "id".into(),
        request.get("id").cloned().unwrap_or(Json::Null),
    );
    let (notation, source) = match read_request(request) {
        Ok(r) => r,
        Err(why) => {
            out.insert("error".into(), json!(format!("adapter: {why}")));
            return Json::Object(out);
        }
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
    let (result, draws, random) = match source {
        Source::Random(seed) => {
            let mut source = seed.map_or_else(SystemRandom::new, SystemRandom::seeded);
            (parsed.roll_with(&mut source, limits), None, true)
        }
        Source::Replay(values) => {
            let mut replay = Replay::new(values);
            let result = parsed.roll_with(&mut replay, limits);
            (result, Some(replay.calls()), false)
        }
    };
    match result {
        Ok(roll) => {
            if let Err(why) = answer(&roll, repeated, &mut out) {
                let mut failed = Map::new();
                failed.insert("id".into(), out["id"].clone());
                failed.insert("error".into(), json!(format!("adapter: {why}")));
                return Json::Object(failed);
            }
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
/// the surrogate (Section 4.1).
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
        // U+2028 and U+2029 end a line for some readers, so they go out escaped (C5).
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

    /// A request the adapter does not understand is an error, never read loosely:
    /// unknown fields, rolls that are not integers, a seed on a replay, rolls on a random request.
    #[test]
    fn a_malformed_request_is_an_error() {
        for request in [
            json!({ "id": 1, "notation": "1d6", "seedRolls": [3], "sides": [6] }),
            json!({ "id": 1, "notation": "1d6", "seedRolls": [3.5] }),
            json!({ "id": 1, "notation": "1d6", "seedRolls": [[3, 6]] }),
            json!({ "id": 1, "notation": "1d6", "seedRolls": 3 }),
            json!({ "id": 1, "notation": "1d6", "seedRolls": [3], "seed": 1 }),
            json!({ "id": 1, "notation": "1d6", "random": true, "seedRolls": [3] }),
            json!({ "id": 1, "notation": "1d6", "random": "yes" }),
            json!({ "id": 1, "notation": 6 }),
            json!({ "notation": "1d6", "seedRolls": [3] }),
            json!([1, "1d6"]),
        ] {
            let out = respond(&request);
            assert!(
                out["error"]
                    .as_str()
                    .is_some_and(|e| e.starts_with("adapter: ")),
                "{request}: {out}"
            );
            assert!(
                out.get("total").is_none() && out.get("pool").is_none(),
                "{request}: {out}"
            );
        }
    }

    /// [4.2#10] [4.2#11] The total is the crate's own: `null` for string faces, the sum for numeric custom faces.
    #[test]
    fn the_total_is_reported_as_the_crate_gives_it() {
        let text = respond(&json!({ "id": 1, "notation": "2d{fire,ice}", "seedRolls": [1, 2] }));
        assert_eq!(text["pool"], json!(["fire", "ice"]), "{text}");
        assert!(
            text.get("total").is_some_and(serde_json::Value::is_null),
            "{text}"
        );
        let numbers = respond(&json!({ "id": 1, "notation": "2d{2,4,8}", "seedRolls": [1, 3] }));
        assert_eq!(numbers["pool"], json!([2, 8]), "{numbers}");
        assert_eq!(numbers["total"], json!(10), "{numbers}");
    }
}
