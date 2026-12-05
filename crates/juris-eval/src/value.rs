use juris_core::decimal::ExactDecimal;
use juris_core::types::Ty;
use juris_syntax::ast::{DateValue, DurationUnit, EvidenceStandard, PhysicalUnit};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Concrete runtime value in `juris`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    /// Boolean value.
    Bool(bool),
    /// Exact integer value.
    Int(i128),
    /// Exact 6-decimal scalar.
    Decimal(ExactDecimal),
    /// Exact percentage scalar (`0.05` = `5%`).
    Percent(ExactDecimal),
    /// Currency-tagged exact monetary amount.
    Money {
        /// ISO currency code (e.g., `"USD"`).
        currency: String,
        /// Exact decimal amount.
        amount: ExactDecimal,
    },
    /// Exact Gregorian calendar date.
    Date(DateValue),
    /// Calendar duration.
    Duration {
        /// Whole duration count.
        amount: i128,
        /// Calendar unit (`Days`, `Months`, `Years`).
        unit: DurationUnit,
    },
    /// Dimensional physical quantity.
    Physical {
        /// Exact decimal magnitude.
        amount: ExactDecimal,
        /// Dimensional unit (`Feet`, `SqFt`, `Mph`, `Acres`).
        unit: PhysicalUnit,
    },
    /// UTF-8 string value.
    String(String),
    /// Legal party identifier.
    Party(String),
    /// Tagged enum variant value with optional payload.
    Enum {
        /// Enum type name.
        enum_name: String,
        /// Selected variant name.
        variant: String,
        /// Optional variant payload value.
        payload: Option<Box<EvalVal>>,
    },
    /// Struct record value with 3-valued field entries.
    Struct {
        /// Struct type name.
        name: String,
        /// Field values keyed by name.
        fields: BTreeMap<String, EvalVal>,
    },
    /// List of 3-valued elements.
    List(Vec<EvalVal>),
    /// Ordered key-value lookup table (`Map<K, V>`).
    Map(Vec<(Self, EvalVal)>),
    /// Unit value `()`.
    Unit,
}

impl Value {
    /// Extract a numeric [`ExactDecimal`] representation when applicable.
    pub const fn as_numeric_decimal(&self) -> Option<ExactDecimal> {
        match self {
            Self::Int(i) => Some(ExactDecimal::from_int(*i)),
            Self::Decimal(d) | Self::Percent(d) => Some(*d),
            Self::Money { amount, .. } | Self::Physical { amount, .. } => Some(*amount),
            _ => None,
        }
    }

    /// Return the bottom/zero element for a type (used to initialize monotonic `fixpoint` tables).
    pub fn zero_for_ty(ty: &Ty) -> Self {
        match ty.base_type() {
            Ty::Bool => Self::Bool(false),
            Ty::Decimal => Self::Decimal(ExactDecimal::ZERO),
            Ty::Percent => Self::Percent(ExactDecimal::ZERO),
            Ty::Money(c) => Self::Money {
                currency: c.clone(),
                amount: ExactDecimal::ZERO,
            },
            Ty::Physical(u) => Self::Physical {
                amount: ExactDecimal::ZERO,
                unit: *u,
            },
            Ty::Duration => Self::Duration {
                amount: 0,
                unit: DurationUnit::Hours,
            },
            Ty::Map(_, _) => Self::Map(Vec::new()),
            _ => Self::Int(0),
        }
    }

    /// Return `true` if `self` and `other` agree within `tolerance`.
    pub fn diff_within(&self, other: &Self, tolerance: ExactDecimal) -> bool {
        match (self.as_numeric_decimal(), other.as_numeric_decimal()) {
            (Some(a), Some(b)) => (a - b).abs() <= tolerance,
            _ => self == other,
        }
    }

