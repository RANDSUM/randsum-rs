//! Claims about an implementation that the shared conformance vectors cannot
//! reach from outside: limits, the canonical form, octets, the random source
//! and how errors are signalled.

mod support;

use randsum::random::{DieSource, Faces, Replay, SystemRandom};
use randsum::{ErrorKind, Limits};
use support::{accepted, rejected, rolled};

/// [10.1#4] [10.1#5] [9#1] A limit can be changed but not removed; the defaults are the spec's values.
#[test]
fn limits_can_change_but_not_be_removed() {
    let notation = accepted("1d6!");
    let sixes = vec![6; 2000];
    let tight = Limits::default().explosions(3);
    let out = notation
        .roll_with(&mut Replay::new(sixes.clone()), tight)
        .unwrap();
    assert_eq!(out.evaluations[0].expressions[0].pool.len(), 4);
    let default = notation
        .roll_with(&mut Replay::new(sixes), Limits::default())
        .unwrap();
    assert_eq!(default.evaluations[0].expressions[0].pool.len(), 1001);
    // The bound on die rolls cannot be raised past 10,000,000.
    assert!(Limits::default().die_rolls(Limits::MAX_DIE_ROLLS).is_ok());
    assert_eq!(
        Limits::default()
            .die_rolls(Limits::MAX_DIE_ROLLS + 1)
            .unwrap_err()
            .kind(),
        ErrorKind::Limit
    );
    assert_eq!(
        Limits::default().die_rolls(u64::MAX).unwrap_err().kind(),
        ErrorKind::Limit
    );
}

/// [10.3#2] [10.3#4] [10.3#5] [10.3#6] The documented bound: 1,000,000 die rolls and a quantity of 10,000.
#[test]
fn the_bound_on_die_rolls() {
    rejected("10000d6x1001");
    rejected("10001d6");
    accepted("10000d6");
    // Reached during evaluation: each explosion is a die roll.
    let small = Limits::default().die_rolls(10).unwrap();
    let err = accepted("5d6!")
        .roll_with(&mut Replay::new(vec![6; 20]), small)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit);
}

/// [11.6#1] [11.6#2] [9#3] The canonical form re-parses to the same roll and renders the RDN form.
#[test]
fn canonical_form() {
    for (input, canonical) in [
        ("z6", "1z6"),
        ("4d6L!", "4d6L!"),
        ("4d6!L", "4d6!L"),
        ("2D6+3[fire]", "2d6[fire]+3"),
        ("4d6dh", "4d6H"),
        ("1d20r<3", "1d20ro{<3}"),
        ("5d10x10cs>=8", "5d10!{10}#{>=8}"),
        ("4d10min3", "4d10C{<3}"),
        ("4d6cs6df1", "4d6S{6,1}"),
        ("2d20kh1", "2d20K"),
        ("d{fire, ice}", "1d{fire,ice}"),
        ("4d6Lx2x3", "4d6Lx2x3"),
        ("-1d6+2-1d4", "-1d6+2-1d4"),
        ("( 1d8 + 4 ) * 2", "(1d8+4)*2"),
        ("2d6+3*2+1", "2d6+3*2+1"),
        ("FLOOR( (1d20-10) / 2 )", "floor((1d20-10)/2)"),
        ("abs(1d6-4)", "abs(1d6-4)"),
        ("6d10#{>=7,10*2}", "6d10#{>=7,10*2}"),
        ("4d6#{6*1}", "4d6#{6}"),
        ("{4d6, 3d8}kh", "{4d6,3d8}K"),
        ("3d6sf<3", "3d6sf{<3}"),
        ("4d6df", "4d6df{1}"),
        ("1d20ms<=15", "1d20ms{<15}"),
        ("6d10xo", "6d10!o"),
        ("6d10x5=10", "6d10!5{=10}"),
        ("4dcc", "4dc#{=1}"),
    ] {
        let parsed = accepted(input);
        assert_eq!(parsed.to_string(), canonical, "{input}");
        assert_eq!(
            accepted(canonical),
            parsed,
            "{canonical} re-parses to {input}"
        );
    }
}

