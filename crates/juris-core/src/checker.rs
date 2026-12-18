use crate::bitemporal::is_retroactive;
use crate::calendar::{
    BUILTIN_CALENDAR_NAMES, ResolvedCalendar, builtin_calendar, holiday_rule_matches_exclusion,
};
use crate::delegation::is_internal_delegation_ref;
use crate::ir::{
    CheckedDeontic, CheckedHolding, CheckedInterpretation, CheckedProgram, CheckedRepeal,
    CheckedRule, DiscretionarySite, EffectSummary, EnumInfo, ModuleSummary, PrecedentStatus,
    StructInfo,
};
use crate::manifest::PackageSummary;
use crate::precedent::compute_holding_statuses;
use crate::types::Ty;
use juris_syntax::ast::{
    AuthorityTier, BinaryOp, Block, CalendarDecl, EffectSpec, EnumDecl, EvidenceStandard, Expr,
    ExprKind, Item, NormKind, ObservedPolicy, OptimizeDecl, Pattern, PhysicalUnit, PreemptionMode,
    Program, Stmt, StructDecl, TemporalSpec, TestDecl, TypeExpr, UnaryOp, VerifyDecl, VerifyKind,
    Weekday,
};
use juris_syntax::span::{RelatedSpan, Span};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Input unit representing a single parsed module participating in multi-file checking.
#[derive(Debug, Clone)]
pub struct ModuleCheckInput {
    /// Display source file path.
    pub path: String,
    /// Optional canonical filesystem path for identity comparison across packages.
    pub canonical_path: Option<String>,
    /// Optional enclosing `juris.toml` package name.
    pub package: Option<String>,
    /// Resolved direct imports (`(resolved_module_path, optional_alias)`).
    pub imports: Vec<(String, Option<String>)>,
    /// Parsed (and alias-canonicalized) AST for this module.
    pub program: Program,
}

/// Static diagnostic produced by [`check_program`].
#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[error("check error [{code}] at {span}: {message}")]
pub struct CheckDiagnostic {
    /// Stable diagnostic error code (e.g., `"E0202"` for undeclared discretionary effect).
    pub code: String,
    /// Human-readable error explanation.
    pub message: String,
    /// Exact source span in the `.law` or `.law.md` file.
    pub span: Span,
    /// Optional secondary source locations (e.g., governing `non_derogable` floor, original
    /// type definition, or higher-court precedent that cannot be overruled).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedSpan>,
}

impl CheckDiagnostic {
    /// Construct a new [`CheckDiagnostic`].
    pub fn new(code: impl Into<String>, message: impl Into<String>, span: Span) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            span,
            related: Vec::new(),
        }
    }

    /// Attach a secondary related source span (possibly in another imported file).
    #[must_use]
    pub fn with_related(mut self, label: impl Into<String>, span: Span) -> Self {
        self.related.push(RelatedSpan::new(label, span));
        self
    }

    /// Render this diagnostic with a source code snippet pointing at [`Self::span`] and any
    /// same-file related notes.
    pub fn render(&self, source: &str) -> String {
        let mut out = self
            .span
            .render_snippet(source, &format!("[{}] {}", self.code, self.message));
        for rel in &self.related {
            let rel_src = if rel.span.file == self.span.file {
                source
            } else {
                ""
            };
            out.push_str(&rel.span.render_note_snippet(rel_src, &rel.label));
        }
        out
    }

    /// Render this diagnostic using a multi-file source map keyed by `span.file`, showing
    /// both the primary site and all cross-file related source snippets.
    pub fn render_with_sources(&self, sources: &BTreeMap<String, String>) -> String {
        let primary_src = sources.get(&self.span.file).map_or("", String::as_str);
        let mut out = self
            .span
            .render_snippet(primary_src, &format!("[{}] {}", self.code, self.message));
        for rel in &self.related {
            let rel_src = sources.get(&rel.span.file).map_or("", String::as_str);
            out.push_str(&rel.span.render_note_snippet(rel_src, &rel.label));
        }
        out
    }
}

/// Type-check, effect-check, evidence-check, and authority-check a single parsed [`Program`].
pub fn check_program(program: &Program) -> Result<CheckedProgram, Vec<CheckDiagnostic>> {
    let unit = ModuleCheckInput {
        path: program.source_name.clone(),
        canonical_path: None,
        package: None,
        imports: Vec::new(),
        program: program.clone(),
    };
    check_program_units(&program.source_name, program.is_literate, None, &[unit])
}

/// Type-check, effect-check, evidence-check, and authority-check a topologically ordered
/// multi-file module graph while preserving per-file `authority` and `domain` isolation.
pub fn check_program_units(
    root_name: &str,
    root_is_literate: bool,
    package: Option<PackageSummary>,
    units: &[ModuleCheckInput],
) -> Result<CheckedProgram, Vec<CheckDiagnostic>> {
    let mut checker = Checker::new(root_name, root_is_literate, package, units);
    checker.run()
}

struct Checker<'a> {
    root_name: &'a str,
    root_is_literate: bool,
    package: Option<PackageSummary>,
    units: &'a [ModuleCheckInput],
    diagnostics: Vec<CheckDiagnostic>,
    structs: BTreeMap<String, StructInfo>,
    enums: BTreeMap<String, EnumInfo>,
    adjudicators: BTreeSet<String>,
    parties: BTreeSet<String>,
    raw_calendars: BTreeMap<String, (String, CalendarDecl)>,
    calendars: BTreeMap<String, ResolvedCalendar>,
    rules: Vec<CheckedRule>,
    interpretations: Vec<CheckedInterpretation>,
    holdings: Vec<CheckedHolding>,
    repeals: Vec<CheckedRepeal>,
    deontics: Vec<CheckedDeontic>,
    verifies: Vec<VerifyDecl>,
    optimizes: Vec<OptimizeDecl>,
    tests: Vec<TestDecl>,
}

impl<'a> Checker<'a> {
    const fn new(
        root_name: &'a str,
        root_is_literate: bool,
        package: Option<PackageSummary>,
        units: &'a [ModuleCheckInput],
    ) -> Self {
        Self {
            root_name,
            root_is_literate,
            package,
            units,
            diagnostics: Vec::new(),
            structs: BTreeMap::new(),
            enums: BTreeMap::new(),
            adjudicators: BTreeSet::new(),
            parties: BTreeSet::new(),
            raw_calendars: BTreeMap::new(),
            calendars: BTreeMap::new(),
            rules: Vec::new(),
            interpretations: Vec::new(),
            holdings: Vec::new(),
            repeals: Vec::new(),
            deontics: Vec::new(),
            verifies: Vec::new(),
            optimizes: Vec::new(),
            tests: Vec::new(),
        }
    }

    fn err(&mut self, code: &str, msg: impl Into<String>, span: Span) {
        self.diagnostics.push(CheckDiagnostic::new(code, msg, span));
    }

    fn err_with_related(
        &mut self,
        code: &str,
        msg: impl Into<String>,
        span: Span,
        related_label: impl Into<String>,
        related_span: Span,
    ) {
        self.diagnostics
            .push(CheckDiagnostic::new(code, msg, span).with_related(related_label, related_span));
    }

