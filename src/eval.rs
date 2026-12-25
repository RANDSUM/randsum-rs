//! Rolling a parsed notation (Sections 6 and 9).

use crate::classify::{ModifierKind, Stage};
use crate::describe;
use crate::error::Error;
use crate::model::{
    BinaryOp, Condition, CustomFaces, Depth, Die, DieExpression, Expr, Modifier, Notation, Op,
    PoolGroup, SortOrder,
};
use crate::parse::{STANDARD_SIZES, count_conditions};
use crate::random::{DieSource, Faces};

/// One die value: an integer, or a string face of a Custom Faces die.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A numeric value.
    Int(i64),
    /// A string face.
    Text(String),
}

/// One die expression's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionRoll {
    /// The pool after every modifier, Sort included.
    pub pool: Vec<Value>,
    /// Its total, before any arithmetic around it; `None` for string faces.
    pub total: Option<i64>,
    /// Its annotation.
    pub annotation: Option<String>,
    /// What each modifier did: the dice as rolled, then one step per modifier,
    /// in the order they ran (Section 10.9.1).
    pub steps: Vec<Step>,
}

/// One step over a pool: the dice as rolled, or what one modifier left (Section 10.9.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The modifier that ran; `None` on the first step.
    pub modifier: Option<ModifierKind>,
    /// The pool after the step.
    pub pool: Vec<Value>,
    /// For each die of `pool`, its index in the previous step's pool, or `None`
    /// for a die the step added.
    pub origins: Vec<Option<usize>>,
    /// The total after the step, on a step that sets one: Count, Count Successes,
    /// Count Failures, Subtract Failures, Deduct Failures, Margin of Success and
    /// Margin Below.
    pub total: Option<i64>,
    /// What the step did, in the sentence Table 10.3 gives for it (Section 10.9.2).
    pub description: String,
}

/// One node of the expression, with the value it produced (Section 10.9.1, Table 10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// What the node is.
    pub kind: NodeKind,
    /// Its value; `None` for string faces.
    pub value: Option<i64>,
}

/// The kinds of expression node (Table 10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A die expression: the index of its entry in [`Evaluation::expressions`].
    Dice(usize),
    /// A number.
    Number,
    /// Unary minus.
    Negate(Box<Node>),
    /// Parentheses.
    Parenthesis(Box<Node>),
    /// `+`, `-`, `*`, `//` or `%`.
    Operation {
        /// The operator.
        operator: BinaryOp,
        /// Its left operand.
        left: Box<Node>,
        /// Its right operand.
        right: Box<Node>,
    },
    /// `**N`.
    MultiplyTotal {
        /// N.
        factor: u64,
        /// What it multiplies.
        operand: Box<Node>,
    },
    /// A pool group.
    Group {
        /// One node per member, in written order.
        members: Vec<Node>,
        /// The steps over the group's pool.
        steps: Vec<Step>,
    },
}

/// One evaluation of a notation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evaluation {
    /// Each die expression's result, in written order, pool group members included.
    pub expressions: Vec<ExpressionRoll>,
    /// The value of the whole expression; `None` for string faces.
    pub total: Option<i64>,
    /// The expression, each node with its value: with `expressions`, the roll
    /// record of Section 10.9.1.
    pub expression: Node,
}

/// The result of a roll: one evaluation, or one per repeat, in order (Section 6.8.3).
/// No combined total of a repeat is defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roll {
    /// The evaluations.
    pub evaluations: Vec<Evaluation>,
}

impl Roll {
    /// The total of a notation that is not repeated.
    pub fn total(&self) -> Option<i64> {
        match self.evaluations.as_slice() {
            [only] => only.total,
            _ => None,
        }
    }
}

/// The safety limits of Section 9. Each can be changed, none removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub(crate) explosions: u64,
    pub(crate) rerolls: u64,
    pub(crate) geometric: u64,
    pub(crate) die_rolls: u64,
    pub(crate) quantity: u64,
    pub(crate) sides: u64,
}

impl Limits {
    /// The bound no die-roll limit may pass (Section 9.4).
    pub const MAX_DIE_ROLLS: u64 = 10_000_000;

    /// New dice per die for Explode, rolls per die for Compound, Penetrate and Wild Die,
    /// and rolls past the sequence for Explode Sequence (Section 9.1). Default 1000.
    #[must_use]
    pub fn explosions(self, n: u64) -> Self {
        Limits {
            explosions: n,
            ..self
        }
    }