/// [4.1#1] [4.1#2] [4.1#3] [12#3] Octets are UTF-8, and ill-formed UTF-8 is rejected, never repaired.
#[test]
fn octets_are_utf8() {
    assert!(randsum::parse_bytes(b"2d6[fire]").is_ok());
    assert!(randsum::parse_bytes("2d6[f\u{00e9}u]".as_bytes()).is_ok());
    for bad in [
        &b"2d6[\xff]"[..],
        b"2d6[\xc3]",
        b"2d6[\xed\xa0\x80]",
        b"\xef\xbb",
    ] {
        assert!(randsum::parse_bytes(bad).is_err(), "{bad:?}");
    }
}

/// [12#11] A byte order mark before UTF-8 octets is the stream's, not the notation's.
#[test]
fn a_byte_order_mark_on_octets() {
    assert!(randsum::parse_bytes(b"\xef\xbb\xbf2d6").is_ok());
    rejected("\u{feff}2d6");
}

/// [10.4#5] [10.4#1] [10.4#4] Errors are a `Result`: a rejected notation or a failed roll returns no result.
#[test]
fn errors_are_results() {
    assert_eq!(rejected("4d").kind(), ErrorKind::Syntax);
    assert_eq!(rejected("2d6L2").kind(), ErrorKind::Invalid);
    let err = support::roll_error("3d6U", &[3, 3, 3, 3, 3, 3]);
    assert_eq!(err.kind(), ErrorKind::Source);
}

/// [13.4#1] [13.4#2] [13.4#3] [13.4#4] [4.1#6] [6.2#5] [4.1#3] [4.2#3] [6.2#6] Faces are drawn uniformly, with no remainder bias.
#[test]
fn the_random_source_is_uniform() {
    let mut rng = SystemRandom::seeded(7);
    // A range that does not divide 2^64 shows remainder bias if the mapping has it.
    let n = (1u64 << 63) + (1u64 << 62);
    let low = (0..20_000).filter(|_| rng.below(n) < n / 2).count();
    assert!(
        (9_500..10_500).contains(&low),
        "{low} of 20000 in the lower half"
    );
    let mut counts = [0u32; 6];
    for _ in 0..60_000 {
        counts[usize::try_from(rng.pick(Faces::Range { low: 1, high: 6 }).unwrap()).unwrap()] += 1;
    }
    assert!(
        counts.iter().all(|&c| (9_400..10_600).contains(&c)),
        "{counts:?}"
    );
    let ones = (0..30_000)
        .filter(|_| rolled_at(&mut rng, "d{1,1,2}") == 1)
        .count();
    assert!(
        (19_400..20_600).contains(&ones),
        "d{{1,1,2}} shows 1 two times in three: {ones}"
    );
}

fn rolled_at(rng: &mut SystemRandom, notation: &str) -> i64 {
    match &randsum::roll_with(notation, rng).unwrap().evaluations[0].expressions[0].pool[0] {
        randsum::Value::Int(n) => *n,
        randsum::Value::Text(_) => unreachable!(),
    }
}

/// [4.4#6] [4.4#7] [4.4#8] [4.4#9] [4.4#10] A draw pass is a uniform permutation, reshuffled once exhausted.
#[test]
fn draw_dice_shuffle_without_bias() {
    let mut rng = SystemRandom::seeded(11);
    let mut orders = std::collections::HashMap::new();
    for _ in 0..24_000 {
        let roll = randsum::roll_with("3DD3", &mut rng).unwrap();
        *orders
            .entry(format!("{:?}", roll.evaluations[0].expressions[0].pool))
            .or_insert(0u32) += 1;
    }
    assert_eq!(orders.len(), 6);
    assert!(
        orders.values().all(|&c| (3_700..4_300).contains(&c)),
        "{orders:?}"
    );
    for _ in 0..100 {
        let pool = support::rolled_at_random("8DD6").pool;
        let mut first: Vec<i64> = pool[..6].to_vec();
        first.sort_unstable();
        assert_eq!(first, [1, 2, 3, 4, 5, 6]);
        assert_ne!(pool[6], pool[7], "a new pass draws distinct values");
    }
}

