//! Parsing and validation (Sections 4 to 10, Appendix A).
//!
//! Notation is an arithmetic expression (Section 5.3) read by recursive descent.
//! Die cores and modifiers are matched against the specification's lexicon
//! (`src/lexicon.rs`, generated): at each position the longest whole token wins
//! and is committed, the first listed winning a tie (Section 4.4, P3, P10).
//! Alternative spellings are rewritten to their RDN modifiers as they are read
//! (Section 9), and every rule the grammar cannot carry is checked once a die
//! expression is complete (P8).

use crate::error::Error;
use crate::eval::Limits;
use crate::lexicon::{Operand, Rule, TOKENS, Token, TokenKind};
use crate::model::{
    BinaryOp, Condition, CustomFaces, Depth, Die, DieExpression, Expr, Function, Modifier,
    Notation, Op, PoolGroup, Replacement, SortOrder,
};

/// The longest notation accepted, in characters (Section 13.1).
pub const MAX_LENGTH: usize = 1000;

/// The most evaluations a repeated notation may ask for (Section 10.3).
pub const MAX_EVALUATIONS: u64 = 100_000;

/// How deeply parentheses and pool groups may nest (Section 13.1).
pub const MAX_DEPTH: usize = 64;

/// The standard die set of Inflation and Reduction (Sections 8.7.7, 8.7.8).
pub(crate) const STANDARD_SIZES: [u64; 7] = [4, 6, 8, 10, 12, 20, 100];

/// The whitespace of Section 4.3, and nothing else.
fn is_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// A character Section 4.1 allows in annotation or face text: the Unicode
/// Assignables of RFC 9839 less tab, line feed, carriage return, U+2028 and U+2029.
pub(crate) fn is_text_char(c: char) -> bool {
    let n = u32::from(c);
    match n {
        0x20..=0x7E | 0xA0..=0x2027 | 0x202A..=0xD7FF | 0xE000..=0xFDCF | 0xFDF0..=0xFFFD => true,
        0x1_0000..=0x10_FFFF => n & 0xFFFE != 0xFFFE,
        _ => false,
    }
}

pub(crate) fn parse(notation: &str, limits: Limits) -> Result<Notation, Error> {
    let trimmed = notation.trim_matches(is_whitespace);
    if trimmed.chars().count() > MAX_LENGTH {
        return Err(Error::limit(format!(
            "notation longer than {MAX_LENGTH} characters"
        )));
    }
    if trimmed.is_empty() {
        return Err(Error::syntax("empty notation"));
    }
    let mut parser = Parser {
        chars: trimmed.chars().collect(),
        pos: 0,
        limits,
        depth: 0,
        dice: 0,
        number_annotations: Vec::new(),
        exact: false,
    };
    let mut parsed = parser.notation()?;
    parser.place_number_annotations(parsed.expression_mut())?;
    check_notation(&parsed, limits)?;
    Ok(parsed)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    limits: Limits,
    /// Open parentheses and pool groups.
    depth: usize,
    /// Die expressions read so far.
    dice: usize,
    /// An annotation after a number names the die expression before it (5.6):
    /// that die expression's index, and the text.
    number_annotations: Vec<(usize, String)>,
    /// Whether `/` divides here: within `floor`, `ceil` or `round` (Section 5.4).
    exact: bool,
}

/// One lexicon token matched at a position.
#[derive(Clone, Copy)]
struct Match {
    token: &'static Token,
    /// The literal as written, lowercased.
    literal: &'static str,
    /// Where the operand starts and ends.
    operand: (usize, usize),
}

/// What an alternative spelling leaves to be settled once the die expression is complete.
#[derive(Default)]
struct Pending {
    /// `min` and `max` collected into one Cap, and where it goes.
    clamp: Option<(usize, Vec<Condition>)>,
    /// A `cs` spelling's Count index and condition, for a `df` to pair with.
    success_count: Option<(usize, Condition)>,
    /// A `df` spelling's Deduct Failures index and condition.
    deduct: Option<(usize, Condition)>,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// Whether the input at `at` continues with `word`, ASCII letters in either case.
    fn at_word(&self, at: usize, word: &str) -> bool {
        word.chars().enumerate().all(|(i, w)| {
            self.chars
                .get(at + i)
                .is_some_and(|c| c.eq_ignore_ascii_case(&w))
        })
    }

    fn at(&self, word: &str) -> bool {
        self.at_word(self.pos, word)
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.at(word) {
            self.pos += word.chars().count();
            true
        } else {
            false
        }
    }

    fn here(&self) -> String {
        let rest: String = self.chars[self.pos..].iter().take(12).collect();
        if rest.is_empty() {
            "the end".to_owned()
        } else {
            format!("`{}`", rest.escape_debug())
        }
    }

    fn unexpected(&self) -> Error {
        match self.peek() {
            Some(c) if is_whitespace(c) => {
                Error::syntax(format!("whitespace between tokens at {}", self.here()))
            }
            None => Error::syntax("the notation ends where more was expected"),
            _ => Error::syntax(format!("unexpected {}", self.here())),
        }
    }

    /// `ows`: whitespace where Section 4.3 allows it.
    fn ows(&mut self) {
        while self.peek().is_some_and(is_whitespace) {
            self.pos += 1;
        }
    }

    fn at_digit(&self) -> bool {
        self.peek().is_some_and(|c| c.is_ascii_digit())
    }