    /// Parse a JSON value into a typed [`EvalVal`] (supporting `"unknown"`, evidentiary wrappers,
    /// ISO dates, money strings like `"$1500.00"` or `"-$500.00"`, percentages, and physical units).
    pub fn from_json(
        json: &serde_json::Value,
        expected_ty: &Ty,
        fact_path: &str,
    ) -> Result<EvalVal, String> {
        if json.is_null() {
            let mut deps = BTreeSet::new();
            deps.insert(fact_path.to_string());
            return Ok(EvalVal::Unknown {
                missing_facts: deps,
            });
        }

        if let Some(obj) = json.as_object() {
            if obj.get("unknown").and_then(serde_json::Value::as_bool) == Some(true) {
                let mut deps = BTreeSet::new();
                deps.insert(fact_path.to_string());
                return Ok(EvalVal::Unknown {
                    missing_facts: deps,
                });
            }
            if let (Some(inner_v), Some(ev_s)) = (
                obj.get("value"),
                obj.get("evidence").and_then(serde_json::Value::as_str),
            ) {
                let std = EvidenceStandard::from_name(ev_s).ok_or_else(|| {
                    format!("unknown evidence standard '{ev_s}' at '{fact_path}'")
                })?;
                let mut parsed = Self::from_json(inner_v, expected_ty.base_type(), fact_path)?;
                if let EvalVal::Known { evidence, .. } = &mut parsed {
                    *evidence = std;
                }
                return Ok(parsed);
            }
        }

        if let Some(s) = json.as_str()
            && s.eq_ignore_ascii_case("unknown")
        {
            let mut deps = BTreeSet::new();
            deps.insert(fact_path.to_string());
            return Ok(EvalVal::Unknown {
                missing_facts: deps,
            });
        }

        let default_std = expected_ty.evidence_standard();
        let val = match expected_ty.base_type() {
            Ty::Bool => Self::Bool(
                json.as_bool()
                    .ok_or_else(|| format!("expected Bool at '{fact_path}'"))?,
            ),
            Ty::Int => Self::Int(
                json.as_i64()
                    .map(i128::from)
                    .ok_or_else(|| format!("expected Int at '{fact_path}'"))?,
            ),
            Ty::Decimal => Self::Decimal(parse_json_decimal(json, fact_path)?),
            Ty::Percent => {
                if let Some(s) = json.as_str() {
                    if let Some(stripped) = s.strip_suffix('%') {
                        Self::Percent(ExactDecimal::parse_percent(stripped)?)
                    } else {
                        Self::Percent(ExactDecimal::parse(s)?)
                    }
                } else {
                    Self::Percent(parse_json_decimal(json, fact_path)?)
                }
            }
            Ty::Money(currency) => {
                if let Some(s) = json.as_str() {
                    let clean = s.trim().replace(['$', ','], "");
                    Self::Money {
                        currency: currency.clone(),
                        amount: ExactDecimal::parse(&clean)?,
                    }
                } else {
                    Self::Money {
                        currency: currency.clone(),
                        amount: parse_json_decimal(json, fact_path)?,
                    }
                }
            }
            Ty::Date => {
                let s = json
                    .as_str()
                    .ok_or_else(|| format!("expected ISO date string at '{fact_path}'"))?;
                Self::Date(juris_core::date::parse_iso_date(s)?)
            }
            Ty::Duration => parse_json_duration(json, fact_path)?,
            Ty::Physical(unit) => {
                if let Some(s) = json.as_str() {
                    let num_part = s
                        .trim()
                        .trim_end_matches(".ft")
                        .trim_end_matches(".sqft")
                        .trim_end_matches(".mph")
                        .trim_end_matches(".acres")
                        .trim_end_matches("ft")
                        .trim_end_matches("sqft")
                        .trim_end_matches("mph")
                        .trim_end_matches("acres")
                        .trim();
                    Self::Physical {
                        amount: ExactDecimal::parse(num_part)?,
                        unit: *unit,
                    }
                } else {
                    Self::Physical {
                        amount: parse_json_decimal(json, fact_path)?,
                        unit: *unit,
                    }
                }
            }
            Ty::String => Self::String(
                json.as_str()
                    .ok_or_else(|| format!("expected String at '{fact_path}'"))?
                    .to_string(),
            ),
            Ty::Party => Self::Party(
                json.as_str()
                    .ok_or_else(|| format!("expected Party string at '{fact_path}'"))?
                    .to_string(),
            ),
            Ty::Enum(ename) => {
                let raw = json.as_str().ok_or_else(|| {
                    format!("expected Enum `{ename}` variant string at '{fact_path}'")
                })?;
                let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v).to_string();
                Self::Enum {
                    enum_name: ename.clone(),
                    variant,
                    payload: None,
                }
            }
            Ty::List(el_ty) => {
                let arr = json
                    .as_array()
                    .ok_or_else(|| format!("expected JSON array at '{fact_path}'"))?;
                let mut elems = Vec::with_capacity(arr.len());
                for (i, item) in arr.iter().enumerate() {
                    elems.push(Self::from_json(item, el_ty, &format!("{fact_path}[{i}]"))?);
                }
                Self::List(elems)
            }
            Ty::Struct(sname) => {
                return Err(format!(
                    "struct `{sname}` at '{fact_path}' requires program metadata for decoding"
                ));
            }
            _ => json.as_bool().map_or_else(
                || {
                    json.as_i64().map_or_else(
                        || {
                            json.as_str()
                                .map_or(Self::Unit, |s| Self::String(s.to_string()))
                        },
                        |i| Self::Int(i128::from(i)),
                    )
                },
                Self::Bool,
            ),
        };

