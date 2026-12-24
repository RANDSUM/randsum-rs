//! A parsed notation: what [`parse`](crate::parse) returns.

use crate::classify::ModifierKind;

/// A whole RDN string: one or more die expressions, then any repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notation {
    /// The die expressions, in written order.
    pub expressions: Vec<DieExpression>,
    /// The repeat counts as written (`x2x3` is `[2, 3]`); empty when not repeated.
    pub repeats: Vec<u64>,
}

impl Notation {
    /// How many times the notation is evaluated: the product of its repeats.
    pub fn evaluations(&self) -> u64 {
        self.repeats.iter().product()
    }
}

/// The sign that joins a die expression to the notation (Section 8.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Added to the notation's total.
    Plus,
    /// Subtracted from it.
    Minus,
}

/// One die core with its modifiers and at most one annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DieExpression {
    /// How it joins the notation; the first die expression is `Plus` unless written with `-`.
    pub sign: Sign,
    /// The dice.
    pub die: Die,
    /// The modifiers, in written order, Foundry spellings rewritten to their RDN forms.
    pub modifiers: Vec<Modifier>,
    /// The annotation's text.
    pub annotation: Option<String>,
}

/// The faces of a Custom Faces die (Section 4.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomFaces {
    /// Every face is an integer.
    Numeric(Vec<i64>),
    /// Otherwise every face is a string.
    Text(Vec<String>),
}

/// A die core (Section 4).
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// `NgS`.
    Geometric {
        /// N.
        quantity: u64,
        /// S.
        sides: u64,
    },
    /// `NDDS`.
    Draw {
        /// N.
        quantity: u64,
        /// S.
        sides: u64,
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
            | Die::Geometric { quantity, .. }
            | Die::Draw { quantity, .. } => *quantity,
        }
    }

    /// The die's sides when its faces run 1 to S (standard, percentile, geometric and draw dice).
    pub fn numbered_sides(&self) -> Option<u64> {
        match self {
            Die::Standard { sides, .. }
            | Die::Geometric { sides, .. }
            | Die::Draw { sides, .. } => Some(*sides),
            Die::Percentile { .. } => Some(100),
            _ => None,
        }
    }
}

/// A comparison operator (Section 5.1).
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
    /// `N`, whose meaning depends on the modifier (Section 5.3).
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

/// A modifier, or Sort, as written (Section 6).
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// `#{...}`.
    Count(Vec<Condition>),
    /// `S{N}` and `S{N,B}`.
    CountSuccesses {
        /// N.
        at_least: u64,
        /// B.
        botch: Option<u64>,
    },
    /// `F{N}`.
    CountFailures(u64),
    /// `ms{N}`.
    MarginOfSuccess(u64),
    /// `sa` and `sd`.
    Sort(SortOrder),
    /// `*N`.
    Multiply(u64),
    /// `**N`.
    MultiplyTotal(u64),
    /// `+N`.
    Plus(u64),
    /// `-N`.
    Minus(u64),
    /// `//N`.
    IntegerDivide(u64),
    /// `%N`.
    Modulo(u64),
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
            Modifier::Unique(_) => ModifierKind::Unique,
            Modifier::DropLowest(_) | Modifier::DropHighest(_) | Modifier::DropIf(_) => {
                ModifierKind::Drop
            }
            Modifier::Keep(_) | Modifier::KeepLowest(_) => ModifierKind::Keep,
            Modifier::KeepMiddle(_) => ModifierKind::KeepMiddle,
            Modifier::Count(_) => ModifierKind::Count,
            Modifier::CountSuccesses { .. } => ModifierKind::CountSuccesses,
            Modifier::CountFailures(_) => ModifierKind::CountFailures,
            Modifier::MarginOfSuccess(_) => ModifierKind::MarginOfSuccess,
            Modifier::Sort(_) => ModifierKind::Sort,
            Modifier::Multiply(_) => ModifierKind::Multiply,
            Modifier::MultiplyTotal(_) => ModifierKind::MultiplyTotal,
            Modifier::Plus(_) => ModifierKind::Plus,
            Modifier::Minus(_) => ModifierKind::Minus,
            Modifier::IntegerDivide(_) => ModifierKind::IntegerDivide,
            Modifier::Modulo(_) => ModifierKind::Modulo,
        }
    }
}