    /// `1*DIGIT`, leading zeros allowed.
    fn digits(&mut self) -> Result<u64, Error> {
        let start = self.pos;
        while self.at_digit() {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(Error::syntax(format!(
                "expected a number at {}",
                self.here()
            )));
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        // Every operand is an integer the roller can represent exactly (Section 10.3).
        text.parse::<u64>()
            .ok()
            .filter(|&n| i64::try_from(n).is_ok())
            .ok_or_else(|| {
                Error::invalid(format!(
                    "the operand {text} is too large to represent exactly"
                ))
            })
    }

    // ---- Lexicon matching ------------------------------------------------

    /// Length of `[0-9]+` at `at`.
    fn len_digits(&self, at: usize) -> usize {
        self.chars[at.min(self.chars.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    }

    /// Length of `[1-9][0-9]*` at `at`, if there.
    fn len_positive(&self, at: usize) -> Option<usize> {
        match self.chars.get(at) {
            Some('1'..='9') => Some(self.len_digits(at)),
            _ => None,
        }
    }

    /// Length of a comparison operator at `at`; `with_eq` admits `=`.
    fn len_op(&self, at: usize, with_eq: bool) -> usize {
        if self.at_word(at, ">=") || self.at_word(at, "<=") {
            2
        } else {
            usize::from(
                matches!(self.chars.get(at), Some('>' | '<'))
                    || (with_eq && self.chars.get(at) == Some(&'=')),
            )
        }
    }

    /// Length of `[op] 1*DIGIT` at `at`, if there.
    fn len_condition(&self, at: usize) -> Option<usize> {
        let op = self.len_op(at, true);
        let n = self.len_digits(at + op);
        (n > 0).then_some(op + n)
    }

    /// Length of `"{" item *("," item) "}"` at `at`, if there.
    fn len_block(&self, at: usize, item: &dyn Fn(usize) -> Option<usize>) -> Option<usize> {
        if self.chars.get(at) != Some(&'{') {
            return None;
        }
        let mut i = at + 1;
        loop {
            i += item(i)?;
            match self.chars.get(i) {
                Some(',') => i += 1,
                Some('}') => return Some(i + 1 - at),
                _ => return None,
            }
        }
    }

    /// The length of `operand` at `at`; `None` when it is required and absent.
    #[allow(clippy::too_many_lines)]
    fn operand_len(&self, operand: Operand, at: usize) -> Option<usize> {
        let digits = |i| {
            let n = self.len_digits(i);
            (n > 0).then_some(n)
        };
        let condition_block = |i| self.len_block(i, &|j| self.len_condition(j));
        let optional = |r: Option<usize>| Some(r.unwrap_or(0));
        match operand {
            Operand::None => Some(0),
            Operand::NonNegInteger => digits(at),
            Operand::NonNegIntegerOpt => Some(self.len_digits(at)),
            Operand::PositiveInteger => self.len_positive(at),
            Operand::PositiveIntegerOpt => optional(self.len_positive(at)),
            Operand::ConditionBlock => condition_block(at),
            Operand::ConditionBlockOpt => optional(condition_block(at)),
            Operand::ConditionBlockPositiveIntegerOpt => {
                let b = condition_block(at)?;
                Some(b + self.len_positive(at + b).unwrap_or(0))
            }
            Operand::PositiveIntegerConditionBlockOpt => {
                let n = self.len_positive(at)?;
                Some(n + condition_block(at + n).unwrap_or(0))
            }
            Operand::ReplaceBlock => self.len_block(at, &|j| {
                let op = self.len_op(j, false);
                let from = digits(j + op)?;
                if self.chars.get(j + op + from) != Some(&'=') {
                    return None;
                }
                Some(op + from + 1 + digits(j + op + from + 1)?)
            }),
            Operand::SidesBlock => self.len_block(at, &|j| self.len_positive(j)),
            Operand::UniqueBlockOpt => optional(self.len_block(at, &digits)),
            Operand::SuccessesBlock => {
                if self.chars.get(at) != Some(&'{') {
                    return None;
                }
                let a = digits(at + 1)?;
                let mut i = at + 1 + a;
                if self.chars.get(i) == Some(&',') {
                    i += 1 + digits(i + 1)?;
                }
                (self.chars.get(i) == Some(&'}')).then_some(i + 1 - at)
            }
            Operand::IntegerBlock => {
                if self.chars.get(at) != Some(&'{') {
                    return None;
                }
                let n = digits(at + 1)?;
                (self.chars.get(at + 1 + n) == Some(&'}')).then_some(n + 2)
            }
            Operand::MarginBelowBlock => {
                if self.chars.get(at) != Some(&'{') {
                    return None;
                }
                let op = if self.at_word(at + 1, "<=") {
                    2
                } else if self.chars.get(at + 1) == Some(&'<') {
                    1
                } else {
                    return None;
                };
                let n = digits(at + 1 + op)?;
                (self.chars.get(at + 1 + op + n) == Some(&'}')).then_some(op + n + 2)
            }
            Operand::BareCondition => self.len_condition(at),
            Operand::BareConditionOpt => optional(self.len_condition(at)),
            Operand::Comparison => {
                let op = self.len_op(at, true);
                if op == 0 {
                    return None;
                }
                Some(op + digits(at + op)?)
            }
            Operand::LimitCondition => {
                let n = self.len_positive(at)?;
                let op = self.len_op(at + n, true);
                if op == 0 {
                    return None;
                }
                Some(n + op + digits(at + n + op)?)
            }
            Operand::FaceBlock => {
                // The braces and what lies between them; faces() checks the text.
                if self.chars.get(at) != Some(&'{') {
                    return None;
                }
                let close = self.chars[at..].iter().position(|&c| c == '}')?;
                Some(close + 1)
            }
            Operand::FateVariantOpt => Some(if self.at_word(at, ".1") || self.at_word(at, ".2") {
                2
            } else {
                0
            }),
            Operand::WeightedConditionBlock => self.len_block(at, &|j| {
                let c = self.len_condition(j)?;
                if self.chars.get(j + c) == Some(&'*') {
                    Some(c + 1 + self.len_positive(j + c + 1)?)
                } else {
                    Some(c)
                }
            }),
            // A function reads its own argument (Section 5.4).
            Operand::OpenParen => (self.chars.get(at) == Some(&'(')).then_some(1),
            Operand::AnnotationText => None,
        }
    }

    /// Whether only repeats (`x` and a positive integer) follow `at` to the end.
    fn only_repeats_from(&self, mut at: usize) -> bool {
        while at < self.chars.len() {
            if !self.at_word(at, "x") {
                return false;
            }
            let Some(n) = self.len_positive(at + 1) else {
                return false;
            };
            at += 1 + n;
        }
        true
    }

    /// The longest lexicon token of `kinds` at the current position (Section 4.4).
    fn longest(&self, kinds: &[TokenKind], after: Option<Rule>) -> Option<Match> {
        let mut best: Option<(usize, Match)> = None;
        for token in &TOKENS {
            if !kinds.contains(&token.kind) {
                continue;
            }
            if !token.after.is_empty() && !after.is_some_and(|r| token.after.contains(&r)) {
                continue;
            }
            for &literal in token.literals {
                if !self.at(literal) {
                    continue;
                }
                let start = self.pos + literal.chars().count();
                if token.not_before.iter().any(|w| self.at_word(start, w)) {
                    continue;
                }
                let Some(len) = self.operand_len(token.operand, start) else {
                    continue;
                };
                let end = start + len;
                if token.trailing && !self.only_repeats_from(end) {
                    continue;
                }
                if best.as_ref().is_none_or(|(b, _)| end > *b) {
                    best = Some((
                        end,
                        Match {
                            token,
                            literal,
                            operand: (start, end),
                        },
                    ));
                }
            }
        }
        best.map(|(_, m)| m)
    }

    /// Takes a match: checks P3's committed forms and moves past it.
    fn commit(&mut self, m: Match) -> Result<(), Error> {
        let (start, end) = m.operand;
        if start == end && m.token.reject_before.iter().any(|w| self.at_word(start, w)) {
            return Err(Error::invalid(format!(
                "`{}` before `{}` reads two ways (Section 4.4)",
                m.literal,
                m.token.reject_before.join("`, `")
            )));
        }
        self.pos = start;
        Ok(())
    }

    /// Parses the operand of a committed match with `f`, which sees only the operand's
    /// text, so it reads exactly what the lexicon matched.
    fn operand<T>(
        &mut self,
        m: Match,
        f: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let rest = self.chars.split_off(m.operand.1);
        let value = f(self);
        let consumed = self.pos == self.chars.len();
        self.chars.extend(rest);
        let value = value?;
        if !consumed {
            return Err(self.unexpected());
        }
        Ok(value)
    }

    // ---- Expressions (Section 5.3) ----------------------------------------

    fn notation(&mut self) -> Result<Notation, Error> {
        let expression = self.expression()?;
        let mut repeats = Vec::new();
        if self.only_repeats_from(self.pos) {
            while self.eat("x") {
                repeats.push(self.digits()?);
            }
        }
        if self.pos != self.chars.len() {
            return Err(self.unexpected());
        }
        Ok(Notation::new(expression, repeats))
    }

    /// `expression`: a sum (Section 5.3).
    fn expression(&mut self) -> Result<Expr, Error> {
        self.sum()
    }

    /// `sum = [sign] term *(add-op term)`.
    fn sum(&mut self) -> Result<Expr, Error> {
        let negate = if self.eat("-") {
            self.ows();
            true
        } else {
            if self.eat("+") {
                self.ows();
            }
            false
        };
        let first = self.factor()?;
        let first = if negate {
            Expr::Negate(Box::new(first))
        } else {
            first
        };
        let term = self.more_factors(first)?;
        self.more_terms(term)
    }

    fn more_terms(&mut self, mut left: Expr) -> Result<Expr, Error> {
        loop {
            let save = self.pos;
            self.ows();
            let op = match self.peek() {
                Some('+') => BinaryOp::Add,
                Some('-') => BinaryOp::Subtract,
                _ => {
                    self.pos = save;
                    return Ok(left);
                }
            };
            self.pos += 1;
            self.ows();
            let first = self.factor()?;
            let right = self.more_factors(first)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
    }

    fn more_factors(&mut self, mut left: Expr) -> Result<Expr, Error> {
        loop {
            let save = self.pos;
            self.ows();
            let op = if self.at("**") {
                return Err(Error::syntax(
                    "`**` is not RDN: write `*` to multiply (Sections 4.5 and 5.3)",
                ));
            } else if self.eat("*") {
                BinaryOp::Multiply
            } else if self.eat("//") {
                BinaryOp::Divide
            } else if self.eat("%") {
                BinaryOp::Remainder
            } else if self.peek() == Some('/') {
                if !self.exact {
                    return Err(Error::syntax(
                        "`/` divides only within `floor`, `ceil` or `round`: write `//` for integer division (Section 5.3)",
                    ));
                }
                self.pos += 1;
                BinaryOp::ExactDivide
            } else {
                self.pos = save;
                return Ok(left);
            };
            self.ows();
            let right = self.factor()?;
            if matches!(
                op,
                BinaryOp::Divide | BinaryOp::Remainder | BinaryOp::ExactDivide
            ) && matches!(right, Expr::Number(0))
            {
                return Err(Error::invalid(
                    "a divisor written as 0 (Sections 5.3 and 5.4)",
                ));
            }
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
    }

    /// `factor`: a die expression, a number, a parenthesized expression or a pool group.
    fn factor(&mut self) -> Result<Expr, Error> {
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                self.enter()?;
                self.ows();
                if self.peek() == Some(')') {
                    return Err(Error::syntax("empty parentheses (Section 5.3)"));
                }
                let inner = self.expression()?;
                self.ows();
                if !self.eat(")") {
                    return Err(match self.peek() {
                        None => Error::syntax("an unclosed parenthesis (Section 5.3)"),
                        _ => self.unexpected(),
                    });
                }
                self.depth -= 1;
                Ok(Expr::Paren(Box::new(inner)))
            }
            Some('{') => {
                let exact = std::mem::replace(&mut self.exact, false);
                let group = self.pool_group();
                self.exact = exact;
                group
            }
            Some(c) if c.is_ascii_alphabetic() && self.name_call().is_some() => self.function(),
            Some('+' | '-' | '*' | '/' | '%') => Err(Error::syntax(format!(
                "two operators together at {} (Section 5.3)",
                self.here()
            ))),
            None => Err(Error::syntax(
                "the notation ends where an operand was expected",
            )),
            _ => {
                if let Some(die) = self.die_core()? {
                    return Ok(Expr::Dice(self.die_expression(die)?));
                }
                if self.at_digit() {
                    let n = self.digits()?;
                    if self.peek() == Some('[') {
                        self.pos += 1;
                        let text = self.annotation()?;
                        if self.dice == 0 {
                            return Err(Error::invalid(
                                "an annotation after a number names the die expression before it, and there is none",
                            ));
                        }
                        self.number_annotations.push((self.dice - 1, text));
                    }
                    return Ok(Expr::Number(n));
                }
                Err(self.unexpected())
            }
        }
    }

    /// The length of a name of ASCII letters directly followed by `(` here, if there.
    fn name_call(&self) -> Option<usize> {
        let n = self.chars[self.pos..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
        (n > 0 && self.chars.get(self.pos + n) == Some(&'(')).then_some(n)
    }

    /// A function (Section 5.4), or a reserved name followed by `(` (Section 4.5).
    fn function(&mut self) -> Result<Expr, Error> {
        let Some(m) = self.longest(&[TokenKind::Function], None) else {
            let name: String = self.chars[self.pos..self.pos + self.name_call().unwrap_or(0)]
                .iter()
                .collect();
            return Err(Error::syntax(format!(
                "`{name}(` is reserved: RDN's functions are floor, ceil, round and abs (Section 4.5)"
            )));
        };
        let function = match m.literal {
            "floor" => Function::Floor,
            "ceil" => Function::Ceil,
            "round" => Function::Round,
            _ => Function::Abs,
        };
        // The literal and its `(`.
        self.pos = m.operand.1;
        self.enter()?;
        self.ows();
        if self.peek() == Some(')') {
            return Err(Error::syntax(
                "a function without an argument (Section 5.4)",
            ));
        }
        let exact = std::mem::replace(&mut self.exact, function.rounds());
        let argument = self.expression();
        self.exact = exact;
        let argument = argument?;
        self.ows();
        if !self.eat(")") {
            return Err(match self.peek() {
                None => Error::syntax("an unclosed function (Section 5.4)"),
                _ => self.unexpected(),
            });
        }
        self.depth -= 1;
        Ok(Expr::Function {
            function,
            argument: Box::new(argument),
        })
    }

    fn enter(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Error::limit(format!(
                "parentheses and pool groups nested more than {MAX_DEPTH} deep"
            )));
        }
        Ok(())
    }

    /// `pool-group` (Section 5.5).
    fn pool_group(&mut self) -> Result<Expr, Error> {
        self.pos += 1;
        self.enter()?;
        self.ows();
        if self.peek() == Some('}') {
            return Err(Error::syntax("an empty pool group (Section 5.5)"));
        }
        let mut members = vec![self.expression()?];
        loop {
            self.ows();
            if self.eat(",") {
                self.ows();
                members.push(self.expression()?);
            } else if self.eat("}") {
                break;
            } else if self.peek().is_none() {
                return Err(Error::syntax("a pool group without its closing `}`"));
            } else {
                return Err(self.unexpected());
            }
        }
        self.depth -= 1;
        let mut modifiers = Vec::new();
        loop {
            if self.only_repeats_from(self.pos) {
                break;
            }
            let Some(m) = self.longest(
                &[
                    TokenKind::Modifier,
                    TokenKind::Alternative,
                    TokenKind::Directive,
                ],
                None,
            ) else {
                break;
            };
            let allowed = matches!(
                m.token.rule,
                Rule::ModKeep
                    | Rule::ModKeepLowest
                    | Rule::ModDropLowest
                    | Rule::ModDropHighest
                    | Rule::AltDrop
                    | Rule::ModCount
                    | Rule::AltTarget
            ) || (m.token.rule == Rule::AltCount && m.operand.0 < m.operand.1);
            if !allowed {
                return Err(Error::invalid(format!(
                    "a pool group takes only Keep, Drop and Count, not {} (Section 5.5)",
                    m.token.feature
                )));
            }
            let counts = matches!(
                m.token.rule,
                Rule::ModCount | Rule::AltCount | Rule::AltTarget
            );
            if members.len() == 1 && !counts {
                return Err(Error::invalid(
                    "a pool group of one member takes no Keep or Drop (Section 5.5)",
                ));
            }
            if modifiers
                .iter()
                .any(|x: &Modifier| x.kind() == crate::ModifierKind::Count)
            {
                return Err(Error::invalid(
                    "nothing may follow a pool group's Count (Section 5.5)",
                ));
            }
            self.no_weight_after(m)?;
            self.commit(m)?;
            let modifier = match m.token.rule {
                Rule::ModCount => self.operand(m, Self::count_block)?,
                Rule::AltCount => Modifier::Count(vec![self.operand(m, Self::condition)?]),
                Rule::AltTarget => Modifier::Count(vec![self.target(m)?]),
                _ => self
                    .modifier_from(
                        m,
                        &Die::Standard {
                            quantity: 1,
                            sides: 1,
                        },
                        &mut Pending::default(),
                        &[],
                    )?
                    .ok_or_else(|| Error::invalid("unexpected pool group modifier"))?,
            };
            modifiers.push(modifier);
        }
        let group = PoolGroup { members, modifiers };
        check_group(&group)?;
        Ok(Expr::Group(group))
    }

    // ---- Die expressions (Sections 6 to 6) --------------------------------

    /// A die core here (P4), or `None` when the input is not one.
    fn die_core(&mut self) -> Result<Option<Die>, Error> {
        let start = self.pos;
        let quantity_len = self.len_digits(start);
        self.pos = start + quantity_len;
        let Some(m) = self.longest(&[TokenKind::Die], None) else {
            self.pos = start;
            return Ok(None);
        };
        let quantity = if quantity_len == 0 {
            1
        } else {
            if self.chars[start] == '0' {
                return Err(Error::invalid(
                    "a quantity must be a positive integer without a leading zero (Section 5.1)",
                ));
            }
            let save = self.pos;
            self.pos = start;
            let q = self.digits()?;
            self.pos = save;
            q
        };
        if quantity > self.limits.quantity {
            return Err(Error::limit(format!(
                "a quantity above {}",
                self.limits.quantity
            )));
        }
        self.commit(m)?;
        let die = match m.token.rule {
            Rule::StandardDie => Die::Standard {
                quantity,
                sides: self.sides()?,
            },
            Rule::CustomFacesDie => {
                self.pos += 1;
                Die::Custom {
                    quantity,
                    faces: self.faces()?,
                }
            }
            Rule::DrawDie => Die::Draw {
                quantity,
                sides: self.sides()?,
            },
            Rule::PercentileDie => Die::Percentile { quantity },
            Rule::FateDie => {
                let extent = if self.eat(".2") {
                    2
                } else {
                    self.eat(".1");
                    1
                };
                Die::Fate { quantity, extent }
            }
            Rule::ZeroBiasDie => Die::ZeroBias {
                quantity,
                sides: self.sides()?,
            },
            Rule::CoinDie => Die::Coin { quantity },
            other => unreachable!("{other:?} is not a die core"),
        };
        self.dice += 1;
        Ok(Some(die))
    }

    fn sides(&mut self) -> Result<u64, Error> {
        let sides = self.digits()?;
        if sides > self.limits.sides {
            return Err(Error::limit(format!(
                "a die with more than {} sides",
                self.limits.sides
            )));
        }
        Ok(sides)
    }

    /// The faces of `d{...}`, after the `{` (Sections 6.2, 4.1, 4.3).
    fn faces(&mut self) -> Result<CustomFaces, Error> {
        let mut faces = Vec::new();
        let mut current = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(Error::syntax("a face list without its closing `}`"));
            };
            self.pos += 1;
            match c {
                ',' | '}' => {
                    let face = current.trim_matches(' ');
                    if face.is_empty() {
                        return Err(Error::invalid("every face must be non-empty"));
                    }
                    faces.push(face.to_owned());
                    current.clear();
                    if c == '}' {
                        break;
                    }
                }
                c if is_text_char(c) => current.push(c),
                c => {
                    return Err(Error::invalid(format!(
                        "the character U+{:04X} is not allowed in a face",
                        u32::from(c)
                    )));
                }
            }
        }
        let numeric: Option<Vec<i64>> = faces.iter().map(|f| integer_face(f)).collect();
        Ok(match numeric {
            Some(values) => CustomFaces::Numeric(values),
            None => CustomFaces::Text(faces),
        })
    }