    /// Reroll attempts per die, for Reroll and Unique (Section 9.3). Default 99.
    #[must_use]
    pub fn rerolls(self, n: u64) -> Self {
        Limits { rerolls: n, ..self }
    }

    /// Iterations of a geometric die (Section 9.2). Default 1000.
    #[must_use]
    pub fn geometric(self, n: u64) -> Self {
        Limits {
            geometric: n,
            ..self
        }
    }

    /// The most die rolls one notation may cause (Section 9.4). Default 1,000,000.
    ///
    /// # Errors
    /// When `n` is above [`Limits::MAX_DIE_ROLLS`].
    pub fn die_rolls(self, n: u64) -> Result<Self, Error> {
        if n > Self::MAX_DIE_ROLLS {
            return Err(Error::limit(format!(
                "the bound on die rolls may not pass {}",
                Self::MAX_DIE_ROLLS
            )));
        }
        Ok(Limits {
            die_rolls: n,
            ..self
        })
    }

    /// The largest quantity of one die expression. Default 10,000.
    #[must_use]
    pub fn quantity(self, n: u64) -> Self {
        Limits {
            quantity: n,
            ..self
        }
    }

    /// The most sides a die may have. Default 1,000,000.
    #[must_use]
    pub fn sides(self, n: u64) -> Self {
        Limits { sides: n, ..self }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            explosions: 1000,
            rerolls: 99,
            geometric: 1000,
            die_rolls: 1_000_000,
            quantity: 10_000,
            sides: 1_000_000,
        }
    }
}

pub(crate) fn evaluate(
    notation: &Notation,
    source: &mut dyn DieSource,
    limits: Limits,
) -> Result<Roll, Error> {
    let mut roller = Roller {
        source,
        limits,
        draws: 0,
    };
    let mut evaluations = Vec::new();
    for _ in 0..notation.evaluations() {
        let mut expressions = Vec::new();
        let expression = roller.value(&notation.expression, &mut expressions)?;
        evaluations.push(Evaluation {
            expressions,
            total: expression.value,
            expression,
        });
    }
    Ok(Roll { evaluations })
}

fn overflow() -> Error {
    Error::evaluation("a value passed the range of a 64-bit integer")
}

/// Whether `value` matches `c`; a bare operand matches exactly (Section 5.3, but Cap).
fn matches(c: &Condition, value: i64) -> bool {
    let n = i128::from(c.value);
    let v = i128::from(value);
    match c.op {
        Op::Gt => v > n,
        Op::Ge => v >= n,
        Op::Lt => v < n,
        Op::Le => v <= n,
        Op::Eq | Op::Bare => v == n,
    }
}

fn matches_any(conditions: &[Condition], value: i64) -> bool {
    conditions.iter().any(|c| matches(c, value))
}

/// What sets off an explosion: the maximum face, or conditions.
enum Trigger<'a> {
    Maximum(i64),
    Conditions(&'a [Condition]),
}

impl Trigger<'_> {
    fn fires(&self, value: i64) -> bool {
        match self {
            Trigger::Maximum(max) => value == *max,
            Trigger::Conditions(c) => matches_any(c, value),
        }
    }
}

struct Roller<'a> {
    source: &'a mut dyn DieSource,
    limits: Limits,
    draws: u64,
}

