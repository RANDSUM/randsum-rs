//! RANDSUM Dice Notation (RDN) 1.0.0 in Rust.
//!
//! Written from the specification at <https://notation.randsum.dev/v/1.0.0/>
//! and checked by its conformance vectors.
//!
//! ```
//! use randsum::random::Replay;
//!
//! let roll = randsum::roll_with("4d6L", &mut Replay::new(vec![3, 5, 2, 6])).unwrap();
//! assert_eq!(roll.total(), Some(14));
//! ```

mod classify;
mod describe;
mod display;
mod error;
mod eval;
mod lexicon;
mod model;
mod parse;
pub mod random;

pub use classify::{Channel, ModifierKind, Stage, Status, Verb};
pub use error::{Error, ErrorKind};
pub use eval::{Evaluation, ExpressionRoll, Fraction, Limits, Node, NodeKind, Roll, Step, Value};
pub use model::{
    BinaryOp, Condition, CustomFaces, Depth, Die, DieExpression, Expr, Function, Modifier,
    Notation, Op, PoolGroup, Replacement, SortOrder,
};

use random::{DieSource, SystemRandom};

/// The spec version, as a literal for `concat!`. `scripts/sync-spec.sh` reads it here;
/// `tests/versions.rs` holds the docs and `spec/SOURCE` to it.
macro_rules! spec_version {
    () => {
        "1.0.0"
    };
}

/// The version of the specification this crate implements.
pub const SPEC_VERSION: &str = spec_version!();

/// This crate's conformance claim (RDN Conformance Sections C2 and C3).
pub const CONFORMANCE: &str = concat!(
    "RDN ",
    spec_version!(),
    " Level 4 (Full) conformant, with Records, Descriptions, Seeded, Foundry spellings,",
    " Roll20 spellings, d20 spellings and rpg-dice-roller spellings"
);

/// Parses and validates `notation` without rolling it.
///
/// # Errors
/// When the notation is not valid RDN ([`SPEC_VERSION`]) or passes the default [`Limits`].
pub fn parse(notation: &str) -> Result<Notation, Error> {
    parse_with(notation, Limits::default())
}

/// Parses `notation` against `limits`.
///
/// # Errors
/// As [`parse`].
pub fn parse_with(notation: &str, limits: Limits) -> Result<Notation, Error> {
    parse::parse(notation, limits)
}

/// Parses notation carried as UTF-8 octets. Ill-formed UTF-8 is rejected, never repaired (Section 4.1).
///
/// # Errors
/// As [`parse`], and on ill-formed UTF-8.
pub fn parse_bytes(notation: &[u8]) -> Result<Notation, Error> {
    let text = std::str::from_utf8(notation)
        .map_err(|e| Error::syntax(format!("ill-formed UTF-8: {e}")))?;
    // A byte order mark belongs to the octet stream, not the notation (Section 12).
    parse(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// Rolls `notation` with [`SystemRandom`].
///
/// # Errors
/// As [`parse`], and when evaluation cannot finish (Section 10.4).
pub fn roll(notation: &str) -> Result<Roll, Error> {
    roll_with(notation, &mut SystemRandom::new())
}

/// Rolls `notation`, drawing die values from `source`.
///
/// # Errors
/// As [`roll`], and when `source` fails.
pub fn roll_with(notation: &str, source: &mut dyn DieSource) -> Result<Roll, Error> {
    let limits = Limits::default();
    let parsed = parse_with(notation, limits)?;
    parsed.roll_with(source, limits)
}

impl Notation {
    /// Rolls this notation, drawing die values from `source`.
    ///
    /// # Errors
    /// When evaluation cannot finish (Section 10.4), or `source` fails.
    pub fn roll_with(&self, source: &mut dyn DieSource, limits: Limits) -> Result<Roll, Error> {
        eval::evaluate(self, source, limits)
    }
}