    /// The modifiers and annotation after a die core.
    fn die_expression(&mut self, die: Die) -> Result<DieExpression, Error> {
        let rule = match die {
            Die::Coin { .. } => Rule::CoinDie,
            _ => Rule::StandardDie,
        };
        let mut expression = DieExpression {
            die,
            modifiers: Vec::new(),
            annotation: None,
        };
        let mut pending = Pending::default();
        // Whether the last token was an explosion that ends without braces (9).
        let mut braceless_explosion = false;
        loop {
            if self.peek() == Some('[') {
                self.pos += 1;
                let text = self.annotation()?;
                if expression.annotation.is_some() {
                    return Err(Error::invalid(
                        "a die expression takes at most one annotation",
                    ));
                }
                expression.annotation = Some(text);
                continue;
            }
            if self.only_repeats_from(self.pos) {
                break;
            }
            let Some(m) = self.longest(
                &[
                    TokenKind::Modifier,
                    TokenKind::Alternative,
                    TokenKind::Directive,
                ],
                Some(rule),
            ) else {
                if self.at("c") && rule != Rule::CoinDie && !self.at("c{") {
                    return Err(Error::invalid(
                        "a call (`c`) is only for coins (Section 6.7)",
                    ));
                }
                break;
            };
            if matches!(m.token.rule, Rule::AltX | Rule::AltXLimit) && self.misplaced_repeat(m) {
                return Err(Error::invalid(
                    "a repeat comes after the annotation (Section 5.7)",
                ));
            }
            if m.token.rule == Rule::AltTarget && braceless_explosion {
                return Err(Error::invalid(
                    "a condition straight after an explosion without braces could be either's: \
                     put the explosion's in braces, or write #{...} for a Count (Section 9)",
                ));
            }
            self.no_weight_after(m)?;
            braceless_explosion = EXPLOSIONS.contains(&m.token.feature)
                && m.operand.1 > 0
                && self.chars.get(m.operand.1 - 1) != Some(&'}');
            self.commit(m)?;
            if let Some(modifier) =
                self.modifier_from(m, &expression.die, &mut pending, &expression.modifiers)?
            {
                expression.modifiers.push(modifier);
            }
        }
        Self::settle(&mut expression, pending)?;
        check_expression(&expression)?;
        // A flag written twice is the same flag, run once where first written (8.3).
        let mut seen: Vec<Modifier> = Vec::new();
        expression.modifiers.retain(|m| {
            if is_flag(m) && seen.contains(m) {
                return false;
            }
            seen.push(m.clone());
            true
        });
        Ok(expression)
    }

