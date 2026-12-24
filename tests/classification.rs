//! The faceted classification (Section 3, Appendices A to C), checked against
//! the crate's own metadata and against how each modifier behaves.

mod support;

use randsum::ModifierKind::{self, *};
use randsum::{Channel, Stage, Status, Verb};
use support::{kinds, rolled};

/// Appendix C, one row per kind: status, stage, verb, channel, priority.
const TABLE: [(ModifierKind, Status, Stage, Option<Verb>, Channel, u8); 26] = [
    (
        Cap,
        Status::Primitive,
        Stage::One,
        Some(Verb::Clamp),
        Channel::Pool,
        10,
    ),
    (
        Replace,
        Status::Primitive,
        Stage::One,
        Some(Verb::Map),
        Channel::Pool,
        30,
    ),
    (
        Reroll,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Substitute),
        Channel::Pool,
        40,
    ),
    (
        RerollOnce,
        Status::Alias(Reroll),
        Stage::Two,
        Some(Verb::Substitute),
        Channel::Pool,
        40,
    ),
    (
        Explode,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Generate),
        Channel::Pool,
        50,
    ),
    (
        Compound,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Accumulate),
        Channel::Pool,
        51,
    ),
    (
        Penetrate,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Accumulate),
        Channel::Pool,
        52,
    ),
    (
        ExplodeSequence,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Generate),
        Channel::Pool,
        53,
    ),
    (
        Inflation,
        Status::Alias(ExplodeSequence),
        Stage::Two,
        Some(Verb::Generate),
        Channel::Pool,
        53,
    ),
    (
        Reduction,
        Status::Alias(ExplodeSequence),
        Stage::Two,
        Some(Verb::Generate),
        Channel::Pool,
        53,
    ),
    (WildDie, Status::Macro, Stage::Two, None, Channel::Pool, 55),
    (
        Unique,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Substitute),
        Channel::Pool,
        60,
    ),
    (
        Drop,
        Status::Primitive,
        Stage::Two,
        Some(Verb::Filter),
        Channel::Pool,
        65,
    ),
    (
        Keep,
        Status::Alias(Drop),
        Stage::Two,
        Some(Verb::Filter),
        Channel::Pool,
        66,
    ),
    (
        KeepMiddle,
        Status::Alias(Drop),
        Stage::Two,
        Some(Verb::Filter),
        Channel::Pool,
        65,
    ),
    (
        Count,
        Status::Primitive,
        Stage::Three,
        Some(Verb::Reinterpret),
        Channel::Total,
        80,
    ),
    (
        CountSuccesses,
        Status::Alias(Count),
        Stage::Three,
        Some(Verb::Reinterpret),
        Channel::Total,
        80,
    ),
    (
        CountFailures,
        Status::Alias(Count),
        Stage::Three,
        Some(Verb::Reinterpret),
        Channel::Total,
        80,
    ),
    (
        Multiply,
        Status::Primitive,
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        85,
    ),
    (
        Plus,
        Status::Primitive,
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        90,
    ),
    (
        Minus,
        Status::Alias(Plus),
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        91,
    ),
    (
        MarginOfSuccess,
        Status::Alias(Plus),
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        91,
    ),
    (
        IntegerDivide,
        Status::Primitive,
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        93,
    ),
    (
        Modulo,
        Status::Primitive,
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        94,
    ),
    (
        Sort,
        Status::Directive,
        Stage::Three,
        None,
        Channel::Pool,
        95,
    ),
    (
        MultiplyTotal,
        Status::Alias(Multiply),
        Stage::Three,
        Some(Verb::Scale),
        Channel::Total,
        100,
    ),
];

/// [C#1] [C#2] [C#3] [C#4] [C#5] [C#6] [C#7] [C#8] [C#9] [C#10] [C#11] [C#12] [C#13] [C#14] [C#15] [C#16] [C#17]
/// [C#18] [C#19] [C#20] [C#21] [C#22] [C#23] [C#24] [C#25] [C#26] [C#27] [3.1#1] [3.1#2] [3.1#3] [3.1#4] [3.1#5]
/// Every modifier, alias and macro, and Sort, has the facets of Appendix C.
#[test]
fn appendix_c() {
    assert_eq!(ModifierKind::ALL.len(), TABLE.len());
    for (kind, status, stage, verb, channel, priority) in TABLE {
        assert_eq!(kind.status(), status, "{kind:?}");
        assert_eq!(kind.stage(), stage, "{kind:?}");
        assert_eq!(kind.verb(), verb, "{kind:?}");
        assert_eq!(kind.channel(), channel, "{kind:?}");
        assert_eq!(kind.priority(), priority, "{kind:?}");
    }
}

