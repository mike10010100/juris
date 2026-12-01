# Commercial Escrow & Statutory Rounding Verification Showcase

## § 1 — Statutory Whole-Dollar Tax Rounding & Presumptions

All tax assessments rounded under statutory whole-dollar rules (`floor_dollars`,
`round_half_up`, `ceil_dollars`) must satisfy exact monotonicity and bracketing
invariants, proved independently by both Z3 (`juris verify`) and the Lean 4.36+
trusted kernel (`juris export --target lean4 --verify`, 0 `sorry`s).

## § 2 — Commercial Escrow Deontic State Machine

Governs buyer funding, seller title delivery, and escrow agent disbursement
under a non-derogable state escrow-protection floor, symbolically model-checked
across all event interleavings, timings, and breach cascades by Z3.

```juris
authority Statute(State) non_derogable;
domain Commercial;

party Buyer, Seller, EscrowAgent;

pure rule rounded_assessment(amount: Money<USD>) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-11-01
{
    round_half_up(amount)
}

pure rule rounding_bracket_holds(amount: Money<USD>) -> Bool
  effective 2026-01-01..
  enacted 2025-11-01
{
    floor_dollars(amount) <= round_half_up(amount)
        && round_half_up(amount) <= ceil_dollars(amount)
}

pure rule rebuttal_semantics(rebutted: Bool) -> Bool
  effective 2026-01-01..
  enacted 2025-11-01
{
    presumed(false, rebuttable_by Buyer at ClearAndConvincing, rebutted)
}

deontic state_escrow_floor()
  effective 2026-01-01..
  enacted 2025-11-01
{
    prohibition no_commingling:
        bearer EscrowAgent
        must_not CommingleTrustFunds
        on_breach => remedy LicenseSuspension + StatutoryDamages($25_000.00)

    prohibition no_unauthorized_release:
        bearer EscrowAgent
        must_not ReleaseWithoutClosing
        on_breach => remedy Restitution + StatutoryDamages($10_000.00)
}

authority Contract;

deontic commercial_escrow(
    buyer: Party,
    seller: Party,
    agent: Party,
    purchase_price: Money<USD>,
)
  effective 2026-01-01..
{
    obligation deposit_earnest_money:
        bearer buyer
        beneficiary agent
        must Pay(purchase_price * 5%) within 3.days of ContractSigned
        on_breach => permission cancel_for_non_deposit:
            bearer seller
            may CancelEscrow

    obligation deliver_clear_title:
        bearer seller
        beneficiary buyer
        must DeliverTitle within 15.days of EarnestDeposited
        on_breach => {
            obligation cure_title_defect:
                bearer seller
                beneficiary buyer
                must CureTitleDefect within 10.days of Breach
                on_breach => remedy RefundEarnest + LiquidatedDamages($5_000.00)
        }

    obligation disburse_closing_funds:
        bearer agent
        beneficiary seller
        must DisburseFunds(purchase_price) within 2.days of ClosingConfirmed
        on_breach => remedy EscrowFeeForfeiture($1_500.00)
}

verify "Whole-dollar rounding brackets floor <= round_half_up <= ceil" {
    forall amt: Money<USD> in $0.00..=$10_000_000.00 {
        rounding_bracket_holds(amt)
    }
}

verify "Rebuttable default-false presumption matches rebuttal boolean" {
    forall r: Bool {
        rebuttal_semantics(r) == r
    }
}

verify "Commercial escrow is symbolically free of Catch-22s, floor violations, and deadlocks" {
    deontic_consistent commercial_escrow
}

test "Statutory rounding and rebuttal rules behave deterministically" {
    assert_eq(rounded_assessment($100.50), $101.00);
    assert_eq(rounded_assessment($100.49), $100.00);
    assert(rounding_bracket_holds($4321.78));
    assert_eq(rebuttal_semantics(false), false);
    assert_eq(rebuttal_semantics(true), true);
}
```