    /// Whether an `x` and digits is followed only by an annotation, then the end or
    /// repeats: a misplaced repeat (Section 5.7, P9).
    fn misplaced_repeat(&self, m: Match) -> bool {
        let (start, end) = m.operand;
        if start == end || !self.chars[start..end].iter().all(char::is_ascii_digit) {
            return false;
        }
        if self.chars.get(end) != Some(&'[') {
            return false;
        }
        let Some(close) = self.chars[end..].iter().position(|&c| c == ']') else {
            return false;
        };
        self.only_repeats_from(end + close + 1)
    }

    fn annotation(&mut self) -> Result<String, Error> {
        let mut text = String::new();
        loop {
            match self.peek() {
                None => return Err(Error::syntax("an annotation without its closing `]`")),
                Some(']') => {
                    self.pos += 1;
                    break;
                }
                Some(c) if is_text_char(c) => {
                    text.push(c);
                    self.pos += 1;
                }
                Some(c) => {
                    return Err(Error::invalid(format!(
                        "the character U+{:04X} is not allowed in an annotation",
                        u32::from(c)
                    )));
                }
            }
        }
        if text.is_empty() {
            return Err(Error::syntax("an empty annotation"));
        }
        Ok(text)
    }

    /// Gives each number's annotation to the die expression before it (Section 5.6).
    fn place_number_annotations(&mut self, e: &mut Expr) -> Result<(), Error> {
        let mut annotations = std::mem::take(&mut self.number_annotations);
        let mut index = 0;
        walk_dice(e, &mut |d| {
            for (i, text) in &mut annotations {
                if *i == index {
                    if d.annotation.is_some() {
                        return Err(Error::invalid(
                            "a die expression takes at most one annotation",
                        ));
                    }
                    d.annotation = Some(std::mem::take(text));
                }
            }
            index += 1;
            Ok(())
        })
    }

    /// `{` condition-list `}`.
    fn condition_block(&mut self) -> Result<Vec<Condition>, Error> {
        if !self.eat("{") {
            return Err(self.unexpected());
        }
        let mut conditions = vec![self.condition()?];
        while self.eat(",") {
            conditions.push(self.condition()?);
        }
        if !self.eat("}") {
            return Err(self.unexpected());
        }
        Ok(conditions)
    }

    /// `cs>=7*2` and `4d6>=4*2` write a weight outside Count's braces, which no
    /// spelling takes (Section 8.8.1); after any other spelling `*` multiplies.
    fn no_weight_after(&self, m: Match) -> Result<(), Error> {
        let (start, end) = m.operand;
        let counted = matches!(m.token.rule, Rule::AltCount | Rule::AltTarget);
        if counted
            && (start < end || m.token.rule == Rule::AltTarget)
            && self.chars.get(end) == Some(&'*')
        {
            return Err(Error::invalid(
                "a weight is written only inside Count's braces, as `#{...*W}` (Section 8.8.1)",
            ));
        }
        Ok(())
    }

    /// Count's `#{...}`, whose conditions may carry weights (Section 8.8.1).
    fn count_block(&mut self) -> Result<Modifier, Error> {
        if !self.eat("{") {
            return Err(self.unexpected());
        }
        let mut weighted = Vec::new();
        loop {
            let c = self.condition()?;
            let w = if self.eat("*") { self.digits()? } else { 1 };
            if w == 0 {
                return Err(Error::invalid("a weight of 0 (Section 8.8.1)"));
            }
            weighted.push((c, w));
            if !self.eat(",") {
                break;
            }
        }
        if !self.eat("}") {
            return Err(self.unexpected());
        }
        // A weight of 1 counts as no weight.
        Ok(if weighted.iter().all(|&(_, w)| w == 1) {
            Modifier::Count(weighted.into_iter().map(|(c, _)| c).collect())
        } else {
            Modifier::WeightedCount(weighted)
        })
    }

    fn op(&mut self) -> Op {
        if self.eat(">=") {
            Op::Ge
        } else if self.eat("<=") {
            Op::Le
        } else if self.eat(">") {
            Op::Gt
        } else if self.eat("<") {
            Op::Lt
        } else if self.eat("=") {
            Op::Eq
        } else {
            Op::Bare
        }
    }

