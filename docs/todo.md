# Todo

Active plan: [Whole-codebase review fixes (2026-12-16)](superpowers/plans/2026-12-16-review-fixes.md).
The findings are in [`reviews/2026-12-16-full-review.md`](reviews/2026-12-16-full-review.md);
the UX overhaul's decisions are in `superpowers/rulings/`. The per-task ledgers (reviews,
reports) are in `.superpowers/sdd/`, which git ignores.

## Review fixes (2026-12-16)

- [x] T1 Data safety: three-way Keep my edits, damage check, small data fixes
- [x] T2 One entry point for model edits; lighter drafts
- [x] T3 AccountsScreen split into a controller and the UI
- [x] T4 Check script and hook, tests, portability (Linux and macOS data folders)
- [x] T5 Docs match the app; clearer errors; data attribution

## Open

- [ ] UX overhaul step 6 (density): planned in
  [`superpowers/plans/2026-12-16-ux-step6-density.md`](superpowers/plans/2026-12-16-ux-step6-density.md),
  not started.
- [ ] Device checks on the phone (KernelSU Next): the APK starts from
  `bankstander-android`; drafts flush on pause; a hung root command ends the job with a
  timeout; the folder listing under mksh and toybox; Keep my edits after playing; Save,
  Copy settings and Restore on the root listing.

## Done

Earlier plans, all complete (their plans are in `superpowers/plans/`): Bankstander
(2026-12-02), review fixes 2026-12-09 (R1 to R9) and 2026-12-14 (T1 to T15), and the UX
overhaul's steps 1 to 5 (2026-12-15 and 2026-12-16; specs in `superpowers/specs/`,
decisions in `superpowers/rulings/`; step 6 is under "Open"). The specs describe the app as
built.
