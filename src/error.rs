use std::fmt;

/// What kind of error a parse or roll signalled (spec Section 10.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The notation matches no die core, modifier, annotation or repeat (Section 4.4).
    Syntax,
    /// The notation parses but breaks a rule of the specification.
    Invalid,
    /// The notation asks for more work than a limit allows (Section 10.3).
    Limit,
    /// Evaluation could not finish: Unique found no unique value, or a value overflowed.
    Evaluation,
    /// The die source failed, such as a replay that ran out of values.
    Source,
}

/// An error: the notation was rejected, or the roll could not finish. No result is returned with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Error {
            kind,
            message: message.into(),
        }
    }
    pub(crate) fn syntax(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Syntax, message)
    }
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }
    pub(crate) fn limit(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Limit, message)
    }
    pub(crate) fn evaluation(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Evaluation, message)
    }
    pub(crate) fn source(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Source, message)
    }

    /// What kind of error this is.
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// A description of the error. It may quote the notation, which is untrusted text (Section 13.3).
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
