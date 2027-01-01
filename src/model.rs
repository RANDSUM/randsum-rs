//! A parsed notation: what [`parse`](crate::parse) returns.

use crate::classify::ModifierKind;
use crate::error::Error;

/// A whole RDN string: an arithmetic expression, then any repeats.
///
/// Only [`parse`](crate::parse) makes one, so every `Notation` has passed its checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notation {
    expression: Expr,
    repeats: Vec<u64>,
}

impl Notation {
    pub(crate) fn new(expression: Expr, repeats: Vec<u64>) -> Self {
        Notation {
            expression,
            repeats,
        }
    }

    /// The expression.
    pub fn expression(&self) -> &Expr {
        &self.expression
    }

    /// The repeat counts as written (`x2x3` is `[2, 3]`); empty when not repeated.
    pub fn repeats(&self) -> &[u64] {
        &self.repeats
    }

    pub(crate) fn expression_mut(&mut self) -> &mut Expr {
        &mut self.expression
    }

    /// How many times the notation is evaluated: the product of its repeats.
    ///
    /// # Errors
    /// When the product passes the range of a 64-bit integer.
    pub fn evaluations(&self) -> Result<u64, Error> {
        self.repeats
            .iter()
            .try_fold(1u64, |a, &r| a.checked_mul(r))
            .ok_or_else(|| {
                Error::limit("the repeats' product passes the range of a 64-bit integer")
            })
    }

    /// Every die expression, in written order.
    pub fn dice(&self) -> Vec<&DieExpression> {
        let mut out = Vec::new();
        self.expression.collect_dice(&mut out);
        out
    }
}

/// An arithmetic expression (Section 5.3).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expr {
    /// A die expression.
    Dice(DieExpression),
    /// A non-negative integer.
    Number(u64),
    /// A parenthesized expression.
    Paren(Box<Expr>),
    /// A pool group (Section 5.5).
    Group(PoolGroup),
    /// A unary minus.
    Negate(Box<Expr>),
    /// Two operands and an operator.
    Binary {
        /// The operator.
        op: BinaryOp,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
    },
    /// `floor(...)`, `ceil(...)`, `round(...)` or `abs(...)` (Section 5.4).
    Function {
        /// The function.
        function: Function,
        /// Its argument.
        argument: Box<Expr>,
    },
}

/// A function of Section 5.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Function {
    /// The greatest integer not above its argument.
    Floor,
    /// The least integer not below its argument.
    Ceil,
    /// The nearest integer, halves away from zero.
    Round,
    /// The absolute value.
    Abs,
}

impl Function {
    /// The function's name, in lowercase.
    pub const fn name(self) -> &'static str {
        match self {
            Function::Floor => "floor",
            Function::Ceil => "ceil",
            Function::Round => "round",
            Function::Abs => "abs",
        }
    }

    /// Whether `/` divides exactly within its argument (Section 5.4): all but `abs`.
    pub const fn rounds(self) -> bool {
        !matches!(self, Function::Abs)
    }
}

impl Expr {
    fn collect_dice<'a>(&'a self, out: &mut Vec<&'a DieExpression>) {
        match self {
            Expr::Dice(d) => out.push(d),
            Expr::Number(_) => {}
            Expr::Paren(e) | Expr::Negate(e) | Expr::Function { argument: e, .. } => {
                e.collect_dice(out);
            }
            Expr::Group(g) => {
                for m in &g.members {
                    m.collect_dice(out);
                }
            }
            Expr::Binary { left, right, .. } => {
                left.collect_dice(out);
                right.collect_dice(out);
            }
        }
    }
}

/// An arithmetic operator (Section 5.3), or `/` within a rounding function (Section 5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BinaryOp {
    /// `+`.
    Add,
    /// `-`.
    Subtract,
    /// `*`.
    Multiply,
    /// `//`, truncating toward zero.
    Divide,
    /// `%`, taking the dividend's sign.
    Remainder,
    /// `/`, exact division, only within `floor`, `ceil` and `round`.
    ExactDivide,
}

impl BinaryOp {
    /// The operator as notation writes it.
    pub const fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "//",
            BinaryOp::Remainder => "%",
            BinaryOp::ExactDivide => "/",
        }
    }
}

/// `{a,b,...}` and the modifiers after its closing brace (Section 5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolGroup {
    /// The members, in written order.
    pub members: Vec<Expr>,
    /// Keep, positional Drop and Count, in written order.
    pub modifiers: Vec<Modifier>,
}