/// [A#1] [A#2] [A#3] [A#4] [A#5] [A#6] [A#7] [A#8] [A#9] [A#10] [A#11] [A#12] [A#13] [A#14] [A#15] [A#16]
/// [A#17] [A#18] [A#19] [A#20] [A#21] [A#22] [6.3#9] [6.3#10] Appendix A's priorities are labels: the
/// notation's order runs, whatever the labels say.
#[test]
fn appendix_a_priorities_do_not_order_execution() {
    let names = [
        (Cap, "Cap"),
        (Replace, "Replace"),
        (Reroll, "Reroll"),
        (Explode, "Explode"),
        (Compound, "Compound"),
        (Penetrate, "Penetrate"),
        (ExplodeSequence, "Explode Sequence"),
        (WildDie, "Wild Die"),
        (Unique, "Unique"),
        (Drop, "Drop"),
        (Keep, "Keep"),
        (Count, "Count"),
        (Multiply, "Multiply"),
        (Plus, "Plus"),
        (Minus, "Minus"),
        (IntegerDivide, "Integer Divide"),
        (Modulo, "Modulo"),
        (Sort, "Sort"),
        (MultiplyTotal, "Multiply Total"),
    ];
    for (kind, name) in names {
        assert_eq!(kind.name(), name);
    }
    // Drop (65) written before Explode (50) runs first.
    assert_eq!(rolled("4d6L!", &[1, 6, 3, 4, 2]).pool, [6, 3, 4, 2]);
    // Plus (90) written before Multiply (85) runs first.
    assert_eq!(rolled("2d6+3*2", &[3, 4]).total, Some(20));
}

/// [3.2#1] [3.2#2] [3.2#3] [3.2#4] [3.6#7] [3.6#8] [3.6#9] [B#1] [B#2] [B#3] [B#4] [B#5] [B#6] [B#7] [B#8]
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
    support::same_roll("2d6**3", "2d6*3", &[2, 5]);
    support::same_roll("5d10S{7}", "5d10#{>=7}", &[8, 1, 10, 7, 2]);
    support::same_roll("5d10S{7,2}", "5d10#{>=7,<=2}", &[8, 1, 10, 7, 2]);
    support::same_roll("5d10F{3}", "5d10#{<=3}", &[8, 1, 10, 7, 2]);
    support::same_roll("1d6!i", "1d6!s{8,10,12,20,100}", &[6, 8, 3]);
    support::same_roll("1d20!r", "1d20!s{12,10,8,6,4}", &[20, 12, 3]);
}

/// [3.3#1] [3.3#2] [3.3#3] [3.3#4] [3.4#1] [3.4#2] [3.4#3] [3.4#4] [3.4#5] [3.4#6] [3.4#7] [3.4#8] [3.4#9] [3.4#10] [3.4#11]
/// [3.5#1] [3.5#2] [3.5#3] [3.6#1] [3.6#2] [3.6#3] [3.6#4] [3.6#5] [3.6#6] [3.7#1] [3.7#2] [3.7#3] [3.7#4] [3.7#5] [3.7#6]
/// [3.7#7] [3.7#8] [3.7#9] [3.7#10] [3.7#11] [3.1#6] Stage fixes the channel, eight verbs each fit one stage, and a macro has none.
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

/// [3.6#10] [6.7.2#5] An alias runs where it is written; Keep Middle runs as Drop.
#[test]
fn an_alias_runs_where_written() {
    assert_eq!(kinds("5d6KM!"), [KeepMiddle, Explode]);
    assert_eq!(rolled("5d6KM!", &[1, 6, 3, 6, 2, 5]).pool, [3, 6, 2, 5]);
}

fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Pool => "Pool",
        Channel::Total => "Total",
    }
}

/// [6.4.2#1] [6.4.3#1] [6.5.2#1] [6.5.3#1] [6.5.4#1] [6.5.6#1] [6.5.7#1] [6.5.8#1] [6.5.9#1] [6.5.10#1]
/// [6.6.2#1] [6.6.3#1] [6.6.4#1] [6.6.5#1] [6.6.6#1] [6.7.1#9] [6.7.1#10] [6.7.3#5] [6.7.4#4] [6.7.4#5] [6.7.5#4]
/// [6.7.5#5] [6.7.6#5] [6.7.6#6] [6.7.7#5] [6.7.8#4] [6.7.9#4] [6.7.10#6] [6.8.1#1] [6.8.1#3] [4.1#1] [4.2#1]
/// [4.3#1] [4.4#1] Each section's classification line matches the crate's metadata.
#[test]
fn classification_lines() {
    let spec = support::spec();
    for (kind, status, stage, verb, channel, priority) in TABLE {
        if matches!(status, Status::Primitive | Status::Macro) {
            let line = format!(
                "`{} | Stage {} | {} | {} channel | Priority {priority}`",
                if status == Status::Macro {
                    "Macro"
                } else {
                    "Primitive"
                },
                stage as u8 + 1,
                verb.map_or("Dispatch".to_owned(), |v| format!("{v:?}")),
                channel_name(channel),
            );
            assert!(spec.contains(&line), "{kind:?}: {line}");
        }
    }
    assert_eq!(Sort.priority(), 95);
}
