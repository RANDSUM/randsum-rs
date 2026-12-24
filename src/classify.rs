//! The faceted classification of Section 3 and Appendices A to C.

/// A pipeline stage (Section 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Deterministic Value Shaping: rolls no dice, keeps the pool size.
    One,
    /// Pool Dynamics: may roll dice.
    Two,
    /// Total Derivation: changes no die value.
    Three,
}

/// An operational verb (Section 3.4). A macro has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verb {
    /// Constrain die values to bounds.
    Clamp,
    /// Substitute values deterministically.
    Map,
    /// Remove dice.
    Filter,
    /// Reroll matching dice.
    Substitute,
    /// Append new dice.
    Generate,
    /// Fold further rolls into a die.
    Accumulate,
    /// Transform the total arithmetically.
    Scale,
    /// Replace the sum with a count.
    Reinterpret,
}

/// An output channel (Section 3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    /// The pool.
    Pool,
    /// The total.
    Total,
}

/// A derivation status (Section 3.2), or Sort's place as a presentation directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Irreducible behavior.
    Primitive,
    /// De-aliases to the primitive named.
    Alias(ModifierKind),
    /// Dispatches to different primitives at runtime.
    Macro,
    /// Sort: reorders the pool for display; not a modifier.
    Directive,
}

/// Each modifier, alias and macro of RDN, and Sort (Appendix C).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum ModifierKind {
    Cap,
    Replace,
    Reroll,
    RerollOnce,
    Explode,
    Compound,
    Penetrate,
    ExplodeSequence,
    Inflation,
    Reduction,
    WildDie,
    Unique,
    Drop,
    Keep,
    KeepMiddle,
    Count,
    CountSuccesses,
    CountFailures,
    Multiply,
    Plus,
    Minus,
    MarginOfSuccess,
    IntegerDivide,
    Modulo,
    Sort,
    MultiplyTotal,
}

impl ModifierKind {
    /// Every kind, in the order of Appendix C.
    pub const ALL: [ModifierKind; 26] = [
        Self::Cap,
        Self::Replace,
        Self::Reroll,
        Self::RerollOnce,
        Self::Explode,
        Self::Compound,
        Self::Penetrate,
        Self::ExplodeSequence,
        Self::Inflation,
        Self::Reduction,
        Self::WildDie,
        Self::Unique,
        Self::Drop,
        Self::Keep,
        Self::KeepMiddle,
        Self::Count,
        Self::CountSuccesses,
        Self::CountFailures,
        Self::Multiply,
        Self::Plus,
        Self::Minus,
        Self::MarginOfSuccess,
        Self::IntegerDivide,
        Self::Modulo,
        Self::Sort,
        Self::MultiplyTotal,
    ];

    /// The name the specification gives it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cap => "Cap",
            Self::Replace => "Replace",
            Self::Reroll => "Reroll",
            Self::RerollOnce => "Reroll Once",
            Self::Explode => "Explode",
            Self::Compound => "Compound",
            Self::Penetrate => "Penetrate",
            Self::ExplodeSequence => "Explode Sequence",
            Self::Inflation => "Inflation",
            Self::Reduction => "Reduction",
            Self::WildDie => "Wild Die",
            Self::Unique => "Unique",
            Self::Drop => "Drop",
            Self::Keep => "Keep",
            Self::KeepMiddle => "Keep Middle",
            Self::Count => "Count",
            Self::CountSuccesses => "Count Successes",
            Self::CountFailures => "Count Failures",
            Self::Multiply => "Multiply",
            Self::Plus => "Plus",
            Self::Minus => "Minus",
            Self::MarginOfSuccess => "Margin of Success",
            Self::IntegerDivide => "Integer Divide",
            Self::Modulo => "Modulo",
            Self::Sort => "Sort",
            Self::MultiplyTotal => "Multiply Total",
        }
    }

    /// Its derivation status.
    pub fn status(self) -> Status {
        match self {
            Self::RerollOnce => Status::Alias(Self::Reroll),
            Self::Inflation | Self::Reduction => Status::Alias(Self::ExplodeSequence),
            Self::Keep | Self::KeepMiddle => Status::Alias(Self::Drop),
            Self::CountSuccesses | Self::CountFailures => Status::Alias(Self::Count),
            Self::Minus | Self::MarginOfSuccess => Status::Alias(Self::Plus),
            Self::MultiplyTotal => Status::Alias(Self::Multiply),
            Self::WildDie => Status::Macro,
            Self::Sort => Status::Directive,
            _ => Status::Primitive,
        }
    }

    /// Its stage.
    pub fn stage(self) -> Stage {
        match self.priority() {
            0..=39 => Stage::One,
            40..=69 => Stage::Two,
            _ => Stage::Three,
        }
    }

    /// Its verb; `None` for the Wild Die macro and for Sort.
    pub fn verb(self) -> Option<Verb> {
        Some(match self {
            Self::Cap => Verb::Clamp,
            Self::Replace => Verb::Map,
            Self::Reroll | Self::RerollOnce | Self::Unique => Verb::Substitute,
            Self::Explode | Self::ExplodeSequence | Self::Inflation | Self::Reduction => {
                Verb::Generate
            }
            Self::Compound | Self::Penetrate => Verb::Accumulate,
            Self::Drop | Self::Keep | Self::KeepMiddle => Verb::Filter,
            Self::Count | Self::CountSuccesses | Self::CountFailures => Verb::Reinterpret,
            Self::Multiply
            | Self::Plus
            | Self::Minus
            | Self::MarginOfSuccess
            | Self::IntegerDivide
            | Self::Modulo
            | Self::MultiplyTotal => Verb::Scale,
            Self::WildDie | Self::Sort => return None,
        })
    }

    /// Its channel. Sort is the one Stage 3 feature on the Pool channel.
    pub fn channel(self) -> Channel {
        if self.stage() == Stage::Three && self != Self::Sort {
            Channel::Total
        } else {
            Channel::Pool
        }
    }

    /// Its priority label, which places it in its stage and does not order execution.
    pub fn priority(self) -> u8 {
        match self {
            Self::Cap => 10,
            Self::Replace => 30,
            Self::Reroll | Self::RerollOnce => 40,
            Self::Explode => 50,
            Self::Compound => 51,
            Self::Penetrate => 52,
            Self::ExplodeSequence | Self::Inflation | Self::Reduction => 53,
            Self::WildDie => 55,
            Self::Unique => 60,
            Self::Drop | Self::KeepMiddle => 65,
            Self::Keep => 66,
            Self::Count | Self::CountSuccesses | Self::CountFailures => 80,
            Self::Multiply => 85,
            Self::Plus => 90,
            Self::Minus | Self::MarginOfSuccess => 91,
            Self::IntegerDivide => 93,
            Self::Modulo => 94,
            Self::Sort => 95,
            Self::MultiplyTotal => 100,
        }
    }

    /// Whether it is a modifier: everything but Sort.
    pub fn is_modifier(self) -> bool {
        self != Self::Sort
    }

    /// Whether it is arithmetic: a Scale modifier other than Margin of Success (Section 6.9).
    pub fn is_arithmetic(self) -> bool {
        self.verb() == Some(Verb::Scale) && self != Self::MarginOfSuccess
    }
}