/// [4.4#6] [4.4#7] [13.1#1] [13.1#2] A draw costs the same however many sides the die has,
/// so the largest draw the limits allow rolls quickly, and each pass still repeats no value.
#[test]
fn a_large_draw_is_quick() {
    let start = std::time::Instant::now();
    let roll = randsum::roll_with("10000DD1000000x10", &mut SystemRandom::seeded(3)).unwrap();
    assert!(
        start.elapsed() < std::time::Duration::from_secs(10),
        "took {:?}",
        start.elapsed()
    );
    assert_eq!(roll.evaluations.len(), 10);
    for e in &roll.evaluations {
        let pool = &e.expressions[0].pool;
        let distinct: std::collections::HashSet<_> = pool
            .iter()
            .map(|v| match v {
                randsum::Value::Int(n) => *n,
                other @ randsum::Value::Text(_) => {
                    panic!("a draw die shows integers, not {other:?}")
                }
            })
            .collect();
        assert_eq!((pool.len(), distinct.len()), (10_000, 10_000));
    }
}

/// [C3.3#11] [13.4#9] [13.4#5] [13.4#6] [13.4#7] [13.4#10] A caller that supplies the source chooses every result;
/// the default source is documented as not cryptographically secure.
#[test]
fn the_caller_chooses_the_source() {
    struct Always(u64);
    impl DieSource for Always {
        fn pick(&mut self, _: Faces<'_>) -> Result<u64, randsum::Error> {
            Ok(self.0)
        }
    }
    assert_eq!(
        randsum::roll_with("3d6", &mut Always(5)).unwrap().total(),
        Some(18)
    );
    let docs = include_str!("../src/random.rs");
    assert!(docs.contains("not cryptographically secure"));
}

/// [13.1#1] [13.1#2] [13.1#3] [13.1#4] [13.6#2] A short notation can ask for billions of rolls; it is refused before rolling.
#[test]
fn resource_exhaustion() {
    rejected("10000d1000000!x1000");
    // Input length is bounded too.
    rejected(&format!("1d6{}", "+1".repeat(600)));
}

/// [13.2#2] [13.2#3] [10.3#8] [10.3#9] Integers that would overflow are an error, never a wrapped value.
#[test]
fn overflow_is_an_error() {
    rejected("1d6+99999999999999999999");
    assert_eq!(
        support::roll_error("1d6*9223372036854775807", &[6]).kind(),
        ErrorKind::Evaluation
    );
    let err = support::roll_error("1d1000000!!*9223372036854775807", &[1_000_000, 1]);
    assert_eq!(err.kind(), ErrorKind::Evaluation);
    let err = support::roll_error(
        "floor(1d6/9223372036854775807*9223372036854775807*9223372036854775807)",
        &[6],
    );
    assert_eq!(err.kind(), ErrorKind::Evaluation);
}

/// [4.1#9] [13.3#1] [13.3#2] [13.3#3] [13.3#4] [13.3#5] [13.3#6] [13.3#7] [13.3#8] [13.3#9] [13.3#10] [13.3#11] [13.3#12]
/// Annotation and face text come back as data, never interpreted; bidirectional format characters are allowed.
#[test]
fn untrusted_text_is_returned_as_data() {
    let out = rolled("1d20[= 20 (natural)]", &[3]);
    assert_eq!(
        out.roll.evaluations[0].expressions[0].annotation.as_deref(),
        Some("= 20 (natural)")
    );
    assert_eq!(out.total, Some(3));
    accepted("1d6[<script>&\"'</script>]");
    accepted("1d6[\u{202e}gnihton\u{202c}]");
    accepted("d{\u{2067}a\u{2069},b}");
    rejected("1d6[a\u{0007}b]");
}