/// One die core with its modifiers and at most one annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DieExpression {
    /// The dice.
    pub die: Die,
    /// The modifiers, in written order, alternative spellings rewritten to their RDN forms.
    pub modifiers: Vec<Modifier>,
    /// The annotation's text.
    pub annotation: Option<String>,
}

/// The faces of a Custom Faces die (Section 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomFaces {
    /// Every face is an integer.
    Numeric(Vec<i64>),
    /// Otherwise every face is a string.
    Text(Vec<String>),
}

/// A die core (Section 6).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Die {
    /// `NdS`.
    Standard {
        /// N.
        quantity: u64,
        /// S.
        sides: u64,
    },
    /// `Nd%`, an alias of `Nd100`.
    Percentile {
        /// N.
        quantity: u64,
    },
    /// `NdF`, `NdF.1` (`extent` 1) and `NdF.2` (`extent` 2): faces -extent to extent.
    Fate {
        /// N.
        quantity: u64,
        /// 1 or 2.
        extent: u8,
    },
    /// `NzS`: faces 0 to S - 1.
    ZeroBias {
        /// N.
        quantity: u64,
        /// S.
        sides: u64,
    },
    /// `Nd{...}`.
    Custom {
        /// N.
        quantity: u64,
        /// The listed faces.
        faces: CustomFaces,
    },
    /// `NDDS`.
    Draw {
        /// N.
        quantity: u64,
        /// S.
        sides: u64,
    },
    /// `Ndc`, an alias of `Nd{0,1}`: tails 0, heads 1.
    Coin {
        /// N.
        quantity: u64,
    },
}

impl Die {
    /// The number of dice.
    pub fn quantity(&self) -> u64 {
        match self {
            Die::Standard { quantity, .. }
            | Die::Percentile { quantity }
            | Die::Fate { quantity, .. }
            | Die::ZeroBias { quantity, .. }
            | Die::Custom { quantity, .. }
            | Die::Draw { quantity, .. }
            | Die::Coin { quantity } => *quantity,
        }
    }

    /// The die's sides when its faces run 1 to S (standard, percentile and draw dice).
    pub fn numbered_sides(&self) -> Option<u64> {
        match self {
            Die::Standard { sides, .. } | Die::Draw { sides, .. } => Some(*sides),
            Die::Percentile { .. } => Some(100),
            _ => None,
        }
    }
}

/// A comparison operator (Section 7.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `>N`.
    Gt,
    /// `>=N`.
    Ge,
    /// `<N`.
    Lt,
    /// `<=N`.
    Le,
    /// `=N`.
    Eq,
    /// `N`, whose meaning depends on the modifier (Section 7.3).
    Bare,
}

/// A condition: an operator and a non-negative operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Condition {
    /// The operator.
    pub op: Op,
    /// The operand.
    pub value: u64,
}

/// One rule of Replace: a value or condition, and the value it becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Replacement {
    /// The value (`Bare`) or condition matched.
    pub from: Condition,
    /// The value it becomes.
    pub to: u64,
}

/// How far a Compound or Penetrate goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Depth {
    /// Bare `!!` or `!p`: on the maximum, up to the safety limit.
    Unlimited,
    /// `!!N` or `!pN`: on the maximum, up to N rolls; 0 is unlimited.
    Rolls(u64),
    /// `!!{...}` or `!p{...}`: on the conditions, up to the safety limit.
    Conditions(Vec<Condition>),
}

/// The order Sort puts the pool in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    /// `sa`.
    Ascending,
    /// `sd`.
    Descending,
}

