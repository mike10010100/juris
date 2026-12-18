use crate::value::Value;
use juris_core::decimal::ExactDecimal;
use juris_core::types::Ty;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A supplied judicial, jury, or agency ruling for a specific `discretionary` citation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OracleRuling {
    /// Statutory or contractual citation resolved by this ruling.
    pub citation: String,
    /// Optional adjudicator name.
    pub adjudicator: Option<String>,
    /// Typed value decided by the human adjudicator.
    pub value: Value,
    /// Optional written rationale recorded in the audit trace.
    pub rationale: Option<String>,
}

/// Pluggable Oracle provider that resolves `discretionary` blocks when supplied
/// (e.g., during judicial ruling verification, policy simulations, or tests).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OracleMap {
    /// Map of citation (or `citation@adjudicator`) to supplied [`OracleRuling`].
    pub rulings: BTreeMap<String, OracleRuling>,
}

impl OracleMap {
    /// Construct an empty [`OracleMap`].
    pub const fn new() -> Self {
        Self {
            rulings: BTreeMap::new(),
        }
    }

    /// Insert a ruling for `citation` with an optional human rationale.
    pub fn insert(&mut self, citation: impl Into<String>, value: Value, rationale: Option<String>) {
        let cite = citation.into();
        self.rulings.insert(
            cite.clone(),
            OracleRuling {
                citation: cite,
                adjudicator: None,
                value,
                rationale,
            },
        );
    }

    /// Look up a supplied ruling by `citation@adjudicator` or plain `citation`.
    pub fn lookup(&self, citation: &str, adjudicator: &str) -> Option<&OracleRuling> {
        let composite = format!("{citation}@{adjudicator}");
        self.rulings
            .get(&composite)
            .or_else(|| self.rulings.get(citation))
    }
}

/// Validate that a supplied Oracle ruling obeys both the exact runtime type and any bounded
/// refinement contract of a `discretionary` block.
pub fn validate_ruling_bounds(value: &Value, expected: &Ty, citation: &str) -> Result<(), String> {
    match expected {
        Ty::Proven(inner, _) | Ty::Presumed { inner, .. } => {
            validate_ruling_bounds(value, inner, citation)
        }
        Ty::Bounded {
            inner,
            min,
            max,
            inclusive,
        } => {
            validate_ruling_bounds(value, inner, citation)?;
            if let Value::Date(actual) = value {
                let min_d = juris_core::date::parse_iso_date(min)?;
                let max_d = juris_core::date::parse_iso_date(max)?;
                let ok = if *inclusive {
                    *actual >= min_d && *actual <= max_d
                } else {
                    *actual >= min_d && *actual < max_d
                };
                if !ok {
                    return Err(format!(
                        "oracle ruling for `{citation}` violates statutory bounds: `{value}` is outside `{expected}`"
                    ));
                }
                return Ok(());
            }
            let Some(actual) = value.as_numeric_decimal() else {
                return Err(format!(
                    "oracle ruling for `{citation}` returned non-numeric `{value}` for bounded type `{expected}`"
                ));
            };
            let min_d = parse_bound_number(min)?;
            let max_d = parse_bound_number(max)?;
            let ok = if *inclusive {
                actual >= min_d && actual <= max_d
            } else {
                actual >= min_d && actual < max_d
            };
            if !ok {
                return Err(format!(
                    "oracle ruling for `{citation}` violates statutory bounds: `{value}` is outside `{expected}`"
                ));
            }
            Ok(())
        }
        Ty::Bool => match value {
            Value::Bool(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Bool`, got `{value}`"
            )),
        },
        Ty::Int => match value {
            Value::Int(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Int`, got `{value}`"
            )),
        },
        Ty::Decimal => match value {
            Value::Decimal(_) | Value::Int(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Decimal`, got `{value}`"
            )),
        },
        Ty::Percent => match value {
            Value::Percent(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Percent`, got `{value}`"
            )),
        },
        Ty::Money(expected_cur) => match value {
            Value::Money { currency, .. } if currency == expected_cur => Ok(()),
            Value::Money { currency, .. } => Err(format!(
                "oracle ruling for `{citation}` has wrong currency: expected `Money<{expected_cur}>`, got `Money<{currency}>`"
            )),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Money<{expected_cur}>`, got `{value}`"
            )),
        },
        Ty::Date => match value {
            Value::Date(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Date`, got `{value}`"
            )),
        },
        Ty::Duration => match value {
            Value::Duration { .. } => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Duration`, got `{value}`"
            )),
        },
        Ty::Physical(expected_unit) => match value {
            Value::Physical { unit, .. } if unit == expected_unit => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `{expected}`, got `{value}`"
            )),
        },
        Ty::String => match value {
            Value::String(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `String`, got `{value}`"
            )),
        },
        Ty::Party => match value {
            Value::Party(_) | Value::String(_) => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected `Party`, got `{value}`"
            )),
        },
        Ty::Enum(expected_enum) => match value {
            Value::Enum { enum_name, .. } if enum_name == expected_enum => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected enum `{expected_enum}`, got `{value}`"
            )),
        },
        Ty::Struct(expected_struct) => match value {
            Value::Struct { name, .. } if name == expected_struct => Ok(()),
            _ => Err(format!(
                "oracle ruling for `{citation}` has wrong type: expected struct `{expected_struct}`, got `{value}`"
            )),
        },
        Ty::Any | Ty::Norm | Ty::Unit | Ty::List(_) | Ty::Map(_, _) => Ok(()),
    }
}

fn parse_bound_number(raw: &str) -> Result<ExactDecimal, String> {
    let s = raw.trim();
    if s.contains('$') {
        return ExactDecimal::parse(&s.replace(['$', ','], ""));
    }
    if let Some(stripped) = s.strip_suffix('%') {
        return ExactDecimal::parse_percent(stripped);
    }
    let clean = s
        .trim_end_matches(".ft")
        .trim_end_matches(".sqft")
        .trim_end_matches(".mph")
        .trim_end_matches(".acres");
    ExactDecimal::parse(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mismatched_types_on_unbounded_bool_enum_and_money_oracles() {
        assert!(
            validate_ruling_bounds(&Value::String("Garbage".to_string()), &Ty::Bool, "TestCite")
                .is_err()
        );
        assert!(
            validate_ruling_bounds(
                &Value::String("PreFlightPassedNoFlags".to_string()),
                &Ty::Enum("ColaOutcome".to_string()),
                "TestCite"
            )
            .is_err()
        );
        assert!(
            validate_ruling_bounds(
                &Value::Enum {
                    enum_name: "ColaOutcome".to_string(),
                    variant: "PreFlightPassedNoFlags".to_string(),
                    payload: None,
                },
                &Ty::Enum("ColaOutcome".to_string()),
                "TestCite"
            )
            .is_ok()
        );
        assert!(
            validate_ruling_bounds(
                &Value::Money {
                    currency: "EUR".to_string(),
                    amount: ExactDecimal::from_int(10),
                },
                &Ty::Money("USD".to_string()),
                "TestCite"
            )
            .is_err()
        );
    }
}