    /// An `alt-target`'s condition: its literal is the operator (Section 9).
    fn target(&mut self, m: Match) -> Result<Condition, Error> {
        let op = match m.literal {
            ">=" => Op::Ge,
            "<=" => Op::Le,
            ">" => Op::Gt,
            "<" => Op::Lt,
            _ => Op::Eq,
        };
        Ok(Condition {
            op,
            value: self.operand(m, Self::digits)?,
        })
    }

    fn condition(&mut self) -> Result<Condition, Error> {
        let op = self.op();
        Ok(Condition {
            op,
            value: self.digits()?,
        })
    }

    /// An optional `bare-condition`.
    fn bare_condition(&mut self) -> Result<Option<Condition>, Error> {
        if self.at_digit() || matches!(self.peek(), Some('<' | '>' | '=')) {
            Ok(Some(self.condition()?))
        } else {
            Ok(None)
        }
    }

    /// An optional count, `default` when absent.
    fn count(&mut self, default: u64) -> Result<u64, Error> {
        if self.at_digit() {
            self.digits()
        } else {
            Ok(default)
        }
    }

    fn depth(&mut self) -> Result<Depth, Error> {
        if self.peek() == Some('{') {
            Ok(Depth::Conditions(self.condition_block()?))
        } else if self.at_digit() {
            Ok(Depth::Rolls(self.digits()?))
        } else {
            Ok(Depth::Unlimited)
        }
    }

    /// The modifier a committed match spells, its operand read. `None` when an
    /// alternative spelling folds into a modifier already read.
    #[allow(clippy::too_many_lines)]
    fn modifier_from(
        &mut self,
        m: Match,
        die: &Die,
        pending: &mut Pending,
        written: &[Modifier],
    ) -> Result<Option<Modifier>, Error> {
        let at = written.len();
        let lowest = || target(die, Target::Lowest);
        let highest = || target(die, Target::Highest);
        let modifier = match m.token.rule {
            Rule::ModCap => Modifier::Cap(self.operand(m, Self::condition_block)?),
            Rule::ModReplace => Modifier::Replace(self.operand(m, |p| {
                p.pos += 1;
                let mut rules = vec![p.replacement()?];
                while p.eat(",") {
                    rules.push(p.replacement()?);
                }
                p.pos += 1;
                Ok(rules)
            })?),
            Rule::ModReroll => self.operand(m, |p| {
                let conditions = p.condition_block()?;
                let limit = if p.at_digit() {
                    Some(p.digits()?)
                } else {
                    None
                };
                Ok(Modifier::Reroll { conditions, limit })
            })?,
            Rule::ModRerollOnce => Modifier::RerollOnce(self.operand(m, Self::condition_block)?),
            Rule::ModExplode => Modifier::Explode(self.operand(m, Self::optional_block)?),
            Rule::ModExplodeOnce => Modifier::ExplodeOnce(self.operand(m, Self::optional_block)?),
            Rule::ModExplodeLimit => self.operand(m, |p| {
                let limit = p.digits()?;
                let conditions = p.optional_block()?;
                Ok(Modifier::ExplodeLimit { limit, conditions })
            })?,
            Rule::ModCompound => Modifier::Compound(self.operand(m, Self::depth)?),
            Rule::ModPenetrate => Modifier::Penetrate(self.operand(m, Self::depth)?),
            Rule::ModExplodeSeq => Modifier::ExplodeSequence(self.operand(m, |p| {
                p.pos += 1;
                let mut sizes = Vec::new();
                loop {
                    sizes.push(p.sides()?);
                    if p.eat("}") {
                        return Ok(sizes);
                    }
                    p.pos += 1;
                }
            })?),
            Rule::ModInflation => Modifier::Inflation,
            Rule::ModReduction => Modifier::Reduction,
            Rule::ModWildDie => Modifier::WildDie,
            Rule::ModUnique => Modifier::Unique(self.operand(m, |p| {
                let mut exempt = Vec::new();
                if p.eat("{") {
                    exempt.push(p.digits()?);
                    while p.eat(",") {
                        exempt.push(p.digits()?);
                    }
                    p.pos += 1;
                }
                Ok(exempt)
            })?),
            Rule::ModDropLowest => Modifier::DropLowest(self.operand(m, |p| p.count(1))?),
            Rule::ModDropHighest => Modifier::DropHighest(self.operand(m, |p| p.count(1))?),
            Rule::ModDropConditional => Modifier::DropIf(self.operand(m, Self::condition_block)?),
            Rule::ModKeep => Modifier::Keep(self.operand(m, |p| p.count(1))?),
            Rule::ModKeepLowest => Modifier::KeepLowest(self.operand(m, |p| p.count(1))?),
            Rule::ModKeepMiddle => Modifier::KeepMiddle(self.operand(m, |p| p.count(1))?),
            Rule::ModCount => self.operand(m, Self::count_block)?,
            Rule::ModCountSuccesses => self.operand(m, |p| {
                p.pos += 1;
                let at_least = p.digits()?;
                let botch = if p.eat(",") { Some(p.digits()?) } else { None };
                p.pos += 1;
                Ok(Modifier::CountSuccesses { at_least, botch })
            })?,
            Rule::ModCountFailures => Modifier::CountFailures(self.operand(m, |p| {
                p.pos += 1;
                let n = p.digits()?;
                p.pos += 1;
                Ok(n)
            })?),
            Rule::ModSubtractFailures => {
                Modifier::SubtractFailures(self.operand(m, Self::condition_block)?)
            }
            Rule::ModDeductFailures => {
                Modifier::DeductFailures(self.operand(m, Self::condition_block)?)
            }
            Rule::ModCoinCall => {
                let face = self.operand(m, |p| p.count(1))?;
                Modifier::Count(vec![Condition {
                    op: Op::Eq,
                    value: face,
                }])
            }
            Rule::ModMarginOfSuccess => Modifier::MarginOfSuccess(self.operand(m, |p| {
                p.pos += 1;
                let n = p.digits()?;
                p.pos += 1;
                Ok(n)
            })?),
            Rule::ModMarginBelow => Modifier::MarginBelow(self.operand(m, |p| {
                p.pos += 1;
                if !p.eat("<=") {
                    p.pos += 1;
                }
                let n = p.digits()?;
                p.pos += 1;
                Ok(n)
            })?),
            Rule::ModSort => {
                if m.literal == "sa" {
                    Modifier::Sort(SortOrder::Ascending)
                } else {
                    Modifier::Sort(SortOrder::Descending)
                }
            }
            // Alternative spellings (Section 9).
            Rule::AltDrop => {
                let n = self.operand(m, |p| p.count(1))?;
                if m.literal == "dh" || m.literal == "ph" {
                    Modifier::DropHighest(n)
                } else {
                    Modifier::DropLowest(n)
                }
            }
            Rule::AltReroll => {
                let c = self.operand(m, Self::bare_condition)?;
                let c = c.map_or_else(lowest, Ok)?;
                if m.literal == "rr" {
                    Modifier::Reroll {
                        conditions: vec![c],
                        limit: None,
                    }
                } else {
                    Modifier::RerollOnce(vec![c])
                }
            }
            Rule::AltX => {
                let c = self.operand(m, Self::bare_condition)?;
                match c {
                    None => Modifier::Explode(None),
                    Some(c) => {
                        exact_face(die, c)?;
                        Modifier::Explode(Some(vec![c]))
                    }
                }
            }
            Rule::AltXOnce => {
                let c = self.operand(m, Self::bare_condition)?;
                Modifier::ExplodeOnce(c.map(|c| vec![c]))
            }
            Rule::AltXLimit => self.operand(m, |p| {
                let limit = p.digits()?;
                let c = p.condition()?;
                exact_face(die, c)?;
                Ok(Modifier::ExplodeLimit {
                    limit,
                    conditions: Some(vec![c]),
                })
            })?,
            Rule::AltClamp => {
                let n = self.operand(m, Self::digits)?;
                let op = if m.literal.starts_with("mi") {
                    Op::Lt
                } else {
                    Op::Gt
                };
                return Self::clamp(at, pending, Condition { op, value: n }, written);
            }
            Rule::AltCount => {
                let c = self.operand(m, Self::bare_condition)?;
                if m.literal == "cs" {
                    let c = c.map_or_else(highest, Ok)?;
                    if pending.success_count.is_some() {
                        return Err(Error::invalid(
                            "a die expression takes one Count-family modifier",
                        ));
                    }
                    pending.success_count = Some((at, c));
                    Modifier::Count(vec![c])
                } else {
                    Modifier::Count(vec![c.map_or_else(lowest, Ok)?])
                }
            }
            Rule::AltDeduct => {
                let c = self.operand(m, Self::bare_condition)?;
                let c = c.map_or_else(lowest, Ok)?;
                if pending.deduct.is_some() {
                    return Err(Error::invalid("Deduct Failures written twice"));
                }
                pending.deduct = Some((at, c));
                Modifier::DeductFailures(vec![c])
            }
            Rule::AltParity => Modifier::Count(parity(die, u64::from(m.literal == "odd"))?),
            Rule::AltMs => {
                let c = self.operand(m, Self::condition)?;
                match c.op {
                    Op::Lt | Op::Le => Modifier::MarginBelow(c.value),
                    _ => Modifier::MarginOfSuccess(c.value),
                }
            }
            Rule::AltSf => {
                let c = self.operand(m, Self::bare_condition)?;
                Modifier::SubtractFailures(vec![c.map_or_else(lowest, Ok)?])
            }
            Rule::AltRerollOnce => {
                let c = self.operand(m, Self::bare_condition)?;
                Modifier::RerollOnce(vec![c.map_or_else(lowest, Ok)?])
            }
            Rule::AltE | Rule::AltExplodeCompare => {
                let c = self.operand(m, Self::condition)?;
                exact_face(die, c)?;
                Modifier::Explode(Some(vec![c]))
            }
            Rule::AltRa => {
                let c = self.operand(m, Self::condition)?;
                exact_face(die, c)?;
                Modifier::ExplodeLimit {
                    limit: 1,
                    conditions: Some(vec![c]),
                }
            }
            Rule::AltCompoundCompare => {
                let c = self.operand(m, Self::condition)?;
                exact_face(die, c)?;
                Modifier::Compound(Depth::Conditions(vec![c]))
            }
            Rule::AltPenetrateCompare => {
                let c = self.operand(m, Self::condition)?;
                exact_face(die, c)?;
                Modifier::Penetrate(Depth::Conditions(vec![c]))
            }
            Rule::AltDropMatch => Modifier::DropIf(vec![self.operand(m, Self::condition)?]),
            Rule::AltSort => Modifier::Sort(SortOrder::Ascending),
            Rule::AltTarget => Modifier::Count(vec![self.target(m)?]),
            other => unreachable!("{other:?} is not a modifier"),
        };
        Ok(Some(modifier))
    }