        Ok(EvalVal::Known {
            value: val,
            evidence: default_std,
        })
    }

    /// Parse JSON into a typed [`EvalVal`] using [`juris_core::CheckedProgram`] struct definitions.
    pub fn from_json_with_program(
        program: &juris_core::CheckedProgram,
        json: &serde_json::Value,
        expected_ty: &Ty,
        fact_path: &str,
    ) -> Result<EvalVal, String> {
        if let Ty::Struct(sname) = expected_ty.base_type() {
            if json.is_null()
                || json
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("unknown"))
            {
                let mut deps = BTreeSet::new();
                deps.insert(fact_path.to_string());
                return Ok(EvalVal::Unknown {
                    missing_facts: deps,
                });
            }
            let obj = json.as_object().ok_or_else(|| {
                format!("expected JSON object for struct `{sname}` at '{fact_path}'")
            })?;
            let sinfo = program
                .structs
                .get(sname)
                .ok_or_else(|| format!("unknown struct `{sname}`"))?;
            let mut fields = BTreeMap::new();
            for (fname, fty) in &sinfo.fields {
                let child_path = format!("{fact_path}.{fname}");
                let field_val = if let Some(v) = obj.get(fname) {
                    Self::from_json_with_program(program, v, fty, &child_path)?
                } else {
                    let mut deps = BTreeSet::new();
                    deps.insert(child_path);
                    EvalVal::Unknown {
                        missing_facts: deps,
                    }
                };
                fields.insert(fname.clone(), field_val);
            }
            return Ok(EvalVal::Known {
                value: Self::Struct {
                    name: sname.clone(),
                    fields,
                },
                evidence: expected_ty.evidence_standard(),
            });
        }
        if let Ty::List(el_ty) = expected_ty.base_type()
            && let Some(arr) = json.as_array()
        {
            let mut elems = Vec::with_capacity(arr.len());
            for (i, item) in arr.iter().enumerate() {
                elems.push(Self::from_json_with_program(
                    program,
                    item,
                    el_ty,
                    &format!("{fact_path}[{i}]"),
                )?);
            }
            return Ok(EvalVal::Known {
                value: Self::List(elems),
                evidence: expected_ty.evidence_standard(),
            });
        }
        if let Ty::Enum(ename) = expected_ty.base_type()
            && let Some(obj) = json.as_object()
            && !obj.contains_key("unknown")
            && !obj.contains_key("evidence")
            && obj.len() == 1
            && let Some((raw_var, payload_json)) = obj.iter().next()
        {
            let variant = raw_var
                .rsplit_once("::")
                .map_or(raw_var.as_str(), |(_, v)| v)
                .to_string();
            let payload_ty = program
                .enums
                .get(ename)
                .and_then(|ei| ei.variants.iter().find(|(v, _)| v == &variant))
                .and_then(|(_, pt)| pt.as_ref())
                .ok_or_else(|| {
                    format!("enum `{ename}` has no payload-carrying variant `{variant}` at '{fact_path}'")
                })?;
            let payload_val = Self::from_json_with_program(
                program,
                payload_json,
                payload_ty,
                &format!("{fact_path}.{variant}"),
            )?;
            return Ok(EvalVal::Known {
                value: Self::Enum {
                    enum_name: ename.clone(),
                    variant,
                    payload: Some(Box::new(payload_val)),
                },
                evidence: expected_ty.evidence_standard(),
            });
        }
        if let Ty::Map(k_ty, v_ty) = expected_ty.base_type() {
            if json.is_null()
                || json
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("unknown"))
            {
                let mut deps = BTreeSet::new();
                deps.insert(fact_path.to_string());
                return Ok(EvalVal::Unknown {
                    missing_facts: deps,
                });
            }
            if let Some(obj) = json.as_object() {
                let mut entries = Vec::with_capacity(obj.len());
                for (k_str, v_json) in obj {
                    let k_json = if *k_ty.base_type() == Ty::Int {
                        serde_json::Value::Number(
                            k_str
                                .parse::<i64>()
                                .map_err(|_| {
                                    format!("expected Int map key at '{fact_path}.{k_str}'")
                                })?
                                .into(),
                        )
                    } else {
                        serde_json::Value::String(k_str.clone())
                    };
                    let EvalVal::Known { value: k_val, .. } = Self::from_json_with_program(
                        program,
                        &k_json,
                        k_ty,
                        &format!("{fact_path}.{k_str}"),
                    )?
                    else {
                        return Err(format!("map key must be known at '{fact_path}.{k_str}'"));
                    };
                    let v_val = Self::from_json_with_program(
                        program,
                        v_json,
                        v_ty,
                        &format!("{fact_path}[{k_str}]"),
                    )?;
                    entries.push((k_val, v_val));
                }
                return Ok(EvalVal::Known {
                    value: Self::Map(entries),
                    evidence: expected_ty.evidence_standard(),
                });
            }
        }
        Self::from_json(json, expected_ty, fact_path)
    }
}

