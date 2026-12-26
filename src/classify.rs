//! The faceted classification of Section 3 and Appendices A to C.

/// A pipeline stage (Section 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
pub enum Channel {
    /// The pool.
    Pool,
    /// The total.
    Total,
}

/// A derivation status (Section 3.2), or Sort's place as a presentation directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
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

pub use crate::lexicon::ModifierKind;
use crate::lexicon::RawStatus;

impl ModifierKind {
    /// The name the specification uses.
    pub fn name(self) -> &'static str {
        self.feature().name
    }

    /// Primitive, alias, macro or directive (Section 3.2).
    pub fn status(self) -> Status {
        match self.feature().status {
            RawStatus::Primitive => Status::Primitive,
            RawStatus::Alias(of) => Status::Alias(of),
            RawStatus::Macro => Status::Macro,
            RawStatus::Directive => Status::Directive,
        }
    }

    /// The pipeline stage (Section 3.3).
    pub fn stage(self) -> Stage {
        self.feature().stage
    }

    /// The verb (Section 3.4); `None` for the macro and the directive.
    pub fn verb(self) -> Option<Verb> {
        self.feature().verb
    }

    /// The channel it writes (Section 3.5).
    pub fn channel(self) -> Channel {
        self.feature().channel
    }

    /// The priority label of Appendix A, which places it in its stage.
    pub fn priority(self) -> u8 {
        self.feature().priority
    }

    /// Whether it is a modifier: everything but Sort, which is a presentation directive.
    pub fn is_modifier(self) -> bool {
        self != Self::Sort
    }

    /// Whether it is arithmetic, written as an operator (Section 8.7).
    pub fn is_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Plus
                | Self::Minus
                | Self::Multiply
                | Self::IntegerDivide
                | Self::Modulo
                | Self::MultiplyTotal
        )
    }
}
