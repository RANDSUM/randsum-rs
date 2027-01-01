//! `src/lexicon.rs` is generated from the specification's lexicon,
//! `spec/lexicon/v<version>.json`: the tokens of Appendix A with the operand each
//! takes, and the faceted record of every modifier (Appendix C). The same file
//! generates the TypeScript roller's lexer, so the two read notation alike.
//!
//! This test fails when the generated file is stale. To regenerate it:
//!
//! ```sh
//! RDN_REGEN=1 cargo test --test lexicon
//! ```

use serde_json::Value;
use std::fmt::Write as _;
use std::fs;

fn source() -> String {
    format!("spec/lexicon/v{}.json", randsum::SPEC_VERSION)
}
const TARGET: &str = "src/lexicon.rs";

/// `Margin of Success` → `MarginOfSuccess`, `mod-keep-lowest` → `ModKeepLowest`.
fn camel(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            let first = chars.next().unwrap().to_ascii_uppercase();
            std::iter::once(first).chain(chars).collect::<String>()
        })
        .collect()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn str_list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| format!("{s:?}")).collect();
    format!("&[{}]", quoted.join(", "))
}

fn verb(name: &str) -> String {
    match name {
        // A macro has no verb; the tables show Dispatch to mark it (Appendix B).
        "None" | "Dispatch" => "None".to_owned(),
        v => format!("Some(Verb::{v})"),
    }
}