fn parse_json_duration(json: &serde_json::Value, fact_path: &str) -> Result<Value, String> {
    if let Some(i) = json.as_i64() {
        return Ok(Value::Duration {
            amount: i128::from(i),
            unit: DurationUnit::Days,
        });
    }
    let s = json
        .as_str()
        .ok_or_else(|| format!("expected Duration string or integer days at '{fact_path}'"))?
        .trim();
    for (suffix, unit) in [
        (".hours", DurationUnit::Hours),
        (".hour", DurationUnit::Hours),
        ("hours", DurationUnit::Hours),
        ("hour", DurationUnit::Hours),
        (".days", DurationUnit::Days),
        (".day", DurationUnit::Days),
        ("days", DurationUnit::Days),
        ("day", DurationUnit::Days),
        (".months", DurationUnit::Months),
        (".month", DurationUnit::Months),
        ("months", DurationUnit::Months),
        ("month", DurationUnit::Months),
        (".years", DurationUnit::Years),
        (".year", DurationUnit::Years),
        ("years", DurationUnit::Years),
        ("year", DurationUnit::Years),
    ] {
        if let Some(num) = s.strip_suffix(suffix) {
            let amount: i128 = num
                .trim()
                .replace('_', "")
                .parse()
                .map_err(|_| format!("invalid Duration `{s}` at '{fact_path}'"))?;
            return Ok(Value::Duration { amount, unit });
        }
    }
    Err(format!(
        "invalid Duration `{s}` at '{fact_path}' (expected e.g. `72.hours`, `30.days`, `6.months`, `1.years`)"
    ))
}

fn parse_json_decimal(json: &serde_json::Value, fact_path: &str) -> Result<ExactDecimal, String> {
    json.as_i64().map_or_else(
        || {
            json.as_f64().map_or_else(
                || {
                    json.as_str().map_or_else(
                        || Err(format!("expected numeric value at '{fact_path}'")),
                        ExactDecimal::parse,
                    )
                },
                |f| ExactDecimal::parse(&format!("{f:.6}")),
            )
        },
        |i| Ok(ExactDecimal::from_int(i128::from(i))),
    )
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Decimal(d) => write!(f, "{d}"),
            Self::Percent(d) => write!(f, "{}", d.format_percent()),
            Self::Money { currency, amount } => write!(f, "{}", amount.format_money(currency)),
            Self::Date(d) => write!(f, "{d}"),
            Self::Duration { amount, unit } => {
                let u = match unit {
                    DurationUnit::Hours => "hours",
                    DurationUnit::Days => "days",
                    DurationUnit::Months => "months",
                    DurationUnit::Years => "years",
                };
                write!(f, "{amount}.{u}")
            }
            Self::Physical { amount, unit } => write!(f, "{amount}.{unit}"),
            Self::String(s) => write!(f, "\"{s}\""),
            Self::Party(p) => write!(f, "{p}"),
            Self::Enum {
                enum_name,
                variant,
                payload,
            } => {
                if let Some(p) = payload {
                    write!(f, "{enum_name}::{variant}({p})")
                } else {
                    write!(f, "{enum_name}::{variant}")
                }
            }
            Self::Struct { name, fields } => {
                write!(f, "{name} {{ ")?;
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                write!(f, " }}")
            }
            Self::List(items) => {
                write!(f, "[")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
            Self::Map(entries) => {
                write!(f, "map {{ ")?;
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k} => {v}")?;
                }
                write!(f, " }}")
            }
            Self::Unit => write!(f, "()"),
        }
    }
}

