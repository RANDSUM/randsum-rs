//! Parsing and validation (Sections 4 to 9, Appendix F).
//!
//! The parser reads left to right and takes the longest token that matches at
//! each position, committing to it (Section 8.3, P3, P10). Foundry VTT
//! spellings are rewritten to their RDN modifiers as they are read (Section
//! 8.9), and every rule the grammar cannot carry is checked once a die
//! expression is complete (P8).

use crate::error::Error;
use crate::eval::Limits;
use crate::model::{
    Condition, CustomFaces, Depth, Die, DieExpression, Modifier, Notation, Op, Replacement, Sign,
    SortOrder,
};

/// The longest notation accepted, in characters (Section 13.1).
pub const MAX_LENGTH: usize = 1000;

/// The most evaluations a repeated notation may ask for (Section 9.4).
pub const MAX_EVALUATIONS: u64 = 100_000;

/// The standard die set of Inflation and Reduction (Sections 6.7.9, 6.7.10).
pub(crate) const STANDARD_SIZES: [u64; 7] = [4, 6, 8, 10, 12, 20, 100];

/// The whitespace of Section 8.2, and nothing else.
fn is_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// A character Section 8 allows in annotation or face text: the Unicode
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
    };
    let parsed = parser.notation()?;
    check_notation(&parsed, limits)?;
    Ok(parsed)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    limits: Limits,
}

/// What a Foundry spelling leaves to be settled once the die expression is complete.
#[derive(Default)]
struct Pending {
    /// `min` and `max` collected into one Cap, and where it goes.
    clamp: Option<(usize, Vec<Condition>)>,
    /// A `cs` spelling's Count index, for a `df` to pair with.
    success_count: Option<(usize, Condition)>,
    /// A `df` spelling's condition.
    deduct: Option<Condition>,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn peek_lower(&self, offset: usize) -> Option<char> {
        self.peek_at(offset).map(|c| c.to_ascii_lowercase())
    }