    fn optional_block(&mut self) -> Result<Option<Vec<Condition>>, Error> {
        if self.peek() == Some('{') {
            Ok(Some(self.condition_block()?))
        } else {
            Ok(None)
        }
    }

    /// `min` and `max` together are one Cap, in either order (Section 9).
    /// `written` holds the modifiers read so far: a pool-phase modifier between `min`
    /// and `max` would split the one Cap they make (Section 8.3, split repeats).
    fn clamp(
        at: usize,
        pending: &mut Pending,
        c: Condition,
        written: &[Modifier],
    ) -> Result<Option<Modifier>, Error> {
        match &mut pending.clamp {
            None => {
                pending.clamp = Some((at, vec![c]));
                Ok(Some(Modifier::Cap(vec![c])))
            }
            Some((first, conditions)) if conditions.len() == 1 && conditions[0].op != c.op => {
                if let Some(between) = written[*first + 1..].iter().find(|m| pool_phase(m)) {
                    return Err(Error::invalid(format!(
                        "{} between `min` and `max`, which make one Cap (Section 8.3)",
                        between.kind().name()
                    )));
                }
                conditions.push(c);
                Ok(None)
            }
            Some(_) => Err(Error::invalid("a Cap appears at most once")),
        }
    }

    /// One Replace rule: `[replace-op] non-neg-integer "=" non-neg-integer`.
    fn replacement(&mut self) -> Result<Replacement, Error> {
        let op = match self.op() {
            Op::Eq => return Err(self.unexpected()),
            op => op,
        };
        let from = Condition {
            op,
            value: self.digits()?,
        };
        if !self.eat("=") {
            return Err(self.unexpected());
        }
        Ok(Replacement {
            from,
            to: self.digits()?,
        })
    }

    /// Writes the alternative spellings that span the expression back into it.
    fn settle(expression: &mut DieExpression, pending: Pending) -> Result<(), Error> {
        if let Some((index, conditions)) = pending.clamp {
            expression.modifiers[index] = Modifier::Cap(conditions);
        }
        let (Some((index, success)), Some((deduct_at, failure))) =
            (pending.success_count, pending.deduct)
        else {
            return Ok(());
        };
        let sides = expression.die.numbered_sides();
        let at_least = match (success.op, sides) {
            (Op::Ge, _) => Some(success.value),
            (Op::Gt, _) => success.value.checked_add(1),
            (Op::Bare | Op::Eq, Some(s)) if success.value == s => Some(s),
            _ => None,
        };
        let botch = match failure.op {
            Op::Le => Some(failure.value),
            Op::Lt => failure.value.checked_sub(1),
            Op::Bare | Op::Eq if failure.value == 1 => Some(1),
            _ => None,
        };
        let (Some(at_least), Some(botch)) = (at_least, botch) else {
            return Err(Error::invalid(
                "`df` pairs only with an at-or-above `cs` and an at-or-below `df` (Section 9)",
            ));
        };
        expression.modifiers[index] = Modifier::CountSuccesses {
            at_least,
            botch: Some(botch),
        };
        expression.modifiers.remove(deduct_at);
        Ok(())
    }
}

/// Calls `f` on every die expression, in written order.
fn walk_dice(
    e: &mut Expr,
    f: &mut dyn FnMut(&mut DieExpression) -> Result<(), Error>,
) -> Result<(), Error> {
    match e {
        Expr::Dice(d) => f(d),
        Expr::Number(_) => Ok(()),
        Expr::Paren(e) | Expr::Negate(e) | Expr::Function { argument: e, .. } => walk_dice(e, f),
        Expr::Group(g) => g.members.iter_mut().try_for_each(|m| walk_dice(m, f)),
        Expr::Binary { left, right, .. } => {
            walk_dice(left, f)?;
            walk_dice(right, f)
        }
    }
}

/// An `x` with an exact face names a face from 1 to S (Section 9).
/// Features whose condition a bare comparison straight after them could be (Section 9).
const EXPLOSIONS: [&str; 7] = [
    "Explode",
    "Explode Once",
    "Explode Limit",
    "Compound",
    "Penetrate",
    "Inflation",
    "Reduction",
];

fn exact_face(die: &Die, c: Condition) -> Result<(), Error> {
    if !matches!(c.op, Op::Bare | Op::Eq) {
        return Ok(());
    }
    // Only a die of S sides numbered 1 to S has the range to check (Section 9).
    let Some(sides) = die.numbered_sides() else {
        return Ok(());
    };
    if c.value < 1 || c.value > sides {
        return Err(Error::invalid(format!(
            "an explosion on {} names no face of a {sides}-sided die (Section 9)",
            c.value
        )));
    }
    Ok(())
}

