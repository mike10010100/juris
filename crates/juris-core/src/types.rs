use juris_syntax::ast::{EvidenceStandard, PhysicalUnit};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Canonical resolved type in the unified `juris` Core IR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ty {
    /// Boolean value (`Bool`).
    Bool,
    /// Exact arbitrary-range integer (`Int`).
    Int,
    /// Exact 6-decimal scalar (`Decimal`).
    Decimal,
    /// Exact percentage (`Percent`).
    Percent,
    /// Currency-tagged exact money (`Money<Currency>`).
    Money(String),
    /// Gregorian calendar date (`Date`).
    Date,
    /// Calendar duration (`Duration`).
    Duration,
    /// UTF-8 string (`String`).
    String,
    /// Legal party identifier (`Party`).
    Party,
    /// Deontic normative value (`Norm`).
    Norm,
    /// Unit type (`Unit`).
    Unit,
    /// Dimensional physical quantity (`Feet`, `SqFt`, `Mph`, `Acres`).
    Physical(PhysicalUnit),
    /// Named struct record type.
    Struct(String),
    /// Named enum union type.
    Enum(String),
    /// Homogeneous list (`List<T>`).
    List(Box<Self>),
    /// Key-value map (`Map<K, V>`).
    Map(Box<Self>, Box<Self>),
    /// Lattice-indexed evidentiary type `Proven<T, S>`.
    /// Plain `T` is equivalent to `Proven<T, Stipulated>`.
    Proven(Box<Self>, EvidenceStandard),
    /// Rebuttable presumption `Presumed<T, rebuttable_by at S>`.
    Presumed {
        /// Presumed underlying value type.
        inner: Box<Self>,
        /// Optional party authorized to rebut the presumption.
        rebuttable_by: Option<String>,
        /// Evidentiary standard required to rebut.
        standard: EvidenceStandard,
    },
    /// Bounded refinement type (used in `discretionary` returns and `verify` quantifiers).
    Bounded {
        /// Underlying scalar or unit type.
        inner: Box<Self>,
        /// Formatted lower bound.
        min: String,
        /// Formatted upper bound.
        max: String,
        /// `true` for inclusive `..=`, `false` for exclusive `..`.
        inclusive: bool,
    },
    /// Polymorphic wildcard for built-in helpers.
    Any,
}

impl Ty {
    /// Strip `Proven`, `Presumed`, and `Bounded` wrappers to inspect the underlying value type.
    pub fn base_type(&self) -> &Self {
        match self {
            Self::Proven(inner, _) | Self::Presumed { inner, .. } | Self::Bounded { inner, .. } => {
                inner.base_type()
            }
            other => other,
        }
    }

    /// Return the static evidentiary standard of this type (`Stipulated` for unannotated types).
    pub fn evidence_standard(&self) -> EvidenceStandard {
        match self {
            Self::Proven(_, std) | Self::Presumed { standard: std, .. } => *std,
            Self::Bounded { inner, .. } => inner.evidence_standard(),
            _ => EvidenceStandard::Stipulated,
        }
    }

    /// Wrap with an evidentiary standard (normalizing `Stipulated` back to plain `T`).
    #[must_use]
    pub fn with_evidence(self, std: EvidenceStandard) -> Self {
        let base = match self {
            Self::Proven(inner, _) => *inner,
            other => other,
        };
        if std == EvidenceStandard::Stipulated {
            base
        } else {
            Self::Proven(Box::new(base), std)
        }
    }

    /// Check assignability under evidentiary lattice subtyping and bounded widening.
    pub fn is_assignable_to(&self, expected: &Self) -> Result<(), String> {
        if matches!(self, Self::Any) || matches!(expected, Self::Any) {
            return Ok(());
        }

        let actual_std = self.evidence_standard();
        let expected_std = expected.evidence_standard();

        if matches!(expected, Self::Proven(_, _)) && actual_std < expected_std {
            return Err(format!(
                "insufficient evidentiary standard: value is only proven to `{actual_std}`, but `{expected_std}` is required"
            ));
        }
        if matches!(self, Self::Proven(_, s) if *s < EvidenceStandard::Stipulated)
            && !matches!(expected, Self::Proven(_, _) | Self::Presumed { .. })
        {
            return Err(format!(
                "cannot pass `{self}` into plain `{expected}` (requires Stipulated evidence; wrap target in `Proven<{expected}, {actual_std}>` or use `meets_standard(...)`)"
            ));
        }

        let a = self.base_type();
        let e = expected.base_type();

        if a == e {
            return Ok(());
        }

        match (a, e) {
            (Self::Int, Self::Decimal)
            | (Self::String, Self::Party)
            | (Self::Party, Self::String) => Ok(()),
            (Self::List(a_el), Self::List(e_el)) => a_el.is_assignable_to(e_el),
            (Self::Map(ak, av), Self::Map(ek, ev)) => {
                ak.is_assignable_to(ek)?;
                av.is_assignable_to(ev)
            }
            _ => Err(format!(
                "type mismatch: expected `{expected}`, found `{self}`"
            )),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool => write!(f, "Bool"),
            Self::Int => write!(f, "Int"),
            Self::Decimal => write!(f, "Decimal"),
            Self::Percent => write!(f, "Percent"),
            Self::Money(c) => write!(f, "Money<{c}>"),
            Self::Date => write!(f, "Date"),
            Self::Duration => write!(f, "Duration"),
            Self::String => write!(f, "String"),
            Self::Party => write!(f, "Party"),
            Self::Norm => write!(f, "Norm"),
            Self::Unit => write!(f, "Unit"),
            Self::Physical(u) => write!(f, "{u:?}"),
            Self::Struct(s) | Self::Enum(s) => write!(f, "{s}"),
            Self::List(inner) => write!(f, "List<{inner}>"),
            Self::Map(k, v) => write!(f, "Map<{k}, {v}>"),
            Self::Proven(inner, std) => write!(f, "Proven<{inner}, {std}>"),
            Self::Presumed {
                inner,
                rebuttable_by,
                standard,
            } => {
                if let Some(p) = rebuttable_by {
                    write!(f, "Presumed<{inner}, rebuttable_by {p} at {standard}>")
                } else {
                    write!(f, "Presumed<{inner}, {standard}>")
                }
            }
            Self::Bounded {
                inner,
                min,
                max,
                inclusive,
            } => {
                let op = if *inclusive { "..=" } else { ".." };
                write!(f, "{inner} in {min}{op}{max}")
            }
            Self::Any => write!(f, "Any"),
        }
    }
}