impl Roller<'_> {
    /// The node of `e` with its value, its operands taken in written order (Section 8.7).
    fn value(&mut self, e: &Expr, out: &mut Vec<ExpressionRoll>) -> Result<Node, Error> {
        let node = |kind, value| Node { kind, value };
        Ok(match e {
            Expr::Dice(d) => {
                let roll = self.expression(d)?;
                let total = roll.total;
                out.push(roll);
                node(NodeKind::Dice(out.len() - 1), total)
            }
            Expr::Number(n) => node(NodeKind::Number, Some(to_i64(*n)?)),
            Expr::Paren(inner) => {
                let inner = self.value(inner, out)?;
                let v = inner.value;
                node(NodeKind::Parenthesis(Box::new(inner)), v)
            }
            Expr::Negate(inner) => {
                let inner = self.value(inner, out)?;
                let v = match inner.value {
                    Some(v) => Some(v.checked_neg().ok_or_else(overflow)?),
                    None => None,
                };
                node(NodeKind::Negate(Box::new(inner)), v)
            }
            Expr::MultiplyTotal { inner, factor } => {
                let inner = self.value(inner, out)?;
                let v = match inner.value {
                    Some(v) => Some(v.checked_mul(to_i64(*factor)?).ok_or_else(overflow)?),
                    None => None,
                };
                node(
                    NodeKind::MultiplyTotal {
                        factor: *factor,
                        operand: Box::new(inner),
                    },
                    v,
                )
            }
            Expr::Binary { op, left, right } => {
                let left = self.value(left, out)?;
                let right = self.value(right, out)?;
                let v = match (left.value, right.value) {
                    (Some(a), Some(b)) => {
                        if matches!(op, BinaryOp::Divide | BinaryOp::Remainder) && b == 0 {
                            return Err(Error::evaluation(
                                "a divisor that evaluates to 0 (Section 9.5)",
                            ));
                        }
                        Some(
                            match op {
                                BinaryOp::Add => a.checked_add(b),
                                BinaryOp::Subtract => a.checked_sub(b),
                                BinaryOp::Multiply => a.checked_mul(b),
                                BinaryOp::Divide => a.checked_div(b),
                                BinaryOp::Remainder => a.checked_rem(b),
                            }
                            .ok_or_else(overflow)?,
                        )
                    }
                    _ => None,
                };
                node(
                    NodeKind::Operation {
                        operator: *op,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    v,
                )
            }
            Expr::Group(g) => self.group(g, out)?,
        })
    }

    /// A pool group: its members' totals, kept, dropped or counted (Section 8.10).
    fn group(&mut self, g: &PoolGroup, out: &mut Vec<ExpressionRoll>) -> Result<Node, Error> {
        let mut members = Vec::new();
        for m in &g.members {
            members.push(self.value(m, out)?);
        }
        let Some(totals) = members
            .iter()
            .map(|m| m.value)
            .collect::<Option<Vec<i64>>>()
        else {
            return Ok(Node {
                kind: NodeKind::Group {
                    members,
                    steps: Vec::new(),
                },
                value: None,
            });
        };
        let mut pool = Pool::rolled(totals);
        let mut steps = vec![pool.step(None, None, describe::GROUP_TOTALS.into())];
        let mut counted = None;
        for m in &g.modifiers {
            pool.restart();
            let unit = Die::Standard {
                quantity: 1,
                sides: 1,
            };
            if let Modifier::Count(conditions) = m {
                let n = count(conditions, &pool.values).ok_or_else(overflow)?;
                counted = Some(n);
                steps.push(pool.step(Some(m.kind()), Some(n), describe::modifier(m, &unit, true)));
            } else {
                self.pool_modifier(m, &unit, &mut pool)?;
                steps.push(pool.step(Some(m.kind()), None, describe::modifier(m, &unit, true)));
            }
        }
        let value = match counted {
            Some(n) => n,
            None => pool.sum()?,
        };
        Ok(Node {
            kind: NodeKind::Group { members, steps },
            value: Some(value),
        })
    }

    fn pick(&mut self, faces: Faces<'_>) -> Result<u64, Error> {
        self.draws += 1;
        if self.draws > self.limits.die_rolls {
            return Err(Error::limit(format!(
                "the roll passed {} die rolls",
                self.limits.die_rolls
            )));
        }
        let index = self.source.pick(faces)?;
        if index >= faces.len() {
            return Err(Error::source(format!(
                "the source picked face {index} of {}",
                faces.len()
            )));
        }
        Ok(index)
    }

    fn range(&mut self, low: i64, high: i64) -> Result<i64, Error> {
        let index = self.pick(Faces::Range { low, high })?;
        low.checked_add_unsigned(index).ok_or_else(overflow)
    }

    /// One new value of `die`, as a reroll or explosion rolls it.
    fn one(&mut self, die: &Die) -> Result<i64, Error> {
        match die {
            Die::Standard { sides, .. }
            | Die::Geometric { sides, .. }
            | Die::Draw { sides, .. } => self.range(1, to_i64(*sides)?),
            Die::Percentile { .. } => self.range(1, 100),
            Die::Coin { .. } => self.range(0, 1),
            Die::Fate { extent, .. } => self.range(-i64::from(*extent), i64::from(*extent)),
            Die::ZeroBias { sides, .. } => self.range(0, to_i64(*sides)? - 1),
            Die::Custom {
                faces: CustomFaces::Numeric(values),
                ..
            } => {
                let index = self.pick(Faces::Listed(values.len()))?;
                Ok(values[usize::try_from(index).map_err(|_| overflow())?])
            }
            Die::Custom {
                faces: CustomFaces::Text(_),
                ..
            } => Err(Error::evaluation("string faces have no value")),
        }
    }

    /// The initial pool (Section 4).
    fn initial(&mut self, die: &Die) -> Result<Vec<i64>, Error> {
        let quantity = die.quantity();
        let mut pool = Vec::new();
        match die {
            Die::Geometric { sides, .. } => {
                let sides = to_i64(*sides)?;
                for _ in 0..quantity {
                    for iteration in 1..=self.limits.geometric {
                        let v = self.range(1, sides)?;
                        pool.push(v);
                        if v < sides || iteration == self.limits.geometric {
                            break;
                        }
                    }
                }
            }
            Die::Draw { sides, .. } => {
                let sides = to_i64(*sides)?;
                let mut left: Vec<i64> = Vec::new();
                for _ in 0..quantity {
                    if left.is_empty() {
                        left = (1..=sides).collect();
                    }
                    let i = usize::try_from(self.pick(Faces::Remaining(&left))?)
                        .map_err(|_| overflow())?;
                    pool.push(left.remove(i));
                }
            }
            _ => {
                for _ in 0..quantity {
                    pool.push(self.one(die)?);
                }
            }
        }
        Ok(pool)
    }

    fn expression(&mut self, e: &DieExpression) -> Result<ExpressionRoll, Error> {
        if let Die::Custom {
            faces: CustomFaces::Text(labels),
            ..
        } = &e.die
        {
            let mut pool = Vec::new();
            for _ in 0..e.die.quantity() {
                let i = usize::try_from(self.pick(Faces::Listed(labels.len()))?)
                    .map_err(|_| overflow())?;
                pool.push(Value::Text(labels[i].clone()));
            }
            let first = Step {
                modifier: None,
                description: describe::rolled(&e.die),
                origins: vec![None; pool.len()],
                pool: pool.clone(),
                total: None,
            };
            return Ok(ExpressionRoll {
                pool,
                total: None,
                annotation: e.annotation.clone(),
                steps: vec![first],
            });
        }
        let mut pool = Pool::rolled(self.initial(&e.die)?);
        let mut steps = vec![pool.step(None, None, describe::rolled(&e.die))];
        // The pool phase, in written order (Section 6.3).
        for m in e
            .modifiers
            .iter()
            .filter(|m| m.kind().stage() != Stage::Three)
        {
            pool.restart();
            self.pool_modifier(m, &e.die, &mut pool)?;
            steps.push(pool.step(Some(m.kind()), None, describe::modifier(m, &e.die, false)));
        }
        // The total phase: the sum, then each Stage 3 modifier and Sort, in written order.
        let mut total = pool.sum()?;
        for m in e
            .modifiers
            .iter()
            .filter(|m| m.kind().stage() == Stage::Three)
        {
            pool.restart();
            total = total_modifier(m, &mut pool, total)?;
            let sets_total = !matches!(m, Modifier::Sort(_));
            steps.push(pool.step(
                Some(m.kind()),
                sets_total.then_some(total),
                describe::modifier(m, &e.die, false),
            ));
        }
        Ok(ExpressionRoll {
            pool: pool.values.into_iter().map(Value::Int).collect(),
            total: Some(total),
            annotation: e.annotation.clone(),
            steps,
        })
    }

    #[allow(
        clippy::too_many_lines,
        clippy::needless_range_loop,
        clippy::similar_names
    )]
    fn pool_modifier(&mut self, m: &Modifier, die: &Die, pool: &mut Pool) -> Result<(), Error> {
        let max = die.numbered_sides().map(to_i64).transpose()?;
        let maximum = || {
            max.map(Trigger::Maximum)
                .ok_or_else(|| Error::invalid("no maximum face"))
        };
        match m {
            Modifier::Cap(conditions) => {
                let upper = conditions
                    .iter()
                    .filter(|c| matches!(c.op, Op::Gt | Op::Ge | Op::Eq | Op::Bare));
                let lower = conditions
                    .iter()
                    .filter(|c| matches!(c.op, Op::Lt | Op::Le));
                for c in upper.chain(lower) {
                    let bound = to_i64(c.value)?;
                    for v in pool.iter_mut() {
                        let beyond = if matches!(c.op, Op::Lt | Op::Le) {
                            *v < bound
                        } else {
                            *v > bound
                        };
                        if beyond {
                            *v = bound;
                        }
                    }
                }
            }
            Modifier::Replace(rules) => {
                for rule in rules {
                    let to = to_i64(rule.to)?;
                    for v in pool.iter_mut() {
                        if matches(&rule.from, *v) {
                            *v = to;
                        }
                    }
                }
            }
            Modifier::Reroll { conditions, limit } => {
                let mut rerolled = 0;
                for i in 0..pool.len() {
                    if limit.is_some_and(|n| rerolled >= n) {
                        break;
                    }
                    if !matches_any(conditions, pool[i]) {
                        continue;
                    }
                    rerolled += 1;
                    for _ in 0..self.limits.rerolls {
                        pool[i] = self.one(die)?;
                        if !matches_any(conditions, pool[i]) {
                            break;
                        }
                    }
                }
            }
            Modifier::RerollOnce(conditions) => {
                for v in pool.iter_mut() {
                    if matches_any(conditions, *v) {
                        *v = self.one(die)?;
                    }
                }
            }
            Modifier::Explode(conditions) => {
                let trigger = match conditions {
                    Some(c) => Trigger::Conditions(c),
                    None => maximum()?,
                };
                for i in 0..pool.len() {
                    if !trigger.fires(pool[i]) {
                        continue;
                    }
                    for _ in 0..self.limits.explosions {
                        let v = self.one(die)?;
                        pool.push(v);
                        if !trigger.fires(v) {
                            break;
                        }
                    }
                }
            }
            Modifier::ExplodeOnce(conditions) => {
                let trigger = match conditions {
                    Some(c) => Trigger::Conditions(c),
                    None => maximum()?,
                };
                for i in 0..pool.len() {
                    if trigger.fires(pool[i]) {
                        let v = self.one(die)?;
                        pool.push(v);
                    }
                }
            }
            Modifier::ExplodeLimit { limit, conditions } => {
                let trigger = match conditions {
                    Some(c) => Trigger::Conditions(c),
                    None => maximum()?,
                };
                let mut added = 0;
                'dice: for i in 0..pool.len() {
                    if !trigger.fires(pool[i]) {
                        continue;
                    }
                    for _ in 0..self.limits.explosions {
                        if added == *limit {
                            break 'dice;
                        }
                        let v = self.one(die)?;
                        pool.push(v);
                        added += 1;
                        if !trigger.fires(v) {
                            break;
                        }
                    }
                }
            }
            Modifier::Compound(depth) | Modifier::Penetrate(depth) => {
                let penetrate = matches!(m, Modifier::Penetrate(_));
                let (trigger, rolls) = match depth {
                    Depth::Conditions(c) => (Trigger::Conditions(c), self.limits.explosions),
                    Depth::Unlimited | Depth::Rolls(0) => (maximum()?, self.limits.explosions),
                    Depth::Rolls(n) => (maximum()?, (*n).min(self.limits.explosions)),
                };
                for i in 0..pool.len() {
                    if !trigger.fires(pool[i]) {
                        continue;
                    }
                    for _ in 0..rolls {
                        let v = self.one(die)?;
                        let added = if penetrate { v - 1 } else { v };
                        pool[i] = pool[i].checked_add(added).ok_or_else(overflow)?;
                        if !trigger.fires(v) {
                            break;
                        }
                    }
                }
            }
            Modifier::ExplodeSequence(_) | Modifier::Inflation | Modifier::Reduction => {
                let sides = die
                    .numbered_sides()
                    .ok_or_else(|| Error::invalid("no maximum face"))?;
                let sizes: Vec<u64> = match m {
                    Modifier::ExplodeSequence(s) => s.clone(),
                    Modifier::Inflation => {
                        STANDARD_SIZES.into_iter().filter(|&s| s > sides).collect()
                    }
                    _ => STANDARD_SIZES
                        .into_iter()
                        .rev()
                        .filter(|&s| s < sides)
                        .collect(),
                };
                let Some(&last) = sizes.last() else {
                    return Ok(());
                };
                let cap = sizes.len() as u64 + self.limits.explosions;
                for i in 0..pool.len() {
                    if Some(pool[i]) != max {
                        continue;
                    }
                    for step in 0..cap {
                        let size = sizes
                            .get(usize::try_from(step).unwrap_or(usize::MAX))
                            .copied()
                            .unwrap_or(last);
                        let size = to_i64(size)?;
                        let v = self.range(1, size)?;
                        pool.push(v);
                        if v != size {
                            break;
                        }
                    }
                }
            }
            Modifier::WildDie => {
                let max = max.ok_or_else(|| Error::invalid("no maximum face"))?;
                let Some(&wild) = pool.values.last() else {
                    return Ok(());
                };
                if wild == max {
                    let last = pool.len() - 1;
                    for _ in 0..self.limits.explosions {
                        let v = self.one(die)?;
                        pool[last] = pool[last].checked_add(v).ok_or_else(overflow)?;
                        if v != max {
                            break;
                        }
                    }
                } else if wild == 1 {
                    pool.pop();
                    drop_by_rank(pool, 1, true);
                }
            }
            Modifier::Unique(exempt) => {
                let exempt = |v: i64| exempt.iter().any(|&e| i128::from(e) == i128::from(v));
                for i in 0..pool.len() {
                    let mut attempts = 0;
                    while !exempt(pool[i]) && pool.values[..i].contains(&pool[i]) {
                        if attempts == self.limits.rerolls {
                            return Err(Error::evaluation(
                                "Unique found no unique value within the reroll limit",
                            ));
                        }
                        attempts += 1;
                        pool[i] = self.one(die)?;
                    }
                }
            }
            Modifier::DropLowest(n) => drop_by_rank(pool, *n, false),
            Modifier::DropHighest(n) => drop_by_rank(pool, *n, true),
            Modifier::DropIf(conditions) => pool.retain(|v| !matches_any(conditions, v)),
            Modifier::Keep(n) => drop_by_rank(pool, (pool.len() as u64).saturating_sub(*n), false),
            Modifier::KeepLowest(n) => {
                drop_by_rank(pool, (pool.len() as u64).saturating_sub(*n), true);
            }
            Modifier::KeepMiddle(n) => {
                drop_by_rank(pool, *n, false);
                drop_by_rank(pool, *n, true);
            }
            _ => unreachable!("{m:?} is not a pool modifier"),
        }
        Ok(())
    }
}