/// The rules of a pool group (Section 5.5, P5, P8). Its members are its dice for
/// Keep and Drop, so the die-expression rules of Sections 8.6.1 and 8.3 apply to them.
fn check_group(g: &PoolGroup) -> Result<(), Error> {
    let members = g.members.len() as u64;
    let counts = g
        .modifiers
        .iter()
        .filter(|m| matches!(m, Modifier::Count(_)))
        .count();
    if counts > 1 {
        return Err(Error::invalid("a pool group takes one Count"));
    }
    let keeps: Vec<(usize, u64)> = g
        .modifiers
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match m {
            Modifier::Keep(n) | Modifier::KeepLowest(n) => Some((i, *n)),
            _ => None,
        })
        .collect();
    if keeps.len() > 1 {
        return Err(Error::invalid(
            "a pool group takes one Keep: Keep highest and Keep lowest cannot be combined",
        ));
    }
    let positional = |m: &Modifier| match m {
        Modifier::DropLowest(n) | Modifier::DropHighest(n) => Some(*n),
        _ => None,
    };
    let dropped = g
        .modifiers
        .iter()
        .filter_map(positional)
        .fold(0u64, u64::saturating_add);
    if dropped >= members {
        return Err(Error::invalid(format!(
            "dropping {dropped} of a pool group of {members} leaves none"
        )));
    }
    if let Some(&(at, n)) = keeps.first() {
        if n == 0 || n > members {
            return Err(Error::invalid(format!(
                "Keep {n} of a pool group of {members}: keep at least 1 and at most its members"
            )));
        }
        let after = g.modifiers[at + 1..]
            .iter()
            .filter_map(positional)
            .fold(0u64, u64::saturating_add);
        if after >= n {
            return Err(Error::invalid(format!(
                "dropping {after} of the {n} kept members leaves none"
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Target {
    Lowest,
    Highest,
}

/// The target an alternative spelling with no condition takes from the die (Section 9).
fn target(die: &Die, target: Target) -> Result<Condition, Error> {
    let Some(sides) = die.numbered_sides() else {
        return Err(Error::invalid(
            "an alternative spelling with no condition needs a die whose faces run 1 to S",
        ));
    };
    let value = match target {
        Target::Lowest => 1,
        Target::Highest => sides,
    };
    Ok(Condition {
        op: Op::Bare,
        value,
    })
}

/// `even` (`rest` 0) and `odd` (`rest` 1) as a Count of every such face.
fn parity(die: &Die, rest: u64) -> Result<Vec<Condition>, Error> {
    let Some(sides) = die.numbered_sides() else {
        return Err(Error::invalid(
            "`even` and `odd` need a die whose faces run 1 to S",
        ));
    };
    if sides > 100 {
        return Err(Error::invalid(
            "`even` and `odd` are limited to dice of at most 100 sides",
        ));
    }
    Ok((1..=sides)
        .filter(|v| v % 2 == rest)
        .map(|value| Condition {
            op: Op::Bare,
            value,
        })
        .collect())
}

/// A face that is an integer, optionally negative (Section 6.2).
fn integer_face(face: &str) -> Option<i64> {
    let digits = face.strip_prefix('-').unwrap_or(face);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    face.parse().ok()
}

/// The faces a die can show, when they are integers: (lowest, highest, how many distinct).
pub(crate) fn face_values(die: &Die) -> Option<Vec<i64>> {
    let range = |low: i64, high: i64| Some((low..=high).collect());
    match die {
        Die::Standard { sides, .. } | Die::Draw { sides, .. } => {
            range(1, i64::try_from(*sides).ok()?)
        }
        Die::Percentile { .. } => range(1, 100),
        Die::Coin { .. } => range(0, 1),
        Die::Fate { extent, .. } => range(-i64::from(*extent), i64::from(*extent)),
        Die::ZeroBias { sides, .. } => range(0, i64::try_from(*sides).ok()? - 1),
        Die::Custom {
            faces: CustomFaces::Numeric(values),
            ..
        } => {
            let mut v = values.clone();
            v.sort_unstable();
            v.dedup();
            Some(v)
        }
        Die::Custom {
            faces: CustomFaces::Text(_),
            ..
        } => None,
    }
}

fn distinct_faces(die: &Die) -> Option<u64> {
    match die {
        Die::Standard { sides, .. } | Die::Draw { sides, .. } | Die::ZeroBias { sides, .. } => {
            Some(*sides)
        }
        Die::Percentile { .. } => Some(100),
        Die::Coin { .. } => Some(2),
        Die::Fate { extent, .. } => Some(2 * u64::from(*extent) + 1),
        Die::Custom { .. } => face_values(die).map(|v| v.len() as u64),
    }
}

/// A modifier's identity for the repeat rules of Section 8.3 (P6).
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Family {
    MarginOfSuccess,
    DropLowest,
    DropHighest,
    Other(crate::classify::ModifierKind),
    ExplodeSequence,
    Explode,
}

fn family(m: &Modifier) -> Family {
    use crate::classify::ModifierKind as K;
    match m {
        Modifier::MarginOfSuccess(_) => Family::MarginOfSuccess,
        Modifier::DropLowest(_) => Family::DropLowest,
        Modifier::DropHighest(_) => Family::DropHighest,
        Modifier::ExplodeSequence(_) | Modifier::Inflation | Modifier::Reduction => {
            Family::ExplodeSequence
        }
        Modifier::Explode(_) => Family::Explode,
        Modifier::KeepLowest(_) => Family::Other(K::Keep),
        // Reroll Once is Reroll (8.5.2): one Reroll per die expression.
        Modifier::RerollOnce(_) => Family::Other(K::Reroll),
        Modifier::CountSuccesses { .. }
        | Modifier::CountFailures(_)
        | Modifier::SubtractFailures(_)
        | Modifier::DeductFailures(_) => Family::Other(K::Count),
        other => Family::Other(other.kind()),
    }
}

/// A flag with no operand, which may be written twice to the same effect (Section 8.3).
fn is_flag(m: &Modifier) -> bool {
    matches!(
        m,
        Modifier::Explode(None)
            | Modifier::Compound(Depth::Unlimited)
            | Modifier::Penetrate(Depth::Unlimited)
            | Modifier::Inflation
            | Modifier::Reduction
            | Modifier::WildDie
            | Modifier::Sort(_)
    ) || matches!(m, Modifier::Unique(exempt) if exempt.is_empty())
}

/// Modifiers whose order among themselves does not change a roll, so one may come
/// between the other's repeats: positional drops remove the same dice in any order.
fn commutes(a: Family, b: Family) -> bool {
    let positional = |f| {
        matches!(
            f,
            Family::DropLowest
                | Family::DropHighest
                | Family::Other(crate::classify::ModifierKind::KeepMiddle)
        )
    };
    positional(a) && positional(b)
}

fn pool_phase(m: &Modifier) -> bool {
    m.kind().stage() != crate::classify::Stage::Three
}

/// The rules a die expression must meet that the grammar cannot carry (P8).
#[allow(clippy::too_many_lines)]
fn check_expression(e: &DieExpression) -> Result<(), Error> {
    use crate::classify::ModifierKind as K;
    let mods = &e.modifiers;
    let quantity = e.die.quantity();

    // String faces: what a modifier does to them is implementation-defined (6.2); this crate takes none.
    if matches!(
        e.die,
        Die::Custom {
            faces: CustomFaces::Text(_),
            ..
        }
    ) && !mods.is_empty()
    {
        return Err(Error::invalid(
            "a die with string faces takes no modifier in this implementation",
        ));
    }
    // A maximum-face trigger needs faces 1 to S (6.8).
    if e.die.numbered_sides().is_none() {
        let maximum = mods.iter().any(|m| {
            matches!(
                m,
                Modifier::Explode(None)
                    | Modifier::ExplodeOnce(None)
                    | Modifier::ExplodeLimit {
                        conditions: None,
                        ..
                    }
                    | Modifier::Compound(Depth::Unlimited | Depth::Rolls(_))
                    | Modifier::Penetrate(Depth::Unlimited | Depth::Rolls(_))
                    | Modifier::ExplodeSequence(_)
                    | Modifier::Inflation
                    | Modifier::Reduction
                    | Modifier::WildDie
            )
        });
        if maximum {
            return Err(Error::invalid(
                "a modifier that triggers on the maximum face needs a die whose faces run 1 to S",
            ));
        }
    }
    // An exact Reroll value must be a face (8.5.1).
    if let Some(faces) = face_values(&e.die) {
        for m in mods {
            if let Modifier::Reroll { conditions, .. } | Modifier::RerollOnce(conditions) = m {
                for c in conditions {
                    if matches!(c.op, Op::Bare | Op::Eq)
                        && !faces.contains(&i64::try_from(c.value).unwrap_or(i64::MAX))
                    {
                        return Err(Error::invalid(format!(
                            "Reroll names {}, which is not a face of the die",
                            c.value
                        )));
                    }
                }
            }
        }
    }

    // Count: one per die expression, no Margin of Success before it, no overlap (8.8.1, 8.3).
    let counts: Vec<usize> = mods
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            matches!(
                m.kind(),
                K::Count
                    | K::CountSuccesses
                    | K::CountFailures
                    | K::SubtractFailures
                    | K::DeductFailures
            )
        })
        .map(|(i, _)| i)
        .collect();
    if counts.len() > 1 {
        return Err(Error::invalid(
            "a die expression takes one Count-family modifier",
        ));
    }
    if let Some(&at) = counts.first() {
        if mods[..at]
            .iter()
            .any(|m| matches!(m, Modifier::MarginOfSuccess(_) | Modifier::MarginBelow(_)))
        {
            return Err(Error::invalid(
                "a Margin of Success or Margin Below before a Count would be lost",
            ));
        }
        check_count(&count_conditions(&mods[at]))?;
    }

    // Keep (8.6.2) and Keep + Keep (8.3).
    let keeps: Vec<(usize, u64)> = mods
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match m {
            Modifier::Keep(n) | Modifier::KeepLowest(n) => Some((i, *n)),
            _ => None,
        })
        .collect();
    if mods.iter().any(|m| matches!(m, Modifier::Keep(_)))
        && mods.iter().any(|m| matches!(m, Modifier::KeepLowest(_)))
    {
        return Err(Error::invalid(
            "Keep highest and Keep lowest cannot be combined",
        ));
    }
    for &(_, n) in &keeps {
        if n == 0 || n > quantity {
            return Err(Error::invalid(format!(
                "Keep {n} of {quantity} dice: keep at least 1 and at most the quantity"
            )));
        }
    }
    // Positional drops: fewer than the quantity, and fewer than a Keep written before them (8.6.1).
    let positional = |m: &Modifier| match m {
        Modifier::DropLowest(n) | Modifier::DropHighest(n) => Some(*n),
        Modifier::KeepMiddle(n) => Some(n.saturating_mul(2)),
        _ => None,
    };
    let dropped = mods
        .iter()
        .filter_map(positional)
        .fold(0u64, u64::saturating_add);
    if dropped >= quantity {
        return Err(Error::invalid(format!(
            "dropping {dropped} of {quantity} dice by position leaves none"
        )));
    }
    if let Some(&(at, kept)) = keeps.first() {
        let after = mods[at + 1..]
            .iter()
            .filter_map(positional)
            .fold(0u64, u64::saturating_add);
        if after >= kept {
            return Err(Error::invalid(format!(
                "dropping {after} of the {kept} kept dice leaves none"
            )));
        }
    }
    // A conditional Drop comes before any positional one (8.6.1).
    if let Some(first) = mods.iter().position(|m| positional(m).is_some()) {
        if mods[first..]
            .iter()
            .any(|m| matches!(m, Modifier::DropIf(_)))
        {
            return Err(Error::invalid(
                "a conditional Drop must come before L, H or Keep Middle",
            ));
        }
    }
    // Wild Die before any Drop or Keep (8.7.9, 8.3).
    if let Some(first) = mods
        .iter()
        .position(|m| matches!(m.kind(), K::Drop | K::Keep | K::KeepMiddle))
    {
        if mods[first..].iter().any(|m| matches!(m, Modifier::WildDie)) {
            return Err(Error::invalid("Wild Die must come before any Drop or Keep"));
        }
    }
    // Unique needs as many distinct faces as dice (8.5.3).
    for m in mods {
        if let Modifier::Unique(exempt) = m {
            if let (Some(distinct), Some(faces)) = (distinct_faces(&e.die), face_values(&e.die)) {
                let exempt_face = exempt
                    .iter()
                    .any(|v| i64::try_from(*v).is_ok_and(|v| faces.contains(&v)));
                if quantity > distinct && !exempt_face {
                    return Err(Error::invalid(format!(
                        "{quantity} dice cannot be unique on {distinct} faces"
                    )));
                }
            }
        }
    }

    // L, H, D{} and Keep Middle are all Drop, and its repeats merge, so nothing else
    // of the pool phase may come between them (8.3). A Keep runs where written.
    let drops: Vec<usize> = mods
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.kind(), K::Drop | K::KeepMiddle))
        .map(|(i, _)| i)
        .collect();
    if let (Some(&first), Some(&last)) = (drops.first(), drops.last()) {
        if let Some(b) = mods[first..last]
            .iter()
            .find(|b| pool_phase(b) && !matches!(b.kind(), K::Drop | K::KeepMiddle))
        {
            return Err(Error::invalid(format!(
                "{} between the Drops of one die expression",
                b.kind().name()
            )));
        }
    }

    // Repeated and split modifiers (8.3, P6).
    for (i, m) in mods.iter().enumerate() {
        let f = family(m);
        let Some(j) = mods[i + 1..]
            .iter()
            .position(|n| family(n) == f)
            .map(|j| j + i + 1)
        else {
            continue;
        };
        let n = &mods[j];
        let repeats = matches!(
            f,
            Family::MarginOfSuccess | Family::DropLowest | Family::DropHighest
        ) || (is_flag(m) && m == n);
        if !repeats {
            return Err(Error::invalid(format!("{} written twice", m.kind().name())));
        }
        let phase = pool_phase(m);
        if let Some(between) = mods[i + 1..j]
            .iter()
            .find(|b| pool_phase(b) == phase && family(b) != f && !commutes(family(b), f))
        {
            return Err(Error::invalid(format!(
                "{} between the repeats of {}: repeats run once, where first written",
                between.kind().name(),
                m.kind().name()
            )));
        }
    }
    Ok(())
}

