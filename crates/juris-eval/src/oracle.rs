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

/// Validate that a supplied Oracle ruling obeys the bounded return-type contract of a `discretionary` block.
pub fn validate_ruling_bounds(value: &Value, expected: &Ty, citation: &str) -> Result<(), String> {
    if let Ty::Bounded {
        inner,
        min,
        max,
        inclusive,
    } = expected
    {
        validate_ruling_bounds(value, inner, citation)?;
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
    }
    Ok(())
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