    /// Whether the input continues with `word`, ASCII letters matched in either case.
    fn at(&self, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(i, w)| self.peek_lower(i) == Some(w))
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
            _ => Error::syntax(format!("unexpected {}", self.here())),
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
        // Every operand is an integer the roller can represent exactly (Section 9.4).
        text.parse::<u64>()
            .ok()
            .filter(|&n| i64::try_from(n).is_ok())
            .ok_or_else(|| {
                Error::invalid(format!(
                    "the operand {text} is too large to represent exactly"
                ))
            })
    }

    /// `positive-integer`: no leading zero (Section 8.4).
    fn positive(&mut self, what: &str) -> Result<u64, Error> {
        if self.peek() == Some('0') {
            return Err(Error::invalid(format!(
                "{what} must be a positive integer without a leading zero"
            )));
        }
        self.digits()
    }

    fn notation(&mut self) -> Result<Notation, Error> {
        let mut expressions = Vec::new();
        let mut sign = Sign::Plus;
        if self.eat("+") {
        } else if self.eat("-") {
            sign = Sign::Minus;
        }
        loop {
            let (expression, next) = self.die_expression(sign)?;
            expressions.push(expression);
            match next {
                Next::Expression(s) => sign = s,
                Next::Repeats => break,
                Next::End => {
                    return Ok(Notation {
                        expressions,
                        repeats: Vec::new(),
                    });
                }
            }
        }
        let mut repeats = Vec::new();
        while self.eat("x") {
            repeats.push(self.positive("a repeat count")?);
        }
        if self.pos != self.chars.len() {
            return Err(self.unexpected());
        }
        Ok(Notation {
            expressions,
            repeats,
        })
    }

    /// Whether a die core starts here (P4).
    fn at_die_core(&self) -> bool {
        let mut i = 0;
        while self.peek_at(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        matches!(self.peek_lower(i), Some('d' | 'g' | 'z'))
    }

    fn die_core(&mut self) -> Result<Die, Error> {
        let quantity = if self.at_digit() {
            self.positive("a quantity")?
        } else {
            1
        };
        if quantity == 0 {
            return Err(Error::invalid("a quantity must be at least 1"));
        }
        if quantity > self.limits.quantity {
            return Err(Error::limit(format!(
                "a quantity above {}",
                self.limits.quantity
            )));
        }
        let die = if self.at("dd") && self.peek_at(2).is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 2;
            Die::Draw {
                quantity,
                sides: self.sides()?,
            }
        } else if self.eat("d%") {
            Die::Percentile { quantity }
        } else if self.eat("df") {
            let extent = if self.eat(".1") {
                1
            } else if self.eat(".2") {
                2
            } else {
                1
            };
            Die::Fate { quantity, extent }
        } else if self.eat("d{") {
            Die::Custom {
                quantity,
                faces: self.faces()?,
            }
        } else if self.eat("d") {
            Die::Standard {
                quantity,
                sides: self.sides()?,
            }
        } else if self.eat("g") {
            Die::Geometric {
                quantity,
                sides: self.sides()?,
            }
        } else if self.eat("z") {
            Die::ZeroBias {
                quantity,
                sides: self.sides()?,
            }
        } else {
            return Err(self.unexpected());
        };
        Ok(die)
    }

    fn sides(&mut self) -> Result<u64, Error> {
        let sides = self.positive("a number of sides")?;
        if sides == 0 {
            return Err(Error::invalid("a die must have at least one side"));
        }
        if sides > self.limits.sides {
            return Err(Error::limit(format!(
                "a die with more than {} sides",
                self.limits.sides
            )));
        }
        Ok(sides)
    }

    /// The faces of `d{...}`, after the `{` (Sections 4.2, 8, 8.2).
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

    /// One die expression, and what follows it.
    fn die_expression(&mut self, sign: Sign) -> Result<(DieExpression, Next), Error> {
        if !self.at_die_core() {
            return Err(self.unexpected());
        }
        let die = self.die_core()?;
        let mut expression = DieExpression {
            sign,
            die,
            modifiers: Vec::new(),
            annotation: None,
        };
        let mut pending = Pending::default();
        let next = loop {
            let Some(c) = self.peek() else {
                break Next::End;
            };
            match c {
                '[' => {
                    self.pos += 1;
                    let text = self.annotation()?;
                    if expression.annotation.is_some() {
                        return Err(Error::invalid(
                            "a die expression takes at most one annotation",
                        ));
                    }
                    expression.annotation = Some(text);
                }
                '+' | '-' => {
                    let s = if c == '+' { Sign::Plus } else { Sign::Minus };
                    self.pos += 1;
                    if self.at_die_core() {
                        break Next::Expression(s);
                    }
                    if !self.at_digit() {
                        return Err(if self.peek().is_none() {
                            Error::syntax(format!("`{c}` with nothing after it"))
                        } else {
                            self.unexpected()
                        });
                    }
                    let n = self.digits()?;
                    expression.modifiers.push(if s == Sign::Plus {
                        Modifier::Plus(n)
                    } else {
                        Modifier::Minus(n)
                    });
                }
                'x' | 'X' if self.repeat_follows() => break Next::Repeats,
                _ => {
                    let modifier = self.modifier(&expression, &mut pending)?;
                    if let Some(m) = modifier {
                        expression.modifiers.push(m);
                    }
                }
            }
        };
        Self::settle(&mut expression, pending)?;
        check_expression(&expression)?;
        // A flag written twice is the same flag, run once where first written (6.9).
        let mut seen: Vec<Modifier> = Vec::new();
        expression.modifiers.retain(|m| {
            if is_flag(m) && seen.contains(m) {
                return false;
            }
            seen.push(m.clone());
            true
        });
        Ok((expression, next))
    }

    /// Whether the `x` here starts the repeats: `x` and digits, then only more of them (P9).
    fn repeat_follows(&self) -> bool {
        let mut i = 0;
        let mut any = false;
        while self.peek_lower(i) == Some('x') {
            let start = i + 1;
            let mut end = start;
            while self.peek_at(end).is_some_and(|c| c.is_ascii_digit()) {
                end += 1;
            }
            if end == start {
                return false;
            }
            any = true;
            i = end;
        }
        any && self.peek_at(i).is_none()
    }

    /// Whether an `xN` here is followed only by an annotation, which is a misplaced repeat (Section 8.8).
    fn misplaced_repeat(&self) -> bool {
        let mut i = 1;
        while self.peek_at(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        if i == 1 || self.peek_at(i) != Some('[') {
            return false;
        }
        let Some(close) = self.chars[self.pos + i..].iter().position(|&c| c == ']') else {
            return false;
        };
        let after = Parser {
            chars: self.chars.clone(),
            pos: self.pos + i + close + 1,
            limits: self.limits,
        };
        after.peek().is_none() || after.repeat_follows()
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

    fn condition(&mut self) -> Result<Condition, Error> {
        let op = self.op();
        Ok(Condition {
            op,
            value: self.digits()?,
        })
    }

    /// A Foundry `bare-condition`, if one is written here.
    fn bare_condition(&mut self) -> Result<Option<Condition>, Error> {
        if self.at_digit() || matches!(self.peek(), Some('<' | '>' | '=')) {
            Ok(Some(self.condition()?))
        } else {
            Ok(None)
        }
    }

    /// An optional count: `[positive-integer]` or `[non-neg-integer]`.
    fn count(&mut self, default: u64, positive: Option<&str>) -> Result<u64, Error> {
        if !self.at_digit() {
            return Ok(default);
        }
        match positive {
            Some(what) => self.positive(what),
            None => self.digits(),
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

    /// One modifier, or a Foundry spelling. `None` when a spelling folds into one already read.
    #[allow(clippy::too_many_lines)]
    fn modifier(
        &mut self,
        expression: &DieExpression,
        pending: &mut Pending,
    ) -> Result<Option<Modifier>, Error> {
        let die = &expression.die;
        let m = match self.peek_lower(0) {
            Some('!') => {
                self.pos += 1;
                if self.eat("!") {
                    if self.at("s{") {
                        return Err(Error::invalid(
                            "`!!` before `s{` reads two ways; write the count first",
                        ));
                    }
                    Modifier::Compound(self.depth()?)
                } else if self.eat("p") {
                    Modifier::Penetrate(self.depth()?)
                } else if self.at("s{") {
                    self.pos += 1;
                    let mut sizes = Vec::new();
                    self.pos += 1;
                    loop {
                        let size = self.positive("a sequence die size")?;
                        if size == 0 {
                            return Err(Error::invalid("a sequence die size must be at least 1"));
                        }
                        if size > self.limits.sides {
                            return Err(Error::limit(format!(
                                "a die with more than {} sides",
                                self.limits.sides
                            )));
                        }
                        sizes.push(size);
                        if self.eat("}") {
                            break;
                        }
                        if !self.eat(",") {
                            return Err(self.unexpected());
                        }
                    }
                    Modifier::ExplodeSequence(sizes)
                } else if self.eat("i") {
                    Modifier::Inflation
                } else if self.at("r") && !self.at("r{") && !self.at("ro{") {
                    self.pos += 1;
                    Modifier::Reduction
                } else if self.peek() == Some('{') {
                    Modifier::Explode(Some(self.condition_block()?))
                } else {
                    Modifier::Explode(None)
                }
            }
            Some('*') => {
                self.pos += 1;
                if self.eat("*") {
                    Modifier::MultiplyTotal(self.digits()?)
                } else {
                    Modifier::Multiply(self.digits()?)
                }
            }
            Some('/') if self.at("//") => {
                self.pos += 2;
                Modifier::IntegerDivide(self.positive("a divisor")?)
            }
            Some('%') => {
                self.pos += 1;
                Modifier::Modulo(self.positive("a divisor")?)
            }
            Some('#') => {
                self.pos += 1;
                Modifier::Count(self.condition_block()?)
            }
            Some('c') => {
                if self.at("c{") {
                    self.pos += 1;
                    Modifier::Cap(self.condition_block()?)
                } else if self.eat("cs") {
                    let c = self.bare_condition()?;
                    let condition = c.map_or_else(|| target(die, &Target::Highest), Ok)?;
                    if pending.success_count.is_some() {
                        return Err(Error::invalid(
                            "a die expression takes one Count-family modifier",
                        ));
                    }
                    pending.success_count = Some((expression.modifiers.len(), condition));
                    Modifier::Count(vec![condition])
                } else if self.eat("cf") {
                    let c = self.bare_condition()?;
                    Modifier::Count(vec![c.map_or_else(|| target(die, &Target::Lowest), Ok)?])
                } else {
                    return Err(self.unexpected());
                }
            }
            Some('v') if self.at("v{") => {
                self.pos += 2;
                let mut rules = vec![self.replacement()?];
                while self.eat(",") {
                    rules.push(self.replacement()?);
                }
                if !self.eat("}") {
                    return Err(self.unexpected());
                }
                Modifier::Replace(rules)
            }
            Some('r') => {
                if self.at("ro{") {
                    self.pos += 2;
                    Modifier::RerollOnce(self.condition_block()?)
                } else if self.at("r{") {
                    self.pos += 1;
                    let conditions = self.condition_block()?;
                    let limit = if self.at_digit() {
                        Some(self.positive("a Reroll count")?)
                    } else {
                        None
                    };
                    Modifier::Reroll { conditions, limit }
                } else if self.eat("rr") {
                    let c = self.bare_condition()?;
                    Modifier::Reroll {
                        conditions: vec![c.map_or_else(|| target(die, &Target::Lowest), Ok)?],
                        limit: None,
                    }
                } else {
                    self.pos += 1;
                    let c = self.bare_condition()?;
                    Modifier::RerollOnce(vec![c.map_or_else(|| target(die, &Target::Lowest), Ok)?])
                }
            }
            Some('w') => {
                self.pos += 1;
                Modifier::WildDie
            }
            Some('u') => {
                self.pos += 1;
                let mut exempt = Vec::new();
                if self.eat("{") {
                    exempt.push(self.digits()?);
                    while self.eat(",") {
                        exempt.push(self.digits()?);
                    }
                    if !self.eat("}") {
                        return Err(self.unexpected());
                    }
                }
                Modifier::Unique(exempt)
            }
            Some('l') => {
                self.pos += 1;
                Modifier::DropLowest(self.count(1, None)?)
            }
            Some('h') => {
                self.pos += 1;
                Modifier::DropHighest(self.count(1, None)?)
            }
            Some('d') => {
                if self.at("d{") {
                    self.pos += 1;
                    Modifier::DropIf(self.condition_block()?)
                } else if self.eat("dh") {
                    Modifier::DropHighest(self.count(1, None)?)
                } else if self.eat("dl") {
                    Modifier::DropLowest(self.count(1, None)?)
                } else if self.eat("df") {
                    let c = self.bare_condition()?;
                    if pending.deduct.is_some() {
                        return Err(Error::invalid("`df` written twice"));
                    }
                    pending.deduct = Some(c.map_or_else(|| target(die, &Target::Lowest), Ok)?);
                    return Ok(None);
                } else {
                    self.pos += 1;
                    Modifier::DropLowest(self.count(1, None)?)
                }
            }
            Some('k') => {
                self.pos += 1;
                if self.eat("l") {
                    Modifier::KeepLowest(self.count(1, Some("a Keep count"))?)
                } else if self.eat("m") {
                    Modifier::KeepMiddle(self.count(1, Some("a Keep count"))?)
                } else {
                    self.eat("h");
                    Modifier::Keep(self.count(1, Some("a Keep count"))?)
                }
            }
            Some('s') => {
                if self.at("s{") {
                    self.pos += 2;
                    let at_least = self.digits()?;
                    let botch = if self.eat(",") {
                        Some(self.digits()?)
                    } else {
                        None
                    };
                    if !self.eat("}") {
                        return Err(self.unexpected());
                    }
                    Modifier::CountSuccesses { at_least, botch }
                } else if self.eat("sa") {
                    Modifier::Sort(SortOrder::Ascending)
                } else if self.eat("sd") {
                    Modifier::Sort(SortOrder::Descending)
                } else if self.at("sf") {
                    return Err(Error::invalid(
                        "Foundry's `sf` (subtract failures) has no RDN behavior",
                    ));
                } else {
                    return Err(self.unexpected());
                }
            }
            Some('f') if self.at("f{") => {
                self.pos += 2;
                let n = self.digits()?;
                if !self.eat("}") {
                    return Err(self.unexpected());
                }
                Modifier::CountFailures(n)
            }
            Some('m') => {
                if self.at("ms{") {
                    self.pos += 3;
                    let n = self.digits()?;
                    if !self.eat("}") {
                        return Err(self.unexpected());
                    }
                    Modifier::MarginOfSuccess(n)
                } else if self.eat("ms") {
                    let c = self.condition()?;
                    match c.op {
                        Op::Bare | Op::Eq | Op::Ge | Op::Gt => Modifier::MarginOfSuccess(c.value),
                        Op::Lt | Op::Le => {
                            return Err(Error::invalid(
                                "a margin counted down from the target has no RDN behavior",
                            ));
                        }
                    }
                } else if self.eat("min") {
                    let n = self.digits()?;
                    return Self::clamp(
                        expression,
                        pending,
                        Condition {
                            op: Op::Lt,
                            value: n,
                        },
                    );
                } else if self.eat("max") {
                    let n = self.digits()?;
                    return Self::clamp(
                        expression,
                        pending,
                        Condition {
                            op: Op::Gt,
                            value: n,
                        },
                    );
                } else {
                    return Err(self.unexpected());
                }
            }
            Some('x') => {
                if self.misplaced_repeat() {
                    return Err(Error::invalid("a repeat must come after the annotation"));
                }
                self.pos += 1;
                if self.at("o") {
                    return Err(Error::invalid(
                        "Foundry's `xo` (explode once) has no RDN behavior",
                    ));
                }
                if self.at_digit() {
                    let save = self.pos;
                    let _ = self.digits()?;
                    if matches!(self.peek(), Some('<' | '>' | '=')) {
                        return Err(Error::invalid(
                            "Foundry's `xNc` (explode at most N times) has no RDN behavior",
                        ));
                    }
                    self.pos = save;
                }
                match self.bare_condition()? {
                    None => Modifier::Explode(None),
                    Some(c) => {
                        if matches!(c.op, Op::Bare | Op::Eq) {
                            let Some(sides) = die.numbered_sides() else {
                                return Err(Error::invalid(
                                    "an `x` face needs a die whose faces run 1 to S",
                                ));
                            };
                            if c.value < 1 || c.value > sides {
                                return Err(Error::invalid(format!(
                                    "`x{}` names no face of a {sides}-sided die",
                                    c.value
                                )));
                            }
                        }
                        Modifier::Explode(Some(vec![c]))
                    }
                }
            }
            Some('e') if self.eat("even") => Modifier::Count(parity(die, 0)?),
            Some('o') if self.eat("odd") => Modifier::Count(parity(die, 1)?),
            _ => return Err(self.unexpected()),
        };
        Ok(Some(m))
    }

    /// `min` and `max` together are one Cap, in either order (Section 8.9).
    fn clamp(
        expression: &DieExpression,
        pending: &mut Pending,
        c: Condition,
    ) -> Result<Option<Modifier>, Error> {
        match &mut pending.clamp {
            None => {
                pending.clamp = Some((expression.modifiers.len(), vec![c]));
                Ok(Some(Modifier::Cap(vec![c])))
            }
            Some((_, conditions)) if conditions.len() == 1 && conditions[0].op != c.op => {
                conditions.push(c);
                Ok(None)
            }
            Some(_) => Err(Error::invalid("a Cap appears at most once")),
        }
    }

    /// One Replace rule: `[replace-op] non-neg-integer "=" non-neg-integer`.
    fn replacement(&mut self) -> Result<Replacement, Error> {
        let op = if self.eat(">=") {
            Op::Ge
        } else if self.eat("<=") {
            Op::Le
        } else if self.eat(">") {
            Op::Gt
        } else if self.eat("<") {
            Op::Lt
        } else {
            Op::Bare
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

    /// Writes the Foundry spellings that span the expression back into it.
    fn settle(expression: &mut DieExpression, pending: Pending) -> Result<(), Error> {
        if let Some((index, conditions)) = pending.clamp {
            expression.modifiers[index] = Modifier::Cap(conditions);
        }
        match (pending.success_count, pending.deduct) {
            (_, None) => Ok(()),
            (None, Some(_)) => Err(Error::invalid(
                "`df` deducts from a `cs` in the same die expression",
            )),
            (Some((index, success)), Some(failure)) => {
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
                        "`df` pairs only with an at-or-above `cs` and an at-or-below `df`",
                    ));
                };
                expression.modifiers[index] = Modifier::CountSuccesses {
                    at_least,
                    botch: Some(botch),
                };
                Ok(())
            }
        }
    }
}

enum Next {
    Expression(Sign),
    Repeats,
    End,
}

enum Target {
    Lowest,
    Highest,
}

/// The target a Foundry spelling with no condition takes from the die (Section 8.9).
fn target(die: &Die, target: &Target) -> Result<Condition, Error> {
    let Some(sides) = die.numbered_sides() else {
        return Err(Error::invalid(
            "a Foundry spelling with no condition needs a die whose faces run 1 to S",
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

/// A face that is an integer, optionally negative (Section 4.2).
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
        Die::Standard { sides, .. } | Die::Geometric { sides, .. } | Die::Draw { sides, .. } => {
            range(1, i64::try_from(*sides).ok()?)
        }
        Die::Percentile { .. } => range(1, 100),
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
        Die::Standard { sides, .. }
        | Die::Geometric { sides, .. }
        | Die::Draw { sides, .. }
        | Die::ZeroBias { sides, .. } => Some(*sides),
        Die::Percentile { .. } => Some(100),
        Die::Fate { extent, .. } => Some(2 * u64::from(*extent) + 1),
        Die::Custom { .. } => face_values(die).map(|v| v.len() as u64),
    }
}

/// A modifier's identity for the repeat rules of Section 6.9 (P6).
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Family {
    Plus,
    Minus,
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
        Modifier::Plus(_) => Family::Plus,
        Modifier::Minus(_) => Family::Minus,
        Modifier::MarginOfSuccess(_) => Family::MarginOfSuccess,
        Modifier::DropLowest(_) => Family::DropLowest,
        Modifier::DropHighest(_) => Family::DropHighest,
        Modifier::ExplodeSequence(_) | Modifier::Inflation | Modifier::Reduction => {
            Family::ExplodeSequence
        }
        Modifier::Explode(_) => Family::Explode,
        Modifier::KeepLowest(_) => Family::Other(K::Keep),
        // Reroll Once is Reroll (6.7.3): one Reroll per die expression.
        Modifier::RerollOnce(_) => Family::Other(K::Reroll),
        Modifier::CountSuccesses { .. } | Modifier::CountFailures(_) => Family::Other(K::Count),
        other => Family::Other(other.kind()),
    }
}

/// A flag with no operand, which may be written twice to the same effect (Section 6.9).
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
/// between the other's repeats: Plus, Minus and Margin of Success add up (6.9), and
/// positional drops remove the same dice in any order.
fn commutes(a: Family, b: Family) -> bool {
    let additive = |f| matches!(f, Family::Plus | Family::Minus | Family::MarginOfSuccess);
    let positional = |f| {
        matches!(
            f,
            Family::DropLowest
                | Family::DropHighest
                | Family::Other(crate::classify::ModifierKind::KeepMiddle)
        )
    };
    (additive(a) && additive(b)) || (positional(a) && positional(b))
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

    // String faces: what a modifier does to them is implementation-defined (4.2); this crate takes none.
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
    // A geometric die takes only Scale modifiers (4.3).
    if matches!(e.die, Die::Geometric { .. }) {
        if let Some(m) = mods
            .iter()
            .find(|m| m.kind().verb() != Some(crate::classify::Verb::Scale))
        {
            return Err(Error::invalid(format!(
                "a geometric die takes only Scale modifiers, not {}",
                m.kind().name()
            )));
        }
    }
    // A maximum-face trigger needs faces 1 to S (4.6).
    if e.die.numbered_sides().is_none() {
        let maximum = mods.iter().any(|m| {
            matches!(
                m,
                Modifier::Explode(None)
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
    // An exact Reroll value must be a face (6.5.2).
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

    // Arithmetic last (6.9).
    if let Some(first) = mods.iter().position(|m| m.kind().is_arithmetic()) {
        if let Some(m) = mods[first..].iter().find(|m| !m.kind().is_arithmetic()) {
            return Err(Error::invalid(format!(
                "{} written after arithmetic: arithmetic comes last",
                m.kind().name()
            )));
        }
    }

    // Count: one per die expression, no Margin of Success before it, no overlap (6.6.2, 6.9).
    let counts: Vec<usize> = mods
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.kind(), K::Count | K::CountSuccesses | K::CountFailures))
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
            .any(|m| matches!(m, Modifier::MarginOfSuccess(_)))
        {
            return Err(Error::invalid(
                "a Margin of Success before a Count would be lost",
            ));
        }
        check_count(&count_conditions(&mods[at]))?;
    }

    // Keep (6.7.1) and Keep + Keep (6.9).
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
    // Positional drops: fewer than the quantity, and fewer than a Keep written before them (6.5.4).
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
    // A conditional Drop comes before any positional one (6.5.4).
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
    // Wild Die before any Drop or Keep (6.5.10, 6.9).
    if let Some(first) = mods
        .iter()
        .position(|m| matches!(m.kind(), K::Drop | K::Keep | K::KeepMiddle))
    {
        if mods[first..].iter().any(|m| matches!(m, Modifier::WildDie)) {
            return Err(Error::invalid("Wild Die must come before any Drop or Keep"));
        }
    }
    // Unique needs as many distinct faces as dice (6.5.3).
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
    // of the pool phase may come between them (6.9). A Keep runs where written.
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

    // Repeated and split modifiers (6.9, P6).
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
            Family::Plus
                | Family::Minus
                | Family::MarginOfSuccess
                | Family::DropLowest
                | Family::DropHighest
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

/// A Count-family modifier's conditions, de-aliased (6.7.7, 6.7.8).
pub(crate) fn count_conditions(m: &Modifier) -> Vec<Condition> {
    match m {
        Modifier::Count(c) => c.clone(),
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

/// In deduct mode no value can be both a success and a failure (6.6.2).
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

/// Rules across the whole notation (Sections 8.7, 9.4).
fn check_notation(n: &Notation, limits: Limits) -> Result<(), Error> {
    let strings = n.expressions.iter().any(|e| {
        matches!(
            e.die,
            Die::Custom {
                faces: CustomFaces::Text(_),
                ..
            }
        )
    });
    if strings && (n.expressions.len() > 1 || !n.repeats.is_empty()) {
        return Err(Error::invalid(
            "a die with string faces has no total to share with another die expression or a repeat",
        ));
    }
    let evaluations = n
        .repeats
        .iter()
        .try_fold(1u64, |a, &r| a.checked_mul(r))
        .filter(|&e| e <= MAX_EVALUATIONS)
        .ok_or_else(|| Error::limit(format!("more than {MAX_EVALUATIONS} evaluations")))?;
    let per_evaluation = n
        .expressions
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
