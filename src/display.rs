//! The canonical form (Section 10.8): RDN forms, in written order.

use std::fmt::{self, Write};

use crate::model::{Condition, CustomFaces, Depth, Die, Modifier, Notation, Op, Sign, SortOrder};

fn conditions(f: &mut fmt::Formatter<'_>, list: &[Condition]) -> fmt::Result {
    f.write_char('{')?;
    for (i, c) in list.iter().enumerate() {
        if i > 0 {
            f.write_char(',')?;
        }
        write!(f, "{}{}", op(c.op), c.value)?;
    }
    f.write_char('}')
}

fn op(op: Op) -> &'static str {
    match op {
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Eq => "=",
        Op::Bare => "",
    }
}

fn count(f: &mut fmt::Formatter<'_>, letter: &str, n: u64) -> fmt::Result {
    if n == 1 {
        f.write_str(letter)
    } else {
        write!(f, "{letter}{n}")
    }
}

impl fmt::Display for Die {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let q = self.quantity();
        match self {
            Die::Standard { sides, .. } => write!(f, "{q}d{sides}"),
            Die::Percentile { .. } => write!(f, "{q}d%"),
            Die::Fate { extent: 1, .. } => write!(f, "{q}dF"),
            Die::Fate { extent, .. } => write!(f, "{q}dF.{extent}"),
            Die::ZeroBias { sides, .. } => write!(f, "{q}z{sides}"),
            Die::Geometric { sides, .. } => write!(f, "{q}g{sides}"),
            Die::Draw { sides, .. } => write!(f, "{q}DD{sides}"),
            Die::Custom { faces, .. } => {
                let list: Vec<String> = match faces {
                    CustomFaces::Numeric(v) => v.iter().map(ToString::to_string).collect(),
                    CustomFaces::Text(v) => v.clone(),
                };
                write!(f, "{q}d{{{}}}", list.join(","))
            }
        }
    }
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let depth = |f: &mut fmt::Formatter<'_>, d: &Depth| match d {
            Depth::Unlimited => Ok(()),
            Depth::Rolls(n) => write!(f, "{n}"),
            Depth::Conditions(c) => conditions(f, c),
        };
        match self {
            Modifier::Cap(c) => {
                f.write_char('C')?;
                conditions(f, c)
            }
            Modifier::Replace(rules) => {
                f.write_str("V{")?;
                for (i, r) in rules.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    write!(f, "{}{}={}", op(r.from.op), r.from.value, r.to)?;
                }
                f.write_char('}')
            }
            Modifier::Reroll {
                conditions: c,
                limit,
            } => {
                f.write_char('R')?;
                conditions(f, c)?;
                limit.map_or(Ok(()), |n| write!(f, "{n}"))
            }
            Modifier::RerollOnce(c) => {
                f.write_str("ro")?;
                conditions(f, c)
            }
            Modifier::Explode(c) => {
                f.write_char('!')?;
                c.as_ref().map_or(Ok(()), |c| conditions(f, c))
            }
            Modifier::Compound(d) => {
                f.write_str("!!")?;
                depth(f, d)
            }
            Modifier::Penetrate(d) => {
                f.write_str("!p")?;
                depth(f, d)
            }
            Modifier::ExplodeSequence(sizes) => {
                let list: Vec<String> = sizes.iter().map(ToString::to_string).collect();
                write!(f, "!s{{{}}}", list.join(","))
            }
            Modifier::Inflation => f.write_str("!i"),
            Modifier::Reduction => f.write_str("!r"),
            Modifier::WildDie => f.write_char('W'),
            Modifier::Unique(exempt) if exempt.is_empty() => f.write_char('U'),
            Modifier::Unique(exempt) => {
                let list: Vec<String> = exempt.iter().map(ToString::to_string).collect();
                write!(f, "U{{{}}}", list.join(","))
            }
            Modifier::DropLowest(n) => count(f, "L", *n),
            Modifier::DropHighest(n) => count(f, "H", *n),
            Modifier::DropIf(c) => {
                f.write_char('D')?;
                conditions(f, c)
            }
            Modifier::Keep(n) => count(f, "K", *n),
            Modifier::KeepLowest(n) => count(f, "kl", *n),
            Modifier::KeepMiddle(n) => count(f, "KM", *n),
            Modifier::Count(c) => {
                f.write_char('#')?;
                conditions(f, c)
            }
            Modifier::CountSuccesses {
                at_least,
                botch: None,
            } => write!(f, "S{{{at_least}}}"),
            Modifier::CountSuccesses {
                at_least,
                botch: Some(b),
            } => write!(f, "S{{{at_least},{b}}}"),
            Modifier::CountFailures(n) => write!(f, "F{{{n}}}"),
            Modifier::MarginOfSuccess(n) => write!(f, "ms{{{n}}}"),
            Modifier::Sort(SortOrder::Ascending) => f.write_str("sa"),
            Modifier::Sort(SortOrder::Descending) => f.write_str("sd"),
            Modifier::Multiply(n) => write!(f, "*{n}"),
            Modifier::MultiplyTotal(n) => write!(f, "**{n}"),
            Modifier::Plus(n) => write!(f, "+{n}"),
            Modifier::Minus(n) => write!(f, "-{n}"),
            Modifier::IntegerDivide(n) => write!(f, "//{n}"),
            Modifier::Modulo(n) => write!(f, "%{n}"),
        }
    }
}

impl fmt::Display for Notation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, e) in self.expressions.iter().enumerate() {
            match (i, e.sign) {
                (_, Sign::Minus) => f.write_char('-')?,
                (0, Sign::Plus) => {}
                (_, Sign::Plus) => f.write_char('+')?,
            }
            write!(f, "{}", e.die)?;
            for m in &e.modifiers {
                write!(f, "{m}")?;
            }
            if let Some(text) = &e.annotation {
                write!(f, "[{text}]")?;
            }
        }
        for n in &self.repeats {
            write!(f, "x{n}")?;
        }
        Ok(())
    }
}