/// [13.5#3] The library logs, stores and forwards nothing: it writes to no stream, and its
/// errors never repeat annotation or face text, so a caller's diagnostics carry none of it.
#[test]
fn untrusted_text_stays_out_of_diagnostics() {
    // The library is src/*.rs; src/bin/ is the adapter, which writes its answers.
    for entry in std::fs::read_dir("src").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let (text, file) = (std::fs::read_to_string(&path).unwrap(), path.display());
        for writer in [
            "print!(",
            "println!(",
            "eprint!(",
            "eprintln!(",
            "dbg!(",
            "std::io::",
            "std::fs::",
            "std::net::",
        ] {
            assert!(!text.contains(writer), "{file} uses {writer}");
        }
    }
    for notation in [
        "1d6[hunter2]q",
        "1d6[hunter2]+",
        "1d6[hunter2",
        "2d{hunter2,b}L",
        "2d{hunter2,b}+1",
        "d{hunter2,}",
        "1d6[hunter2\u{0007}]",
    ] {
        let e = rejected(notation);
        assert!(!e.to_string().contains("hunter2"), "{notation}: {e}");
        assert!(!e.message().contains("hunter2"), "{notation}: {e}");
    }
}

/// [6.2#11] A die with string faces takes no modifier.
#[test]
fn string_faces_take_no_modifier() {
    accepted("2d{fire,ice}");
    accepted("2d{fire,ice}[element]");
    rejected("2d{fire,ice}L");
    rejected("2d{fire,ice}U");
}

/// [6.3#8] [5.3#33] [8.2#7] Notation is the one input: there is no options object, so no
/// order of options to keep, and several independent rolls are several calls, never a
/// comma-separated string.
#[test]
fn notation_is_the_only_input() {
    rejected("1d20+5, 2d6");
    assert_eq!(rolled("1d20+5", &[10]).total, Some(15));
    assert_eq!(rolled("2d6", &[3, 4]).total, Some(7));
}

/// [5.7#12] A repeated notation has one result per evaluation and no combined total.
#[test]
fn a_repeat_has_no_combined_total() {
    let roll = randsum::roll_with("1d6x3", &mut Replay::new(vec![1, 2, 3])).unwrap();
    assert_eq!(roll.evaluations.len(), 3);
    assert_eq!(roll.total(), None);
    let totals: Vec<_> = roll.evaluations.iter().map(|e| e.total).collect();
    assert_eq!(totals, [Some(1), Some(2), Some(3)]);
}

/// [10.4#2] Invalid notation is rejected before any die is rolled.
#[test]
fn invalid_notation_rolls_nothing() {
    for notation in ["4d6L!+2L", "(1d6+2", "{1d6,1d8}!", "4d6sf{<3}#{>4}", "2*3"] {
        let mut source = Replay::new(Vec::new());
        let err = randsum::roll_with(notation, &mut source).unwrap_err();
        assert_ne!(
            err.kind(),
            ErrorKind::Source,
            "{notation} rolled before rejecting"
        );
        assert_eq!(source.calls(), 0, "{notation}");
    }
}

/// Readings this crate takes where the specification leaves room. The TypeScript
/// roller (RANDSUM/randsum main) reads each the same way.
#[test]
fn readings_where_the_spec_leaves_room() {
    // `x` and digits before `)` or `}` is followed by more notation, so it explodes
    // (Section 8.8, P9).
    assert_eq!(rolled("(2d20x6)", &[6, 2, 3]).pool, [6, 2, 3]);
    assert_eq!(rolled("{2d20x6}", &[6, 2, 3]).total, Some(11));
    // An exact `x` face is checked against 1 to S only on dice numbered 1 to S (8.9),
    // as the TypeScript roller also rules.
    accepted("4dFx2=1");
    accepted("3dcx1");
    // `min` and `max` make one Cap, so nothing of the pool phase may split them (6.9),
    // as the TypeScript roller also rules.
    rejected("1d6min2R{1}max5");
    accepted("1d6min2max5R{1}");
    // A pool group's members are its dice for Keep and Drop, so the die-expression
    // rules reach it (6.5.4, 6.9), as the TypeScript roller also rules.
    rejected("{1d6,1d6,1d6}K2kl");
    rejected("{1d6,1d6}KK");
    rejected("{2d6}L");
    rejected("{1d6,1d8}L2");
    assert_eq!(rolled("{1d6,1d6,1d6}LH", &[1, 5, 3]).total, Some(3));
    // Keep Middle and Keep with another modifier between them: no rule forbids it.
    accepted("4d10KM!{>5}K2");
}

