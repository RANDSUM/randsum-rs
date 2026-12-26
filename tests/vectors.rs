//! The RDN conformance vectors (spec Section 11.3), replayed in-process.
//! CI also runs them through the `rdn-conformance` runner and `rdn-adapter`.

mod support;

#[path = "../src/bin/rdn-adapter/record.rs"]
mod record;

use randsum::random::Replay;
use randsum::{Roll, Value};
use serde_json::Value as Json;

/// The roll fields, joined in this order, form one queue (11.3).
const FURTHER: [&str; 5] = [
    "rerollRolls",
    "explodeRolls",
    "compoundRolls",
    "penetrateRolls",
    "sequenceRolls",
];

fn file() -> Json {
    serde_json::from_str(&support::read_spec("spec/vectors/v{v}.json"))
        .expect("the vectors file is JSON")
}

fn queue(vector: &Json) -> Vec<i64> {
    std::iter::once("seedRolls")
        .chain(FURTHER)
        .filter_map(|field| vector.get(field).and_then(Json::as_array))
        .flatten()
        .map(|v| v.as_i64().expect("an integer roll"))
        .collect()
}

/// One evaluation's pools, joined in written order, its total and its roll record.
fn evaluations(roll: &Roll) -> Vec<(Json, Json, Json)> {
    roll.evaluations
        .iter()
        .map(|e| {
            (
                record::pool(e.expressions.iter().flat_map(|x| x.pool.iter())),
                e.total.map_or(Json::Null, Json::from),
                record::record(e).unwrap_or_else(|why| panic!("{why}")),
            )
        })
        .collect()
}

/// Why `vector` fails, or `None` when it passes.
fn judge(vector: &Json) -> Option<String> {
    let notation = vector["notation"].as_str().unwrap();
    let mut source = Replay::new(queue(vector));
    let result = randsum::roll_with(notation, &mut source);
    if vector.get("expectedError").is_some() {
        return result
            .ok()
            .map(|r| format!("expected an error, rolled {r:?}"));
    }
    let roll = match result {
        Ok(r) => r,
        Err(e) => return Some(format!("signalled {e}")),
    };
    let got = evaluations(&roll);
    let expected: Vec<(Json, Json, Option<&Json>)> = match vector.get("expectedResults") {
        Some(results) => results
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["pool"].clone(), r["total"].clone(), r.get("record")))
            .collect(),
        None => vec![(
            vector["expectedPool"].clone(),
            vector["expectedTotal"].clone(),
            vector.get("expectedRecord"),
        )],
    };
    // A record is checked where the vector gives one (Section 11.3).
    let matches = got.len() == expected.len()
        && got.iter().zip(&expected).all(|((p, t, r), (ep, et, er))| {
            p == ep && t == et && er.is_none_or(|er| record::holds(r, er))
        });
    (!matches).then(|| format!("expected {expected:?}, got {got:?}"))
}

/// [11.3#1] [11.3#4] [11.3#5] [1.3#6] The vectors file is JSON, and each vector has an id, a notation and a category.
#[test]
fn the_vectors_file_holds_numbered_vectors() {
    let file = file();
    assert_eq!(file["specVersion"], randsum::SPEC_VERSION);
    for v in file["vectors"].as_array().unwrap() {
        assert!(
            v["id"].is_u64() && v["notation"].is_string() && v["category"].is_string(),
            "{v}"
        );
        assert!(
            v["section"].is_string() && v["conformanceLevel"].is_u64(),
            "{v}"
        );
    }
}

/// [11.3#25] [10.6#1] [11.3#29] [11.3#30] [9.5#1] Every vector passes when its rolls are replayed.
#[test]
fn every_vector_passes() {
    let failures: Vec<String> = file()["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| {
            judge(v).map(|why| format!("vector {} `{}`: {why}", v["id"], v["notation"]))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} vectors fail:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// [11.3#23] [10#2] [10.6#1] [10.6#5] [10.6#2] [10.6#11] [10.6#4] [10.6#6] Each level's vectors pass, so the crate claims Level 4.
#[test]
fn every_level_is_reached() {
    let file = file();
    let vectors = file["vectors"].as_array().unwrap();
    let levels = file["conformanceLevels"].as_object().unwrap();
    for (level, ids) in levels {
        for id in ids.as_array().unwrap() {
            let v = vectors
                .iter()
                .find(|v| v["id"] == *id)
                .expect("a listed vector exists");
            assert_eq!(judge(v), None, "level {level} vector {id}");
        }
    }
    assert!(randsum::CONFORMANCE.starts_with(&format!(
        "RDN {} Level 4 (Full) conformant",
        randsum::SPEC_VERSION
    )));
}

/// [10.6#12] [10.6#13] [10.6#14] [10.6#15] [10.6#16] Partial conformance is for an
/// implementation that conforms at no level; the crate conforms at Level 4, so its
/// claim names that level and states no partial conformance.
#[test]
fn the_claim_is_a_level_not_partial_conformance() {
    assert!(randsum::CONFORMANCE.contains("Level 4 (Full) conformant"));
    assert!(!randsum::CONFORMANCE.contains("partially conformant"));
}

/// [10.6#8] [10.9#1] [10.9#2] [10.9#4] [10.9#14] [10.9#13] [10.9.2#2] [10.9.2#4] [10.9#6] [10.9#7] [10.9.1#2] The crate
/// claims the Records profile beside Level 4: every vector of the level that has a record
/// is replayed and its record matches, and the adapter sends the record as JSON while
/// [`randsum::Evaluation`] holds it as [`randsum::Node`]s and [`randsum::Step`]s.
#[test]
fn the_records_profile_holds_at_level_4() {
    let file = file();
    let vectors = file["vectors"].as_array().unwrap();
    let with_records: Vec<&Json> = vectors
        .iter()
        .filter(|v| {
            v.get("expectedRecord").is_some()
                || v["expectedResults"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|r| r.get("record").is_some()))
        })
        .collect();
    assert!(with_records.len() > 100, "{}", with_records.len());
    for v in with_records {
        assert_eq!(judge(v), None, "vector {}", v["id"]);
    }
    assert_eq!(
        randsum::CONFORMANCE,
        format!(
            "RDN {} Level 4 (Full) conformant, with Records, Descriptions and Seeded",
            randsum::SPEC_VERSION
        )
    );
}

