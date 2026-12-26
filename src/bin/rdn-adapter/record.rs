//! The roll record of the Records profile as JSON (spec Section 10.9.1). The
//! adapter answers with it, and the crate's tests compare it with the spec's.

use randsum::{Evaluation, Node, NodeKind, Step, Value};
use serde_json::{Map, Value as Json, json};

/// A pool's values: numbers, or strings for string faces.
pub fn pool<'a>(values: impl Iterator<Item = &'a Value>) -> Json {
    Json::Array(
        values
            .map(|v| match v {
                Value::Int(n) => json!(n),
                Value::Text(t) => json!(t),
            })
            .collect(),
    )
}

fn steps(steps: &[Step]) -> Json {
    steps
        .iter()
        .map(|s| {
            let mut step = Map::new();
            if let Some(m) = s.modifier {
                step.insert("modifier".into(), json!(m.name()));
            }
            step.insert("pool".into(), pool(s.pool.iter()));
            step.insert("origins".into(), json!(s.origins));
            if let Some(t) = s.total {
                step.insert("total".into(), json!(t));
            }
            step.insert("description".into(), json!(s.description));
            Json::Object(step)
        })
        .collect()
}

fn node(n: &Node) -> Json {
    let mut out = match &n.kind {
        NodeKind::Dice(i) => json!({ "kind": "dice", "pool": i }),
        NodeKind::Number => json!({ "kind": "number" }),
        NodeKind::Negate(o) => json!({ "kind": "negate", "operand": node(o) }),
        NodeKind::Parenthesis(o) => json!({ "kind": "parenthesis", "operand": node(o) }),
        NodeKind::Operation {
            operator,
            left,
            right,
        } => json!({
            "kind": "operation",
            "operator": operator.symbol(),
            "left": node(left),
            "right": node(right),
        }),
        NodeKind::MultiplyTotal { factor, operand } => json!({
            "kind": "multiplyTotal",
            "factor": factor,
            "operand": node(operand),
        }),
        NodeKind::Group { members, steps: s } => json!({
            "kind": "group",
            "members": members.iter().map(node).collect::<Vec<_>>(),
            "steps": steps(s),
        }),
        // A kind added to the crate after this adapter: the runner reports the mismatch.
        _ => json!({ "kind": "unknown" }),
    };
    out["value"] = json!(n.value);
    out
}

/// One evaluation's roll record.
pub fn record(e: &Evaluation) -> Json {
    json!({
        "expression": node(&e.expression),
        "pools": e.expressions.iter().map(|x| json!({ "steps": steps(&x.steps) })).collect::<Vec<_>>(),
    })
}

/// Whether `got` holds `expected`: the members `expected` names are equal, lists
/// item by item, and any other member is ignored (Section 11.3), as the
/// Records claim tests leave out the descriptions.
#[allow(dead_code)]
pub fn holds(got: &Json, expected: &Json) -> bool {
    match (got, expected) {
        (Json::Object(g), Json::Object(e)) => e
            .iter()
            .all(|(k, v)| g.get(k).is_some_and(|gv| holds(gv, v))),
        (Json::Array(g), Json::Array(e)) => {
            g.len() == e.len() && g.iter().zip(e).all(|(g, e)| holds(g, e))
        }
        _ => got == expected,
    }
}
