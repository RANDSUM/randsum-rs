//! The sentence RDN Conformance Table C2 gives for each step of a roll record (the Descriptions
//! profile, RDN Conformance Section C3.2).

use crate::model::{Condition, CustomFaces, Depth, Die, Modifier, Op, SortOrder};
use crate::parse::{STANDARD_SIZES, count_conditions};
use std::fmt::Write as _;

/// `n` and `word`, plural after any count but 1.
fn counted(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `a`, `a or b`, or `a, b or c`.
fn list(items: &[String], word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
    }
}

/// A condition list: `showing`, then the exact values, `N or more`, `more than N`,
/// `N or less` and `less than N`, in that order. Conditions are alternatives (7.2),
/// so an operator written twice reads as its wider bound: `{>4,>2}` is `more than 2`
/// (RDN 0.13.0 rev. 2).
fn showing(conditions: &[Condition]) -> String {
    let of = |ops: &[Op]| {
        conditions
            .iter()
            .filter(|c| ops.contains(&c.op))
            .map(|c| c.value)
            .collect::<Vec<_>>()
    };
    let exact: Vec<String> = of(&[Op::Eq, Op::Bare]).iter().map(u64::to_string).collect();
    let mut parts = Vec::new();
    if !exact.is_empty() {
        parts.push(list(&exact, "or"));
    }
    parts.extend(
        of(&[Op::Ge])
            .into_iter()
            .min()
            .map(|n| format!("{n} or more")),
    );
    parts.extend(
        of(&[Op::Gt])
            .into_iter()
            .min()
            .map(|n| format!("more than {n}")),
    );
    parts.extend(
        of(&[Op::Le])
            .into_iter()
            .max()
            .map(|n| format!("{n} or less")),
    );
    parts.extend(
        of(&[Op::Lt])
            .into_iter()
            .max()
            .map(|n| format!("less than {n}")),
    );
    let text = match parts.as_slice() {
        [one] => one.clone(),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        [] => String::new(),
    };
    format!("showing {text}")
}

/// The first step of a die expression: its dice as rolled.
pub(crate) fn rolled(die: &Die) -> String {
    match die {
        Die::Standard { quantity, sides } => {
            format!("Roll {quantity} {sides}-sided {}", noun(*quantity))
        }
        Die::Percentile { quantity } => format!("Roll {quantity} 100-sided {}", noun(*quantity)),
        Die::Fate { quantity, extent } => {
            let base = format!("Roll {} Fate {}", quantity, noun(*quantity));
            if *extent == 1 {
                base
            } else {
                format!("{base} from -{extent} to {extent}")
            }
        }
        Die::ZeroBias { quantity, sides } => format!(
            "Roll {quantity} {sides}-sided {} from 0 to {}",
            noun(*quantity),
            sides.saturating_sub(1)
        ),
        Die::Custom { quantity, faces } => {
            let faces = match faces {
                CustomFaces::Numeric(v) => v.iter().map(i64::to_string).collect::<Vec<_>>(),
                CustomFaces::Text(v) => v.clone(),
            };
            format!(
                "Roll {} with faces {}",
                counted(*quantity, "die", "dice"),
                faces.join(", ")
            )
        }
        Die::Coin { quantity } => format!("Flip {}", counted(*quantity, "coin", "coins")),
        Die::Draw { quantity, sides } => format!(
            "Draw {} from 1 to {sides} without replacement",
            counted(*quantity, "value", "values")
        ),
    }
}

fn noun(n: u64) -> &'static str {
    if n == 1 { "die" } else { "dice" }
}

/// The first step of a pool group.
pub(crate) const GROUP_TOTALS: &str = "Total each member";