/// A modifier, or Sort, as written (Section 8).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Modifier {
    /// `C{...}`.
    Cap(Vec<Condition>),
    /// `V{...}`.
    Replace(Vec<Replacement>),
    /// `R{...}` and `R{...}N`.
    Reroll {
        /// The conditions.
        conditions: Vec<Condition>,
        /// The most dice rerolled.
        limit: Option<u64>,
    },
    /// `ro{...}`.
    RerollOnce(Vec<Condition>),
    /// `!` and `!{...}`.
    Explode(Option<Vec<Condition>>),
    /// `!!`, `!!N` and `!!{...}`.
    Compound(Depth),
    /// `!p`, `!pN` and `!p{...}`.
    Penetrate(Depth),
    /// `!s{...}`.
    ExplodeSequence(Vec<u64>),
    /// `!i`.
    Inflation,
    /// `!r`.
    Reduction,
    /// `W`.
    WildDie,
    /// `!o` and `!o{...}`.
    ExplodeOnce(Option<Vec<Condition>>),
    /// `!N` and `!N{...}`.
    ExplodeLimit {
        /// N, the most new dice.
        limit: u64,
        /// The conditions; `None` is the maximum face.
        conditions: Option<Vec<Condition>>,
    },
    /// `U` and `U{...}`: the exempt values.
    Unique(Vec<u64>),
    /// `L` and `LN`.
    DropLowest(u64),
    /// `H` and `HN`.
    DropHighest(u64),
    /// `D{...}`.
    DropIf(Vec<Condition>),
    /// `K`, `KN`, `KH` and `KHN`.
    Keep(u64),
    /// `kl` and `klN`.
    KeepLowest(u64),
    /// `KM` and `KMN`.
    KeepMiddle(u64),
    /// `#{...}` with no weight.
    Count(Vec<Condition>),
    /// `#{...}` with a weight on a condition, `*W` (Section 8.8.1): each condition
    /// with what a die that matches it counts.
    WeightedCount(Vec<(Condition, u64)>),
    /// `S{N}` and `S{N,B}`.
    CountSuccesses {
        /// N.
        at_least: u64,
        /// B.
        botch: Option<u64>,
    },
    /// `F{N}`.
    CountFailures(u64),
    /// `sf{...}`.
    SubtractFailures(Vec<Condition>),
    /// `df{...}`.
    DeductFailures(Vec<Condition>),
    /// `ms{N}`.
    MarginOfSuccess(u64),
    /// `ms{<N}` and `ms{<=N}`.
    MarginBelow(u64),
    /// `sa` and `sd`.
    Sort(SortOrder),
}

impl Modifier {
    /// The modifier's kind, which carries its classification.
    pub fn kind(&self) -> ModifierKind {
        match self {
            Modifier::Cap(_) => ModifierKind::Cap,
            Modifier::Replace(_) => ModifierKind::Replace,
            Modifier::Reroll { .. } => ModifierKind::Reroll,
            Modifier::RerollOnce(_) => ModifierKind::RerollOnce,
            Modifier::Explode(_) => ModifierKind::Explode,
            Modifier::Compound(_) => ModifierKind::Compound,
            Modifier::Penetrate(_) => ModifierKind::Penetrate,
            Modifier::ExplodeSequence(_) => ModifierKind::ExplodeSequence,
            Modifier::Inflation => ModifierKind::Inflation,
            Modifier::Reduction => ModifierKind::Reduction,
            Modifier::WildDie => ModifierKind::WildDie,
            Modifier::ExplodeOnce(_) => ModifierKind::ExplodeOnce,
            Modifier::ExplodeLimit { .. } => ModifierKind::ExplodeLimit,
            Modifier::Unique(_) => ModifierKind::Unique,
            Modifier::DropLowest(_) | Modifier::DropHighest(_) | Modifier::DropIf(_) => {
                ModifierKind::Drop
            }
            // A record names Keep lowest's step Keep (RDN Conformance, Section C3.1).
            Modifier::Keep(_) | Modifier::KeepLowest(_) => ModifierKind::Keep,
            Modifier::KeepMiddle(_) => ModifierKind::KeepMiddle,
            Modifier::Count(_) | Modifier::WeightedCount(_) => ModifierKind::Count,
            Modifier::CountSuccesses { .. } => ModifierKind::CountSuccesses,
            Modifier::CountFailures(_) => ModifierKind::CountFailures,
            Modifier::SubtractFailures(_) => ModifierKind::SubtractFailures,
            Modifier::DeductFailures(_) => ModifierKind::DeductFailures,
            Modifier::MarginOfSuccess(_) => ModifierKind::MarginOfSuccess,
            Modifier::MarginBelow(_) => ModifierKind::MarginBelow,
            Modifier::Sort(_) => ModifierKind::Sort,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Expr, Notation};
    use crate::error::ErrorKind;

    /// The product of repeats is checked, never wrapped (Section 10.3).
    #[test]
    fn evaluations_overflow_is_an_error() {
        let n = Notation::new(Expr::Number(1), vec![1 << 32, 1 << 32]);
        assert_eq!(n.evaluations().map_err(|e| e.kind()), Err(ErrorKind::Limit));
        let n = Notation::new(Expr::Number(1), vec![2, 3]);
        assert_eq!(n.evaluations(), Ok(6));
    }
}