/// [C3.1#15] [C3.1#18] [C3.1#23] [C3.1#37] In this crate's own interface a roll record is
/// each [`randsum::ExpressionRoll`]'s steps and the evaluation's expression tree.
#[test]
fn a_roll_records_each_step_and_the_arithmetic() {
    use randsum::{ModifierKind, NodeKind, Value};
    let roll = accepted("4d6R{<3}L")
        .roll_with(&mut Replay::new(vec![1, 5, 4, 4, 4]), Limits::default())
        .unwrap();
    let e = &roll.evaluations[0];
    let steps = &e.expressions[0].steps;
    let pools: Vec<Vec<Value>> = steps.iter().map(|s| s.pool.clone()).collect();
    let ints = |v: &[i64]| v.iter().map(|&n| Value::Int(n)).collect::<Vec<_>>();
    assert_eq!(
        pools,
        vec![ints(&[1, 5, 4, 4]), ints(&[4, 5, 4, 4]), ints(&[5, 4, 4])]
    );
    assert_eq!(
        steps.iter().map(|s| s.modifier).collect::<Vec<_>>(),
        vec![None, Some(ModifierKind::Reroll), Some(ModifierKind::Drop)]
    );
    assert_eq!(steps[2].origins, vec![Some(1), Some(2), Some(3)]);
    assert_eq!(e.expression.kind, NodeKind::Dice(0));
    assert_eq!(e.expression.value, Some(13));

    let roll = accepted("(1d8+4)*2")
        .roll_with(&mut Replay::new(vec![5]), Limits::default())
        .unwrap();
    let NodeKind::Operation { left, right, .. } = &roll.evaluations[0].expression.kind else {
        panic!("an operation");
    };
    assert_eq!(roll.evaluations[0].expression.value, Some(18));
    assert!(matches!(left.kind, NodeKind::Parenthesis(_)) && left.value == Some(9));
    assert_eq!((&right.kind, right.value), (&NodeKind::Number, Some(2)));
}

/// [C3.2#23] [12#15] A draw die's first step reads as values drawn without replacement;
/// the shared tests can't replay a draw, so it is checked here. Each step carries its
/// sentence in [`randsum::Step::description`], in English only.
#[test]
fn a_draw_describes_its_values() {
    let roll = accepted("3DD6")
        .roll_with(&mut Replay::new(vec![2, 5, 1]), Limits::default())
        .unwrap();
    assert_eq!(
        roll.evaluations[0].expressions[0].steps[0].description,
        "Draw 3 values from 1 to 6 without replacement"
    );
    let roll = accepted("1DD6")
        .roll_with(&mut Replay::new(vec![2]), Limits::default())
        .unwrap();
    assert_eq!(
        roll.evaluations[0].expressions[0].steps[0].description,
        "Draw 1 value from 1 to 6 without replacement"
    );
}

/// An operator written twice reads once, with the bound that matches more values,
/// and Cap with the bound that holds (RDN 0.13.0 rev. 2, Section 10.9.2).
#[test]
fn a_repeated_bound_reads_once() {
    let described = |notation: &str, rolls: Vec<i64>| {
        accepted(notation)
            .roll_with(&mut Replay::new(rolls), Limits::default())
            .unwrap()
            .evaluations[0]
            .expressions[0]
            .steps[1]
            .description
            .clone()
    };
    assert_eq!(
        described("4d6D{>4,>2}", vec![1, 2, 5, 6]),
        "Drop dice showing more than 2"
    );
    assert_eq!(
        described("4d6D{<2,<4}", vec![1, 2, 5, 6]),
        "Drop dice showing less than 4"
    );
    assert_eq!(described("4d6C{>5,>3}", vec![1, 2, 5, 6]), "Cap dice at 3");
    assert_eq!(
        described("4d6C{<2,<3}", vec![1, 2, 5, 6]),
        "Raise dice to at least 3"
    );
}

