//! The faceted classification (Section 3, Appendices A to C), checked against
//! the crate's own metadata and against how each modifier behaves.

mod support;

use randsum::ModifierKind::{self, *};
use randsum::{Channel, Stage, Status, Verb};
use support::{kinds, rolled};

/// The rows of the table that follows `heading` in the spec, split into cells.
fn table(heading: &str) -> Vec<Vec<String>> {
    let text = support::spec();
    let start = text.find(heading).expect("the appendix");
    text[start..]
        .lines()
        .skip_while(|l| !l.starts_with('|'))
        .take_while(|l| l.starts_with('|'))
        .skip(2)
        .map(|l| {
            l.trim_matches('|')
                .split(" | ")
                .map(|c| c.trim().to_owned())
                .collect()
        })
        .collect()
}

fn kind(name: &str) -> ModifierKind {
    *ModifierKind::ALL
        .iter()
        .find(|k| k.name() == name)
        .unwrap_or_else(|| panic!("no kind named {name}"))
}

fn stage_number(s: Stage) -> &'static str {
    match s {
        Stage::One => "1",
        Stage::Two => "2",
        Stage::Three => "3",
        other => panic!("no table names the stage {other:?}"),
    }
}

/// Every modifier, alias and macro has the facets of Appendix B. The crate's
/// records are generated from the lexicon; this reads them against the spec's own table.
#[test]
fn appendix_b() {
    let rows = table("## Appendix B");
    // Sort is a presentation directive, which the table leaves out.
    assert_eq!(rows.len(), ModifierKind::ALL.len() - 1);
    for row in rows {
        let k = kind(&row[0]);
        let status = match k.status() {
            Status::Alias(_) | Status::Operator(_) => "Alias",
            Status::Primitive => "Primitive",
            Status::Macro => "Macro",
            other => panic!("no row has the status {other:?}"),
        };
        assert_eq!(row[2], status, "{k:?}");
        assert_eq!(row[3], stage_number(k.stage()), "{k:?}");
        let verb = match k.verb() {
            Some(v) => format!("{v:?}"),
            None => "(Accumulate or Filter)".to_owned(),
        };
        assert_eq!(row[4], verb, "{k:?}");
        let channel = if k.stage() == Stage::Three {
            Channel::Total
        } else {
            Channel::Pool
        };
        assert_eq!(k.channel(), channel, "{k:?}");
        assert!(
            k.section() == row[6],
            "{k:?}: section {} vs {}",
            k.section(),
            row[6]
        );
    }
    assert_eq!(Sort.status(), Status::Directive);
    assert_eq!(
        MarginOfSuccess.status(),
        Status::Operator(randsum::BinaryOp::Subtract)
    );
    // The order written runs, whatever the stage.
    assert_eq!(rolled("4d6L!", &[1, 6, 3, 4, 2]).pool, [6, 3, 4, 2]);
    assert_eq!(rolled("1d6!C{>5}", &[6, 6, 2]).pool, [5, 5, 2]);
}

/// [B#1] [B#14] [B#15] [B#4] [B#5] [B#6] [B#7]
/// [B#9] [B#10] [B#11] [B#12] Three statuses; an alias has the facets of its primitive and rolls as its de-aliased form.
#[test]
fn aliases_inherit_their_primitive() {
    for kind in ModifierKind::ALL {
        if let Status::Alias(of) = kind.status() {
            assert!(
                matches!(of.status(), Status::Primitive),
                "{kind:?} de-aliases to a primitive"
            );
            assert_eq!(
                (kind.stage(), kind.verb(), kind.channel()),
                (of.stage(), of.verb(), of.channel())
            );
        }
    }
    let values = [2, 5, 3, 6, 4];
    support::same_roll("4d6K3", "4d6L1", &values);
    support::same_roll("4d6kl3", "4d6H1", &values);
    support::same_roll("5d6KM", "5d6LH", &values);
    support::same_roll("4d6ro{2}", "4d6R{2}1", &[2, 5, 3, 6, 4]);
    support::same_roll("2d6-3", "2d6+0-3", &[2, 5]);
    support::same_roll("2d6ms{3}", "2d6-3", &[2, 5]);
    support::same_roll("5d10S{7}", "5d10#{>=7}", &[8, 1, 10, 7, 2]);
    support::same_roll("5d10S{7,2}", "5d10#{>=7,<=2}", &[8, 1, 10, 7, 2]);
    support::same_roll("5d10F{3}", "5d10#{<=3}", &[8, 1, 10, 7, 2]);
    support::same_roll("1d6!i", "1d6!s{8,10,12,20,100}", &[6, 8, 3]);
    support::same_roll("1d20!r", "1d20!s{12,10,8,6,4}", &[20, 12, 3]);
}

///
///
/// Stage fixes the channel, eight verbs each fit one stage, and a macro has none.
#[test]
fn facets_combine_as_section_3_says() {
    let verbs: std::collections::HashSet<_> =
        ModifierKind::ALL.iter().filter_map(|k| k.verb()).collect();
    assert_eq!(verbs.len(), 8);
    for kind in ModifierKind::ALL {
        if kind == Sort {
            assert_eq!(kind.channel(), Channel::Pool);
            assert!(!kind.is_modifier());
            continue;
        }
        assert!(kind.is_modifier());
        let channel = if kind.stage() == Stage::Three {
            Channel::Total
        } else {
            Channel::Pool
        };
        assert_eq!(kind.channel(), channel, "{kind:?}");
        if let Some(verb) = kind.verb() {
            let stage = match verb {
                Verb::Clamp | Verb::Map => Stage::One,
                Verb::Scale | Verb::Reinterpret => Stage::Three,
                _ => Stage::Two,
            };
            assert_eq!(kind.stage(), stage, "{kind:?}");
        } else {
            assert_eq!(kind.status(), Status::Macro);
        }
    }
    // Wild Die dispatches to Accumulate, Filter or nothing, by the value rolled.
    assert_eq!(rolled("3d6W", &[3, 4, 6, 6, 2]).pool, [3, 4, 14]);
    assert_eq!(rolled("3d6W", &[3, 5, 1]).pool, [3]);
    assert_eq!(rolled("3d6W", &[3, 5, 4]).pool, [3, 5, 4]);
    // A Stage 1 modifier draws no value and keeps the size; Stage 3 changes no die.
    let capped = rolled("4d6C{>5}V{1=2}", &[6, 1, 3, 2]);
    assert_eq!((capped.pool.clone(), capped.draws), (vec![5, 2, 3, 2], 4));
    assert_eq!(
        rolled("4d6#{>3}*2+1//2%5", &[6, 1, 3, 2]).pool,
        [6, 1, 3, 2]
    );
}

/// [8.1#15] An alias runs where it is written; Keep Middle runs as Drop.
#[test]
fn an_alias_runs_where_written() {
    assert_eq!(kinds("5d6KM!"), [KeepMiddle, Explode]);
    assert_eq!(rolled("5d6KM!", &[1, 6, 3, 6, 2, 5]).pool, [3, 6, 2, 5]);
}