/// Request returned when execution crosses a `discretionary` boundary without a matching
/// `safe_harbor` or supplied Oracle ruling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjudicationRequest {
    /// Statutory or contractual citation of the discretionary clause.
    pub citation: String,
    /// Adjudicator owning this judgment (`TaxCourt`, `ZoningBoard`, `Jury`, etc.).
    pub adjudicator: String,
    /// Plain-language question posed to the human adjudicator.
    pub prompt: String,
    /// Formatted bounded return-type contract.
    pub return_type: String,
    /// Guiding legal factors for the adjudicator.
    pub factors: Vec<String>,
    /// Safe harbors evaluated before falling back to human judgment.
    pub safe_harbors_checked: Vec<String>,
    /// Unknown facts that prevented determining whether a safe harbor could apply.
    pub unknown_safe_harbor_deps: BTreeSet<String>,
}

/// 3-valued, evidence-carrying, discretion-aware evaluation value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalVal {
    /// Concrete known value paired with its evidentiary strength.
    Known {
        /// Evaluated runtime value.
        value: Value,
        /// Evidentiary standard supporting this value.
        evidence: EvidenceStandard,
    },
    /// Indeterminate value tracking the minimal set of missing facts needed to resolve it.
    Unknown {
        /// Minimal missing input fact paths.
        missing_facts: BTreeSet<String>,
    },
    /// Suspended awaiting a bounded human/agency ruling at a `discretionary` boundary.
    NeedsAdjudication(Box<AdjudicationRequest>),
}

impl EvalVal {
    /// Construct a stipulated known [`EvalVal`].
    pub const fn known(value: Value) -> Self {
        Self::Known {
            value,
            evidence: EvidenceStandard::Stipulated,
        }
    }

    /// Construct a known [`EvalVal`] carrying an explicit [`EvidenceStandard`].
    pub const fn known_with_evidence(value: Value, evidence: EvidenceStandard) -> Self {
        Self::Known { value, evidence }
    }

    /// Construct an `Unknown` value depending on a single missing fact name.
    pub fn unknown_fact(name: impl Into<String>) -> Self {
        let mut s = BTreeSet::new();
        s.insert(name.into());
        Self::Unknown { missing_facts: s }
    }

    /// Construct an `Unknown` value from a precomputed dependency set.
    pub const fn unknown_deps(missing_facts: BTreeSet<String>) -> Self {
        Self::Unknown { missing_facts }
    }

    /// Return `true` if this value is [`EvalVal::Known`].
    pub const fn is_known(&self) -> bool {
        matches!(self, Self::Known { .. })
    }

    /// Return `true` if this value is [`EvalVal::Unknown`].
    pub const fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }

    /// Return `true` if this value is [`EvalVal::NeedsAdjudication`].
    pub const fn is_needs_adjudication(&self) -> bool {
        matches!(self, Self::NeedsAdjudication(_))
    }
}

impl fmt::Display for EvalVal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known { value, evidence } => {
                if *evidence == EvidenceStandard::Stipulated {
                    write!(f, "{value}")
                } else {
                    write!(f, "{value} [proven: {evidence}]")
                }
            }
            Self::Unknown { missing_facts } => {
                let list: Vec<&str> = missing_facts.iter().map(String::as_str).collect();
                write!(f, "Unknown(missing: [{}])", list.join(", "))
            }
            Self::NeedsAdjudication(req) => {
                write!(
                    f,
                    "NeedsAdjudication({} by {}: \"{}\")",
                    req.citation, req.adjudicator, req.prompt
                )
            }
        }
    }
}