/// Removes the `n` lowest (or highest) dice, the earliest of tied dice first (Section 6.5.1).
fn drop_by_rank(pool: &mut Pool, n: u64, highest: bool) {
    let values = &pool.values;
    let mut order: Vec<usize> = (0..values.len()).collect();
    if highest {
        order.sort_by(|&a, &b| values[b].cmp(&values[a]).then(a.cmp(&b)));
    } else {
        order.sort_by(|&a, &b| values[a].cmp(&values[b]).then(a.cmp(&b)));
    }
    let n = usize::try_from(n).unwrap_or(usize::MAX).min(values.len());
    let mut gone = vec![false; values.len()];
    for &i in &order[..n] {
        gone[i] = true;
    }
    pool.keep(|i, _| !gone[i]);
}

/// A pool with, for each die, its index in the pool before the current step.
struct Pool {
    values: Vec<i64>,
    origins: Vec<Option<usize>>,
}

impl Pool {
    /// Dice as rolled: none has an origin.
    fn rolled(values: Vec<i64>) -> Self {
        Pool {
            origins: vec![None; values.len()],
            values,
        }
    }

    /// Starts a step: each die's origin is where it stands now.
    fn restart(&mut self) {
        self.origins = (0..self.values.len()).map(Some).collect();
    }