/// A modifier's step. `member` reads a pool group's steps, with `member` for `die`.
#[allow(clippy::too_many_lines)]
pub(crate) fn modifier(m: &Modifier, die: &Die, member: bool) -> String {
    let (one, many) = if member {
        ("member", "members")
    } else {
        ("die", "dice")
    };
    let n = |k: u64| counted(k, one, many);
    let maximum = |each: bool| {
        if each {
            format!("each {one} showing its maximum")
        } else {
            format!("{many} showing their maximum")
        }
    };
    let explode = |verb: &str, c: &Option<Vec<Condition>>| match c {
        Some(c) => format!("{verb} {many} {}", showing(c)),
        None => format!("{verb} {}", maximum(false)),
    };
    let sequence = |sizes: Vec<u64>| {
        if sizes.is_empty() {
            // Inflation on a d100, Reduction on a d4: no size left (RDN Conformance Section C3.2)
            return format!("Explode {} through no other size", maximum(false));
        }
        let names: Vec<String> = sizes.iter().map(|s| format!("d{s}")).collect();
        format!("Explode {} through {}", maximum(false), list(&names, "and"))
    };
    let sides = die.numbered_sides().unwrap_or(0);
    match m {
        Modifier::Cap(conditions) => {
            // A bound written twice reads once, as the one that holds (C3.2):
            // the least upper bound and the greatest lower bound.
            let upper = conditions
                .iter()
                .filter(|c| matches!(c.op, Op::Gt | Op::Ge | Op::Eq | Op::Bare))
                .map(|c| c.value)
                .min()
                .map(|v| format!("cap {many} at {v}"));
            let lower = conditions
                .iter()
                .filter(|c| matches!(c.op, Op::Lt | Op::Le))
                .map(|c| c.value)
                .max()
                .map(|v| format!("raise {many} to at least {v}"));
            capital(&list(
                &upper.into_iter().chain(lower).collect::<Vec<_>>(),
                "and",
            ))
        }
        Modifier::Replace(rules) => {
            let parts: Vec<String> = rules
                .iter()
                .map(|r| format!("{many} {} with {}", showing(&[r.from]), r.to))
                .collect();
            format!("Replace {}", list(&parts, "and"))
        }
        Modifier::Reroll { conditions, limit } => {
            let base = format!("Reroll {many} {}", showing(conditions));
            match limit {
                Some(l) => format!("{base}, at most {}", n(*l)),
                None => base,
            }
        }
        Modifier::RerollOnce(c) => format!("Reroll each {one} {} once", showing(c)),
        Modifier::Unique(exempt) if exempt.is_empty() => "Reroll repeated values".into(),
        Modifier::Unique(exempt) => {
            let values: Vec<String> = exempt.iter().map(u64::to_string).collect();
            format!("Reroll repeated values except {}", list(&values, "and"))
        }
        Modifier::Explode(c) => explode("Explode", c),
        Modifier::ExplodeOnce(Some(c)) => format!("Explode each {one} {} once", showing(c)),
        Modifier::ExplodeOnce(None) => format!("Explode {} once", maximum(true)),
        Modifier::ExplodeLimit { limit, conditions } => format!(
            "{}, at most {}",
            explode("Explode", conditions),
            counted(*limit, &format!("new {one}"), &format!("new {many}"))
        ),
        Modifier::Compound(depth) | Modifier::Penetrate(depth) => {
            let verb = if matches!(m, Modifier::Compound(_)) {
                "Compound"
            } else {
                "Penetrate"
            };
            match depth {
                Depth::Conditions(c) => explode(verb, &Some(c.clone())),
                Depth::Unlimited | Depth::Rolls(0) => explode(verb, &None),
                Depth::Rolls(l) => format!(
                    "{}, at most {} each",
                    explode(verb, &None),
                    counted(*l, "time", "times")
                ),
            }
        }
        Modifier::ExplodeSequence(s) => sequence(s.clone()),
        Modifier::Inflation => {
            sequence(STANDARD_SIZES.into_iter().filter(|&s| s > sides).collect())
        }
        Modifier::Reduction => sequence(
            STANDARD_SIZES
                .into_iter()
                .rev()
                .filter(|&s| s < sides)
                .collect(),
        ),
        Modifier::WildDie => format!("Make the last {one} wild"),
        Modifier::DropLowest(k) => format!("Drop the lowest {}", ranked(*k, one, many)),
        Modifier::DropHighest(k) => format!("Drop the highest {}", ranked(*k, one, many)),
        Modifier::DropIf(c) => format!("Drop {many} {}", showing(c)),
        Modifier::Keep(k) => format!("Keep the highest {}", ranked(*k, one, many)),
        Modifier::KeepLowest(k) => format!("Keep the lowest {}", ranked(*k, one, many)),
        Modifier::KeepMiddle(k) => format!(
            "Drop the lowest {} and the highest {}",
            ranked(*k, one, many),
            ranked(*k, one, many)
        ),
        Modifier::Count(_)
        | Modifier::WeightedCount(_)
        | Modifier::CountSuccesses { .. }
        | Modifier::CountFailures(_) => {
            let conditions = count_conditions(m);
            let upper = conditions.iter().any(|c| matches!(c.op, Op::Gt | Op::Ge));
            let (lower, rest): (Vec<Condition>, Vec<Condition>) = conditions
                .iter()
                .partition(|c| matches!(c.op, Op::Lt | Op::Le));
            let mut text = if upper && !lower.is_empty() {
                format!(
                    "Count {many} {}, less {many} {}",
                    showing(&rest),
                    showing(&lower)
                )
            } else {
                format!("Count {many} {}", showing(&conditions))
            };
            // Each weight above 1, in ascending order, with its conditions (C3.2).
            if let Modifier::WeightedCount(weighted) = m {
                let mut weights: Vec<u64> = weighted
                    .iter()
                    .map(|&(_, w)| w)
                    .filter(|&w| w > 1)
                    .collect();
                weights.sort_unstable();
                weights.dedup();
                for w in weights {
                    let of: Vec<Condition> = weighted
                        .iter()
                        .filter(|&&(_, x)| x == w)
                        .map(|&(c, _)| c)
                        .collect();
                    let _ = write!(text, ", {many} {} counting {w} each", showing(&of));
                }
            }
            text
        }
        Modifier::SubtractFailures(c) => format!("Subtract {many} {} from the total", showing(c)),
        Modifier::DeductFailures(c) => format!("Count each {one} {} as -1", showing(c)),
        Modifier::MarginOfSuccess(v) => format!("Subtract {v} from the total"),
        Modifier::MarginBelow(v) => format!("Subtract the total from {v}"),
        Modifier::Sort(SortOrder::Ascending) => format!("Sort the {many} from lowest to highest"),
        Modifier::Sort(SortOrder::Descending) => format!("Sort the {many} from highest to lowest"),
    }
}

/// `die` for 1, `N dice` past it: `the lowest die`, `the lowest 2 dice`.
fn ranked(k: u64, one: &str, many: &str) -> String {
    if k == 1 {
        one.to_string()
    } else {
        format!("{k} {many}")
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
