# Showcase 16: Business-Day Calendars, Legal Holidays & Deadline Rollover

Demonstrates `juris`'s first-class business-day calendar system (`Weekdays`, `USFederal`, `USBanking`, and declarative `calendar` blocks) across federal, banking, and Oregon statutory/contract deadlines:

- **Federal vs. Banking Observance:** `USFederal` (`5 U.S.C. § 6103(a)–(b)` / EO 11582) observes Saturday July 4, 2026 on Friday July 3, while `USBanking` (Federal Reserve `MondayIfSunday`) keeps Friday July 3 open.
- **Declarative State & Agency Calendars:** `calendar OregonLegal extends USFederal` removes Columbus Day (`ORS 187.010`), and `calendar OregonAgency extends OregonLegal` adds Day After Thanksgiving (`nth_weekday(11, Thursday, 4) + 1`, exact even when Nov 1 is a Friday).
- **Deontic Rollover & Business-Day Deadlines:** `CommercialRolloverLease` combines calendar rollover (`within 2.days of MonthStart rollover USFederal`), business-day counting (`within 3.business_days(OregonAgency) of CureNotice`), and preceding rollover (`rollover prev USBanking`).
- **Full Three-Backend Verification & SDK Parity:** Proved universally in Z3 SMT (`verify` 5/5) and Lean 4.36.0 (`0` errors, `0` `sorry`s), simulated via `juris simulate`, and compiled to exact Python, TypeScript, and Rust SDKs.

## Quick Commands

```bash
juris check examples/16_business_day_deadlines/business_day_deadlines.law.md
juris test examples/16_business_day_deadlines/business_day_deadlines.law.md
juris verify examples/16_business_day_deadlines/business_day_deadlines.law.md
juris export examples/16_business_day_deadlines/business_day_deadlines.law.md --target lean4 --verify
juris simulate examples/16_business_day_deadlines/business_day_deadlines.law.md \
  --contract CommercialRolloverLease \
  --params '{"tenant": "Alice", "landlord": "Landlord", "rent": "$2000.00"}' \
  --events @examples/16_business_day_deadlines/events_rollover.json \
  --horizon 2026-12-15
```
