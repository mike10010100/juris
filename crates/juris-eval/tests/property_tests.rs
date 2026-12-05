#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use juris_core::check_program;
use juris_core::decimal::ExactDecimal;
use juris_eval::{EvalOptions, EvalVal, Value, eval_rule};
use juris_syntax::parse_source;
use proptest::prelude::*;
use std::collections::BTreeMap;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    #[test]
    fn kleene_three_valued_short_circuit_laws(a in any::<bool>()) {
        let src = "
pure rule conj(x: Bool, y: Bool) -> Bool { x && y }
pure rule disj(x: Bool, y: Bool) -> Bool { x || y }
";
        let checked = check_program(&parse_source(src, "kleene_prop.law").unwrap()).unwrap();

        let c = eval_rule(
            &checked,
            "conj",
            vec![EvalVal::known(Value::Bool(a)), EvalVal::unknown_fact("y")],
            EvalOptions::default(),
        )
        .unwrap();
        if !a {
            prop_assert_eq!(c.result, EvalVal::known(Value::Bool(false)));
        } else {
            prop_assert!(c.result.is_unknown());
        }

        let d = eval_rule(
            &checked,
            "disj",
            vec![EvalVal::known(Value::Bool(a)), EvalVal::unknown_fact("y")],
            EvalOptions::default(),
        )
        .unwrap();
        if a {
            prop_assert_eq!(d.result, EvalVal::known(Value::Bool(true)));
        } else {
            prop_assert!(d.result.is_unknown());
        }
    }

    #[test]
    fn smooth_credit_phaseout_is_monotone_for_all_incomes(
        a_cents in 0_i64..=20_000_000_i64,
        b_cents in 0_i64..=20_000_000_i64,
    ) {
        let src = "
pure rule net_income(gross: Money<USD>) -> Money<USD> {
    let phaseout = max($0.00, (gross - $50_000.00) * 20%);
    let credit = max($0.00, $5_000.00 - phaseout);
    gross + credit
}
";
        let checked = check_program(&parse_source(src, "mono.law").unwrap()).unwrap();
        let (lo, hi) = if a_cents <= b_cents { (a_cents, b_cents) } else { (b_cents, a_cents) };
        let to_money = |cents: i64| {
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::from_raw(i128::from(cents) * 10_000),
            })
        };

        let r_lo = eval_rule(&checked, "net_income", vec![to_money(lo)], EvalOptions::default()).unwrap();
        let r_hi = eval_rule(&checked, "net_income", vec![to_money(hi)], EvalOptions::default()).unwrap();
        let (
            EvalVal::Known { value: Value::Money { amount: v_lo, .. }, .. },
            EvalVal::Known { value: Value::Money { amount: v_hi, .. }, .. },
        ) = (r_lo.result, r_hi.result) else {
            panic!("expected Money outputs");
        };
        prop_assert!(v_lo <= v_hi);
    }

    #[test]
    fn irc_121_exclusion_never_exceeds_gain_or_statutory_cap(
        gain_cents in -1_000_000_i64..=100_000_000_i64,
        months_owned in 0_i64..=60_i64,
        months_lived in 0_i64..=60_i64,
        married in any::<bool>(),
        used_recently in any::<bool>(),
    ) {
        let src = include_str!("../../../examples/01_us_tax_code/irc_tax_showcase.law.md");
        let checked = check_program(&parse_source(src, "irc_tax_showcase.law.md").unwrap()).unwrap();

        let mut fields = BTreeMap::new();
        fields.insert(
            "gain".to_string(),
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::from_raw(i128::from(gain_cents) * 10_000),
            }),
        );
        fields.insert("months_owned_in_last_5yr".to_string(), EvalVal::known(Value::Int(i128::from(months_owned))));
        fields.insert("months_lived_in_last_5yr".to_string(), EvalVal::known(Value::Int(i128::from(months_lived))));
        fields.insert(
            "status".to_string(),
            EvalVal::known(Value::Enum {
                enum_name: "FilingStatus".to_string(),
                variant: if married { "MarriedFilingJointly" } else { "Single" }.to_string(),
                payload: None,
            }),
        );
        fields.insert("used_exclusion_in_last_2yr".to_string(), EvalVal::known(Value::Bool(used_recently)));

        let out = eval_rule(
            &checked,
            "irc_121_exclusion",
            vec![EvalVal::known(Value::Struct { name: "HomeSale".to_string(), fields })],
            EvalOptions::default(),
        )
        .unwrap();

        let EvalVal::Known { value: Value::Money { amount, .. }, .. } = out.result else {
            panic!("expected Money");
        };

        let expected_cents = if gain_cents <= 0 || used_recently || months_owned < 24 || months_lived < 24 {
            0
        } else {
            let cap = if married { 50_000_000 } else { 25_000_000 };
            gain_cents.min(cap)
        };
        prop_assert_eq!(amount, ExactDecimal::from_raw(i128::from(expected_cents) * 10_000));
        prop_assert!(!out.trace.used_discretion);
    }
}