/// [11.3#6] [11.3#7] Seed values feed the die expressions in written order, and the pools join in that order.
#[test]
fn seeds_feed_the_die_expressions_in_order() {
    let out = support::rolled("2d6+1d8", &[3, 4, 8]);
    assert_eq!(
        out.pools,
        vec![vec![Value::Int(3), Value::Int(4)], vec![Value::Int(8)]]
    );
    assert_eq!(out.total, Some(15));
}

/// [11.3#8] On a Custom Faces die a value is the 1-based position of a face.
#[test]
fn custom_faces_replay_by_position() {
    let out = support::rolled("2d{fire,ice,lightning}", &[2, 1]);
    assert_eq!(
        out.pools[0],
        vec![Value::Text("ice".into()), Value::Text("fire".into())]
    );
    assert_eq!(support::pool("d{5,7,9}", &[3]), [9]);
}

/// [11.3#9] [11.3#10] [11.3#11] [11.3#12] [11.3#13] The further rolls are one queue, drawn in turn whatever their field.
#[test]
fn further_rolls_are_one_queue() {
    // Vector 55: a reroll value listed in explodeRolls is drawn after the explosion.
    assert_eq!(
        support::pool("4d6!R{1}", &[1, 3, 6, 2, 5, 4]),
        [4, 3, 6, 2, 5]
    );
    // A sequence roll is the value its sequence die shows: the d4 of vector 39.
    assert_eq!(support::pool("3d6!s{4,6,8}", &[6, 2, 5, 3]), [6, 2, 5, 3]);
    // Unique draws rerolls, and Wild Die its compounding rolls, from the same queue.
    assert_eq!(support::pool("3d6U", &[3, 3, 5, 4]), [3, 4, 5]);
    assert_eq!(support::pool("3d6W", &[3, 4, 6, 6, 2]), [3, 4, 14]);
}

/// [11.3#15] [11.3#17] [11.3#18] [11.3#19] [11.3#20] [11.3#21] [11.3#22] The vector fields this suite reads.
#[test]
fn vector_fields() {
    let file = file();
    let vectors = file["vectors"].as_array().unwrap();
    let by_id = |id: u64| vectors.iter().find(|v| v["id"] == id).unwrap();
    assert_eq!(by_id(31)["expectedTotal"], Json::Null);
    assert!(by_id(106)["expectedResults"].is_array() && by_id(106).get("expectedPool").is_none());
    assert_eq!(by_id(28)["expectedError"], true);
    assert!(
        by_id(28)["errorDescription"].is_string() || by_id(28).get("errorDescription").is_none()
    );
    assert!(by_id(55)["note"].is_string());
    assert_eq!(by_id(33)["unseeded"]["distinct"], true);
    // Each evaluation of a repeat takes the next seed values.
    let out = randsum::roll_with("2d6+3x3", &mut Replay::new(vec![1, 2, 3, 4, 5, 6])).unwrap();
    let totals: Vec<_> = out.evaluations.iter().map(|e| e.total).collect();
    assert_eq!(totals, [Some(6), Some(10), Some(14)]);
}

/// [11.3#26] [11.3#27] [11.3#28] Draw dice and string faces also pass unseeded: the right size, faces and distinctness.
#[test]
fn unseeded_vectors_pass_at_random() {
    for _ in 0..200 {
        let out = support::rolled_at_random("3DD6");
        let mut pool = out.pool.clone();
        assert!(pool.iter().all(|v| (1..=6).contains(v)));
        pool.dedup();
        pool.sort_unstable();
        pool.dedup();
        assert_eq!(pool.len(), 3);
        assert_eq!(support::rolled_at_random("3DD6L").pool.len(), 2);
        let faces = support::rolled_at_random("2d{fire,ice,lightning}");
        assert_eq!(faces.total, None);
        assert_eq!(faces.pools[0].len(), 2);
    }
}

/// [11.3#3] [11.3#24] The vectors file is the one served for this version, with its schema beside it.
#[test]
fn the_vectors_file_is_the_served_one() {
    let file = file();
    assert_eq!(
        file["$id"],
        format!(
            "https://notation.randsum.dev/conformance/v{}.json",
            randsum::SPEC_VERSION
        )
    );
    assert_eq!(
        file["$schema"],
        "https://notation.randsum.dev/conformance/conformance.schema.json"
    );
    let appendix = support::spec().split("## Appendix G").nth(1).unwrap();
    for v in file["vectors"].as_array().unwrap() {
        assert!(
            appendix.contains(&format!("| {} ", v["id"])),
            "vector {} is in Appendix G",
            v["id"]
        );
    }
}