/// A Count-family modifier's conditions, de-aliased (8.8.2, 8.8.3).
pub(crate) fn count_conditions(m: &Modifier) -> Vec<Condition> {
    match m {
        Modifier::Count(c) => c.clone(),
        Modifier::WeightedCount(c) => c.iter().map(|&(c, _)| c).collect(),
        Modifier::CountSuccesses { at_least, botch } => {
            let mut c = vec![Condition {
                op: Op::Ge,
                value: *at_least,
            }];
            if let Some(b) = botch {
                c.push(Condition {
                    op: Op::Le,
                    value: *b,
                });
            }
            c
        }
        Modifier::CountFailures(n) => vec![Condition {
            op: Op::Le,
            value: *n,
        }],
        _ => Vec::new(),
    }
}

/// In deduct mode no value can be both a success and a failure (8.8.1).
fn check_count(conditions: &[Condition]) -> Result<(), Error> {
    let value = |c: &Condition| i128::from(c.value);
    let upper = conditions
        .iter()
        .filter(|c| matches!(c.op, Op::Gt | Op::Ge));
    let lower: Vec<i128> = conditions
        .iter()
        .filter_map(|c| match c.op {
            Op::Lt => Some(value(c) - 1),
            Op::Le => Some(value(c)),
            _ => None,
        })
        .collect();
    let upper: Vec<i128> = upper
        .map(|c| {
            if c.op == Op::Gt {
                value(c) + 1
            } else {
                value(c)
            }
        })
        .collect();
    if upper.is_empty() || lower.is_empty() {
        return Ok(());
    }
    let exact = conditions
        .iter()
        .filter(|c| matches!(c.op, Op::Eq | Op::Bare))
        .map(value);
    let lowest_success = upper
        .iter()
        .copied()
        .chain(exact)
        .min()
        .unwrap_or(i128::MAX);
    let highest_failure = lower.iter().copied().max().unwrap_or(i128::MIN);
    if highest_failure >= lowest_success {
        return Err(Error::invalid(
            "a Count whose success and failure conditions overlap",
        ));
    }
    Ok(())
}

/// Rules across the whole notation (Sections 5.3, 10.3).
fn check_notation(n: &Notation, limits: Limits) -> Result<(), Error> {
    let dice = n.dice();
    if dice.is_empty() {
        return Err(Error::invalid(
            "a notation holds at least one die (Section 5.3)",
        ));
    }
    let strings = dice.iter().any(|e| {
        matches!(
            e.die,
            Die::Custom {
                faces: CustomFaces::Text(_),
                ..
            }
        )
    });
    if strings && (!matches!(n.expression(), Expr::Dice(_)) || !n.repeats().is_empty()) {
        return Err(Error::invalid(
            "a die with string faces has no total, so nothing else may join it (Section 5.3)",
        ));
    }
    let evaluations = n
        .evaluations()
        .ok()
        .filter(|&e| e <= MAX_EVALUATIONS)
        .ok_or_else(|| Error::limit(format!("more than {MAX_EVALUATIONS} evaluations")))?;
    let per_evaluation = dice
        .iter()
        .fold(0u64, |a, e| a.saturating_add(e.die.quantity()));
    if per_evaluation.saturating_mul(evaluations) > limits.die_rolls {
        return Err(Error::limit(format!(
            "more than {} die rolls",
            limits.die_rolls
        )));
    }
    Ok(())
}