#[allow(clippy::too_many_lines)]
fn generate(lexicon: &Value) -> String {
    let mut out = String::new();
    let version = lexicon["specVersion"].as_str().unwrap();
    writeln!(
        out,
        "//! The vocabulary of RDN {version}: every token of Appendix A and every modifier's\n\
         //! record (Appendix B).\n\
         //!\n\
         //! Generated from `spec/lexicon/v{version}.json` by `tests/lexicon.rs`. Do not edit: run\n\
         //! `RDN_REGEN=1 cargo test --test lexicon`.\n\
         \n\
         use crate::classify::{{Channel, Stage, Verb}};\n\
         use crate::model::BinaryOp;\n"
    )
    .unwrap();

    // Features: ModifierKind and its records.
    let features = lexicon["features"].as_array().unwrap();
    writeln!(
        out,
        "/// A modifier, alias, macro or directive (Appendix B).\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n\
         #[non_exhaustive]\n\
         pub enum ModifierKind {{"
    )
    .unwrap();
    for f in features {
        let name = f["name"].as_str().unwrap();
        writeln!(out, "    /// {name}.\n    {},", camel(name)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(
        out,
        "/// What a modifier is (Appendix B), as the lexicon spells it.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub(crate) enum RawStatus {{\n    Primitive,\n    Alias(ModifierKind),\n    Operator(BinaryOp),\n    Macro,\n    Directive,\n}}\n\n\
         /// One modifier's record.\n\
         #[derive(Clone, Copy, Debug)]\n\
         pub(crate) struct Feature {{\n    pub name: &'static str,\n    pub status: RawStatus,\n    pub stage: Stage,\n    pub verb: Option<Verb>,\n    pub channel: Channel,\n    pub section: &'static str,\n}}\n"
    )
    .unwrap();

    writeln!(
        out,
        "impl ModifierKind {{\n    /// Every kind, in the order of Appendix B.\n    pub const ALL: [ModifierKind; {}] = [",
        features.len()
    )
    .unwrap();
    for f in features {
        writeln!(out, "        Self::{},", camel(f["name"].as_str().unwrap())).unwrap();
    }
    writeln!(
        out,
        "    ];\n\n    #[allow(clippy::too_many_lines)]\n    pub(crate) const fn feature(self) -> Feature {{\n        match self {{"
    )
    .unwrap();
    for f in features {
        let name = f["name"].as_str().unwrap();
        let status = match f["status"].as_str().unwrap() {
            // An alias of an operator (Margin of Success of Minus) names no modifier.
            "alias" => match f["aliasOf"].as_str().unwrap() {
                "Plus" => "RawStatus::Operator(BinaryOp::Add)".to_owned(),
                "Minus" => "RawStatus::Operator(BinaryOp::Subtract)".to_owned(),
                "Multiply" => "RawStatus::Operator(BinaryOp::Multiply)".to_owned(),
                of => format!("RawStatus::Alias(Self::{})", camel(of)),
            },
            s => format!("RawStatus::{}", camel(s)),
        };
        let stage = match f["stage"].as_u64().unwrap() {
            1 => "One",
            2 => "Two",
            _ => "Three",
        };
        writeln!(
            out,
            "            Self::{} => Feature {{\n                name: {name:?},\n                status: {status},\n                stage: Stage::{stage},\n                verb: {},\n                channel: Channel::{},\n                section: {:?},\n            }},",
            camel(name),
            verb(f["verb"].as_str().unwrap()),
            camel(f["channel"].as_str().unwrap()),
            f["section"].as_str().unwrap(),
        )
        .unwrap();
    }
    writeln!(out, "        }}\n    }}\n}}\n").unwrap();

    // Tokens: a retired one is reserved (Section 4.5), so it matches nothing.
    let tokens: Vec<&Value> = lexicon["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t.get("retired").is_none())
        .collect();
    let mut operands: Vec<String> = lexicon["operands"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    operands.sort();
    writeln!(
        out,
        "/// The operand a token takes after its literal; `Opt` marks an optional one.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub(crate) enum Operand {{"
    )
    .unwrap();
    for o in &operands {
        let name = if let Some(base) = o.strip_suffix('?') {
            format!("{}Opt", camel(base))
        } else {
            camel(o)
        };
        writeln!(out, "    /// `{o}`.\n    {name},").unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    let mut rules: Vec<String> = Vec::new();
    for t in &tokens {
        let r = t["rule"].as_str().unwrap().to_owned();
        if !rules.contains(&r) {
            rules.push(r);
        }
    }
    writeln!(
        out,
        "/// The Appendix A rule a token derives from.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub(crate) enum Rule {{"
    )
    .unwrap();
    for r in &rules {
        writeln!(out, "    /// `{r}`.\n    {},", camel(r)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(
        out,
        "/// What a token is.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub(crate) enum TokenKind {{\n    Die,\n    Modifier,\n    Alternative,\n    Operator,\n    Function,\n    Group,\n    Directive,\n    Annotation,\n}}\n\n\
         /// One token: literals matched without regard to case (Section 4.2), then an operand.\n\
         #[derive(Clone, Copy, Debug)]\n\
         pub(crate) struct Token {{\n    pub rule: Rule,\n    pub kind: TokenKind,\n    pub feature: &'static str,\n    pub literals: &'static [&'static str],\n    pub operand: Operand,\n    /// The lowest conformance level that requires it (Table 11.1).\n    #[allow(dead_code)]\n    pub level: u8,\n    /// Where the specification defines it.\n    #[allow(dead_code)]\n    pub section: &'static str,\n    /// The token does not match when one of these follows its literal.\n    pub not_before: &'static [&'static str],\n    /// With no operand written, one of these after the literal is an error (P3).\n    pub reject_before: &'static [&'static str],\n    /// The token follows only these rules.\n    pub after: &'static [Rule],\n    /// The token matches only where nothing but more of it follows.\n    pub trailing: bool,\n}}\n\n\
         /// Every token, in the lexicon's order: of two matches of one length, the first wins.\n\
         pub(crate) static TOKENS: [Token; {}] = [",
        tokens.len()
    )
    .unwrap();
    for t in &tokens {
        let operand = t["operand"].as_str().unwrap();
        let operand = if let Some(base) = operand.strip_suffix('?') {
            format!("{}Opt", camel(base))
        } else {
            camel(operand)
        };
        let after: Vec<String> = strs(&t["after"])
            .iter()
            .map(|r| format!("Rule::{}", camel(r)))
            .collect();
        writeln!(
            out,
            "    Token {{\n        rule: Rule::{},\n        kind: TokenKind::{},\n        feature: {:?},\n        literals: {},\n        operand: Operand::{operand},\n        level: {},\n        section: {:?},\n        not_before: {},\n        reject_before: {},\n        after: &[{}],\n        trailing: {},\n    }},",
            camel(t["rule"].as_str().unwrap()),
            camel(t["kind"].as_str().unwrap()),
            t["feature"].as_str().unwrap(),
            str_list(&strs(&t["literals"])),
            t["level"],
            t["section"].as_str().unwrap(),
            str_list(&strs(&t["notBefore"])),
            str_list(&strs(&t["rejectBefore"])),
            after.join(", "),
            t["trailing"].as_bool().unwrap_or(false),
        )
        .unwrap();
    }
    writeln!(out, "];").unwrap();
    out
}

#[test]
fn the_lexicon_is_generated_from_the_spec() {
    let lexicon: Value =
        serde_json::from_str(&fs::read_to_string(source()).expect("the lexicon")).unwrap();
    assert_eq!(lexicon["specVersion"], randsum::SPEC_VERSION);
    let generated = generate(&lexicon);
    if std::env::var_os("RDN_REGEN").is_some() {
        fs::write(TARGET, &generated).unwrap();
        return;
    }
    let current = fs::read_to_string(TARGET).unwrap_or_default();
    assert!(
        current == generated,
        "{TARGET} is stale: run `RDN_REGEN=1 cargo test --test lexicon`"
    );
}

/// The whitespace characters the lexicon names are exactly the four of Section 4.3.
#[test]
fn the_lexicon_names_the_whitespace_of_section_4_3() {
    let lexicon: Value = serde_json::from_str(&fs::read_to_string(source()).unwrap()).unwrap();
    let mut ws = strs(&lexicon["whitespace"]);
    ws.sort();
    assert_eq!(ws, ["\t", "\n", "\r", " "]);
}
