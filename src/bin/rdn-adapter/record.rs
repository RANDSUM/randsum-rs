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
