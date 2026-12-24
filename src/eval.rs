//! Rolling a parsed notation (Sections 6 and 9).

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
}

/// One evaluation of a notation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evaluation {
    /// Each die expression's result, in written order, pool group members included.
    pub expressions: Vec<ExpressionRoll>,
    /// The value of the whole expression; `None` for string faces.
    pub total: Option<i64>,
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
        let total = roller.value(&notation.expression, &mut expressions)?;
        evaluations.push(Evaluation { expressions, total });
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
    /// The value of `e`, its operands taken in written order (Section 8.7).
    fn value(&mut self, e: &Expr, out: &mut Vec<ExpressionRoll>) -> Result<Option<i64>, Error> {
        Ok(match e {
            Expr::Dice(d) => {
                let roll = self.expression(d)?;
                let total = roll.total;
                out.push(roll);
                total
            }
            Expr::Number(n) => Some(to_i64(*n)?),
            Expr::Paren(inner) => self.value(inner, out)?,
            Expr::Negate(inner) => match self.value(inner, out)? {
                Some(v) => Some(v.checked_neg().ok_or_else(overflow)?),
                None => None,
            },
            Expr::MultiplyTotal { inner, factor } => match self.value(inner, out)? {
                Some(v) => Some(v.checked_mul(to_i64(*factor)?).ok_or_else(overflow)?),
                None => None,
            },
            Expr::Binary { op, left, right } => {
                let a = self.value(left, out)?;
                let b = self.value(right, out)?;
                let (Some(a), Some(b)) = (a, b) else {
                    return Ok(None);
                };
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
            Expr::Group(g) => self.group(g, out)?,
        })
    }

    /// A pool group: its members' totals, kept, dropped or counted (Section 8.10).
    fn group(
        &mut self,
        g: &PoolGroup,
        out: &mut Vec<ExpressionRoll>,
    ) -> Result<Option<i64>, Error> {
        let mut totals = Vec::new();
        for m in &g.members {
            let Some(v) = self.value(m, out)? else {
                return Ok(None);
            };
            totals.push(v);
        }
        for m in &g.modifiers {
            match m {
                Modifier::Count(conditions) => {
                    return Ok(Some(count(conditions, &totals).ok_or_else(overflow)?));
                }
                _ => self.pool_modifier(
                    m,
                    &Die::Standard {
                        quantity: 1,
                        sides: 1,
                    },
                    &mut totals,
                )?,
            }
        }
        Ok(Some(
            totals
                .iter()
                .try_fold(0i64, |a, &v| a.checked_add(v))
                .ok_or_else(overflow)?,
        ))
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
        let result = |pool: Vec<Value>, total: Option<i64>| ExpressionRoll {
            pool,
            total,
            annotation: e.annotation.clone(),
        };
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
            return Ok(result(pool, None));
        }
        let mut pool = self.initial(&e.die)?;
        // The pool phase, in written order (Section 6.3).
        for m in e
            .modifiers
            .iter()
            .filter(|m| m.kind().stage() != crate::classify::Stage::Three)
        {
            self.pool_modifier(m, &e.die, &mut pool)?;
        }
        // The total phase: the sum, then each Stage 3 modifier and Sort, in written order.
        let mut total = pool
            .iter()
            .try_fold(0i64, |a, &v| a.checked_add(v))
            .ok_or_else(overflow)?;
        for m in e
            .modifiers
            .iter()
            .filter(|m| m.kind().stage() == crate::classify::Stage::Three)
        {
            total = total_modifier(m, &mut pool, total)?;
        }
        Ok(result(
            pool.into_iter().map(Value::Int).collect(),
            Some(total),
        ))
    }

    #[allow(
        clippy::too_many_lines,
        clippy::needless_range_loop,
        clippy::similar_names
    )]
    fn pool_modifier(&mut self, m: &Modifier, die: &Die, pool: &mut Vec<i64>) -> Result<(), Error> {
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
                let Some(&wild) = pool.last() else {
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
                    while !exempt(pool[i]) && pool[..i].contains(&pool[i]) {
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
            Modifier::DropIf(conditions) => pool.retain(|v| !matches_any(conditions, *v)),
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
fn drop_by_rank(pool: &mut Vec<i64>, n: u64, highest: bool) {
    let mut order: Vec<usize> = (0..pool.len()).collect();
    if highest {
        order.sort_by(|&a, &b| pool[b].cmp(&pool[a]).then(a.cmp(&b)));
    } else {
        order.sort_by(|&a, &b| pool[a].cmp(&pool[b]).then(a.cmp(&b)));
    }
    let n = usize::try_from(n).unwrap_or(usize::MAX).min(pool.len());
    let mut gone = vec![false; pool.len()];
    for &i in &order[..n] {
        gone[i] = true;
    }
    let mut i = 0;
    pool.retain(|_| {
        i += 1;
        !gone[i - 1]
    });
}

fn total_modifier(m: &Modifier, pool: &mut [i64], total: i64) -> Result<i64, Error> {
    let t = match m {
        Modifier::Count(_) | Modifier::CountSuccesses { .. } | Modifier::CountFailures(_) => {
            count(&count_conditions(m), pool)
        }
        // Each failure counts as its negative value (6.6.7), or as -1 (6.6.8).
        Modifier::SubtractFailures(c) | Modifier::DeductFailures(c) => {
            let subtract = matches!(m, Modifier::SubtractFailures(_));
            pool.iter().try_fold(0i64, |a, &v| {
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
            match order {
                SortOrder::Ascending => pool.sort_unstable(),
                SortOrder::Descending => pool.sort_unstable_by(|a, b| b.cmp(a)),
            }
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
