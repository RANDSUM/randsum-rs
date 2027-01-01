//! The faceted classification of Appendix B and Appendices A to C.

/// A pipeline stage (Section 8.1).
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

/// An operational verb (Appendix B). A macro has none.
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

/// An output channel (Section 8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Channel {
    /// The pool.
    Pool,
    /// The total.
    Total,
}

/// A derivation status (Appendix B), or Sort's place as a presentation directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Status {
    /// Irreducible behavior.
    Primitive,
    /// De-aliases to the primitive named.
    Alias(ModifierKind),
    /// De-aliases to arithmetic: Margin of Success is Minus (Section 8.9.1).
    Operator(crate::model::BinaryOp),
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

    /// Primitive, alias, macro or directive (Appendix B).
    pub fn status(self) -> Status {
        match self.feature().status {
            RawStatus::Primitive => Status::Primitive,
            RawStatus::Alias(of) => Status::Alias(of),
            RawStatus::Operator(op) => Status::Operator(op),
            RawStatus::Macro => Status::Macro,
            RawStatus::Directive => Status::Directive,
        }
    }

    /// The pipeline stage (Section 8.1).
    pub fn stage(self) -> Stage {
        self.feature().stage
    }

    /// The verb (Appendix B); `None` for the macro and the directive.
    pub fn verb(self) -> Option<Verb> {
        self.feature().verb
    }

    /// The channel it writes (Section 8.1).
    pub fn channel(self) -> Channel {
        self.feature().channel
    }

    /// The section of the specification that defines it.
    pub fn section(self) -> &'static str {
        self.feature().section
    }

    /// Whether it is a modifier: everything but Sort, which is a presentation directive.
    pub fn is_modifier(self) -> bool {
        self != Self::Sort
    }
}