/// RDN 1.0.0: a rounding function divides exactly and rounds once (Section 5.4); the
/// record holds the fraction in lowest terms and the function's node.
#[test]
fn functions_round_exact_fractions() {
    use randsum::{Fraction, Function, NodeKind};
    let total = |n: &str, r: &[i64]| rolled(n, r).total;
    assert_eq!(total("floor((1d20-10)/2)", &[9]), Some(-1));
    assert_eq!(total("(1d20-10)//2", &[9]), Some(0));
    assert_eq!(total("ceil(1d20/3)", &[10]), Some(4));
    assert_eq!(total("round(1d6/4)", &[2]), Some(1));
    assert_eq!(total("round(-1d6/4)", &[2]), Some(-1));
    assert_eq!(total("round(1d6/4)", &[1]), Some(0));
    assert_eq!(total("abs(1d6-5)", &[2]), Some(3));
    assert_eq!(total("floor(1d6/2/2)", &[6]), Some(1));
    assert_eq!(total("floor(1d6/4+1d6/4)", &[3, 3]), Some(1));
    assert_eq!(total("2*ceil(1d6/2)+1", &[5]), Some(7));
    assert_eq!(total("{floor(1d6/2),1}K", &[6]), Some(3));
    let roll = accepted("floor(1d6/4)")
        .roll_with(&mut Replay::new(vec![3]), Limits::default())
        .unwrap();
    let node = &roll.evaluations[0].expression;
    let NodeKind::Function { function, operand } = &node.kind else {
        panic!("a function node");
    };
    assert_eq!((*function, node.value), (Function::Floor, Some(0)));
    assert_eq!(operand.value, None);
    assert_eq!(
        operand.fraction,
        Some(Fraction {
            numerator: 3,
            denominator: 4
        })
    );
    assert_eq!(
        support::roll_error("floor(1d6/(1d2-1))", &[3, 1]).kind(),
        ErrorKind::Evaluation
    );
    for bad in [
        "1d6/2",
        "abs(1d6/2)",
        "floor (1d6/2)",
        "floor(1d6/2)L",
        "floor(1d6/2)[x]",
        "floor(1d6/0)",
        "floor(7/2)",
        "floor()",
        "max(1d6,3)",
        "{1d6/2,1}K",
    ] {
        rejected(bad);
    }
    accepted("abs(floor(1d6/2))");
    accepted("floor(7/2)+1d6");
}

/// RDN 1.0.0: Count weights a condition with `*W`, a die counting the largest weight it
/// matches (Section 8.8.1).
#[test]
fn weighted_counts() {
    let t = |n: &str, r: &[i64]| rolled(n, r).total;
    assert_eq!(t("6d10#{>=7,10*2}", &[10, 8, 3, 7, 10, 1]), Some(6));
    assert_eq!(t("4d10#{>=7*2,10*3}", &[10, 8, 3, 7]), Some(7));
    assert_eq!(t("4d10#{>=7,10*2,<=1*2}", &[10, 8, 1, 1]), Some(-1));
    for bad in [
        "4d6#{6*0}",
        "5d10S{7*2}",
        "4d6R{1*2}",
        "5d10cs>=7*2",
        "4d6sf{1*2}",
    ] {
        rejected(bad);
    }
    let roll = accepted("6d10#{>=7,10*2}")
        .roll_with(
            &mut Replay::new(vec![10, 8, 3, 7, 10, 1]),
            Limits::default(),
        )
        .unwrap();
    assert_eq!(
        roll.evaluations[0].expressions[0].steps[1].description,
        "Count dice showing 10, or 7 or more, dice showing 10 counting 2 each"
    );
}

/// RDN 1.0.0: a pool group of one member takes no Keep or Drop (Section 5.5); `**`, `gN`
/// and the other reserved characters and names are errors (Section 4.5).
#[test]
fn one_member_groups_and_reserved_notation() {
    rejected("{4d6+2d8}K");
    rejected("{4d6+2d8}L");
    assert_eq!(rolled("{1d20+5}#{>=15}", &[12]).total, Some(1));
    for bad in [
        "2d6**2",
        "g6",
        "3g6",
        "4d6a",
        "4d6t2",
        "1d6@",
        "caith:4d6k3",
        "1d6$",
        "1d6|2",
    ] {
        rejected(bad);
    }
}