    fn run(&mut self) -> Result<CheckedProgram, Vec<CheckDiagnostic>> {
        // Pass 1: Collect nominal types, adjudicators, and parties across all modules
        for unit in self.units {
            for item in &unit.program.items {
                match item {
                    Item::Struct(s) => {
                        if let Some(existing) = self.structs.get(&s.name) {
                            let same_fields = existing.decl.fields.len() == s.fields.len()
                                && existing
                                    .decl
                                    .fields
                                    .iter()
                                    .zip(&s.fields)
                                    .all(|(a, b)| a.name == b.name);
                            if existing.source_file != unit.path && !same_fields {
                                let prev_file = existing.source_file.clone();
                                let prev_span = existing.decl.span.clone();
                                self.err_with_related(
                                    "E0109",
                                    format!(
                                        "conflicting duplicate struct `{}` (already defined in `{prev_file}`)",
                                        s.name
                                    ),
                                    s.span.clone(),
                                    format!("original definition of struct `{}` here", s.name),
                                    prev_span,
                                );
                                continue;
                            }
                        }
                        self.structs.insert(
                            s.name.clone(),
                            StructInfo {
                                name: s.name.clone(),
                                source_file: unit.path.clone(),
                                fields: Vec::new(),
                                decl: s.clone(),
                            },
                        );
                    }
                    Item::Enum(e) => {
                        if let Some(existing) = self.enums.get(&e.name) {
                            let same_variants = existing.decl.variants.len() == e.variants.len()
                                && existing
                                    .decl
                                    .variants
                                    .iter()
                                    .zip(&e.variants)
                                    .all(|(a, b)| a.name == b.name);
                            if existing.source_file != unit.path && !same_variants {
                                let prev_file = existing.source_file.clone();
                                let prev_span = existing.decl.span.clone();
                                self.err_with_related(
                                    "E0109",
                                    format!(
                                        "conflicting duplicate enum `{}` (already defined in `{prev_file}`)",
                                        e.name
                                    ),
                                    e.span.clone(),
                                    format!("original definition of enum `{}` here", e.name),
                                    prev_span,
                                );
                                continue;
                            }
                        }
                        self.enums.insert(
                            e.name.clone(),
                            EnumInfo {
                                name: e.name.clone(),
                                source_file: unit.path.clone(),
                                variants: Vec::new(),
                                decl: e.clone(),
                            },
                        );
                    }
                    Item::Adjudicator(a) => {
                        self.adjudicators.insert(a.name.clone());
                    }
                    Item::Party(p) => {
                        for name in &p.names {
                            self.parties.insert(name.clone());
                        }
                    }
                    Item::Calendar(cal) => {
                        if builtin_calendar(&cal.name).is_some() {
                            self.err(
                                "E0150",
                                format!(
                                    "cannot redefine built-in business-day calendar `{}` (reserved: {})",
                                    cal.name,
                                    BUILTIN_CALENDAR_NAMES.join(", ")
                                ),
                                cal.span.clone(),
                            );
                        } else if let Some((_, existing)) = self.raw_calendars.get(&cal.name) {
                            let prev_span = existing.span.clone();
                            self.err_with_related(
                                "E0150",
                                format!("duplicate business-day calendar `{}`", cal.name),
                                cal.span.clone(),
                                format!("previous declaration of calendar `{}` here", cal.name),
                                prev_span,
                            );
                        } else {
                            self.raw_calendars
                                .insert(cal.name.clone(), (unit.path.clone(), cal.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }

        // Resolve business-day calendar inheritance, exclusions, and termination invariants
        self.resolve_calendars();

        // Resolve struct field types and enum variant payload types
        let struct_decls: Vec<StructDecl> = self.structs.values().map(|s| s.decl.clone()).collect();
        for sd in struct_decls {
            let mut resolved_fields = Vec::new();
            for f in &sd.fields {
                let ty = self.resolve_type(&f.ty);
                resolved_fields.push((f.name.clone(), ty));
            }
            if let Some(info) = self.structs.get_mut(&sd.name) {
                info.fields = resolved_fields;
            }
        }

        let enum_decls: Vec<EnumDecl> = self.enums.values().map(|e| e.decl.clone()).collect();
        for ed in enum_decls {
            let mut resolved_variants = Vec::new();
            for v in &ed.variants {
                let payload = v.payload.as_ref().map(|t| self.resolve_type(t));
                resolved_variants.push((v.name.clone(), payload));
            }
            if let Some(info) = self.enums.get_mut(&ed.name) {
                info.variants = resolved_variants;
            }
        }

        // Pass 2: Collect rule signatures, repeals, deontics, verifies, tests per module.
        // Crucially, `authority` and `domain` directives are scoped to each module so one
        // imported file's authority tier can never leak into another file.
        for unit in self.units {
            let mut active_authority = (AuthorityTier::StatuteFederal, false, PreemptionMode::None);
            let mut active_domain = "General".to_string();

            for item in &unit.program.items {
                match item {
                    Item::Authority(a) => {
                        let mode = a.preemption.normalize(a.non_derogable);
                        active_authority = (a.tier.clone(), mode.is_non_derogable_floor(), mode);
                    }
                    Item::Domain(d) => {
                        active_domain.clone_from(&d.domain);
                    }
                    Item::Rule(r) => {
                        let r = r.as_ref();
                        let (authority, non_derogable, preemption) =
                            if let Some((tier, non_derog)) = &r.authority {
                                let mode = r
                                    .preemption
                                    .unwrap_or(PreemptionMode::None)
                                    .normalize(*non_derog);
                                (tier.clone(), mode.is_non_derogable_floor(), mode)
                            } else {
                                active_authority.clone()
                            };
                        let domain = r.domain.clone().unwrap_or_else(|| active_domain.clone());
                        let param_types: Vec<(String, Ty)> = r
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), self.resolve_type(&p.ty)))
                            .collect();
                        let return_type = self.resolve_type(&r.return_type);
                        self.validate_temporal(&r.temporal, &r.name, &r.span);

                        let mut effects = EffectSummary {
                            is_fixpoint: r.is_fixpoint,
                            ..Default::default()
                        };
                        for eff in &r.declared_effects {
                            match eff {
                                EffectSpec::Discretionary(adjs) => {
                                    for a in adjs {
                                        effects.discretionary_adjudicators.insert(a.clone());
                                        self.adjudicators.insert(a.clone());
                                    }
                                }
                                EffectSpec::Deontic => effects.has_deontic = true,
                            }
                        }

                        self.rules.push(CheckedRule {
                            name: r.name.clone(),
                            source_file: unit.path.clone(),
                            param_types,
                            return_type,
                            authority,
                            non_derogable,
                            preemption,
                            domain,
                            temporal: r.temporal.clone(),
                            is_retroactive: is_retroactive(&r.temporal),
                            inferred_effects: effects,
                            discretionary_sites: Vec::new(),
                            decl: r.clone(),
                        });
                    }
                    Item::Interpretation(interp) => {
                        let interp = interp.as_ref();
                        let (authority, _, preemption) =
                            if let Some((tier, non_derog)) = &interp.authority {
                                let mode = interp
                                    .preemption
                                    .unwrap_or(PreemptionMode::None)
                                    .normalize(*non_derog);
                                (tier.clone(), mode.is_non_derogable_floor(), mode)
                            } else {
                                active_authority.clone()
                            };
                        let domain = interp
                            .domain
                            .clone()
                            .unwrap_or_else(|| active_domain.clone());
                        let param_types: Vec<(String, Ty)> = interp
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), self.resolve_type(&p.ty)))
                            .collect();
                        let return_type = self.resolve_type(&interp.return_type);
                        self.interpretations.push(CheckedInterpretation {
                            name: interp.name.clone(),
                            target: interp.target.clone(),
                            proponent: interp.proponent.clone(),
                            source_file: unit.path.clone(),
                            authority,
                            preemption,
                            domain,
                            follows: interp.follows.clone(),
                            delegated_by: interp.delegated_by.clone(),
                            param_types,
                            return_type,
                            decl: interp.clone(),
                        });
                    }
                    Item::Holding(h) => {
                        let param_types: Vec<(String, Ty)> = h
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), self.resolve_type(&p.ty)))
                            .collect();
                        let return_type = h.return_type.as_ref().map(|rt| self.resolve_type(rt));
                        self.holdings.push(CheckedHolding {
                            name: h.name.clone(),
                            source_file: unit.path.clone(),
                            court: h.court.clone(),
                            decided: h.decided,
                            interprets: h.interprets.clone(),
                            overrules: h.overrules.clone(),
                            follows: h.follows.clone(),
                            distinguishes: h.distinguishes.clone(),
                            abrogated_by: h.abrogated_by.clone(),
                            status: PrecedentStatus::GoodLaw,
                            param_types,
                            return_type,
                            decl: (**h).clone(),
                        });
                    }
                    Item::Repeal(rep) => {
                        let (authority, non_derogable, preemption) =
                            if let Some((tier, non_derog)) = &rep.authority {
                                let mode = rep
                                    .preemption
                                    .unwrap_or(PreemptionMode::None)
                                    .normalize(*non_derog);
                                (tier.clone(), mode.is_non_derogable_floor(), mode)
                            } else {
                                active_authority.clone()
                            };
                        self.validate_temporal(&rep.temporal, &rep.target, &rep.span);
                        self.repeals.push(CheckedRepeal {
                            target: rep.target.clone(),
                            source_file: unit.path.clone(),
                            authority,
                            non_derogable,
                            preemption,
                            temporal: rep.temporal.clone(),
                            is_retroactive: is_retroactive(&rep.temporal),
                            decl: rep.clone(),
                        });
                    }
                    Item::Deontic(d) => {
                        let (authority, non_derogable, preemption) =
                            if let Some((tier, non_derog)) = &d.authority {
                                let mode = d
                                    .preemption
                                    .unwrap_or(PreemptionMode::None)
                                    .normalize(*non_derog);
                                (tier.clone(), mode.is_non_derogable_floor(), mode)
                            } else {
                                active_authority.clone()
                            };
                        let domain = d.domain.clone().unwrap_or_else(|| active_domain.clone());
                        let param_types: Vec<(String, Ty)> = d
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), self.resolve_type(&p.ty)))
                            .collect();
                        self.validate_temporal(&d.temporal, &d.name, &d.span);
                        self.deontics.push(CheckedDeontic {
                            name: d.name.clone(),
                            source_file: unit.path.clone(),
                            param_types,
                            authority,
                            non_derogable,
                            preemption,
                            domain,
                            temporal: d.temporal.clone(),
                            is_retroactive: is_retroactive(&d.temporal),
                            decl: d.clone(),
                        });
                    }
                    Item::Verify(v) => self.verifies.push(v.clone()),
                    Item::Optimize(o) => self.optimizes.push(o.clone()),
                    Item::Test(t) => self.tests.push(t.clone()),
                    _ => {}
                }
            }
        }

        // Pass 3: Check authority supremacy, 3D preemption (floor/ceiling/field), & overrides/amends/repeals
        self.check_authority_and_targets();

        // Pass 3b: Check case-law court hierarchy, holding references, dates, cycles, and statuses
        self.check_holdings_and_precedent();

        // Pass 3c: Check competing statutory interpretations & Hohfeldian delegation chains
        self.check_interpretations_and_delegations();

        // Pass 4: Type-check, evidence-check, and effect-check rule bodies
        for idx in 0..self.rules.len() {
            self.check_rule_body(idx);
        }

        // Pass 4b: Type-check executable holding bodies & competing statutory interpretation bodies
        for idx in 0..self.holdings.len() {
            self.check_holding_body(idx);
        }
        for idx in 0..self.interpretations.len() {
            self.check_interpretation_body(idx);
        }

        // Pass 5: Check deontic bodies, statutory floor violations (E0303), & Hohfeldian immunities (E0306)
        self.check_deontics();

        // Pass 6: Type-check verify and test blocks
        self.check_verifies_and_tests();

        if self.diagnostics.is_empty() {
            let modules = self.build_module_summaries();
            Ok(CheckedProgram {
                source_name: self.root_name.to_string(),
                is_literate: self.root_is_literate,
                package: self.package.clone(),
                modules,
                structs: self.structs.clone(),
                enums: self.enums.clone(),
                adjudicators: self.adjudicators.clone(),
                parties: self.parties.clone(),
                calendars: self.calendars.clone(),
                rules: self.rules.clone(),
                interpretations: self.interpretations.clone(),
                holdings: self.holdings.clone(),
                repeals: self.repeals.clone(),
                deontics: self.deontics.clone(),
                verifies: self.verifies.clone(),
                optimizes: self.optimizes.clone(),
                tests: self.tests.clone(),
            })
        } else {
            Err(self.diagnostics.clone())
        }
    }

    fn build_module_summaries(&self) -> Vec<ModuleSummary> {
        self.units
            .iter()
            .map(|unit| {
                let mut tiers: BTreeSet<String> = BTreeSet::new();
                let mut rule_count = 0usize;
                let mut discretionary_count = 0usize;
                for r in &self.rules {
                    if r.source_file == unit.path {
                        rule_count += 1;
                        tiers.insert(r.authority.to_string());
                        discretionary_count += r.discretionary_sites.len();
                    }
                }
                let mut deontic_count = 0usize;
                for d in &self.deontics {
                    if d.source_file == unit.path {
                        deontic_count += 1;
                        tiers.insert(d.authority.to_string());
                    }
                }
                ModuleSummary {
                    path: unit.path.clone(),
                    canonical_path: unit.canonical_path.clone(),
                    package: unit.package.clone(),
                    is_literate: unit.program.is_literate,
                    imports: unit.imports.clone(),
                    authority_tiers: tiers.into_iter().collect(),
                    rule_count,
                    deontic_count,
                    discretionary_count,
                }
            })
            .collect()
    }

    fn validate_temporal(&mut self, t: &TemporalSpec, name: &str, span: &Span) {
        if let (Some(start), Some(end)) = (t.effective_start, t.effective_end)
            && end < start
        {
            self.err(
                "E0401",
                format!(
                    "invalid effective window on '{name}': end date {end} precedes start date {start}"
                ),
                span.clone(),
            );
        }
    }

    fn resolve_type(&mut self, te: &TypeExpr) -> Ty {
        match te {
            TypeExpr::Named(name, span) => match name.as_str() {
                "Bool" => Ty::Bool,
                "Int" => Ty::Int,
                "Decimal" => Ty::Decimal,
                "Percent" => Ty::Percent,
                "Date" => Ty::Date,
                "Duration" => Ty::Duration,
                "String" => Ty::String,
                "Party" => Ty::Party,
                "Norm" => Ty::Norm,
                "Unit" => Ty::Unit,
                "Feet" => Ty::Physical(PhysicalUnit::Feet),
                "SqFt" => Ty::Physical(PhysicalUnit::SqFt),
                "Mph" => Ty::Physical(PhysicalUnit::Mph),
                "Acres" => Ty::Physical(PhysicalUnit::Acres),
                other => {
                    if self.structs.contains_key(other) {
                        Ty::Struct(other.to_string())
                    } else if self.enums.contains_key(other) {
                        Ty::Enum(other.to_string())
                    } else {
                        self.err("E0101", format!("unknown type `{other}`"), span.clone());
                        Ty::Any
                    }
                }
            },
            TypeExpr::Money { currency, .. } => Ty::Money(currency.clone()),
            TypeExpr::Proven {
                inner, standard, ..
            } => {
                let inner_ty = self.resolve_type(inner);
                Ty::Proven(Box::new(inner_ty), *standard)
            }
            TypeExpr::Presumed {
                inner,
                rebuttable_by,
                standard,
                ..
            } => {
                let inner_ty = self.resolve_type(inner);
                Ty::Presumed {
                    inner: Box::new(inner_ty),
                    rebuttable_by: rebuttable_by.clone(),
                    standard: *standard,
                }
            }
            TypeExpr::List(inner, _) => Ty::List(Box::new(self.resolve_type(inner))),
            TypeExpr::Map(k, v, _) => Ty::Map(
                Box::new(self.resolve_type(k)),
                Box::new(self.resolve_type(v)),
            ),
            TypeExpr::Bounded {
                inner,
                min,
                max,
                inclusive,
                ..
            } => {
                let inner_ty = self.resolve_type(inner);
                Ty::Bounded {
                    inner: Box::new(inner_ty),
                    min: format_bound_expr(min),
                    max: format_bound_expr(max),
                    inclusive: *inclusive,
                }
            }
        }
    }

    fn check_authority_and_targets(&mut self) {
        struct RuleTargetSnap {
            name: String,
            auth: AuthorityTier,
            preemption: PreemptionMode,
            domain: String,
            return_type: Ty,
            overrides: Option<String>,
            amends: Option<String>,
            span: Span,
        }

        let rule_snapshot: Vec<RuleTargetSnap> = self
            .rules
            .iter()
            .map(|r| RuleTargetSnap {
                name: r.name.clone(),
                auth: r.authority.clone(),
                preemption: r.preemption.normalize(r.non_derogable),
                domain: r.domain.clone(),
                return_type: r.return_type.clone(),
                overrides: r.decl.overrides.clone(),
                amends: r.decl.amends.clone(),
                span: r.decl.span.clone(),
            })
            .collect();

        // 1. Field Preemption (`E0304`): higher-authority `field` occupies an entire non-General `domain`
        let mut occupied_fields: Vec<(String, AuthorityTier, String, String, Span)> = Vec::new();
        for r in &rule_snapshot {
            if r.preemption == PreemptionMode::Field && r.domain != "General" {
                occupied_fields.push((
                    r.domain.clone(),
                    r.auth.clone(),
                    "rule".to_string(),
                    r.name.clone(),
                    r.span.clone(),
                ));
            }
        }
        for d in &self.deontics {
            if d.preemption.normalize(d.non_derogable) == PreemptionMode::Field
                && d.domain != "General"
            {
                occupied_fields.push((
                    d.domain.clone(),
                    d.authority.clone(),
                    "deontic".to_string(),
                    d.name.clone(),
                    d.decl.span.clone(),
                ));
            }
        }

        for r in &rule_snapshot {
            if r.domain == "General" {
                continue;
            }
            if let Some((_, f_auth, f_kind, f_name, f_span)) = occupied_fields
                .iter()
                .find(|(dom, f_auth, _, _, _)| dom == &r.domain && r.auth.rank() < f_auth.rank())
            {
                self.err_with_related(
                    "E0304",
                    format!(
                        "field preemption violation: rule `{}` ({}) cannot legislate in domain `{}`, which is field-preempted by {f_kind} `{f_name}` ({f_auth})",
                        r.name, r.auth, r.domain
                    ),
                    r.span.clone(),
                    format!("field-preempting {f_kind} `{f_name}` ({f_auth}) occupying domain `{}` declared here", r.domain),
                    f_span.clone(),
                );
            }
        }

        let deontic_field_snaps: Vec<(String, AuthorityTier, String, Span)> = self
            .deontics
            .iter()
            .map(|d| {
                (
                    d.name.clone(),
                    d.authority.clone(),
                    d.domain.clone(),
                    d.decl.span.clone(),
                )
            })
            .collect();
        for (d_name, d_auth, d_domain, d_span) in deontic_field_snaps {
            if d_domain == "General" {
                continue;
            }
            if let Some((_, f_auth, f_kind, f_name, f_span)) = occupied_fields
                .iter()
                .find(|(dom, f_auth, _, _, _)| dom == &d_domain && d_auth.rank() < f_auth.rank())
            {
                self.err_with_related(
                    "E0304",
                    format!(
                        "field preemption violation: deontic `{d_name}` ({d_auth}) cannot regulate domain `{d_domain}`, which is field-preempted by {f_kind} `{f_name}` ({f_auth})"
                    ),
                    d_span,
                    format!(
                        "field-preempting {f_kind} `{f_name}` ({f_auth}) occupying domain `{d_domain}` declared here"
                    ),
                    f_span.clone(),
                );
            }
        }

        let interp_field_snaps: Vec<(String, AuthorityTier, String, Span)> = self
            .interpretations
            .iter()
            .map(|i| {
                (
                    i.name.clone(),
                    i.authority.clone(),
                    i.domain.clone(),
                    i.decl.span.clone(),
                )
            })
            .collect();
        for (i_name, i_auth, i_domain, i_span) in interp_field_snaps {
            if i_domain == "General" {
                continue;
            }
            if let Some((_, f_auth, f_kind, f_name, f_span)) = occupied_fields
                .iter()
                .find(|(dom, f_auth, _, _, _)| dom == &i_domain && i_auth.rank() < f_auth.rank())
            {
                self.err_with_related(
                    "E0304",
                    format!(
                        "field preemption violation: interpretation `{i_name}` ({i_auth}) cannot regulate domain `{i_domain}`, which is field-preempted by {f_kind} `{f_name}` ({f_auth})"
                    ),
                    i_span,
                    format!(
                        "field-preempting {f_kind} `{f_name}` ({f_auth}) occupying domain `{i_domain}` declared here"
                    ),
                    f_span.clone(),
                );
            }
        }

        // 2. Overrides & amends supremacy + 3D preemption (`E0301`, `E0302`, `E0304`, `E0305`)
        for snap in &rule_snapshot {
            for (kind, target_opt) in [("overrides", &snap.overrides), ("amends", &snap.amends)] {
                if let Some(target_name) = target_opt {
                    let targets: Vec<&RuleTargetSnap> = rule_snapshot
                        .iter()
                        .filter(|t| &t.name == target_name)
                        .collect();
                    if targets.is_empty() {
                        self.err(
                            "E0301",
                            format!("rule `{}` {kind} unknown rule `{target_name}`", snap.name),
                            snap.span.clone(),
                        );
                    } else {
                        for t in targets {
                            if snap.auth.rank() < t.auth.rank() {
                                match t.preemption {
                                    PreemptionMode::None => {}
                                    PreemptionMode::NonDerogable => {
                                        self.err_with_related(
                                            "E0302",
                                            format!(
                                                "non-derogable authority violation: `{}` ({}) cannot {kind} non-derogable rule `{target_name}` ({})",
                                                snap.name, snap.auth, t.auth
                                            ),
                                            snap.span.clone(),
                                            format!(
                                                "locked non_derogable `{target_name}` ({}) declared here",
                                                t.auth
                                            ),
                                            t.span.clone(),
                                        );
                                    }
                                    PreemptionMode::Field => {
                                        self.err_with_related(
                                            "E0304",
                                            format!(
                                                "field preemption violation: `{}` ({}) cannot {kind} field-preempted rule `{target_name}` ({})",
                                                snap.name, snap.auth, t.auth
                                            ),
                                            snap.span.clone(),
                                            format!(
                                                "field-preempted `{target_name}` ({}) declared here",
                                                t.auth
                                            ),
                                            t.span.clone(),
                                        );
                                    }
                                    PreemptionMode::Floor => {
                                        if !is_preemption_orderable(&t.return_type) {
                                            self.err_with_related(
                                                "E0302",
                                                format!(
                                                    "floor preemption violation: `{}` ({}) cannot {kind} non-orderable floor rule `{target_name}` ({}; return type `{}` cannot be compared for `>=`)",
                                                    snap.name, snap.auth, t.auth, t.return_type
                                                ),
                                                snap.span.clone(),
                                                format!(
                                                    "floor rule `{target_name}` ({}) declared here",
                                                    t.auth
                                                ),
                                                t.span.clone(),
                                            );
                                        }
                                    }
                                    PreemptionMode::Ceiling => {
                                        if !is_preemption_orderable(&t.return_type) {
                                            self.err_with_related(
                                                "E0305",
                                                format!(
                                                    "ceiling preemption violation: `{}` ({}) cannot {kind} non-orderable ceiling rule `{target_name}` ({}; return type `{}` cannot be compared for `<=`)",
                                                    snap.name, snap.auth, t.auth, t.return_type
                                                ),
                                                snap.span.clone(),
                                                format!(
                                                    "ceiling rule `{target_name}` ({}) declared here",
                                                    t.auth
                                                ),
                                                t.span.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Repeals supremacy + 3D preemption (`E0301`, `E0302`, `E0304`, `E0305`)
        let repeal_snapshot: Vec<(String, AuthorityTier, Span)> = self
            .repeals
            .iter()
            .map(|r| (r.target.clone(), r.authority.clone(), r.decl.span.clone()))
            .collect();

        for (target_name, auth, span) in repeal_snapshot {
            let targets: Vec<&RuleTargetSnap> = rule_snapshot
                .iter()
                .filter(|t| t.name == target_name)
                .collect();
            if targets.is_empty() {
                self.err(
                    "E0301",
                    format!("repeals targets unknown rule `{target_name}`"),
                    span,
                );
            } else {
                for t in targets {
                    if auth.rank() < t.auth.rank() {
                        match t.preemption {
                            PreemptionMode::None => {}
                            PreemptionMode::NonDerogable | PreemptionMode::Floor => {
                                self.err_with_related(
                                    "E0302",
                                    format!(
                                        "non-derogable authority violation: {auth} cannot repeal {} rule `{target_name}` ({})",
                                        t.preemption, t.auth
                                    ),
                                    span.clone(),
                                    format!(
                                        "locked {} `{target_name}` ({}) declared here",
                                        t.preemption, t.auth
                                    ),
                                    t.span.clone(),
                                );
                            }
                            PreemptionMode::Ceiling => {
                                self.err_with_related(
                                    "E0305",
                                    format!(
                                        "ceiling preemption violation: {auth} cannot repeal ceiling rule `{target_name}` ({})",
                                        t.auth
                                    ),
                                    span.clone(),
                                    format!("ceiling rule `{target_name}` ({}) declared here", t.auth),
                                    t.span.clone(),
                                );
                            }
                            PreemptionMode::Field => {
                                self.err_with_related(
                                    "E0304",
                                    format!(
                                        "field preemption violation: {auth} cannot repeal field-preempted rule `{target_name}` ({})",
                                        t.auth
                                    ),
                                    span.clone(),
                                    format!(
                                        "field-preempted rule `{target_name}` ({}) declared here",
                                        t.auth
                                    ),
                                    t.span.clone(),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn check_rule_body(&mut self, rule_idx: usize) {
        let rule = self.rules[rule_idx].clone();
        let mut env: BTreeMap<String, Ty> = BTreeMap::new();
        for (pname, pty) in &rule.param_types {
            env.insert(pname.clone(), pty.clone());
        }
        for party in &self.parties {
            env.insert(party.clone(), Ty::Party);
        }

        let mut inferred_adjs: BTreeSet<String> = BTreeSet::new();
        let mut sites: Vec<DiscretionarySite> = Vec::new();

        let body_ty = self.check_block(
            &rule.decl.body,
            &env,
            &rule.return_type,
            &rule.name,
            &mut inferred_adjs,
            &mut sites,
        );

        if let Err(msg) = body_ty.is_assignable_to(&rule.return_type) {
            self.err(
                "E0102",
                format!("rule `{}` return type error: {msg}", rule.name),
                rule.decl.body.span.clone(),
            );
        }

        // Enforce Rust-style `discretionary` effect discipline!
        let mut declared_adjs: BTreeSet<String> = BTreeSet::new();
        for eff in &rule.decl.declared_effects {
            if let EffectSpec::Discretionary(adjs) = eff {
                for a in adjs {
                    declared_adjs.insert(a.clone());
                }
            }
        }

        if rule.decl.explicitly_pure && !inferred_adjs.is_empty() {
            self.err(
                "E0201",
                format!(
                    "pure rule `{}` cannot invoke discretionary adjudication ({:?})",
                    rule.name, inferred_adjs
                ),
                rule.decl.span.clone(),
            );
        } else {
            for adj in &inferred_adjs {
                if !declared_adjs.contains(adj) {
                    self.err(
                        "E0202",
                        format!(
                            "undeclared discretionary effect in rule `{}`: invokes adjudicator `{adj}` without declaring `! Discretionary<{adj}>` in signature",
                            rule.name
                        ),
                        rule.decl.span.clone(),
                    );
                }
            }
        }

        // Check grandfather_if expression if present
        if let Some(gf) = &rule.decl.grandfather_if {
            let mut gf_adjs = BTreeSet::new();
            let mut gf_sites = Vec::new();
            let gf_ty = self.check_expr(gf, &mut env, &rule.name, &mut gf_adjs, &mut gf_sites);
            if let Err(msg) = gf_ty.is_assignable_to(&Ty::Bool) {
                self.err(
                    "E0103",
                    format!("grandfather_if predicate must be Bool: {msg}"),
                    gf.span.clone(),
                );
            }
        }

        let r = &mut self.rules[rule_idx];
        r.inferred_effects.discretionary_adjudicators = inferred_adjs;
        r.discretionary_sites = sites;
    }

    fn check_block(
        &mut self,
        block: &Block,
        env: &BTreeMap<String, Ty>,
        expected_return: &Ty,
        rule_name: &str,
        adjs: &mut BTreeSet<String>,
        sites: &mut Vec<DiscretionarySite>,
    ) -> Ty {
        let mut local_env = env.clone();
        let mut last_ty = Ty::Unit;
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let {
                    name,
                    ty,
                    value,
                    span,
                } => {
                    let val_ty = self.check_expr(value, &mut local_env, rule_name, adjs, sites);
                    let bound_ty = if let Some(annot) = ty {
                        let resolved = self.resolve_type(annot);
                        if let Err(msg) = val_ty.is_assignable_to(&resolved) {
                            self.err(
                                "E0104",
                                format!("let binding `{name}` type error: {msg}"),
                                span.clone(),
                            );
                        }
                        resolved
                    } else {
                        val_ty
                    };
                    local_env.insert(name.clone(), bound_ty);
                }
                Stmt::Require {
                    cond,
                    else_expr,
                    span,
                } => {
                    let cty = self.check_expr(cond, &mut local_env, rule_name, adjs, sites);
                    if *cty.base_type() != Ty::Bool && !matches!(cty, Ty::Any) {
                        self.err(
                            "E0105",
                            format!("`require` condition must be Bool, found `{cty}`"),
                            cond.span.clone(),
                        );
                    }
                    let ety = self.check_expr(else_expr, &mut local_env, rule_name, adjs, sites);
                    if let Err(msg) = ety.is_assignable_to(expected_return) {
                        self.err(
                            "E0106",
                            format!("`require ... else` return type error: {msg}"),
                            span.clone(),
                        );
                    }
                }
                Stmt::Return { value, span } => {
                    let vty = self.check_expr(value, &mut local_env, rule_name, adjs, sites);
                    if let Err(msg) = vty.is_assignable_to(expected_return) {
                        self.err(
                            "E0102",
                            format!("`return` type mismatch: {msg}"),
                            span.clone(),
                        );
                    }
                    last_ty = vty;
                }
                Stmt::Expr { expr, .. } => {
                    last_ty = self.check_expr(expr, &mut local_env, rule_name, adjs, sites);
                }
            }
        }
        block.tail.as_ref().map_or(last_ty, |tail| {
            self.check_expr(tail, &mut local_env, rule_name, adjs, sites)
        })
    }

    fn check_expr(
        &mut self,
        expr: &Expr,
        env: &mut BTreeMap<String, Ty>,
        rule_name: &str,
        adjs: &mut BTreeSet<String>,
        sites: &mut Vec<DiscretionarySite>,
    ) -> Ty {
        match &expr.kind {
            ExprKind::IntLit(_) => Ty::Int,
            ExprKind::DecimalLit(_) => Ty::Decimal,
            ExprKind::MoneyLit { currency, .. } => Ty::Money(currency.clone()),
            ExprKind::PercentLit(_) => Ty::Percent,
            ExprKind::DateLit(_) => Ty::Date,
            ExprKind::DurationLit { .. } => Ty::Duration,
            ExprKind::PhysicalLit { unit, .. } => Ty::Physical(*unit),
            ExprKind::BoolLit(_) => Ty::Bool,
            ExprKind::UnknownLit | ExprKind::Lambda { .. } => Ty::Any,
            ExprKind::StringLit(_) => Ty::String,
            ExprKind::Ident(name) => {
                if let Some(ty) = env.get(name) {
                    ty.clone()
                } else if self.parties.contains(name) {
                    Ty::Party
                } else if let Some(r) = self.rules.iter().find(|r| &r.name == name) {
                    r.return_type.clone()
                } else {
                    self.err(
                        "E0110",
                        format!("undefined identifier `{name}`"),
                        expr.span.clone(),
                    );
                    Ty::Any
                }
            }
            ExprKind::Path(segs) => {
                if segs.len() == 2
                    && let Some(enum_info) = self.enums.get(&segs[0]).cloned()
                {
                    if let Some((_, payload_ty)) =
                        enum_info.variants.iter().find(|(v, _)| v == &segs[1])
                    {
                        if let Some(pty) = payload_ty {
                            self.err(
                                "E0142",
                                format!(
                                    "enum variant `{}::{}` requires a payload argument of type `{pty}`",
                                    segs[0], segs[1]
                                ),
                                expr.span.clone(),
                            );
                        }
                        return Ty::Enum(segs[0].clone());
                    }
                    self.err(
                        "E0111",
                        format!("enum `{}` has no variant `{}`", segs[0], segs[1]),
                        expr.span.clone(),
                    );
                    return Ty::Any;
                }
                self.err(
                    "E0111",
                    format!("unresolved path `{}`", segs.join("::")),
                    expr.span.clone(),
                );
                Ty::Any
            }
            ExprKind::MapLit(entries) => {
                if entries.is_empty() {
                    Ty::Map(Box::new(Ty::Any), Box::new(Ty::Any))
                } else {
                    let first_k = self.check_expr(&entries[0].0, env, rule_name, adjs, sites);
                    let first_v = self.check_expr(&entries[0].1, env, rule_name, adjs, sites);
                    for (k, v) in &entries[1..] {
                        let kt = self.check_expr(k, env, rule_name, adjs, sites);
                        let vt = self.check_expr(v, env, rule_name, adjs, sites);
                        if let Err(msg) = kt.is_assignable_to(&first_k) {
                            self.err(
                                "E0112",
                                format!("inconsistent map key type: {msg}"),
                                k.span.clone(),
                            );
                        }
                        if let Err(msg) = vt.is_assignable_to(&first_v) {
                            self.err(
                                "E0112",
                                format!("inconsistent map value type: {msg}"),
                                v.span.clone(),
                            );
                        }
                    }
                    Ty::Map(Box::new(first_k), Box::new(first_v))
                }
            }
            ExprKind::ListLit(elems) => {
                if elems.is_empty() {
                    Ty::List(Box::new(Ty::Any))
                } else {
                    let first = self.check_expr(&elems[0], env, rule_name, adjs, sites);
                    for el in &elems[1..] {
                        let ety = self.check_expr(el, env, rule_name, adjs, sites);
                        if let Err(msg) = ety.is_assignable_to(&first) {
                            self.err(
                                "E0112",
                                format!("inconsistent list element type: {msg}"),
                                el.span.clone(),
                            );
                        }
                    }
                    Ty::List(Box::new(first))
                }
            }
            ExprKind::StructLit { name, fields } => {
                let Some(sinfo) = self.structs.get(name).cloned() else {
                    self.err(
                        "E0113",
                        format!("unknown struct `{name}`"),
                        expr.span.clone(),
                    );
                    return Ty::Any;
                };
                let mut seen = BTreeSet::new();
                for (fname, fexpr) in fields {
                    seen.insert(fname.clone());
                    let actual = self.check_expr(fexpr, env, rule_name, adjs, sites);
                    if let Some((_, expected)) = sinfo.fields.iter().find(|(f, _)| f == fname) {
                        if let Err(msg) = actual.is_assignable_to(expected) {
                            self.err(
                                "E0114",
                                format!("struct `{name}` field `{fname}` type error: {msg}"),
                                fexpr.span.clone(),
                            );
                        }
                    } else {
                        self.err(
                            "E0115",
                            format!("struct `{name}` has no field `{fname}`"),
                            fexpr.span.clone(),
                        );
                    }
                }
                for (fname, _) in &sinfo.fields {
                    if !seen.contains(fname) {
                        self.err(
                            "E0116",
                            format!("missing required field `{fname}` in struct `{name}`"),
                            expr.span.clone(),
                        );
                    }
                }
                Ty::Struct(name.clone())
            }
            ExprKind::Unary { op, expr: inner } => {
                let ity = self.check_expr(inner, env, rule_name, adjs, sites);
                let std = ity.evidence_standard();
                match op {
                    UnaryOp::Not => {
                        if *ity.base_type() != Ty::Bool && !matches!(ity, Ty::Any) {
                            self.err(
                                "E0117",
                                format!("logical `!` requires Bool, found `{ity}`"),
                                expr.span.clone(),
                            );
                        }
                        Ty::Bool.with_evidence(std)
                    }
                    UnaryOp::Neg => ity,
                }
            }
            ExprKind::Binary { op, left, right } => {
                let lty = self.check_expr(left, env, rule_name, adjs, sites);
                let rty = self.check_expr(right, env, rule_name, adjs, sites);
                self.check_binary(*op, &lty, &rty, &expr.span)
            }
            ExprKind::InList { item, list } => {
                let ity = self.check_expr(item, env, rule_name, adjs, sites);
                let lty = self.check_expr(list, env, rule_name, adjs, sites);
                match lty.base_type() {
                    Ty::List(elem_ty) => {
                        if let Err(msg) = ity.is_assignable_to(elem_ty) {
                            self.err(
                                "E0118",
                                format!("`in` element type mismatch: {msg}"),
                                expr.span.clone(),
                            );
                        }
                    }
                    Ty::Map(key_ty, _) => {
                        if let Err(msg) = ity.is_assignable_to(key_ty) {
                            self.err(
                                "E0118",
                                format!("`in` map key type mismatch: {msg}"),
                                expr.span.clone(),
                            );
                        }
                    }
                    Ty::Any => {}
                    other => {
                        self.err(
                            "E0118",
                            format!(
                                "right-hand side of `in` must be a List or Map, found `{other}`"
                            ),
                            list.span.clone(),
                        );
                    }
                }
                Ty::Bool.with_evidence(ity.evidence_standard().min(lty.evidence_standard()))
            }
            ExprKind::FieldAccess { target, field } => {
                let tty = self.check_expr(target, env, rule_name, adjs, sites);
                match tty.base_type() {
                    Ty::Struct(sname) => {
                        if let Some(sinfo) = self.structs.get(sname)
                            && let Some((_, fty)) = sinfo.fields.iter().find(|(f, _)| f == field)
                        {
                            return fty.clone();
                        }
                        self.err(
                            "E0119",
                            format!("struct `{sname}` has no field `{field}`"),
                            expr.span.clone(),
                        );
                        Ty::Any
                    }
                    Ty::Date if matches!(field.as_str(), "year" | "month" | "day") => Ty::Int,
                    Ty::Any => Ty::Any,
                    other => {
                        self.err(
                            "E0119",
                            format!("cannot access field `{field}` on type `{other}`"),
                            expr.span.clone(),
                        );
                        Ty::Any
                    }
                }
            }
            ExprKind::Index { target, index } => {
                let tty = self.check_expr(target, env, rule_name, adjs, sites);
                let ity = self.check_expr(index, env, rule_name, adjs, sites);
                match tty.base_type() {
                    Ty::List(el) => {
                        if *ity.base_type() != Ty::Int && !matches!(ity, Ty::Any) {
                            self.err(
                                "E0120",
                                format!("list index must be Int, found `{ity}`"),
                                index.span.clone(),
                            );
                        }
                        (**el).clone()
                    }
                    Ty::Map(k, v) => {
                        if let Err(msg) = ity.is_assignable_to(k) {
                            self.err(
                                "E0120",
                                format!("map index key type mismatch: {msg}"),
                                index.span.clone(),
                            );
                        }
                        (**v).clone()
                    }
                    Ty::Any => Ty::Any,
                    other => {
                        self.err(
                            "E0120",
                            format!("cannot index type `{other}`"),
                            expr.span.clone(),
                        );
                        Ty::Any
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                self.check_call(callee, args, env, rule_name, adjs, sites, &expr.span)
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cty = self.check_expr(cond, env, rule_name, adjs, sites);
                if *cty.base_type() != Ty::Bool && !matches!(cty, Ty::Any) {
                    self.err(
                        "E0121",
                        format!("`if` condition must be Bool, found `{cty}`"),
                        cond.span.clone(),
                    );
                }
                let then_ty = self.check_block(then_branch, env, &Ty::Any, rule_name, adjs, sites);
                else_branch.as_ref().map_or(Ty::Unit, |eb| {
                    let else_ty = self.check_expr(eb, env, rule_name, adjs, sites);
                    let std = cty
                        .evidence_standard()
                        .min(then_ty.evidence_standard())
                        .min(else_ty.evidence_standard());
                    if then_ty.base_type() != else_ty.base_type()
                        && !matches!(then_ty, Ty::Any)
                        && !matches!(else_ty, Ty::Any)
                    {
                        self.err(
                            "E0122",
                            format!("`if`/`else` branch mismatch: `{then_ty}` vs `{else_ty}`"),
                            expr.span.clone(),
                        );
                    }
                    then_ty.with_evidence(std)
                })
            }
            ExprKind::Match { scrutinee, arms } => {
                let scrutinee_ty = self.check_expr(scrutinee, env, rule_name, adjs, sites);
                let mut result_ty: Option<Ty> = None;
                let mut covered_variants: BTreeSet<String> = BTreeSet::new();
                let mut has_catchall = false;
                for arm in arms {
                    let mut arm_env = env.clone();
                    match &arm.pattern {
                        Pattern::Wildcard => has_catchall = true,
                        Pattern::Ident(var) => {
                            has_catchall = true;
                            arm_env.insert(var.clone(), scrutinee_ty.clone());
                        }
                        Pattern::Variant { path, binding } => {
                            if path.len() == 2
                                && let Some(einfo) = self.enums.get(&path[0]).cloned()
                            {
                                if let Some((_, payload_ty)) =
                                    einfo.variants.iter().find(|(v, _)| v == &path[1])
                                {
                                    covered_variants.insert(path[1].clone());
                                    match (payload_ty, binding) {
                                        (Some(pty), Some(bvar)) => {
                                            if bvar != "_" {
                                                arm_env.insert(bvar.clone(), pty.clone());
                                            }
                                        }
                                        (Some(pty), None) => {
                                            self.err(
                                                "E0125",
                                                format!(
                                                    "variant `{}::{}` carries payload `{pty}`; bind it as `{}::{}(x)` or ignore with `{}::{}(_)`",
                                                    path[0], path[1], path[0], path[1], path[0], path[1]
                                                ),
                                                arm.span.clone(),
                                            );
                                        }
                                        (None, Some(_)) => {
                                            self.err(
                                                "E0125",
                                                format!(
                                                    "unit variant `{}::{}` has no payload to destructure",
                                                    path[0], path[1]
                                                ),
                                                arm.span.clone(),
                                            );
                                        }
                                        (None, None) => {}
                                    }
                                } else {
                                    self.err(
                                        "E0124",
                                        format!("enum `{}` has no variant `{}`", path[0], path[1]),
                                        arm.span.clone(),
                                    );
                                }
                            } else {
                                self.err(
                                    "E0124",
                                    format!("unknown enum variant pattern `{}`", path.join("::")),
                                    arm.span.clone(),
                                );
                            }
                        }
                        _ => {}
                    }
                    let bty = self.check_expr(&arm.body, &mut arm_env, rule_name, adjs, sites);
                    if let Some(prev) = &result_ty {
                        if prev.base_type() != bty.base_type()
                            && !matches!(prev, Ty::Any)
                            && !matches!(bty, Ty::Any)
                        {
                            self.err(
                                "E0123",
                                format!("`match` arm type mismatch: `{prev}` vs `{bty}`"),
                                arm.span.clone(),
                            );
                        }
                    } else {
                        result_ty = Some(bty);
                    }
                }
                if !has_catchall
                    && let Ty::Enum(ename) = scrutinee_ty.base_type()
                    && let Some(einfo) = self.enums.get(ename).cloned()
                {
                    let missing: Vec<&str> = einfo
                        .variants
                        .iter()
                        .filter(|(v, _)| !covered_variants.contains(v))
                        .map(|(v, _)| v.as_str())
                        .collect();
                    if !missing.is_empty() {
                        self.err(
                            "E0126",
                            format!(
                                "non-exhaustive `match` on enum `{ename}`: missing variant(s) {}",
                                missing.join(", ")
                            ),
                            expr.span.clone(),
                        );
                    }
                }
                result_ty.unwrap_or(Ty::Unit)
            }
            ExprKind::Block(b) => self.check_block(b, env, &Ty::Any, rule_name, adjs, sites),
            ExprKind::Discretionary(d) => {
                let ret_ty = self.resolve_type(&d.return_type);
                adjs.insert(d.adjudicator.clone());
                self.adjudicators.insert(d.adjudicator.clone());

                let mut sh_names = Vec::new();
                for sh in &d.safe_harbors {
                    sh_names.push(sh.name.clone());
                    let cty = self.check_expr(&sh.condition, env, rule_name, adjs, sites);
                    if *cty.base_type() != Ty::Bool && !matches!(cty, Ty::Any) {
                        self.err(
                            "E0203",
                            format!(
                                "safe_harbor `{}` condition must be Bool, found `{cty}`",
                                sh.name
                            ),
                            sh.condition.span.clone(),
                        );
                    }
                    let rty = self.check_expr(&sh.result, env, rule_name, adjs, sites);
                    if let Err(msg) = rty.is_assignable_to(&ret_ty) {
                        self.err(
                            "E0204",
                            format!("safe_harbor `{}` result mismatch: {msg}", sh.name),
                            sh.result.span.clone(),
                        );
                    }
                }

                sites.push(DiscretionarySite {
                    rule_name: rule_name.to_string(),
                    source_file: expr.span.file.clone(),
                    citation: d.citation.clone(),
                    adjudicator: d.adjudicator.clone(),
                    return_type: ret_ty.to_string(),
                    safe_harbor_count: d.safe_harbors.len(),
                    safe_harbor_names: sh_names,
                    factors: d.factors.clone(),
                    prompt: d.prompt.clone(),
                    span: expr.span.clone(),
                });

                ret_ty
            }
            ExprKind::Presumed {
                default_expr,
                rebuttable_by,
                standard,
                rebuttal,
            } => {
                let dty = self.check_expr(default_expr, env, rule_name, adjs, sites);
                let _rty = self.check_expr(rebuttal, env, rule_name, adjs, sites);
                Ty::Presumed {
                    inner: Box::new(dty.base_type().clone()),
                    rebuttable_by: Some(rebuttable_by.clone()),
                    standard: *standard,
                }
            }
        }
    }

    fn check_binary(&mut self, op: BinaryOp, lty: &Ty, rty: &Ty, span: &Span) -> Ty {
        let std = lty.evidence_standard().min(rty.evidence_standard());
        let l = lty.base_type();
        let r = rty.base_type();

        if matches!(l, Ty::Any) || matches!(r, Ty::Any) {
            return match op {
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => Ty::Bool.with_evidence(std),
                _ => {
                    if matches!(l, Ty::Any) {
                        rty.clone()
                    } else {
                        lty.clone()
                    }
                }
            };
        }

        match op {
            BinaryOp::And | BinaryOp::Or => {
                if *l != Ty::Bool || *r != Ty::Bool {
                    self.err(
                        "E0130",
                        format!(
                            "logical operator requires Bool operands, found `{lty}` and `{rty}`"
                        ),
                        span.clone(),
                    );
                }
                Ty::Bool.with_evidence(std)
            }
            BinaryOp::Eq | BinaryOp::Ne => {
                if l != r
                    && !matches!(
                        (l, r),
                        (Ty::Int, Ty::Decimal)
                            | (Ty::Decimal, Ty::Int)
                            | (Ty::String, Ty::Party)
                            | (Ty::Party, Ty::String)
                    )
                {
                    self.err(
                        "E0131",
                        format!("cannot compare incompatible types `{lty}` and `{rty}`"),
                        span.clone(),
                    );
                }
                Ty::Bool.with_evidence(std)
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                if l != r && !matches!((l, r), (Ty::Int, Ty::Decimal) | (Ty::Decimal, Ty::Int)) {
                    self.err(
                        "E0132",
                        format!("cannot order incompatible types `{lty}` and `{rty}`"),
                        span.clone(),
                    );
                }
                Ty::Bool.with_evidence(std)
            }
            BinaryOp::Add | BinaryOp::Sub => match (l, r) {
                (Ty::Int, Ty::Int) => Ty::Int.with_evidence(std),
                (Ty::Decimal | Ty::Int, Ty::Decimal) | (Ty::Decimal, Ty::Int) => {
                    Ty::Decimal.with_evidence(std)
                }
                (Ty::Percent, Ty::Percent) => Ty::Percent.with_evidence(std),
                (Ty::Money(c1), Ty::Money(c2)) if c1 == c2 => {
                    Ty::Money(c1.clone()).with_evidence(std)
                }
                (Ty::Physical(u1), Ty::Physical(u2)) if u1 == u2 => {
                    Ty::Physical(*u1).with_evidence(std)
                }
                (Ty::Date, Ty::Duration) => Ty::Date.with_evidence(std),
                (Ty::Date, Ty::Date) if op == BinaryOp::Sub => Ty::Duration.with_evidence(std),
                (Ty::Duration, Ty::Duration) => Ty::Duration.with_evidence(std),
                _ => {
                    self.err(
                        "E0133",
                        format!("incompatible types for arithmetic `{op:?}`: `{lty}` and `{rty}`"),
                        span.clone(),
                    );
                    Ty::Any
                }
            },
            BinaryOp::Mul => match (l, r) {
                (Ty::Int, Ty::Int) => Ty::Int.with_evidence(std),
                (Ty::Decimal | Ty::Int, Ty::Decimal | Ty::Percent)
                | (Ty::Decimal, Ty::Int)
                | (Ty::Percent, Ty::Decimal | Ty::Int) => Ty::Decimal.with_evidence(std),
                (Ty::Money(c), Ty::Percent | Ty::Decimal | Ty::Int)
                | (Ty::Percent | Ty::Decimal | Ty::Int, Ty::Money(c)) => {
                    Ty::Money(c.clone()).with_evidence(std)
                }
                (Ty::Percent, Ty::Percent) => Ty::Percent.with_evidence(std),
                (Ty::Physical(PhysicalUnit::Feet), Ty::Physical(PhysicalUnit::Feet)) => {
                    Ty::Physical(PhysicalUnit::SqFt).with_evidence(std)
                }
                (Ty::Physical(u), Ty::Int | Ty::Decimal | Ty::Percent)
                | (Ty::Int | Ty::Decimal | Ty::Percent, Ty::Physical(u)) => {
                    Ty::Physical(*u).with_evidence(std)
                }
                _ => {
                    self.err(
                        "E0134",
                        format!("incompatible types for `*`: `{lty}` and `{rty}`"),
                        span.clone(),
                    );
                    Ty::Any
                }
            },
            BinaryOp::Div => match (l, r) {
                (Ty::Int | Ty::Decimal, Ty::Int | Ty::Decimal) => Ty::Decimal.with_evidence(std),
                (Ty::Money(c), Ty::Int | Ty::Decimal | Ty::Percent) => {
                    Ty::Money(c.clone()).with_evidence(std)
                }
                (Ty::Money(c1), Ty::Money(c2)) if c1 == c2 => Ty::Decimal.with_evidence(std),
                (Ty::Physical(u1), Ty::Physical(u2)) if u1 == u2 => Ty::Decimal.with_evidence(std),
                (Ty::Physical(u), Ty::Int | Ty::Decimal) => Ty::Physical(*u).with_evidence(std),
                _ => {
                    self.err(
                        "E0135",
                        format!("incompatible types for `/`: `{lty}` and `{rty}`"),
                        span.clone(),
                    );
                    Ty::Any
                }
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        env: &mut BTreeMap<String, Ty>,
        rule_name: &str,
        adjs: &mut BTreeSet<String>,
        sites: &mut Vec<DiscretionarySite>,
        span: &Span,
    ) -> Ty {
        if let ExprKind::Path(segs) = &callee.kind {
            if segs.len() == 2
                && let Some(einfo) = self.enums.get(&segs[0]).cloned()
            {
                if let Some((_, payload_ty)) = einfo.variants.iter().find(|(v, _)| v == &segs[1]) {
                    if let Some(expected_ty) = payload_ty {
                        if args.len() != 1 {
                            self.err(
                                "E0141",
                                format!(
                                    "enum variant `{}::{}` expects 1 payload argument, found {}",
                                    segs[0],
                                    segs[1],
                                    args.len()
                                ),
                                span.clone(),
                            );
                            return Ty::Enum(segs[0].clone());
                        }
                        let actual_ty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                        if let Err(msg) = actual_ty.is_assignable_to(expected_ty) {
                            self.err(
                                "E0142",
                                format!("payload argument for `{}::{}`: {msg}", segs[0], segs[1]),
                                args[0].span.clone(),
                            );
                        }
                        return Ty::Enum(segs[0].clone())
                            .with_evidence(actual_ty.evidence_standard());
                    }
                    self.err(
                        "E0141",
                        format!(
                            "unit enum variant `{}::{}` takes no payload arguments",
                            segs[0], segs[1]
                        ),
                        span.clone(),
                    );
                    return Ty::Enum(segs[0].clone());
                }
                self.err(
                    "E0111",
                    format!("enum `{}` has no variant `{}`", segs[0], segs[1]),
                    span.clone(),
                );
                return Ty::Any;
            }
            self.err(
                "E0143",
                format!("cannot invoke path `{}`", segs.join("::")),
                span.clone(),
            );
            return Ty::Any;
        }

        let name = match &callee.kind {
            ExprKind::Ident(n) => n.as_str(),
            _ => return Ty::Any,
        };

        // Built-in functions
        match name {
            "min" | "max" => {
                let mut ret = Ty::Any;
                for a in args {
                    ret = self.check_expr(a, env, rule_name, adjs, sites);
                }
                return ret;
            }
            "clamp" => {
                if args.len() == 3 {
                    let t = self.check_expr(&args[0], env, rule_name, adjs, sites);
                    let _ = self.check_expr(&args[1], env, rule_name, adjs, sites);
                    let _ = self.check_expr(&args[2], env, rule_name, adjs, sites);
                    return t;
                }
                return Ty::Any;
            }
            "round_half_up" | "floor_dollars" | "ceil_dollars" | "abs" => {
                if let Some(first) = args.first() {
                    let t = self.check_expr(first, env, rule_name, adjs, sites);
                    for rest in &args[1..] {
                        let _ = self.check_expr(rest, env, rule_name, adjs, sites);
                    }
                    return t;
                }
                return Ty::Any;
            }
            "days_between" | "len" => {
                for a in args {
                    let _ = self.check_expr(a, env, rule_name, adjs, sites);
                }
                return Ty::Int;
            }
            "day_of_week"
            | "is_weekend"
            | "is_business_day"
            | "next_business_day"
            | "prev_business_day"
            | "add_business_days"
            | "business_days_between" => {
                return self.check_calendar_builtin(name, args, span, env, rule_name, adjs, sites);
            }
            "get_or" => {
                if args.len() != 3 {
                    self.err(
                        "E0141",
                        format!(
                            "`get_or(map, key, default)` expects 3 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Any;
                }
                let mty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                let kty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                let dty = self.check_expr(&args[2], env, rule_name, adjs, sites);
                if let Ty::Map(ek, ev) = mty.base_type() {
                    if let Err(msg) = kty.is_assignable_to(ek) {
                        self.err(
                            "E0142",
                            format!("`get_or` key type mismatch: {msg}"),
                            args[1].span.clone(),
                        );
                    }
                    if let Err(msg) = dty.is_assignable_to(ev) {
                        self.err(
                            "E0142",
                            format!("`get_or` default value type mismatch: {msg}"),
                            args[2].span.clone(),
                        );
                    }
                    return (**ev).clone().with_evidence(
                        mty.evidence_standard()
                            .min(kty.evidence_standard())
                            .min(dty.evidence_standard()),
                    );
                }
                return dty;
            }
            "contains_key" => {
                if args.len() != 2 {
                    self.err(
                        "E0141",
                        format!(
                            "`contains_key(map, key)` expects 2 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Bool;
                }
                let mty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                let kty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                if let Ty::Map(ek, _) = mty.base_type()
                    && let Err(msg) = kty.is_assignable_to(ek)
                {
                    self.err(
                        "E0142",
                        format!("`contains_key` key type mismatch: {msg}"),
                        args[1].span.clone(),
                    );
                }
                return Ty::Bool
                    .with_evidence(mty.evidence_standard().min(kty.evidence_standard()));
            }
            "insert" => {
                if args.len() != 3 {
                    self.err(
                        "E0141",
                        format!(
                            "`insert(map, key, value)` expects 3 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Any;
                }
                let mty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                let kty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                let vty = self.check_expr(&args[2], env, rule_name, adjs, sites);
                if let Ty::Map(ek, ev) = mty.base_type() {
                    if let Err(msg) = kty.is_assignable_to(ek) {
                        self.err(
                            "E0142",
                            format!("`insert` key type mismatch: {msg}"),
                            args[1].span.clone(),
                        );
                    }
                    if let Err(msg) = vty.is_assignable_to(ev) {
                        self.err(
                            "E0142",
                            format!("`insert` value type mismatch: {msg}"),
                            args[2].span.clone(),
                        );
                    }
                    return Ty::Map(
                        Box::new(if matches!(ek.as_ref(), Ty::Any) {
                            kty
                        } else {
                            (**ek).clone()
                        }),
                        Box::new(if matches!(ev.as_ref(), Ty::Any) {
                            vty
                        } else {
                            (**ev).clone()
                        }),
                    );
                }
                return Ty::Map(Box::new(kty), Box::new(vty));
            }
            "evidence" => {
                // evidence(val, Preponderance)
                if args.len() == 2 {
                    let inner = self.check_expr(&args[0], env, rule_name, adjs, sites);
                    if let ExprKind::Ident(std_name) = &args[1].kind
                        && let Some(std) = EvidenceStandard::from_name(std_name)
                    {
                        return inner.with_evidence(std);
                    }
                    self.err(
                        "E0140",
                        "second argument to `evidence(val, Standard)` must be a valid evidentiary standard",
                        args[1].span.clone(),
                    );
                }
                return Ty::Any;
            }
            "meets_standard" => {
                if args.len() == 2 {
                    let _ = self.check_expr(&args[0], env, rule_name, adjs, sites);
                }
                return Ty::Bool;
            }
            "fold" | "sum" | "any" | "all" | "filter" => {
                let list_ty = args.first().map_or(Ty::Any, |first| {
                    self.check_expr(first, env, rule_name, adjs, sites)
                });
                let elem_ty = match list_ty.base_type() {
                    Ty::List(el) => (**el).clone(),
                    _ => Ty::Any,
                };
                match name {
                    "fold" if args.len() == 3 => {
                        let init_ty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                        if let ExprKind::Lambda { params, body } = &args[2].kind {
                            let mut lenv = env.clone();
                            if let Some(p0) = params.first() {
                                lenv.insert(p0.clone(), init_ty);
                            }
                            if let Some(p1) = params.get(1) {
                                lenv.insert(p1.clone(), elem_ty);
                            }
                            return self.check_expr(body, &mut lenv, rule_name, adjs, sites);
                        }
                        return init_ty;
                    }
                    "sum" if args.len() == 2 => {
                        if let ExprKind::Lambda { params, body } = &args[1].kind {
                            let mut lenv = env.clone();
                            if let Some(p0) = params.first() {
                                lenv.insert(p0.clone(), elem_ty);
                            }
                            return self.check_expr(body, &mut lenv, rule_name, adjs, sites);
                        }
                        return Ty::Decimal;
                    }
                    "any" | "all" => {
                        if let Some(Expr {
                            kind: ExprKind::Lambda { params, body },
                            ..
                        }) = args.get(1)
                        {
                            let mut lenv = env.clone();
                            if let Some(p0) = params.first() {
                                lenv.insert(p0.clone(), elem_ty);
                            }
                            let _ = self.check_expr(body, &mut lenv, rule_name, adjs, sites);
                        }
                        return Ty::Bool;
                    }
                    "filter" => {
                        if let Some(Expr {
                            kind: ExprKind::Lambda { params, body },
                            ..
                        }) = args.get(1)
                        {
                            let mut lenv = env.clone();
                            if let Some(p0) = params.first() {
                                lenv.insert(p0.clone(), elem_ty.clone());
                            }
                            let _ = self.check_expr(body, &mut lenv, rule_name, adjs, sites);
                        }
                        return Ty::List(Box::new(elem_ty));
                    }
                    _ => return Ty::Any,
                }
            }
            "assert"
            | "assert_eq"
            | "assert_pure"
            | "assert_needs_adjudication"
            | "assert_unknown"
            | "with_oracle"
            | "as_of" => {
                for a in args {
                    let _ = self.check_expr(a, env, rule_name, adjs, sites);
                }
                return Ty::Unit;
            }
            _ => {}
        }

        // User-defined rule lookup
        let matching_rules: Vec<CheckedRule> = self
            .rules
            .iter()
            .filter(|r| r.name == name)
            .cloned()
            .collect();

        if let Some(target_rule) = matching_rules.first() {
            if args.len() == target_rule.param_types.len() {
                for (arg, (pname, expected_ty)) in args.iter().zip(&target_rule.param_types) {
                    let actual_ty = self.check_expr(arg, env, rule_name, adjs, sites);
                    if let Err(msg) = actual_ty.is_assignable_to(expected_ty) {
                        self.err(
                            "E0142",
                            format!("argument `{pname}` in call to `{name}`: {msg}"),
                            arg.span.clone(),
                        );
                    }
                }
            } else {
                self.err(
                    "E0141",
                    format!(
                        "rule `{name}` expects {} argument(s), found {}",
                        target_rule.param_types.len(),
                        args.len()
                    ),
                    span.clone(),
                );
            }

            // Propagate declared discretionary effects transitively across rule calls
            for eff in &target_rule.decl.declared_effects {
                if let EffectSpec::Discretionary(target_adjs) = eff {
                    for a in target_adjs {
                        adjs.insert(a.clone());
                    }
                }
            }
            return target_rule.return_type.clone();
        }

        // User-defined executable judicial holding lookup
        if let Some(target_holding) = self
            .holdings
            .iter()
            .find(|h| h.name == name && h.decl.body.is_some())
            .cloned()
        {
            if args.len() == target_holding.param_types.len() {
                for (arg, (pname, expected_ty)) in args.iter().zip(&target_holding.param_types) {
                    let actual_ty = self.check_expr(arg, env, rule_name, adjs, sites);
                    if let Err(msg) = actual_ty.is_assignable_to(expected_ty) {
                        self.err(
                            "E0142",
                            format!("argument `{pname}` in call to holding `{name}`: {msg}"),
                            arg.span.clone(),
                        );
                    }
                }
            } else {
                self.err(
                    "E0141",
                    format!(
                        "holding `{name}` expects {} argument(s), found {}",
                        target_holding.param_types.len(),
                        args.len()
                    ),
                    span.clone(),
                );
            }
            return target_holding.return_type.unwrap_or(Ty::Any);
        }

        // User-defined competing statutory interpretation lookup
        if let Some(target_interp) = self
            .interpretations
            .iter()
            .find(|i| i.name == name)
            .cloned()
        {
            if args.len() == target_interp.param_types.len() {
                for (arg, (pname, expected_ty)) in args.iter().zip(&target_interp.param_types) {
                    let actual_ty = self.check_expr(arg, env, rule_name, adjs, sites);
                    if let Err(msg) = actual_ty.is_assignable_to(expected_ty) {
                        self.err(
                            "E0142",
                            format!("argument `{pname}` in call to interpretation `{name}`: {msg}"),
                            arg.span.clone(),
                        );
                    }
                }
            } else {
                self.err(
                    "E0141",
                    format!(
                        "interpretation `{name}` expects {} argument(s), found {}",
                        target_interp.param_types.len(),
                        args.len()
                    ),
                    span.clone(),
                );
            }
            return target_interp.return_type;
        }

        self.err(
            "E0143",
            format!("call to undefined rule or function `{name}`"),
            span.clone(),
        );
        Ty::Any
    }

    fn check_holdings_and_precedent(&mut self) {
        let mut by_name: BTreeMap<String, CheckedHolding> = BTreeMap::new();
        for h in self.holdings.clone() {
            if let Some(prev) = by_name.insert(h.name.clone(), h.clone()) {
                self.err_with_related(
                    "E0705",
                    format!(
                        "duplicate holding `{}` (already declared in `{}`)",
                        h.name, prev.source_file
                    ),
                    h.decl.span,
                    format!("previous declaration of holding `{}` here", h.name),
                    prev.decl.span,
                );
            }
        }

        let holdings_snap = self.holdings.clone();
        for h in &holdings_snap {
            // Validate `overrules` references, court hierarchy (`E0701`), dates (`E0703`), and self-overrule (`E0704`)
            for target_name in &h.overrules {
                if target_name == &h.name {
                    self.err(
                        "E0704",
                        format!("holding `{}` cannot overrule itself", h.name),
                        h.decl.span.clone(),
                    );
                    continue;
                }
                let Some(target) = by_name.get(target_name) else {
                    self.err(
                        "E0702",
                        format!(
                            "holding `{}` overrules unknown holding `{target_name}`",
                            h.name
                        ),
                        h.decl.span.clone(),
                    );
                    continue;
                };
                if !h.court.can_overrule(&target.court) {
                    self.err_with_related(
                        "E0701",
                        format!(
                            "court hierarchy violation: `{}` ({}) lacks authority to overrule `{target_name}` ({})",
                            h.name, h.court, target.court
                        ),
                        h.decl.span.clone(),
                        format!(
                            "governing holding `{target_name}` ({}) declared here",
                            target.court
                        ),
                        target.decl.span.clone(),
                    );
                }
                if let (Some(d_new), Some(d_old)) = (h.decided, target.decided)
                    && d_new < d_old
                {
                    self.err_with_related(
                        "E0703",
                        format!(
                            "anachronistic overrule: `{}` (decided {d_new}) cannot overrule `{target_name}` (decided {d_old})",
                            h.name
                        ),
                        h.decl.span.clone(),
                        format!("later holding `{target_name}` (decided {d_old}) declared here"),
                        target.decl.span.clone(),
                    );
                }
            }

            // Validate `follows` and `distinguishes` references
            for (rel, refs) in [("follows", &h.follows), ("distinguishes", &h.distinguishes)] {
                for target_name in refs {
                    if target_name == &h.name {
                        self.err(
                            "E0704",
                            format!("holding `{}` cannot {rel} itself", h.name),
                            h.decl.span.clone(),
                        );
                    } else if !by_name.contains_key(target_name) {
                        self.err(
                            "E0702",
                            format!("holding `{}` {rel} unknown holding `{target_name}`", h.name),
                            h.decl.span.clone(),
                        );
                    }
                }
            }
        }

        // Validate `rule ... follows <holding>` and `interpretation ... follows <holding>` references
        for r in self.rules.clone() {
            for target_name in &r.decl.follows {
                if !by_name.contains_key(target_name) {
                    self.err(
                        "E0702",
                        format!("rule `{}` follows unknown holding `{target_name}`", r.name),
                        r.decl.span.clone(),
                    );
                }
            }
        }
        for interp in self.interpretations.clone() {
            for target_name in &interp.follows {
                if !by_name.contains_key(target_name) {
                    self.err(
                        "E0702",
                        format!(
                            "interpretation `{}` follows unknown holding `{target_name}`",
                            interp.name
                        ),
                        interp.decl.span.clone(),
                    );
                }
            }
        }

        // Detect cycles in `overrules` or `follows` graphs (`E0704`)
        for (edge_label, use_overrules) in [("overrules", true), ("follows", false)] {
            let mut visited: BTreeSet<String> = BTreeSet::new();
            let mut stack: BTreeSet<String> = BTreeSet::new();
            for h in &holdings_snap {
                if !visited.contains(&h.name)
                    && Self::detect_holding_cycle(
                        &h.name,
                        use_overrules,
                        &by_name,
                        &mut visited,
                        &mut stack,
                    )
                {
                    self.err(
                        "E0704",
                        format!(
                            "cyclic `{edge_label}` precedent chain involving holding `{}`",
                            h.name
                        ),
                        h.decl.span.clone(),
                    );
                }
            }
        }

        compute_holding_statuses(&mut self.holdings);
    }

    fn detect_holding_cycle(
        node: &str,
        use_overrules: bool,
        by_name: &BTreeMap<String, CheckedHolding>,
        visited: &mut BTreeSet<String>,
        stack: &mut BTreeSet<String>,
    ) -> bool {
        visited.insert(node.to_string());
        stack.insert(node.to_string());
        if let Some(h) = by_name.get(node) {
            let neighbors = if use_overrules {
                &h.overrules
            } else {
                &h.follows
            };
            for next in neighbors {
                if stack.contains(next) {
                    return true;
                }
                if !visited.contains(next)
                    && Self::detect_holding_cycle(next, use_overrules, by_name, visited, stack)
                {
                    return true;
                }
            }
        }
        stack.remove(node);
        false
    }

    fn check_holding_body(&mut self, holding_idx: usize) {
        let holding = self.holdings[holding_idx].clone();
        let (Some(body), Some(ret_ty)) = (&holding.decl.body, &holding.return_type) else {
            return;
        };
        let mut env: BTreeMap<String, Ty> = BTreeMap::new();
        for (pname, pty) in &holding.param_types {
            env.insert(pname.clone(), pty.clone());
        }
        for party in &self.parties {
            env.insert(party.clone(), Ty::Party);
        }
        let mut inferred_adjs: BTreeSet<String> = BTreeSet::new();
        let mut sites: Vec<DiscretionarySite> = Vec::new();
        let body_ty = self.check_block(
            body,
            &env,
            ret_ty,
            &holding.name,
            &mut inferred_adjs,
            &mut sites,
        );
        if let Err(msg) = body_ty.is_assignable_to(ret_ty) {
            self.err(
                "E0102",
                format!("holding `{}` return type mismatch: {msg}", holding.name),
                body.span.clone(),
            );
        }
        if !inferred_adjs.is_empty() {
            self.err(
                "E0201",
                format!(
                    "executable judicial holding `{}` must be deterministic (cannot contain nested discretionary blocks for {:?})",
                    holding.name, inferred_adjs
                ),
                holding.decl.span.clone(),
            );
        }
    }

    fn check_interpretations_and_delegations(&mut self) {
        // 1. Duplicate interpretation names (`E0706`) & signature compatibility (`E0707`)
        let mut seen_interps: BTreeMap<String, CheckedInterpretation> = BTreeMap::new();
        let mut first_by_target: BTreeMap<String, CheckedInterpretation> = BTreeMap::new();
        let interps = self.interpretations.clone();
        let rules = self.rules.clone();

        for interp in &interps {
            if let Some(prev) = seen_interps.insert(interp.name.clone(), interp.clone()) {
                self.err_with_related(
                    "E0706",
                    format!(
                        "duplicate interpretation `{}` (already declared in `{}`)",
                        interp.name, prev.source_file
                    ),
                    interp.decl.span.clone(),
                    format!(
                        "previous declaration of interpretation `{}` here",
                        interp.name
                    ),
                    prev.decl.span,
                );
            }
            if let Some(base_rule) = rules.iter().find(|r| r.name == interp.target) {
                let params_match = base_rule.param_types.len() == interp.param_types.len()
                    && base_rule
                        .param_types
                        .iter()
                        .zip(&interp.param_types)
                        .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type());
                let ret_match = base_rule.return_type.base_type() == interp.return_type.base_type();
                if !params_match || !ret_match {
                    self.err_with_related(
                        "E0707",
                        format!(
                            "interpretation `{}` signature does not match target rule `{}`",
                            interp.name, base_rule.name
                        ),
                        interp.decl.span.clone(),
                        format!("target rule `{}` declared here", base_rule.name),
                        base_rule.decl.span.clone(),
                    );
                }
            } else if let Some(sibling) = first_by_target.get(&interp.target) {
                let params_match = sibling.param_types.len() == interp.param_types.len()
                    && sibling
                        .param_types
                        .iter()
                        .zip(&interp.param_types)
                        .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type());
                let ret_match = sibling.return_type.base_type() == interp.return_type.base_type();
                if !params_match || !ret_match {
                    self.err_with_related(
                        "E0707",
                        format!(
                            "interpretation `{}` signature does not match sibling interpretation `{}` of `{}`",
                            interp.name, sibling.name, interp.target
                        ),
                        interp.decl.span.clone(),
                        format!("sibling interpretation `{}` declared here", sibling.name),
                        sibling.decl.span.clone(),
                    );
                }
            } else {
                first_by_target.insert(interp.target.clone(), interp.clone());
            }
        }

        // 2. Validate internal `delegated_by` references (`E0307`) & cycles (`E0308`)
        let mut valid_delegators: BTreeSet<String> = BTreeSet::new();
        for r in &self.rules {
            valid_delegators.insert(r.name.clone());
        }
        for h in &self.holdings {
            valid_delegators.insert(h.name.clone());
        }
        for d in &self.deontics {
            valid_delegators.insert(d.name.clone());
            for c in &d.decl.clauses {
                if c.kind == NormKind::Power {
                    valid_delegators.insert(format!("{}::{}", d.name, c.id));
                }
            }
        }

        let mut deleg_edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut spans_by_node: BTreeMap<String, Span> = BTreeMap::new();

        for r in self.rules.clone() {
            spans_by_node.insert(r.name.clone(), r.decl.span.clone());
            for dep in &r.decl.delegated_by {
                if is_internal_delegation_ref(dep) && !valid_delegators.contains(dep) {
                    self.err(
                        "E0307",
                        format!(
                            "rule `{}` references unknown delegating authority or power `{dep}`",
                            r.name
                        ),
                        r.decl.span.clone(),
                    );
                } else {
                    let parent = dep.split("::").next().unwrap_or(dep).to_string();
                    deleg_edges.entry(r.name.clone()).or_default().push(parent);
                }
            }
        }
        for d in self.deontics.clone() {
            spans_by_node.insert(d.name.clone(), d.decl.span.clone());
            for dep in &d.decl.delegated_by {
                if is_internal_delegation_ref(dep) && !valid_delegators.contains(dep) {
                    self.err(
                        "E0307",
                        format!(
                            "deontic `{}` references unknown delegating authority or power `{dep}`",
                            d.name
                        ),
                        d.decl.span.clone(),
                    );
                } else {
                    let parent = dep.split("::").next().unwrap_or(dep).to_string();
                    deleg_edges.entry(d.name.clone()).or_default().push(parent);
                }
            }
        }
        for interp in &interps {
            for dep in &interp.delegated_by {
                if is_internal_delegation_ref(dep) && !valid_delegators.contains(dep) {
                    self.err(
                        "E0307",
                        format!(
                            "interpretation `{}` references unknown delegating authority or power `{dep}`",
                            interp.name
                        ),
                        interp.decl.span.clone(),
                    );
                }
            }
        }

        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut stack: BTreeSet<String> = BTreeSet::new();
        let nodes: Vec<String> = deleg_edges.keys().cloned().collect();
        for node in nodes {
            if !visited.contains(&node)
                && Self::detect_delegation_cycle(&node, &deleg_edges, &mut visited, &mut stack)
            {
                let span = spans_by_node.get(&node).cloned().unwrap_or_default();
                self.err(
                    "E0308",
                    format!("cyclic `delegated_by` chain involving `{node}`"),
                    span,
                );
            }
        }
    }

    fn detect_delegation_cycle(
        node: &str,
        edges: &BTreeMap<String, Vec<String>>,
        visited: &mut BTreeSet<String>,
        stack: &mut BTreeSet<String>,
    ) -> bool {
        visited.insert(node.to_string());
        stack.insert(node.to_string());
        if let Some(parents) = edges.get(node) {
            for parent in parents {
                if stack.contains(parent) {
                    return true;
                }
                if !visited.contains(parent)
                    && Self::detect_delegation_cycle(parent, edges, visited, stack)
                {
                    return true;
                }
            }
        }
        stack.remove(node);
        false
    }

    fn check_interpretation_body(&mut self, interp_idx: usize) {
        let interp = self.interpretations[interp_idx].clone();
        let mut env: BTreeMap<String, Ty> = BTreeMap::new();
        for (pname, pty) in &interp.param_types {
            env.insert(pname.clone(), pty.clone());
        }
        for party in &self.parties {
            env.insert(party.clone(), Ty::Party);
        }
        let mut inferred_adjs: BTreeSet<String> = BTreeSet::new();
        let mut sites: Vec<DiscretionarySite> = Vec::new();
        let body_ty = self.check_block(
            &interp.decl.body,
            &env,
            &interp.return_type,
            &interp.name,
            &mut inferred_adjs,
            &mut sites,
        );
        if let Err(msg) = body_ty.is_assignable_to(&interp.return_type) {
            self.err(
                "E0102",
                format!(
                    "interpretation `{}` return type mismatch: {msg}",
                    interp.name
                ),
                interp.decl.body.span.clone(),
            );
        }
        if !inferred_adjs.is_empty() {
            self.err(
                "E0201",
                format!(
                    "statutory interpretation `{}` must be deterministic (cannot contain nested discretionary blocks for {:?})",
                    interp.name, inferred_adjs
                ),
                interp.decl.span.clone(),
            );
        }
    }

    fn check_deontics(&mut self) {
        // Collect all non-derogable prohibitions & Hohfeldian immunities from higher-authority deontics
        let mut banned_actions: Vec<(String, AuthorityTier, String, Span)> = Vec::new();
        let mut protected_immunities: Vec<(String, AuthorityTier, String, String, Span)> =
            Vec::new();
        for d in &self.deontics {
            let mode = d.preemption.normalize(d.non_derogable);
            if mode.is_non_derogable_floor() {
                for c in &d.decl.clauses {
                    if c.kind == NormKind::Prohibition {
                        banned_actions.push((
                            c.action.name.clone(),
                            d.authority.clone(),
                            d.name.clone(),
                            c.span.clone(),
                        ));
                    } else if c.kind == NormKind::Immunity {
                        protected_immunities.push((
                            c.action.name.clone(),
                            d.authority.clone(),
                            d.name.clone(),
                            c.id.clone(),
                            c.span.clone(),
                        ));
                    }
                }
            }
        }

        // Check every deontic block (including nested `on_breach` cascades) for lower-authority
        // floor (E0303) & Hohfeldian immunity (E0306) violations
        let deontics_copy = self.deontics.clone();
        for d in &deontics_copy {
            self.check_deontic_clauses_recursive(
                &d.decl.clauses,
                &d.name,
                &d.authority,
                &banned_actions,
                &protected_immunities,
            );
        }
    }

    fn check_deontic_clauses_recursive(
        &mut self,
        clauses: &[juris_syntax::ast::DeonticClause],
        deontic_name: &str,
        deontic_auth: &AuthorityTier,
        banned_actions: &[(String, AuthorityTier, String, Span)],
        protected_immunities: &[(String, AuthorityTier, String, String, Span)],
    ) {
        for c in clauses {
            if let Some(dl) = &c.deadline {
                if let Some(cal) = &dl.business_days_calendar {
                    self.validate_calendar_name(
                        cal,
                        &format!("deontic clause `{deontic_name}.{}`", c.id),
                        &dl.span,
                    );
                }
                if let Some((_, cal)) = &dl.rollover {
                    self.validate_calendar_name(
                        cal,
                        &format!("deontic clause `{deontic_name}.{}` rollover", c.id),
                        &dl.span,
                    );
                }
            }
            if matches!(
                c.kind,
                NormKind::Permission | NormKind::Obligation | NormKind::Power
            ) {
                for (banned, ban_auth, ban_src, ban_span) in banned_actions {
                    if &c.action.name == banned && deontic_auth.rank() < ban_auth.rank() {
                        self.err_with_related(
                            "E0303",
                            format!(
                                "non-derogable statutory floor violation: clause `{}` in `{deontic_name}` ({deontic_auth}) attempts to permit/require/empower `{banned}`, which is prohibited by non-derogable `{ban_src}` ({ban_auth})",
                                c.id
                            ),
                            c.span.clone(),
                            format!(
                                "non_derogable prohibition of `{banned}` in `{ban_src}` ({ban_auth}) declared here"
                            ),
                            ban_span.clone(),
                        );
                    }
                }
                for (shielded, imm_auth, imm_src, imm_id, imm_span) in protected_immunities {
                    if &c.action.name == shielded && deontic_auth.rank() < imm_auth.rank() {
                        self.err_with_related(
                            "E0306",
                            format!(
                                "Hohfeldian immunity violation: clause `{}` in `{deontic_name}` ({deontic_auth}) attempts to exercise `{shielded}`, against which `{imm_src}.{imm_id}` ({imm_auth}) confers immunity",
                                c.id
                            ),
                            c.span.clone(),
                            format!(
                                "protected immunity `{imm_src}.{imm_id}` (`immune_from {shielded}`, {imm_auth}) declared here"
                            ),
                            imm_span.clone(),
                        );
                    }
                }
            }
            if let Some(bh) = &c.on_breach {
                match bh.as_ref() {
                    juris_syntax::ast::BreachHandler::Clause(sub) => {
                        self.check_deontic_clauses_recursive(
                            std::slice::from_ref(sub.as_ref()),
                            deontic_name,
                            deontic_auth,
                            banned_actions,
                            protected_immunities,
                        );
                    }
                    juris_syntax::ast::BreachHandler::Block(subs) => {
                        self.check_deontic_clauses_recursive(
                            subs,
                            deontic_name,
                            deontic_auth,
                            banned_actions,
                            protected_immunities,
                        );
                    }
                    juris_syntax::ast::BreachHandler::Remedy(actions) => {
                        for act in actions {
                            for (banned, ban_auth, ban_src, ban_span) in banned_actions {
                                if &act.name == banned && deontic_auth.rank() < ban_auth.rank() {
                                    self.err_with_related(
                                        "E0303",
                                        format!(
                                            "non-derogable statutory floor violation: breach remedy in clause `{}` of `{deontic_name}` ({deontic_auth}) invokes `{banned}`, which is prohibited by non-derogable `{ban_src}` ({ban_auth})",
                                            c.id
                                        ),
                                        c.span.clone(),
                                        format!(
                                            "non_derogable prohibition of `{banned}` in `{ban_src}` ({ban_auth}) declared here"
                                        ),
                                        ban_span.clone(),
                                    );
                                }
                            }
                            for (shielded, imm_auth, imm_src, imm_id, imm_span) in
                                protected_immunities
                            {
                                if &act.name == shielded && deontic_auth.rank() < imm_auth.rank() {
                                    self.err_with_related(
                                        "E0306",
                                        format!(
                                            "Hohfeldian immunity violation: breach remedy in clause `{}` of `{deontic_name}` ({deontic_auth}) invokes `{shielded}`, against which `{imm_src}.{imm_id}` ({imm_auth}) confers immunity",
                                            c.id
                                        ),
                                        c.span.clone(),
                                        format!(
                                            "protected immunity `{imm_src}.{imm_id}` (`immune_from {shielded}`, {imm_auth}) declared here"
                                        ),
                                        imm_span.clone(),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn check_verifies_and_tests(&mut self) {
        let verifies = self.verifies.clone();
        for v in &verifies {
            if let VerifyKind::Forall { vars, guard, body } = &v.kind {
                let mut env = BTreeMap::new();
                for var in vars {
                    let ty = self.resolve_type(&var.ty);
                    env.insert(var.name.clone(), ty);
                }
                let mut adjs = BTreeSet::new();
                let mut sites = Vec::new();
                if let Some(g) = guard {
                    let gty = self.check_expr(g, &mut env, &v.name, &mut adjs, &mut sites);
                    if *gty.base_type() != Ty::Bool && !matches!(gty, Ty::Any) {
                        self.err(
                            "E0501",
                            format!("verify `{}` guard must be Bool, found `{gty}`", v.name),
                            g.span.clone(),
                        );
                    }
                }
                let bty = self.check_expr(body, &mut env, &v.name, &mut adjs, &mut sites);
                if *bty.base_type() != Ty::Bool && !matches!(bty, Ty::Any) {
                    self.err(
                        "E0502",
                        format!("verify `{}` body must be Bool, found `{bty}`", v.name),
                        body.span.clone(),
                    );
                }
            } else if let VerifyKind::DeonticConsistent { target } = &v.kind
                && !self.deontics.iter().any(|d| &d.name == target)
            {
                self.err(
                    "E0503",
                    format!(
                        "verify `{}` references unknown deontic contract `{target}`",
                        v.name
                    ),
                    v.span.clone(),
                );
            } else if let VerifyKind::PreemptionSound {
                target: Some(target),
            } = &v.kind
                && !self.rules.iter().any(|r| &r.name == target)
            {
                self.err(
                    "E0503",
                    format!(
                        "verify `{}` references unknown rule `{target}` in `preemption_sound`",
                        v.name
                    ),
                    v.span.clone(),
                );
            }
        }

        let optimizes = self.optimizes.clone();
        for o in &optimizes {
            let mut env = BTreeMap::new();
            for var in &o.vars {
                let ty = self.resolve_type(&var.ty);
                env.insert(var.name.clone(), ty);
            }
            let mut adjs = BTreeSet::new();
            let mut sites = Vec::new();
            if let Some(g) = &o.guard {
                let gty = self.check_expr(g, &mut env, &o.name, &mut adjs, &mut sites);
                if *gty.base_type() != Ty::Bool && !matches!(gty, Ty::Any) {
                    self.err(
                        "E0504",
                        format!("optimize `{}` guard must be Bool, found `{gty}`", o.name),
                        g.span.clone(),
                    );
                }
            }
            let oty = self.check_expr(&o.objective, &mut env, &o.name, &mut adjs, &mut sites);
            let ordered_numeric = matches!(
                oty.base_type(),
                Ty::Int
                    | Ty::Decimal
                    | Ty::Money(_)
                    | Ty::Percent
                    | Ty::Physical(_)
                    | Ty::Duration
                    | Ty::Any
            );
            if !ordered_numeric {
                self.err(
                    "E0505",
                    format!(
                        "optimize `{}` objective must be an ordered numeric type (Money, Decimal, Percent, Int, Physical, Duration), found `{oty}`",
                        o.name
                    ),
                    o.objective.span.clone(),
                );
            }
        }
    }

    fn resolve_calendars(&mut self) {
        let names: Vec<String> = self.raw_calendars.keys().cloned().collect();
        for name in names {
            let mut visiting = Vec::new();
            let _ = self.resolve_calendar_chain(&name, &mut visiting);
        }
    }

    fn resolve_calendar_chain(
        &mut self,
        name: &str,
        visiting: &mut Vec<String>,
    ) -> Option<ResolvedCalendar> {
        if let Some(done) = self.calendars.get(name) {
            return Some(done.clone());
        }
        if let Some(builtin) = builtin_calendar(name) {
            return Some(builtin);
        }
        let (source_file, decl) = self.raw_calendars.get(name)?.clone();
        if visiting.iter().any(|v| v == name) {
            self.err(
                "E0151",
                format!(
                    "cyclic calendar inheritance detected: {} -> {name}",
                    visiting.join(" -> ")
                ),
                decl.span.clone(),
            );
            return None;
        }
        visiting.push(name.to_string());

        let (mut weekends, mut observed, mut holidays) = if let Some(parent_name) = &decl.extends {
            if let Some(parent) = self.resolve_calendar_chain(parent_name, visiting) {
                (parent.weekends, parent.observed, parent.holidays)
            } else {
                if !self.raw_calendars.contains_key(parent_name)
                    && builtin_calendar(parent_name).is_none()
                {
                    self.err(
                        "E0151",
                        format!(
                            "calendar `{name}` extends unknown parent calendar `{parent_name}` (built-ins: {})",
                            BUILTIN_CALENDAR_NAMES.join(", ")
                        ),
                        decl.span.clone(),
                    );
                }
                visiting.pop();
                return None;
            }
        } else {
            (
                vec![Weekday::Saturday, Weekday::Sunday],
                ObservedPolicy::NearestWeekday,
                Vec::new(),
            )
        };

        if let Some(w) = &decl.weekends {
            let mut dedup = Vec::new();
            for wd in w {
                if !dedup.contains(wd) {
                    dedup.push(*wd);
                }
            }
            weekends = dedup;
        }
        if weekends.len() >= 7 {
            self.err(
                "E0151",
                format!(
                    "calendar `{name}` marks all 7 days of the week as weekends; at least one business day per week is required"
                ),
                decl.span.clone(),
            );
            visiting.pop();
            return None;
        }
        if let Some(obs) = decl.observed {
            observed = obs;
        }
        if !decl.exclude.is_empty() {
            holidays.retain(|rule| {
                !decl
                    .exclude
                    .iter()
                    .any(|ex| holiday_rule_matches_exclusion(rule, ex))
            });
        }
        for rule in &decl.holidays {
            if !holidays.contains(rule) {
                holidays.push(rule.clone());
            }
        }

        let resolved = ResolvedCalendar {
            name: name.to_string(),
            source_file,
            weekends,
            observed,
            holidays,
            cite: decl.cite.clone(),
        };
        self.calendars.insert(name.to_string(), resolved.clone());
        visiting.pop();
        Some(resolved)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn check_calendar_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: &Span,
        env: &mut BTreeMap<String, Ty>,
        rule_name: &str,
        adjs: &mut BTreeSet<String>,
        sites: &mut Vec<DiscretionarySite>,
    ) -> Ty {
        match name {
            "day_of_week" => {
                if args.len() != 1 {
                    self.err(
                        "E0153",
                        format!(
                            "`day_of_week(date)` expects 1 argument, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Int;
                }
                let dty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                self.expect_date_arg("day_of_week", &dty, &args[0].span);
                Ty::Int.with_evidence(dty.evidence_standard())
            }
            "is_weekend" => {
                if args.len() != 1 {
                    self.err(
                        "E0153",
                        format!(
                            "`is_weekend(date)` expects 1 argument, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Bool;
                }
                let dty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                self.expect_date_arg("is_weekend", &dty, &args[0].span);
                Ty::Bool.with_evidence(dty.evidence_standard())
            }
            "is_business_day" => {
                if !(1..=2).contains(&args.len()) {
                    self.err(
                        "E0153",
                        format!(
                            "`is_business_day(date [, calendar])` expects 1 or 2 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Bool;
                }
                let dty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                self.expect_date_arg("is_business_day", &dty, &args[0].span);
                if let Some(cal_arg) = args.get(1) {
                    self.validate_calendar_expr(cal_arg, "is_business_day");
                }
                Ty::Bool.with_evidence(dty.evidence_standard())
            }
            "next_business_day" | "prev_business_day" => {
                if !(1..=2).contains(&args.len()) {
                    self.err(
                        "E0153",
                        format!(
                            "`{name}(date [, calendar])` expects 1 or 2 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Date;
                }
                let dty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                self.expect_date_arg(name, &dty, &args[0].span);
                if let Some(cal_arg) = args.get(1) {
                    self.validate_calendar_expr(cal_arg, name);
                }
                Ty::Date.with_evidence(dty.evidence_standard())
            }
            "add_business_days" => {
                if !(2..=3).contains(&args.len()) {
                    self.err(
                        "E0153",
                        format!(
                            "`add_business_days(date, days [, calendar])` expects 2 or 3 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Date;
                }
                let dty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                let nty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                self.expect_date_arg("add_business_days", &dty, &args[0].span);
                if !matches!(nty.base_type(), Ty::Int | Ty::Any) {
                    self.err(
                        "E0153",
                        format!("`add_business_days` day count must be Int, found `{nty}`"),
                        args[1].span.clone(),
                    );
                }
                if let Some(cal_arg) = args.get(2) {
                    self.validate_calendar_expr(cal_arg, "add_business_days");
                }
                Ty::Date.with_evidence(dty.evidence_standard().min(nty.evidence_standard()))
            }
            "business_days_between" => {
                if !(2..=3).contains(&args.len()) {
                    self.err(
                        "E0153",
                        format!(
                            "`business_days_between(start, end [, calendar])` expects 2 or 3 arguments, found {}",
                            args.len()
                        ),
                        span.clone(),
                    );
                    return Ty::Int;
                }
                let aty = self.check_expr(&args[0], env, rule_name, adjs, sites);
                let bty = self.check_expr(&args[1], env, rule_name, adjs, sites);
                self.expect_date_arg("business_days_between", &aty, &args[0].span);
                self.expect_date_arg("business_days_between", &bty, &args[1].span);
                if let Some(cal_arg) = args.get(2) {
                    self.validate_calendar_expr(cal_arg, "business_days_between");
                }
                Ty::Int.with_evidence(aty.evidence_standard().min(bty.evidence_standard()))
            }
            _ => Ty::Any,
        }
    }

    fn expect_date_arg(&mut self, fn_name: &str, ty: &Ty, span: &Span) {
        if !matches!(ty.base_type(), Ty::Date | Ty::Any) {
            self.err(
                "E0153",
                format!("`{fn_name}` expects a Date argument, found `{ty}`"),
                span.clone(),
            );
        }
    }

    fn validate_calendar_expr(&mut self, expr: &Expr, context: &str) {
        match &expr.kind {
            ExprKind::Ident(cname) | ExprKind::StringLit(cname) => {
                self.validate_calendar_name(cname, context, &expr.span);
            }
            _ => {
                self.err(
                    "E0152",
                    format!(
                        "`{context}` calendar argument must be a calendar identifier or name string (e.g., USFederal, USBanking, Weekdays, or a declared `calendar`)"
                    ),
                    expr.span.clone(),
                );
            }
        }
    }

    fn validate_calendar_name(&mut self, name: &str, context: &str, span: &Span) {
        if builtin_calendar(name).is_none() && !self.calendars.contains_key(name) {
            self.err(
                "E0152",
                format!(
                    "{context} references unknown business-day calendar `{name}` (built-ins: {})",
                    BUILTIN_CALENDAR_NAMES.join(", ")
                ),
                span.clone(),
            );
        }
    }
}

fn is_preemption_orderable(ty: &Ty) -> bool {
    matches!(
        ty.base_type(),
        Ty::Bool
            | Ty::Int
            | Ty::Decimal
            | Ty::Money(_)
            | Ty::Percent
            | Ty::Physical(_)
            | Ty::Duration
            | Ty::Any
    )
}

fn format_bound_expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::IntLit(v) => v.to_string(),
        ExprKind::DecimalLit(s) => s.clone(),
        ExprKind::MoneyLit { currency, amount } => {
            if currency == "USD" {
                format!("${amount}")
            } else {
                format!("{currency} {amount}")
            }
        }
        ExprKind::PercentLit(s) => format!("{s}%"),
        ExprKind::DateLit(d) => d.to_string(),
        ExprKind::PhysicalLit { amount, unit } => format!("{amount}.{unit}"),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => format!("-{}", format_bound_expr(expr)),
        _ => "?".to_string(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod authority_tests {
    use super::check_program;
    use juris_syntax::ast::AuthorityTier;
    use juris_syntax::parse_source;

    #[test]
    fn supremacy_clause_ranks_federal_regulation_above_state_statute() {
        assert!(AuthorityTier::Constitution.rank() > AuthorityTier::StatuteFederal.rank());
        assert!(
            AuthorityTier::StatuteFederal.rank()
                > AuthorityTier::RegulationFederal(Some("EPA".into())).rank()
        );
        assert!(
            AuthorityTier::RegulationFederal(Some("EPA".into())).rank()
                > AuthorityTier::StatuteState(Some("CA".into())).rank()
        );
        assert!(
            AuthorityTier::StatuteState(Some("CA".into())).rank()
                > AuthorityTier::RegulationState(Some("CA".into())).rank()
        );
        assert!(
            AuthorityTier::RegulationState(Some("CA".into())).rank()
                > AuthorityTier::Local(Some("SF".into())).rank()
        );
        assert!(AuthorityTier::Local(None).rank() > AuthorityTier::Contract.rank());
    }

    #[test]
    fn federal_regulation_can_preempt_non_derogable_state_statute_but_state_reg_cannot() {
        let valid_preemption = r"
authority Statute(State:CA) non_derogable;
pure rule state_limit(x: Int) -> Int { x }

authority Regulation(Federal:OCC);
pure rule fed_preempt(x: Int) -> Int overrides state_limit { x + 1 }
";
        let prog = parse_source(valid_preemption, "preempt.law").unwrap();
        assert!(check_program(&prog).is_ok());

        let invalid_state_reg = r"
authority Statute(State:CA) non_derogable;
pure rule state_limit(x: Int) -> Int { x }

authority Regulation(State:CA);
pure rule reg_override(x: Int) -> Int overrides state_limit { x + 1 }
";
        let prog2 = parse_source(invalid_state_reg, "invalid_reg.law").unwrap();
        let errs = check_program(&prog2).unwrap_err();
        assert!(
            errs.iter().any(|e| e.code == "E0302"),
            "expected E0302, got {errs:?}"
        );

        let invalid_state_over_fed_reg = r"
authority Regulation(Federal:EPA) non_derogable;
pure rule fed_reg_floor(x: Int) -> Int { x }

authority Statute(State:TX);
pure rule state_override(x: Int) -> Int overrides fed_reg_floor { x + 1 }
";
        let prog3 = parse_source(invalid_state_over_fed_reg, "invalid_state.law").unwrap();
        let errs3 = check_program(&prog3).unwrap_err();
        assert!(
            errs3.iter().any(|e| e.code == "E0302"),
            "expected E0302, got {errs3:?}"
        );
    }
}