    fn step(
        &self,
        modifier: Option<ModifierKind>,
        total: Option<i64>,
        description: String,
    ) -> Step {
        Step {
            modifier,
            description,
            pool: self.values.iter().map(|&v| Value::Int(v)).collect(),
            origins: self.origins.clone(),
            total,
        }
    }

    fn len(&self) -> usize {
        self.values.len()
    }

    fn iter_mut(&mut self) -> std::slice::IterMut<'_, i64> {
        self.values.iter_mut()
    }

    /// Adds a die, which has no origin.
    fn push(&mut self, v: i64) {
        self.values.push(v);
        self.origins.push(None);
    }

    fn pop(&mut self) {
        self.values.pop();
        self.origins.pop();
    }

    fn retain(&mut self, f: impl Fn(i64) -> bool) {
        self.keep(|_, v| f(v));
    }

    /// Keeps the dice `f` accepts, by position and value, in order.
    fn keep(&mut self, f: impl Fn(usize, i64) -> bool) {
        let mut at = 0;
        for i in 0..self.values.len() {
            if f(i, self.values[i]) {
                self.values[at] = self.values[i];
                self.origins[at] = self.origins[i];
                at += 1;
            }
        }
        self.values.truncate(at);
        self.origins.truncate(at);
    }

    /// Sorts the dice, tied dice keeping their order (Section 10.9.1).
    fn sort(&mut self, descending: bool) {
        let mut order: Vec<usize> = (0..self.values.len()).collect();
        if descending {
            order.sort_by(|&a, &b| self.values[b].cmp(&self.values[a]));
        } else {
            order.sort_by(|&a, &b| self.values[a].cmp(&self.values[b]));
        }
        self.values = order.iter().map(|&i| self.values[i]).collect();
        self.origins = order.iter().map(|&i| self.origins[i]).collect();
    }

    fn sum(&self) -> Result<i64, Error> {
        self.values
            .iter()
            .try_fold(0i64, |a, &v| a.checked_add(v))
            .ok_or_else(overflow)
    }
}

impl std::ops::Index<usize> for Pool {
    type Output = i64;
    fn index(&self, i: usize) -> &i64 {
        &self.values[i]
    }
}

impl std::ops::IndexMut<usize> for Pool {
    fn index_mut(&mut self, i: usize) -> &mut i64 {
        &mut self.values[i]
    }
}

fn total_modifier(m: &Modifier, pool: &mut Pool, total: i64) -> Result<i64, Error> {
    let t = match m {
        Modifier::Count(_) | Modifier::CountSuccesses { .. } | Modifier::CountFailures(_) => {
            count(&count_conditions(m), &pool.values)
        }
        // Each failure counts as its negative value (6.6.7), or as -1 (6.6.8).
        Modifier::SubtractFailures(c) | Modifier::DeductFailures(c) => {
            let subtract = matches!(m, Modifier::SubtractFailures(_));
            pool.values.iter().try_fold(0i64, |a, &v| {
                let v = match (matches_any(c, v), subtract) {
                    (false, _) => v,
                    (true, true) => v.checked_neg()?,
                    (true, false) => -1,
                };
                a.checked_add(v)
            })
        }
        Modifier::MarginOfSuccess(v) => total.checked_sub(to_i64(*v)?),
        Modifier::MarginBelow(v) => to_i64(*v)?.checked_sub(total),
        Modifier::Sort(order) => {
            pool.sort(matches!(order, SortOrder::Descending));
            Some(total)
        }
        _ => unreachable!("{m:?} is not a total modifier"),
    };
    t.ok_or_else(overflow)
}

/// Count, in deduct mode when it has both an upper and a lower condition (Section 6.6.2).
fn count(conditions: &[Condition], pool: &[i64]) -> Option<i64> {
    let upper = conditions.iter().any(|c| matches!(c.op, Op::Gt | Op::Ge));
    let lower = conditions.iter().any(|c| matches!(c.op, Op::Lt | Op::Le));
    let tally = |f: &dyn Fn(&Condition) -> bool| {
        pool.iter()
            .filter(|&&v| conditions.iter().any(|c| f(c) && matches(c, v)))
            .count()
    };
    let n = if upper && lower {
        let successes = tally(&|c| !matches!(c.op, Op::Lt | Op::Le));
        let failures = tally(&|c| matches!(c.op, Op::Lt | Op::Le));
        i64::try_from(successes).ok()? - i64::try_from(failures).ok()?
    } else {
        i64::try_from(tally(&|_| true)).ok()?
    };
    Some(n)
}

fn to_i64(v: u64) -> Result<i64, Error> {
    i64::try_from(v).map_err(|_| overflow())
}
